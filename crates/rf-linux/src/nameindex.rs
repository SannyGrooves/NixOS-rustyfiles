//! The names of every file under a folder or drive, kept in memory and in a file, so that a search takes milliseconds.
//!
//! Windows keeps its index fresh with the drive's change journal (rf-win's nameindex.rs). Linux has none that a program without
//! administrator rights can read, and a watch on every folder costs kernel memory for each and has a limit. But a folder's own time
//! changes when a name in it comes or goes, so [`Index::changed`] asks every known folder for its time only, and lists the few that
//! have another one: about a second for a few hundred thousand folders.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::SystemTime;

use rayon::prelude::*;

use crate::search::Matcher;

/// Left out of the index: caches, what tools fetch again by themselves, the recycle bin, and the folders of the system itself
/// (on NixOS every program with all its files is in /nix). A search started in one of them walks the disk.
const SKIP: &[&str] = &[
    "node_modules", ".git", "__pycache__", ".cache", ".cargo", ".rustup", ".gradle", ".nuget", "Trash", "lost+found", "/nix", "/proc", "/sys", "/dev", "/run", "/tmp",
    "/var/tmp", "/var/cache", "/var/lib/docker", "/var/lib/containers", "/boot", "/efi",
];
const CACHE_TAG: &[u8] = b"CACHEDIR.TAG";

/// Folders the user left out (Settings → Search, or a folder's context menu).
static USER_SKIP: parking_lot::RwLock<Vec<PathBuf>> = parking_lot::RwLock::new(Vec::new());

pub fn set_excluded(dirs: &[PathBuf]) {
    *USER_SKIP.write() = dirs.to_vec();
}

/// The built-in exclusions, for showing them.
pub fn default_excluded_names() -> &'static [&'static str] {
    SKIP
}

fn skipped_by_name(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default();
    SKIP.iter().any(|s| if s.starts_with('/') { dir == Path::new(s) } else { name == OsStr::new(s) })
        || name.as_bytes().starts_with(b".Trash-")
        || USER_SKIP.read().iter().any(|u| u == dir)
}

pub fn skipped(dir: &Path) -> bool {
    // a cache folder says so (Cargo's target/, many tools' caches): https://bford.info/cachedir/
    skipped_by_name(dir) || dir.join(OsStr::from_bytes(CACHE_TAG)).exists()
}

/// One folder. A folder stands behind the one it is in, so one pass from the front meets every folder after its parent.
#[derive(Debug, Clone, PartialEq)]
struct Folder {
    parent: u32,
    name: Box<[u8]>,
    /// The folder's own time in nanoseconds when it was listed; 0 is "list it again".
    time: i64,
    /// What is in it: for each a byte ([`FILE`] or [`DIR`]), the name, and a zero.
    entries: Box<[u8]>,
}

const FILE: u8 = b'f';
const DIR: u8 = b'd';
/// The time of a folder that is gone.
const GONE: i64 = i64::MIN;

fn entries(blob: &[u8]) -> impl Iterator<Item = (bool, &[u8])> {
    blob.split(|b| *b == 0).filter_map(|e| e.split_first()).map(|(k, n)| (*k == DIR, n))
}

/// A folder as it is on the disk now: its time, its entries, and the folders in it that the index goes into.
struct Listed {
    time: i64,
    entries: Box<[u8]>,
    dirs: Vec<Box<[u8]>>,
}

fn list(dir: &Path, mounts: &HashSet<PathBuf>) -> Option<Listed> {
    let meta = std::fs::symlink_metadata(dir).ok().filter(|m| m.is_dir())?;
    let mut time = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();
    // (changed just now: it can change again within the same tick of the clock, and nobody could tell)
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
    if now - time < 2_000_000_000 {
        time = 0;
    }
    let (mut out, mut dirs, mut cache) = (Vec::new(), Vec::new(), false);
    // (one that may not be read is known by its name and has nothing in it)
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.as_bytes();
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        cache |= name == CACHE_TAG;
        out.push(if is_dir { DIR } else { FILE });
        out.extend_from_slice(name);
        out.push(0);
        if is_dir {
            let path = e.path();
            // (what is mounted there is another drive: it has an index of its own, or none)
            if !skipped_by_name(&path) && !mounts.contains(&path) {
                dirs.push(name.into());
            }
        }
    }
    if cache {
        out.clear();
        dirs.clear();
    }
    Some(Listed { time, entries: out.into(), dirs })
}

/// The threads that read the disk: few, and behind everything else that wants the processor or the disk.
fn pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::LazyLock<rayon::ThreadPool> = std::sync::LazyLock::new(|| {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let quiet = |_| {
            // SAFETY: plain system calls about the current thread, no pointers. The second is ioprio_set(this thread, "idle").
            unsafe {
                libc::setpriority(libc::PRIO_PROCESS, 0, 15);
                libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
            }
        };
        rayon::ThreadPoolBuilder::new().num_threads((cores / 2).clamp(1, 4)).thread_name(|i| format!("rf-index-{i}")).start_handler(quiet).build().expect("threads")
    });
    &POOL
}

/// Everything under `root`, one level of folders after the other.
fn walk(root: &Path, name: Box<[u8]>, parent: u32, mounts: &HashSet<PathBuf>, cancel: &AtomicBool, progress: &AtomicUsize) -> Vec<Folder> {
    let mut folders: Vec<Folder> = Vec::new();
    let mut level = vec![(parent, name, root.to_path_buf())];
    while !level.is_empty() && !cancel.load(Ordering::Relaxed) {
        let read: Vec<_> = pool().install(|| {
            level
                .into_par_iter()
                .filter_map(|(parent, name, path)| {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let l = list(&path, mounts)?;
                    progress.fetch_add(l.entries.iter().filter(|b| **b == 0).count(), Ordering::Relaxed);
                    Some((parent, name, path, l))
                })
                .collect()
        });
        level = Vec::new();
        for (parent, name, path, l) in read {
            let me = folders.len() as u32;
            level.extend(l.dirs.into_iter().map(|n| (me, n.clone(), path.join(OsStr::from_bytes(&n)))));
            folders.push(Folder { parent, name, time: l.time, entries: l.entries });
        }
    }
    folders
}

/// A match: score, depth, folder, name, whether it is a folder. In this order the best comes first.
type Hit<'a> = (std::cmp::Reverse<i32>, u32, u32, &'a [u8], bool);

fn best(mut hits: Vec<Hit<'_>>, max: usize) -> Vec<Hit<'_>> {
    hits.sort_unstable();
    hits.truncate(max);
    hits
}

/// What [`Index::changed`] found: for each folder with another time how it is now (`None`: gone) and the new folders in it.
pub struct Changes(Vec<Change>, Vec<PathBuf>);

type Change = (u32, Option<Listed>, Vec<Vec<Folder>>);

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug, PartialEq)]
pub struct Index {
    root: PathBuf,
    /// The places under the root that had another drive on them, and so are left out.
    mounts: Vec<PathBuf>,
    folders: Vec<Folder>,
}

/// Those of `mounts` that lie under `root`, in order.
fn below(root: &Path, mounts: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = mounts.iter().filter(|m| *m != root && m.starts_with(root)).cloned().collect();
    v.sort();
    v
}

/// The user's own exclusions as one text: an index that was made with others is of no use.
fn exclusions() -> Vec<u8> {
    let mut v: Vec<PathBuf> = USER_SKIP.read().clone();
    v.sort();
    v.iter().flat_map(|p| [p.as_os_str().as_bytes(), b"\0"].concat()).collect()
}

impl Index {
    /// Reads everything under `root`, but not what is mounted in it (`mounts`).
    pub fn build(root: &Path, mounts: &HashSet<PathBuf>, cancel: &AtomicBool, progress: &AtomicUsize) -> Index {
        Index { root: root.into(), mounts: below(root, mounts), folders: walk(root, Box::default(), 0, mounts, cancel, progress) }
    }

    /// How many files and folders it knows.
    pub fn len(&self) -> usize {
        self.folders.par_iter().filter(|f| f.time != GONE).map(|f| f.entries.iter().filter(|b| **b == 0).count()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    pub fn memory(&self) -> usize {
        self.folders.len() * size_of::<Folder>() + self.folders.par_iter().map(|f| f.name.len() + f.entries.len()).sum::<usize>()
    }

    fn path(&self, i: u32) -> PathBuf {
        let mut names = Vec::new();
        let mut at = i;
        while at != 0 {
            names.push(&self.folders[at as usize].name);
            at = self.folders[at as usize].parent;
        }
        let mut p = self.root.clone();
        p.extend(names.iter().rev().map(|n| OsStr::from_bytes(n)));
        p
    }

    /// The number of the folder `dir`; `None` when the index does not go into it.
    fn find(&self, dir: &Path) -> Option<u32> {
        let mut at = 0;
        for part in dir.strip_prefix(&self.root).ok()?.iter() {
            let is = |f: &Folder| f.parent == at && f.time != GONE && *f.name == *part.as_bytes();
            at = (at as usize + 1..self.folders.len()).into_par_iter().find_any(|i| is(&self.folders[*i]))? as u32;
        }
        (at != 0 || !self.folders.is_empty()).then_some(at)
    }

    /// The folders at and under `under` that a search looks into, with how deep each is.
    fn scope(&self, under: &Path, include_hidden: bool) -> Option<Vec<(u32, u32)>> {
        let from = self.find(under)?;
        let mut depth = vec![0u32; self.folders.len()];
        depth[from as usize] = 1;
        let mut out = vec![(from, 1)];
        for i in from as usize + 1..self.folders.len() {
            let f = &self.folders[i];
            let above = depth[f.parent as usize];
            if above != 0 && f.time != GONE && (include_hidden || !f.name.starts_with(b".")) {
                depth[i] = above + 1;
                out.push((i as u32, above + 1));
            }
        }
        Some(out)
    }

    /// Everything under `under` whose name matches `pattern` (a part of the name, or with `*` and `?` the whole of it), at most
    /// `max`. `None` when `under` is not in the index.
    pub fn search(&self, pattern: &str, under: &Path, include_hidden: bool, max: usize) -> Option<Vec<PathBuf>> {
        let hits = self.search_ranked(pattern, under, include_hidden, false, max, &|_| Some(0))?;
        Some(hits.into_iter().map(|h| h.1).collect())
    }

    /// [`Self::search`] with the best names first, as `rank` says (`None`: not wanted), and the least deep of equal ones. With each
    /// whether it is a folder.
    pub fn search_ranked(&self, pattern: &str, under: &Path, include_hidden: bool, dirs_only: bool, max: usize, rank: &(dyn Fn(&str) -> Option<i32> + Sync)) -> Option<Vec<(i32, PathBuf, bool)>> {
        let scope = self.scope(under, include_hidden)?;
        let matcher = Matcher::new(pattern);
        let plain = pattern.trim().to_ascii_lowercase();
        // (a plain part of a name is looked for in the bytes; other letters, patterns and `ext:` words go the matcher's way)
        let fast = !plain.is_empty() && plain.is_ascii() && !plain.contains(['*', '?']) && !matches!(matcher, Matcher::Ext(..));
        let plain = plain.as_bytes();
        let hits = scope
            .par_chunks(512)
            .map(|part| {
                let mut hits: Vec<Hit<'_>> = Vec::new();
                for &(i, depth) in part {
                    for (is_dir, name) in entries(&self.folders[i as usize].entries) {
                        if (dirs_only && !is_dir) || (!include_hidden && name.starts_with(b".")) {
                            continue;
                        }
                        let text = if fast && name.is_ascii() {
                            if !name.windows(plain.len()).any(|w| w.eq_ignore_ascii_case(plain)) {
                                continue;
                            }
                            String::from_utf8_lossy(name)
                        } else {
                            let text = String::from_utf8_lossy(name);
                            if !matcher.is_match(&text) {
                                continue;
                            }
                            text
                        };
                        if let Some(score) = rank(&text) {
                            hits.push((std::cmp::Reverse(score), depth, i, name, is_dir));
                        }
                    }
                }
                best(hits, max)
            })
            .reduce(Vec::new, |mut a, b| {
                a.extend(b);
                best(a, max)
            });
        Some(hits.into_iter().map(|(score, _, i, name, is_dir)| (score.0, self.path(i).join(OsStr::from_bytes(name)), is_dir)).collect())
    }

    /// Looks at the time of every folder and reads those that changed, with the new folders in them. Searches go on meanwhile.
    pub fn changed(&self, mounts: &HashSet<PathBuf>, cancel: &AtomicBool) -> Changes {
        // where a drive came or went, the folder that it is in has the time it had
        let there = below(&self.root, mounts);
        let differ = there.iter().filter(|m| !self.mounts.contains(m)).chain(self.mounts.iter().filter(|m| !there.contains(m)));
        let again: HashSet<&Path> = differ.filter_map(|m| m.parent()).collect();
        let old: Vec<(u32, Option<Listed>)> = pool().install(|| {
            (0..self.folders.len() as u32)
                .into_par_iter()
                .filter(|i| self.folders[*i as usize].time != GONE && !cancel.load(Ordering::Relaxed))
                .filter_map(|i| {
                    let path = self.path(i);
                    if i != 0 && mounts.contains(&path) {
                        return Some((i, None));
                    }
                    let now = std::fs::symlink_metadata(&path).ok().filter(|m| m.is_dir());
                    let same = now.is_some_and(|m| m.mtime() * 1_000_000_000 + m.mtime_nsec() == self.folders[i as usize].time);
                    if same && !again.contains(&*path) { None } else { Some((i, list(&path, mounts))) }
                })
                .collect()
        });
        if cancel.load(Ordering::Relaxed) {
            return Changes(Vec::new(), self.mounts.clone());
        }
        // (which folders are known in the ones that changed)
        let wanted: HashSet<u32> = old.iter().map(|o| o.0).collect();
        let known: HashSet<(u32, &[u8])> = self.folders.iter().skip(1).filter(|f| f.time != GONE && wanted.contains(&f.parent)).map(|f| (f.parent, &*f.name)).collect();
        let out = old
            .into_iter()
            .map(|(i, listed)| {
                let fresh = listed.iter().flat_map(|l| &l.dirs).filter(|n| !known.contains(&(i, &***n)));
                let new = fresh.map(|n| walk(&self.path(i).join(OsStr::from_bytes(n)), n.clone(), 0, mounts, cancel, &AtomicUsize::new(0))).filter(|f| !f.is_empty()).collect();
                (i, listed, new)
            })
            // (one that changes all the time and has the same names in it is no change)
            .filter(|(i, l, new): &Change| {
                let f = &self.folders[*i as usize];
                l.as_ref().is_none_or(|l| l.time != f.time || l.entries != f.entries || !new.is_empty() || !again.is_empty())
            })
            .collect();
        if cancel.load(Ordering::Relaxed) { Changes(Vec::new(), self.mounts.clone()) } else { Changes(out, there) }
    }

    /// Takes over what [`Self::changed`] found in this same index.
    pub fn apply(&mut self, changes: Changes) {
        self.mounts = changes.1;
        let mut alive: std::collections::HashMap<u32, HashSet<Box<[u8]>>> = Default::default();
        for (i, listed, new) in changes.0 {
            let Some(l) = listed else {
                self.folders[i as usize].time = GONE;
                continue;
            };
            let f = &mut self.folders[i as usize];
            (f.time, f.entries) = (l.time, l.entries);
            alive.insert(i, l.dirs.into_iter().collect());
            for part in new {
                let base = self.folders.len() as u32;
                for (n, mut f) in part.into_iter().enumerate() {
                    f.parent = if n == 0 { i } else { f.parent + base };
                    self.folders.push(f);
                }
            }
        }
        let mut gone = 0;
        for i in 1..self.folders.len() {
            let f = &self.folders[i];
            let out = self.folders[f.parent as usize].time == GONE || alive.get(&f.parent).is_some_and(|names| !names.contains(&f.name));
            if out {
                self.folders[i].time = GONE;
            }
            gone += usize::from(self.folders[i].time == GONE);
        }
        if gone * 8 > self.folders.len() {
            self.compact();
        }
    }

    /// Drops the folders that are gone.
    fn compact(&mut self) {
        let mut place = vec![0u32; self.folders.len()];
        let mut kept: Vec<Folder> = Vec::with_capacity(self.folders.len());
        for (i, mut f) in std::mem::take(&mut self.folders).into_iter().enumerate() {
            if f.time == GONE && i != 0 {
                continue;
            }
            place[i] = kept.len() as u32;
            f.parent = place[f.parent as usize];
            kept.push(f);
        }
        self.folders = kept;
    }

    /// Writes it to `file`, readable by the user only: it holds the names of everything they have.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt as _;
        let tmp = file.with_extension("tmp");
        let mut w = std::io::BufWriter::new(std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?);
        let bytes = |w: &mut dyn Write, b: &[u8]| w.write_all(&(b.len() as u32).to_le_bytes()).and_then(|()| w.write_all(b));
        w.write_all(MAGIC)?;
        bytes(&mut w, self.root.as_os_str().as_bytes())?;
        bytes(&mut w, &exclusions())?;
        w.write_all(&(self.mounts.len() as u32).to_le_bytes())?;
        for m in &self.mounts {
            bytes(&mut w, m.as_os_str().as_bytes())?;
        }
        w.write_all(&(self.folders.len() as u32).to_le_bytes())?;
        for f in &self.folders {
            w.write_all(&f.parent.to_le_bytes())?;
            w.write_all(&f.time.to_le_bytes())?;
            bytes(&mut w, &f.name)?;
            bytes(&mut w, &f.entries)?;
        }
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(tmp, file)
    }

    /// Reads what [`Self::save`] wrote for `root`; `None` when it is not whole or not of this version.
    pub fn load(file: &Path, root: &Path) -> Option<Index> {
        let mut data = Vec::new();
        std::fs::File::open(file).ok()?.read_to_end(&mut data).ok()?;
        let mut rest = data.strip_prefix(MAGIC)?;
        fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (a, b) = rest.split_at_checked(n)?;
            *rest = b;
            Some(a)
        }
        fn number(rest: &mut &[u8]) -> Option<u32> {
            take(rest, 4)?.try_into().ok().map(u32::from_le_bytes)
        }
        fn bytes<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
            let n = number(rest)? as usize;
            take(rest, n)
        }
        if bytes(&mut rest)? != root.as_os_str().as_bytes() || bytes(&mut rest)? != exclusions() {
            return None;
        }
        let n = number(&mut rest)?;
        let mounts = (0..n).map(|_| bytes(&mut rest).map(|m| PathBuf::from(OsStr::from_bytes(m)))).collect::<Option<Vec<_>>>()?;
        let n = number(&mut rest)?;
        let mut folders = Vec::with_capacity((n as usize).min(data.len() / 20));
        for i in 0..n {
            let parent = number(&mut rest)?;
            let time = i64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
            let (name, entries) = (bytes(&mut rest)?.into(), bytes(&mut rest)?.into());
            if i != 0 && parent >= i {
                return None;
            }
            folders.push(Folder { parent, name, time, entries });
        }
        (rest.is_empty() && n > 0).then(|| Index { root: root.into(), mounts, folders })
    }
}

const MAGIC: &[u8] = b"rf-names-linux-1\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-names-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn touch(p: PathBuf) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"").unwrap();
    }
    fn build(d: &Path, mounts: &HashSet<PathBuf>) -> Index {
        Index::build(d, mounts, &AtomicBool::new(false), &AtomicUsize::new(0))
    }
    fn names(ix: &Index, pattern: &str, under: &Path, hidden: bool) -> Option<Vec<String>> {
        let mut v: Vec<String> = ix.search(pattern, under, hidden, 100)?.iter().map(|p| p.strip_prefix(&ix.root).unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        Some(v)
    }

    #[test]
    fn names_are_found_where_they_are() {
        let d = scratch("find");
        for f in ["Kick.wav", "songs/kick 2.WAV", "songs/night/Şarkı.flac", ".secret/kick.wav", "node_modules/kick.js", "build/CACHEDIR.TAG", "build/kick.o", "usb/kick.wav"] {
            touch(d.join(f));
        }
        let ix = build(&d, &HashSet::from([d.join("usb")]));
        assert_eq!(names(&ix, "kick", &d, false).unwrap(), ["Kick.wav", "songs/kick 2.WAV"]);
        assert_eq!(names(&ix, "kick", &d, true).unwrap(), [".secret/kick.wav", "Kick.wav", "songs/kick 2.WAV"]);
        assert_eq!(names(&ix, "*.wav", &d.join("songs"), false).unwrap(), ["songs/kick 2.WAV"]);
        assert_eq!(names(&ix, "şarkı", &d, false).unwrap(), ["songs/night/Şarkı.flac"]);
        assert_eq!(names(&ix, "kick", &d.join(".secret"), false).unwrap(), [".secret/kick.wav"], "asked for in a hidden folder");
        assert_eq!(names(&ix, "kick", &d.join("node_modules"), false), None, "left out: the disk is walked");
        assert_eq!(names(&ix, "kick", &d.join("usb"), false), None, "another drive");
        let best = ix.search_ranked("", &d, false, true, 2, &|n| Some(n.len() as i32)).unwrap();
        assert_eq!(best.iter().map(|b| (b.0, b.2)).collect::<Vec<_>>(), [(12, true), (5, true)]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn it_follows_the_disk_and_is_the_same_as_a_new_one() {
        let d = scratch("follow");
        for i in 0..20 {
            touch(d.join(format!("a{i}/b/file{i}")));
        }
        let (none, go) = (HashSet::new(), AtomicBool::new(false));
        let mut ix = build(&d, &none);
        let step = |ix: &mut Index| {
            let c = ix.changed(&none, &go);
            ix.apply(c);
            let new = build(&d, &none);
            for q in ["file", "b", "new", "a"] {
                assert_eq!(names(ix, q, &d, true), names(&new, q, &d, true), "{q}");
            }
            assert_eq!(ix.len(), new.len());
        };
        touch(d.join("a3/b/c/d/new file"));
        std::fs::remove_dir_all(d.join("a4")).unwrap();
        std::fs::rename(d.join("a5"), d.join("new a")).unwrap();
        std::fs::remove_file(d.join("a6/b/file6")).unwrap();
        step(&mut ix);
        // gone and there again under the same name, with something else in it
        std::fs::remove_dir_all(d.join("a7")).unwrap();
        std::fs::write(d.join("a8/b/new"), b"").unwrap();
        step(&mut ix);
        touch(d.join("a7/other/new"));
        for i in 9..15 {
            std::fs::remove_dir_all(d.join(format!("a{i}"))).unwrap();
        }
        step(&mut ix);
        assert!(ix.folders.iter().all(|f| f.time != GONE), "the gone ones were dropped");

        // a drive is mounted on one of them, and taken out again
        let usb = HashSet::from([d.join("a16")]);
        let c = ix.changed(&usb, &go);
        ix.apply(c);
        assert_eq!(names(&ix, "file16", &d, false).unwrap(), [""; 0]);
        step(&mut ix);
        assert_eq!(names(&ix, "file16", &d, false).unwrap(), ["a16/b/file16"]);

        let file = d.join("saved");
        ix.save(&file).unwrap();
        assert_eq!(Index::load(&file, &d).unwrap(), ix);
        assert_eq!(Index::load(&file, Path::new("/other")), None);
        let mut data = std::fs::read(&file).unwrap();
        data.truncate(data.len() - 1);
        std::fs::write(&file, &data).unwrap();
        assert_eq!(Index::load(&file, &d), None, "cut short");
        let _ = std::fs::remove_dir_all(d);
    }
}
