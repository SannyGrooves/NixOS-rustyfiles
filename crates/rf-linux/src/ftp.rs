//! FTP browsing and transfers. Windows has a library for this (rf-win's ftp.rs, the same functions); here the few commands are
//! spoken directly. As there, the connection is not encrypted: SFTP is the one for a server on the internet. Locations are
//! `ftp://[user[:pass]@]host[:port]/path`. Blocking: call off the UI thread.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use parking_lot::Mutex;
use rf_core::{Entry, EntryKind, attrs};

use crate::tr::tr;

const PORT: u16 = 21;
const CONNECT: Duration = Duration::from_secs(10);
/// How long a server may say nothing.
const SILENCE: Duration = Duration::from_secs(60);
const DEEPEST: u32 = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FtpUrl {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub pass: Option<String>,
    /// Always starts with '/', no trailing '/' except for the root.
    pub path: String,
}

pub fn is_ftp(p: &Path) -> bool {
    p.to_str().is_some_and(|s| s.len() > 6 && s.as_bytes()[..6].eq_ignore_ascii_case(b"ftp://"))
}

/// An FTP or SFTP server's location: one that is not on this computer's disks.
pub fn is_remote(p: &Path) -> bool {
    is_ftp(p) || crate::sftp::is_sftp(p)
}

impl FtpUrl {
    pub fn parse(s: &str) -> Option<FtpUrl> {
        let s = s.replace('\\', "/");
        let rest = s.get(..6).filter(|p| p.eq_ignore_ascii_case("ftp://")).map(|_| &s[6..])?;
        let (authority, path) = rest.find('/').map_or((rest, "/"), |i| rest.split_at(i));
        let (login, server) = authority.rsplit_once('@').map_or((None, authority), |(l, s)| (Some(l), s));
        let (user, pass) = match login.map(|l| l.split_once(':').map_or((l, None), |(u, p)| (u, Some(p)))) {
            Some((u, p)) => (Some(u.to_string()), p.map(str::to_string)),
            None => (None, None),
        };
        // (an address in figures is written in brackets: ftp://[::1]:2121/)
        let (host, port) = match server.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) => (h, p.parse().ok()?),
            _ => (server, PORT),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        // (a line end in an address would be a second command to the server)
        if host.is_empty() || s.chars().any(char::is_control) {
            return None;
        }
        let path = path.replace("//", "/");
        let path = path.trim_end_matches('/');
        Some(FtpUrl { host: host.into(), port, user, pass, path: if path.is_empty() { "/".into() } else { path.into() } })
    }

    fn key(&self) -> Key {
        (self.host.to_ascii_lowercase(), self.port, self.user.clone(), self.pass.clone())
    }

    fn server(&self) -> String {
        if self.port == PORT { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }
}

type Login = (String, String);
/// What an address says about signing in: its server, and the name and password in it.
type Key = (String, u16, Option<String>, Option<String>);

/// Logins the user typed ([`set_login`]), until the program closes; never written anywhere.
static LOGINS: LazyLock<Mutex<HashMap<Key, Login>>> = LazyLock::new(Default::default);

/// Signs in with `user` and `password` from now on, wherever `url`'s server is used with the login `url` has (or lacks).
pub fn set_login(url: &str, user: String, password: String) {
    if let Some(u) = FtpUrl::parse(url) {
        LOGINS.lock().insert(u.key(), (user, password));
    }
}

/// A server wants a login before its folder can be listed. Carried in the listing's error text; the address stays out of it, for it
/// can hold a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub url: String,
    pub server: String,
    /// The name in the address: only the password is asked for.
    pub user: Option<String>,
    /// The server's answer to a password that was sent, when there was one.
    pub refused: Option<String>,
}

const MARK: &str = "\u{1}ftp:";

impl Question {
    /// The question the error text of the listing of `url` carries, if it carries one.
    pub fn decode(error: &str, url: &str) -> Option<Question> {
        let refused = match error.strip_prefix(MARK)?.split_once('\n')? {
            ("wrong", answer) => Some(answer.to_string()),
            _ => None,
        };
        let u = FtpUrl::parse(url)?;
        Some(Question { url: url.to_string(), server: u.server(), user: u.user, refused })
    }
}

fn parsed(url: &str) -> Result<FtpUrl> {
    FtpUrl::parse(url).ok_or_else(|| Error::new(ErrorKind::InvalidInput, tr("geçersiz FTP adresi")))
}

/// `e` with the step that it stopped, in the user's words where there are any.
fn at(what: &str, e: Error) -> Error {
    let why = match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => tr("zaman aşımı").to_string(),
        ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => tr("bağlantı kesildi").to_string(),
        _ => e.to_string(),
    };
    Error::new(e.kind(), format!("{what}: {why}"))
}

/// The server's answer to a command: its number, and its last line.
#[derive(Debug, Clone)]
struct Reply {
    code: u16,
    text: String,
}

impl Reply {
    fn ok(self) -> Result<Reply> {
        if self.code < 400 { Ok(self) } else { Err(Error::other(self.text)) }
    }
}

struct Conn {
    ctl: BufReader<TcpStream>,
    peer: SocketAddr,
    /// It has the listing made for programs (MLSD).
    mlsd: bool,
}

enum Refused {
    /// The server answered no. `login`: it wants a login, or another one than it was given.
    Server { answer: String, login: bool },
    Other(Error),
}

impl From<Error> for Refused {
    fn from(e: Error) -> Self {
        Refused::Other(e)
    }
}

impl From<Refused> for Error {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Server { answer, .. } => Error::other(format!("{}: {answer}", tr("FTP bağlantısı"))),
            Refused::Other(e) => at(tr("FTP bağlantısı"), e),
        }
    }
}

/// Whether the answer to a login says that another one is wanted. A server that is full, or takes only encrypted logins, says no
/// with the same number.
fn wants_login(r: &Reply) -> bool {
    let text = r.text.to_ascii_lowercase();
    matches!(r.code, 530 | 430 | 332 | 532) && !["tls", "ssl", "encrypt", "too many"].iter().any(|w| text.contains(w))
}

impl Conn {
    fn open(host: &str, port: u16) -> Result<Conn> {
        let mut last = Error::other(tr("sunucu adı çözülemedi"));
        for a in (host, port).to_socket_addrs().map_err(|_| Error::other(tr("sunucu adı çözülemedi")))? {
            match TcpStream::connect_timeout(&a, CONNECT) {
                Ok(s) => {
                    s.set_read_timeout(Some(SILENCE))?;
                    s.set_write_timeout(Some(SILENCE))?;
                    let mut c = Conn { ctl: BufReader::new(s), peer: a, mlsd: false };
                    c.answer()?.ok()?;
                    return Ok(c);
                }
                Err(e) if e.kind() == ErrorKind::TimedOut => last = e,
                Err(_) => last = Error::other(tr("sunucuya bağlanılamadı")),
            }
        }
        Err(last)
    }

    /// Reads one answer. One of several lines starts with "123-" and ends with the line that starts with "123 ".
    fn answer(&mut self) -> Result<Reply> {
        let mut first: Option<String> = None;
        let mut read = 0;
        loop {
            let mut raw = Vec::new();
            // (a line that never ends must not fill the memory)
            let n = (&mut self.ctl).take(8192).read_until(b'\n', &mut raw)?;
            read += n;
            if n == 0 || read > 1 << 20 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            let line: String = String::from_utf8_lossy(&raw).chars().filter(|c| !c.is_control()).collect();
            let number = line.get(..3).filter(|c| c.bytes().all(|b| b.is_ascii_digit()));
            match (&first, number) {
                (None, Some(c)) if line.as_bytes().get(3) == Some(&b'-') => first = Some(c.to_string()),
                (None, None) => return Err(Error::new(ErrorKind::InvalidData, line)),
                (Some(f), Some(c)) if f != c || line.as_bytes().get(3) == Some(&b'-') => {}
                (Some(_), None) => {}
                (_, Some(c)) => return Ok(Reply { code: c.parse().unwrap_or(500), text: line.chars().take(200).collect() }),
            }
        }
    }

    /// Sends a command and gives the answer, whatever it is.
    fn ask(&mut self, command: &str) -> Result<Reply> {
        // (a name with a line end in it would be a second command)
        if command.chars().any(char::is_control) {
            return Err(Error::new(ErrorKind::InvalidInput, format!("{command:?}")));
        }
        self.ctl.get_mut().write_all(format!("{command}\r\n").as_bytes())?;
        self.answer()
    }

    fn sign_in(u: &FtpUrl, typed: Option<Login>) -> std::result::Result<Conn, Refused> {
        let mut c = Conn::open(&u.host, u.port)?;
        let anonymous = typed.is_none() && u.user.is_none();
        let (user, pass) = typed.unwrap_or_else(|| (u.user.clone().unwrap_or_else(|| "anonymous".into()), u.pass.clone().unwrap_or_default()));
        let mut r = c.ask(&format!("USER {user}"))?;
        if r.code == 331 {
            r = c.ask(&format!("PASS {}", if anonymous { "anonymous@" } else { &pass }))?;
        }
        if r.code >= 300 {
            let login = wants_login(&r);
            return Err(Refused::Server { answer: r.text, login });
        }
        c.ask("TYPE I")?.ok()?;
        c.ctl.get_mut().write_all(b"FEAT\r\n")?;
        c.mlsd = c.features()?;
        // (the names are sent in UTF-8 whatever it says: a server that does not know the word keeps the bytes as they are)
        c.ask("OPTS UTF8 ON")?;
        Ok(c)
    }

    /// The answer to FEAT, a line for each thing the server knows: whether one is MLST.
    fn features(&mut self) -> Result<bool> {
        let mut found = false;
        for _ in 0..200 {
            let mut raw = Vec::new();
            if (&mut self.ctl).take(8192).read_until(b'\n', &mut raw)? == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            found |= raw.trim_ascii().to_ascii_uppercase().starts_with(b"MLST");
            if raw.len() > 3 && raw[..3].iter().all(u8::is_ascii_digit) && raw[3] == b' ' {
                return Ok(found);
            }
        }
        Err(ErrorKind::InvalidData.into())
    }

    /// Opens the second connection, which the data goes over, and gives the command that uses it.
    fn data(&mut self, command: &str) -> Result<TcpStream> {
        let r = self.ask("EPSV")?;
        let port = if r.code == 229 {
            // 229 Entering Extended Passive Mode (|||6446|)
            r.text.rsplit('|').nth(1).and_then(|p| p.parse().ok())
        } else {
            // 227 Entering Passive Mode (10,0,0,5,25,46)
            let r = self.ask("PASV")?.ok()?;
            let numbers: Vec<u16> = r.text[3..].split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
            numbers.last_chunk::<2>().filter(|n| n.iter().all(|n| *n < 256)).map(|[hi, lo]| hi << 8 | lo)
        };
        let port = port.ok_or_else(|| Error::new(ErrorKind::InvalidData, r.text))?;
        // (always to the server itself: behind a router it names an address nobody can reach, and a bad one could name another's)
        let s = TcpStream::connect_timeout(&SocketAddr::new(self.peer.ip(), port), CONNECT)?;
        s.set_read_timeout(Some(SILENCE))?;
        s.set_write_timeout(Some(SILENCE))?;
        self.ask(command)?.ok()?;
        Ok(s)
    }

    fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        self.ask(&format!("CWD {path}"))?.ok()?;
        let mut raw = Vec::new();
        self.data(if self.mlsd { "MLSD" } else { "LIST" })?.take(256 << 20).read_to_end(&mut raw)?;
        self.answer()?.ok()?;
        let read = if self.mlsd { mlsd_line } else { list_line };
        let mut out: Vec<Entry> = raw.split(|b| *b == b'\n').filter_map(|l| read(&text(l.trim_ascii_end()))).collect();
        // what a link leads to is in no listing: a folder is what can be gone into
        for e in out.iter_mut().filter(|e| e.link).take(100) {
            if self.ask(&format!("CWD {}", join(path, &e.name)))?.code < 300 {
                *e = Entry { link: true, ..entry(&e.name, true, 0, e.modified_ms) };
            }
        }
        Ok(out)
    }

    fn delete(&mut self, path: &str, is_dir: bool, depth: u32) -> Result<()> {
        // A link to a folder is deleted as a file is. Emptied as a folder, what it leads to would lose everything in it, and not
        // every server says which ones are links: so this is tried first, and a real folder refuses it.
        let r = self.ask(&format!("DELE {path}"))?;
        if r.code < 300 || !is_dir {
            return r.ok().map(drop);
        }
        if depth > DEEPEST {
            return Err(Error::other(tr("FTP silme: klasörler çok derin")));
        }
        for e in self.list(path)? {
            self.delete(&join(path, &e.name), e.is_dir() && !e.link, depth + 1)?;
        }
        // (out of the folder first: some servers keep the one they are in)
        self.ask("CWD /")?;
        self.ask(&format!("RMD {path}"))?.ok().map(drop)
    }

    fn fetch(&mut self, path: &str, is_dir: bool, local: &Path, depth: u32) -> Result<()> {
        if !is_dir {
            let mut from = self.data(&format!("RETR {path}"))?;
            let mut to = std::fs::File::create(local)?;
            let r = std::io::copy(&mut from, &mut to).and_then(|_| self.answer()?.ok());
            if r.is_err() {
                // half a file is not left behind as if it were the whole one
                let _ = std::fs::remove_file(local);
            }
            return r.map(drop);
        }
        if depth > DEEPEST {
            return Err(Error::other(tr("FTP indirme: klasörler çok derin")));
        }
        std::fs::create_dir_all(local)?;
        for e in self.list(path)? {
            // (a link to a folder can lead back to where it stands)
            if e.link && e.is_dir() {
                continue;
            }
            self.fetch(&join(path, &e.name), e.is_dir(), &local.join(&*e.name), depth + 1)?;
        }
        Ok(())
    }

    fn store(&mut self, local: &Path, path: &str) -> Result<()> {
        let mut from = std::fs::File::open(local)?;
        let mut to = self.data(&format!("STOR {path}"))?;
        std::io::copy(&mut from, &mut to)?;
        to.shutdown(std::net::Shutdown::Write)?;
        drop(to);
        self.answer()?.ok().map(drop)
    }

    fn store_tree(&mut self, local: &Path, path: &str) -> Result<()> {
        if !local.is_dir() {
            return self.store(local, path);
        }
        // (already there: written into; anything else shows when its files fail)
        self.ask(&format!("MKD {path}"))?;
        for e in std::fs::read_dir(local)? {
            let e = e?;
            // (a link to a folder can lead back to where it stands)
            if e.file_type()?.is_symlink() && e.path().is_dir() {
                continue;
            }
            self.store_tree(&e.path(), &join(path, &e.file_name().to_string_lossy()))?;
        }
        Ok(())
    }
}

/// A line of a listing. One that is not UTF-8 is in an old server's own letters: Latin ones are the likeliest.
fn text(raw: &[u8]) -> String {
    std::str::from_utf8(raw).map_or_else(|_| raw.iter().map(|b| *b as char).collect(), str::to_string)
}

fn join(dir: &str, name: &str) -> String {
    if dir == "/" { format!("/{name}") } else { format!("{dir}/{name}") }
}

/// A name that is one name in one folder, here and on the server. (The server says it, and it becomes a path on this computer.)
fn is_leaf(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

fn entry(name: &str, dir: bool, size: u64, modified: i64) -> Entry {
    let a = if dir { attrs::DIRECTORY } else { 0 } | if name.starts_with('.') { attrs::HIDDEN } else { 0 };
    Entry::new(name, if dir { EntryKind::Dir } else { EntryKind::File }, if dir { 0 } else { size }, modified, 0, a)
}

/// "type=file;size=12;modify=20261223201500; Kick.wav"
fn mlsd_line(l: &str) -> Option<Entry> {
    let (facts, name) = l.split_once(' ')?;
    let fact = |k: &str| facts.split(';').find_map(|f| f.split_once('=').filter(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v));
    let kind = fact("type")?.to_ascii_lowercase();
    if !is_leaf(name) || matches!(kind.as_str(), "cdir" | "pdir") {
        return None;
    }
    let time = fact("modify").and_then(|t| chrono::NaiveDateTime::parse_from_str(t.get(..14)?, "%Y%m%d%H%M%S").ok());
    let mut e = entry(name, kind == "dir", fact("size").and_then(|s| s.parse().ok()).unwrap_or(0), time.map_or(0, |t| t.and_utc().timestamp_millis()));
    e.link = kind.contains("link");
    Some(e)
}

/// A line of LIST, which was made for people: as `ls -l` writes it, or as DOS did.
fn list_line(l: &str) -> Option<Entry> {
    use chrono::{Datelike as _, NaiveDate};
    // each word with where it begins
    let words: Vec<(usize, &str)> = l.split(' ').scan(0, |at, w| Some((std::mem::replace(at, *at + w.len() + 1), w))).filter(|w| !w.1.is_empty()).collect();
    let word = |i: usize| words.get(i).map(|w| w.1);
    let ms = |d: NaiveDate, h: u32, m: u32| d.and_hms_opt(h, m, 0).map_or(0, |t| t.and_utc().timestamp_millis());
    let time = |s: &str| s.get(..5).and_then(|s| s.split_once(':')).and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)));
    let first = word(0)?;
    if first.as_bytes()[0].is_ascii_digit() {
        // 12-23-26  08:15PM       <DIR>          songs
        let mut d = first.split('-').map(|n| n.parse::<i32>().ok());
        let (m, day, y) = (d.next()??, d.next()??, d.next()??);
        let (mut h, min) = time(word(1)?)?;
        match word(1)?.get(5..) {
            Some("PM") if h < 12 => h += 12,
            Some("AM") if h == 12 => h = 0,
            _ => {}
        }
        let size = word(2)?;
        // the name is all that follows, blanks in it too
        let name = l.get(words.get(3)?.0..)?;
        let date = NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, m as u32, day as u32);
        return is_leaf(name).then(|| entry(name, size == "<DIR>", size.parse().unwrap_or(0), date.map_or(0, |d| ms(d, h, min))));
    }
    // drwxr-xr-x   2 me  users   4096 Dec 23 20:15 songs     (some leave the group out: the month is the landmark)
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let kind = first.as_bytes()[0];
    if !matches!(kind, b'd' | b'-' | b'l') {
        return None;
    }
    let is_day = |i: usize| word(i).and_then(|d| d.parse::<u32>().ok()).is_some_and(|d| (1..=31).contains(&d));
    let at = (3..words.len()).find(|&i| MONTHS.contains(&words[i].1) && word(i - 1).is_some_and(|s| s.parse::<u64>().is_ok()) && is_day(i + 1))?;
    let (month, day) = (MONTHS.iter().position(|m| *m == words[at].1)? as u32 + 1, word(at + 1)?.parse().ok()?);
    let when = word(at + 2)?;
    // (one blank after the time, then the name: more of them belong to it)
    let name = l.get(words[at + 2].0 + when.len() + 1..)?;
    let (name, link) = if kind == b'l' { (name.split_once(" -> ").map_or(name, |n| n.0), true) } else { (name, false) };
    let modified = match time(when) {
        // a time and no year is within the last twelve months
        Some((h, m)) => {
            let today = chrono::Utc::now().date_naive();
            let this = NaiveDate::from_ymd_opt(today.year(), month, day).filter(|d| *d <= today + chrono::Days::new(1));
            this.or_else(|| NaiveDate::from_ymd_opt(today.year() - 1, month, day)).map_or(0, |d| ms(d, h, m))
        }
        None => when.parse().ok().and_then(|y| NaiveDate::from_ymd_opt(y, month, day)).map_or(0, |d| ms(d, 0, 0)),
    };
    is_leaf(name).then(|| Entry { link, ..entry(name, kind == b'd', word(at - 1).and_then(|s| s.parse().ok()).unwrap_or(0), modified) })
}

fn connect(u: &FtpUrl) -> Result<Conn> {
    let typed = LOGINS.lock().get(&u.key()).cloned();
    Ok(Conn::sign_in(u, typed)?)
}

/// Does `work` on a connection of its own.
fn on<T>(url: &str, what: &'static str, work: impl FnOnce(&mut Conn, &FtpUrl) -> Result<T>) -> Result<T> {
    let u = parsed(url)?;
    let mut c = connect(&u)?;
    let r = work(&mut c, &u).map_err(|e| at(tr(what), e));
    let _ = c.ctl.get_mut().write_all(b"QUIT\r\n");
    r
}

/// Lists a remote directory.
pub fn list(url: &str) -> Result<Vec<Entry>> {
    on(url, "FTP listeleme", |c, u| c.list(&u.path))
}

/// [`list`] for a folder on show: the error is a [`Question`] when the server wants a login.
pub fn list_or_ask(url: &str) -> Result<Vec<Entry>> {
    let u = parsed(url)?;
    let typed = LOGINS.lock().get(&u.key()).cloned();
    match Conn::sign_in(&u, typed.clone()) {
        Ok(mut c) => c.list(&u.path).map_err(|e| at(tr("FTP listeleme"), e)),
        Err(Refused::Server { answer, login }) => {
            // a refused login is not tried again, unless another folder's question was answered meanwhile
            let mut kept = LOGINS.lock();
            if typed.is_some() && kept.get(&u.key()) == typed.as_ref() {
                kept.remove(&u.key());
            }
            if !login {
                return Err(Refused::Server { answer, login }.into());
            }
            let sent = typed.is_some() || u.pass.as_ref().is_some_and(|p| !p.is_empty());
            Err(Error::other(format!("{MARK}{}\n{answer}", if sent { "wrong" } else { "ask" })))
        }
        Err(e) => Err(e.into()),
    }
}

/// Deletes `url`: a file, or a directory with all it holds.
pub fn delete(url: &str, is_dir: bool) -> Result<()> {
    on(url, "FTP silme", |c, u| c.delete(&u.path, is_dir, 0))
}

/// Renames the item at `url` inside its folder.
pub fn rename(url: &str, new_name: &str) -> Result<()> {
    on(url, "FTP yeniden adlandırma", |c, u| {
        if !is_leaf(new_name) {
            return Err(Error::new(ErrorKind::InvalidInput, new_name));
        }
        let dir = u.path.rsplit_once('/').map_or("/", |(p, _)| if p.is_empty() { "/" } else { p });
        c.ask(&format!("RNFR {}", u.path))?.ok()?;
        c.ask(&format!("RNTO {}", join(dir, new_name)))?.ok().map(drop)
    })
}

/// Makes the directory `name` inside `dir_url`.
pub fn make_dir(dir_url: &str, name: &str) -> Result<()> {
    on(dir_url, "FTP klasör oluşturma", |c, u| c.ask(&format!("MKD {}", join(&u.path, name)))?.ok().map(drop))
}

/// Downloads `url` into the local folder `dest_dir` under its own name: a file, or a directory with all it holds.
pub fn download_into(url: &str, is_dir: bool, dest_dir: &Path) -> Result<PathBuf> {
    on(url, "FTP indirme", |c, u| {
        let name = u.path.rsplit('/').next().filter(|n| is_leaf(n)).unwrap_or("ftp");
        let local = dest_dir.join(name);
        c.fetch(&u.path, is_dir, &local, 0)?;
        Ok(local)
    })
}

/// Downloads `url` (a file) to `dest`.
pub fn download(url: &str, dest: &Path) -> Result<()> {
    on(url, "FTP indirme", |c, u| c.fetch(&u.path, false, dest, 0))
}

fn name_of(local: &Path) -> Result<String> {
    Ok(local.file_name().ok_or_else(|| Error::new(ErrorKind::InvalidInput, tr("dosya adı yok")))?.to_string_lossy().into_owned())
}

/// Uploads a local file into the remote directory `dir_url`.
pub fn upload(local: &Path, dir_url: &str) -> Result<()> {
    upload_tree_as(local, dir_url, &name_of(local)?)
}

/// Uploads the local file or folder `local` into the remote directory `dir_url` (a folder that is already there is written into).
pub fn upload_tree(local: &Path, dir_url: &str) -> Result<()> {
    upload_tree_as(local, dir_url, &name_of(local)?)
}

/// [`upload_tree`] under the name `name`.
pub fn upload_tree_as(local: &Path, dir_url: &str, name: &str) -> Result<()> {
    if !is_leaf(name) {
        return Err(Error::new(ErrorKind::InvalidInput, format!("FTP upload: {name:?}: not a name in one folder")));
    }
    let u = parsed(dir_url)?;
    connect(&u)?.store_tree(local, &join(&u.path, name)).map_err(|e| Error::new(e.kind(), tr("FTP yükleme: {error}").replace("{error}", &e.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A small server for the folder `root`, for user "me" with password "pw". `old`: it knows neither MLSD nor EPSV.
    fn serve(root: PathBuf, old: bool) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let root = root.clone();
                std::thread::spawn(move || session(s, &root, old));
            }
        });
        port
    }

    fn session(s: TcpStream, root: &Path, old: bool) -> Option<()> {
        let mut out = s.try_clone().ok()?;
        let mut say = |t: &str| out.write_all(format!("{t}\r\n").as_bytes()).ok();
        say("220-hello\r\n220 there")?;
        let (mut cwd, mut data, mut from) = (PathBuf::from("/"), None::<TcpListener>, PathBuf::new());
        for line in BufReader::new(s).lines() {
            let line = line.ok()?;
            let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
            let there = root.join(cwd.join(arg).strip_prefix("/").unwrap());
            let done = |ok: std::io::Result<()>| if ok.is_ok() { "250 done" } else { "550 no" };
            match cmd {
                "USER" => say("331 password")?,
                "PASS" if arg == "pw" => say("230 in")?,
                "PASS" => say("530 Login incorrect.")?,
                "FEAT" if old => say("500 what")?,
                "FEAT" => say("211-Features\r\n MLST type*;size*;\r\n211 End")?,
                "CWD" if there.is_dir() => {
                    cwd = cwd.join(arg);
                    say("250 ok")?
                }
                "CWD" => say("550 no such folder")?,
                "EPSV" if old => say("500 what")?,
                "EPSV" | "PASV" => {
                    let l = TcpListener::bind("127.0.0.1:0").unwrap();
                    let p = l.local_addr().unwrap().port();
                    data = Some(l);
                    // (the address of somebody else, as from behind a router)
                    if cmd == "EPSV" { say(&format!("229 ok (|||{p}|)"))? } else { say(&format!("227 ok (203,0,113,9,{},{})", p >> 8, p & 255))? }
                }
                "MLSD" | "LIST" | "RETR" | "STOR" => {
                    if cmd == "RETR" && !there.is_file() {
                        say("550 no such file")?;
                        continue;
                    }
                    say("150 here")?;
                    let mut d = data.take()?.accept().ok()?.0;
                    match cmd {
                        "RETR" => drop(d.write_all(&std::fs::read(there).unwrap())),
                        "STOR" => drop(std::io::copy(&mut d, &mut std::fs::File::create(there).unwrap())),
                        _ => {
                            for e in std::fs::read_dir(root.join(cwd.strip_prefix("/").unwrap())).unwrap().flatten() {
                                let (m, n) = (e.metadata().unwrap(), e.file_name().into_string().unwrap());
                                let l = m.is_symlink();
                                let line = if cmd == "MLSD" {
                                    format!("type={};size={};modify=20261223201500; {n}\r\n", if l { "OS.unix=symlink" } else if m.is_dir() { "dir" } else { "file" }, m.len())
                                } else {
                                    format!("{}rw-r--r--   1 me  users  {:>8} Dec 23  2025 {n}{}\r\n", if l { "l" } else if m.is_dir() { "d" } else { "-" }, m.len(), if l { " -> x" } else { "" })
                                };
                                d.write_all(line.as_bytes()).ok()?;
                            }
                        }
                    }
                    drop(d);
                    say("226 sent")?
                }
                "DELE" => say(done(std::fs::remove_file(there)))?,
                "RMD" => say(done(std::fs::remove_dir(there)))?,
                "MKD" => say(done(std::fs::create_dir(there)))?,
                "RNFR" => {
                    from = there;
                    say("350 to what")?
                }
                "RNTO" => say(done(std::fs::rename(&from, there)))?,
                _ => say("200 ok")?,
            }
        }
        Some(())
    }

    #[test]
    fn a_server_is_browsed_and_changed() {
        for old in [false, true] {
            let d = std::env::temp_dir().join(format!("rf-ftp-{}-{old}", std::process::id()));
            let (root, here) = (d.join("root"), d.join("here"));
            std::fs::create_dir_all(root.join("songs/Nacht muziek")).unwrap();
            std::fs::create_dir_all(root.join("safe")).unwrap();
            std::fs::create_dir_all(&here).unwrap();
            std::fs::write(root.join("safe/keep"), b"1").unwrap();
            std::fs::write(root.join("songs/Nacht muziek/Şarkı  1.wav"), vec![7u8; 200_000]).unwrap();
            std::os::unix::fs::symlink(root.join("safe"), root.join("songs/link")).unwrap();
            let base = format!("ftp://me@127.0.0.1:{}", serve(root.clone(), old));

            let q = Question::decode(&list_or_ask(&base).unwrap_err().to_string(), &base).unwrap();
            assert_eq!((q.user.as_deref(), q.refused), (Some("me"), None));
            set_login(&base, "me".into(), "wrong".into());
            let q = Question::decode(&list_or_ask(&base).unwrap_err().to_string(), &base).unwrap();
            assert_eq!(q.refused.as_deref(), Some("530 Login incorrect."));
            set_login(&base, "me".into(), "pw".into());

            let mut found = list_or_ask(&format!("{base}/songs")).unwrap();
            found.sort_by(|a, b| a.name.cmp(&b.name));
            assert_eq!(found.iter().map(|e| (&*e.name, e.is_dir(), e.link)).collect::<Vec<_>>(), [("Nacht muziek", true, false), ("link", true, true)]);
            let deep = list(&format!("{base}/songs/Nacht muziek")).unwrap();
            assert_eq!((&*deep[0].name, deep[0].size), ("Şarkı  1.wav", 200_000), "two blanks in the name stay two");

            let got = download_into(&format!("{base}/songs"), true, &here).unwrap();
            assert_eq!(std::fs::read(got.join("Nacht muziek/Şarkı  1.wav")).unwrap(), vec![7u8; 200_000]);
            assert!(!got.join("link").exists());
            assert!(download(&format!("{base}/none"), &here.join("none")).is_err() && !here.join("none").exists());

            upload_tree_as(&got, &base, "copy").unwrap();
            rename(&format!("{base}/copy"), "copy 2").unwrap();
            assert_eq!(std::fs::read(root.join("copy 2/Nacht muziek/Şarkı  1.wav")).unwrap().len(), 200_000);
            make_dir(&base, "new").unwrap();
            assert!(make_dir(&base, "a\r\nDELE safe").is_err());

            delete(&format!("{base}/songs"), true).unwrap();
            assert!(!root.join("songs").exists() && root.join("safe/keep").exists(), "the link went, not what it leads to");
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn listings_for_people_are_read() {
        let e = list_line("12-23-26  08:15PM       <DIR>          My songs").unwrap();
        assert_eq!((&*e.name, e.is_dir(), rf_utc(e.modified_ms)), ("My songs", true, "2026-12-23 20:15".into()));
        let e = list_line("01-02-2025  12:05AM            1234 a.wav").unwrap();
        assert_eq!((&*e.name, e.size, rf_utc(e.modified_ms)), ("a.wav", 1234, "2025-01-02 00:05".into()));
        let e = list_line("-rw-r--r-- 1 owner 77 Mar  4  2024 May 5 notes.txt").unwrap();
        assert_eq!((&*e.name, e.size), ("May 5 notes.txt", 77));
        for not in ["total 12", "drwxr-xr-x 2 a b 4096 Dec 23 2025 ..", "", "-rw-r--r-- 1 a b 1 Dec 23 2025 ../../x"] {
            assert!(list_line(not).is_none(), "{not}");
        }
        assert!(mlsd_line("type=file;size=1; ../x").is_none() && mlsd_line("type=cdir; .").is_none());
    }

    fn rf_utc(ms: i64) -> String {
        chrono::DateTime::from_timestamp_millis(ms).unwrap().format("%Y-%m-%d %H:%M").to_string()
    }

    #[test]
    fn addresses_are_taken_apart() {
        let u = FtpUrl::parse("FTP://me:p@ss@host:2121/a//b/").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.user.as_deref(), u.pass.as_deref(), u.path.as_str()), ("host", 2121, Some("me"), Some("p@ss"), "/a/b"));
        assert_eq!(FtpUrl::parse("ftp://[::1]:2121").unwrap().host, "::1");
        assert!(FtpUrl::parse("ftp:///x").is_none() && FtpUrl::parse("ftp://h/a\r\nDELE b").is_none());
        let full = Reply { code: 530, text: "530 Non-anonymous sessions must use encryption.".into() };
        assert!(!wants_login(&full));
    }
}
