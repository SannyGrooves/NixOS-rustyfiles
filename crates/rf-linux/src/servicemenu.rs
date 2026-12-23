//! The commands that programs add to the right-click menu of KDE's file manager ("service menus"): `.desktop` files in
//! `kio/servicemenus`, each with the kinds of file it is for and one or more actions. Ours shows them where Windows has its
//! shell extensions. Those that are a KDE plug-in (a library) and not such a file cannot be run by another program.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

use crate::ctxmenu::{ShellItem, ShellTarget};
use crate::openwith::{Dirs, Entry, command_lines, find_icon, mime_of, unescape, with_parents};

/// The commands of the menus that were built last: a menu's row knows its number only.
static BUILT: Mutex<VecDeque<(u64, Vec<Action>, Vec<PathBuf>)>> = Mutex::new(VecDeque::new());
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

type Action = Entry;

/// One file: its submenu's name, if it wants one, and its actions (`None`: a line between them).
struct Service {
    submenu: Option<String>,
    icon: String,
    actions: Vec<Option<Action>>,
}

type Group = HashMap<String, String>;

fn groups(text: &str) -> HashMap<String, Group> {
    let mut all: HashMap<String, Group> = HashMap::new();
    let mut now = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            now = name.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            all.entry(now.clone()).or_default().entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
        }
    }
    all
}

/// `key` in the language `lang` ("nl_NL.UTF-8"): Name[nl_NL], then Name[nl], then Name.
fn in_language(g: &Group, key: &str, lang: &str) -> Option<String> {
    let code = lang.split(['.', '@']).next().unwrap_or("");
    let short = code.split('_').next().unwrap_or("");
    [format!("{key}[{code}]"), format!("{key}[{short}]"), key.to_string()].iter().find_map(|k| g.get(k).filter(|v| !v.is_empty()).cloned())
}

fn list(g: &Group, key: &str) -> Vec<String> {
    g.get(key).map(|v| v.split([';', ',']).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

/// Whether a menu for the types `wanted` is for an item of the types `kinds` (its own type first, then those it is a kind of).
fn is_for(wanted: &[String], kinds: &[String]) -> bool {
    let folder = kinds.first().is_some_and(|k| k == "inode/directory");
    wanted.iter().any(|w| match w.as_str() {
        "all/all" => true,
        "all/allfiles" | "application/octet-stream" => !folder,
        w => match w.strip_suffix("/*") {
            Some(major) => kinds.iter().any(|k| k.split('/').next() == Some(major)),
            None => kinds.iter().any(|k| k == w),
        },
    })
}

/// The service menu in `text`, if it is for `count` items of the types `kinds`.
fn read(path: &Path, text: &str, kinds: &[Vec<String>], count: usize, writable: bool, lang: &str) -> Option<Service> {
    let all = groups(text);
    let main = all.get("Desktop Entry")?;
    let yes = |g: &Group, k: &str| g.get(k).is_some_and(|v| v == "true");
    if yes(main, "Hidden") || yes(main, "NoDisplay") {
        return None;
    }
    let wanted: Vec<String> = ["MimeType", "ServiceTypes", "X-KDE-ServiceTypes"].iter().flat_map(|k| list(main, k)).collect();
    let not_for = list(main, "ExcludeServiceTypes");
    if !kinds.iter().all(|k| is_for(&wanted, k) && !is_for(&not_for, k)) {
        return None;
    }
    let number = |k: &str| main.get(k).and_then(|v| v.parse::<usize>().ok());
    let exactly = list(main, "X-KDE-RequiredNumberOfUrls");
    if !exactly.is_empty() && !exactly.iter().any(|n| n.parse() == Ok(count))
        || number("X-KDE-MinNumberOfUrls").is_some_and(|n| count < n)
        || number("X-KDE-MaxNumberOfUrls").is_some_and(|n| count > n)
    {
        return None;
    }
    // (a menu for other kinds of address only: the trash, a phone)
    let protocols: Vec<String> = ["X-KDE-Protocol", "X-KDE-Protocols"].iter().flat_map(|k| list(main, k)).collect();
    if !protocols.is_empty() && !protocols.iter().any(|p| p == "file") || protocols.iter().any(|p| p == "!file") {
        return None;
    }
    if list(main, "X-KDE-Require").iter().any(|r| r == "Write") && !writable {
        return None;
    }
    let there = |p: &String| if p.contains('/') { Path::new(p).is_file() } else { crate::on_path(p) };
    if ["X-KDE-ShowIfExecutable", "TryExec"].iter().filter_map(|k| main.get(*k)).any(|p| !p.is_empty() && !there(p)) {
        return None;
    }
    let id = path.file_name()?.to_string_lossy();
    let actions: Vec<Option<Action>> = list(main, "Actions")
        .iter()
        .filter_map(|a| {
            if a == "_SEPARATOR_" {
                return Some(None);
            }
            let g = all.get(&format!("Desktop Action {a}")).filter(|g| !yes(g, "Hidden") && !yes(g, "NoDisplay") && g.get("TryExec").is_none_or(there))?;
            Some(Some(Entry {
                id: format!("{id}:{a}"),
                path: path.to_path_buf(),
                name: in_language(g, "Name", lang)?,
                exec: unescape(g.get("Exec").filter(|e| !e.is_empty())?),
                icon: g.get("Icon").or_else(|| main.get("Icon")).cloned().unwrap_or_default(),
                no_display: false,
            }))
        })
        .collect();
    actions.iter().any(Option::is_some).then(|| Service {
        submenu: in_language(main, "X-KDE-Submenu", lang),
        icon: main.get("Icon").cloned().unwrap_or_default(),
        actions,
    })
}

/// The type of an item and the types it is a kind of.
fn kinds_of(p: &Path, data: &[PathBuf]) -> Vec<String> {
    if p.is_dir() {
        return vec!["inode/directory".into()];
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // ("a.tar.gz" is that before it is a gz)
    let mut rest = name.as_str();
    while let Some((_, ext)) = rest.split_once('.') {
        if let Some(m) = mime_of(ext, data) {
            return with_parents(&m, data);
        }
        rest = ext;
    }
    vec!["application/octet-stream".into()]
}

/// The service menus for `items`, by file name; a user's own file takes the place of the system's with the same name.
fn services(items: &[PathBuf], dirs: &Dirs, lang: &str) -> Vec<Service> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut files: std::collections::BTreeMap<std::ffi::OsString, PathBuf> = Default::default();
    for (i, d) in dirs.data.iter().enumerate() {
        for e in std::fs::read_dir(d.join("kio/servicemenus")).into_iter().flatten().flatten() {
            if !e.file_name().to_string_lossy().ends_with(".desktop") {
                continue;
            }
            // KDE's rule: one in the user's own folder must have been made executable, so that a file that was only put there
            // (by an unpacked archive, a download) adds no command
            if i == 0 && !e.path().metadata().is_ok_and(|m| m.permissions().mode() & 0o100 != 0) {
                continue;
            }
            files.entry(e.file_name()).or_insert_with(|| e.path());
        }
    }
    if files.is_empty() {
        return Vec::new();
    }
    // (many items of a few types: each extension is looked up once)
    let mut seen: HashMap<(bool, Option<String>), ()> = HashMap::new();
    let kinds: Vec<Vec<String>> = items
        .iter()
        .filter(|p| seen.insert((p.is_dir(), p.file_name().and_then(|n| n.to_string_lossy().split_once('.').map(|n| n.1.to_string()))), ()).is_none())
        .map(|p| kinds_of(p, &dirs.data))
        .collect();
    let writable = items.first().and_then(|p| p.parent()).is_some_and(|d| {
        std::ffi::CString::new(d.as_os_str().as_encoded_bytes()).is_ok_and(|d| unsafe { libc::access(d.as_ptr(), libc::W_OK) } == 0)
    });
    files.into_values().filter_map(|p| read(&p, &std::fs::read_to_string(&p).ok()?, &kinds, items.len(), writable, lang)).collect()
}

fn row(id: u32, label: &str, icon: &str, data: &[PathBuf], children: Vec<ShellItem>, separator: bool) -> ShellItem {
    ShellItem {
        id,
        label: label.to_string(),
        hint: None,
        mnemonic: None,
        verb: String::new(),
        icon: find_icon(icon, data),
        enabled: true,
        checked: false,
        separator,
        children,
        deferred: None,
    }
}

/// The rows for `target`, and the number [`invoke`] knows them by.
pub fn build(target: &ShellTarget) -> (u64, Vec<ShellItem>) {
    let items = match target {
        ShellTarget::Items(v) => v.clone(),
        ShellTarget::One(p) | ShellTarget::Background(p) => vec![p.clone()],
    };
    // (something on a server or inside an archive is no file that a program can open)
    if items.is_empty() || !items.iter().all(|p| p.is_absolute() && p.symlink_metadata().is_ok()) {
        return (0, Vec::new());
    }
    let dirs = Dirs::from_env();
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    let mut commands = Vec::new();
    // programs with the same submenu share one, as in KDE
    let mut subs: Vec<(String, String, Vec<ShellItem>)> = Vec::new();
    let mut own = Vec::new();
    for s in services(&items, &dirs, &lang) {
        let rows: Vec<ShellItem> = s
            .actions
            .into_iter()
            .map(|a| match a {
                Some(a) => {
                    let r = row(commands.len() as u32, &a.name, &a.icon, &dirs.data, Vec::new(), false);
                    commands.push(a);
                    r
                }
                None => row(u32::MAX, "", "", &dirs.data, Vec::new(), true),
            })
            .collect();
        match s.submenu {
            Some(name) => match subs.iter_mut().find(|(n, _, _)| *n == name) {
                Some((_, _, all)) => all.extend(rows),
                None => subs.push((name, s.icon, rows)),
            },
            None => own.extend(rows),
        }
    }
    own.extend(subs.into_iter().map(|(name, icon, rows)| row(u32::MAX, &name, &icon, &dirs.data, rows, false)));
    let session = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut built = BUILT.lock();
    // (nothing says when a menu closes: the last few are kept)
    if built.len() >= 8 {
        built.pop_front();
    }
    built.push_back((session, commands, items));
    (session, own)
}

/// Starts the command of the row `id` of the menu `session`.
pub fn invoke(session: u64, id: u32) -> anyhow::Result<()> {
    let (action, items) = {
        let built = BUILT.lock();
        let (_, commands, items) = built.iter().find(|b| b.0 == session).ok_or_else(|| anyhow::anyhow!("the menu is gone"))?;
        (commands.get(id as usize).cloned().ok_or_else(|| anyhow::anyhow!("no command {id}"))?, items.clone())
    };
    let dir = items.first().and_then(|p| p.parent()).map(Path::to_path_buf);
    for argv in command_lines(&action, &items) {
        let (program, args) = argv.split_first().ok_or_else(|| anyhow::anyhow!("{}: empty Exec line", action.id))?;
        crate::shell::spawn_detached(Path::new(program), args, dir.as_deref())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MENU: &str = "[Desktop Entry]\nType=Service\nMimeType=audio/x-wav;image/*;\nActions=one;_SEPARATOR_;two;gone;\nX-KDE-Submenu=Tools\nX-KDE-Submenu[nl]=Gereedschap\nX-KDE-MaxNumberOfUrls=2\n\n[Desktop Action one]\nName=Play\nName[nl]=Afspelen\nExec=play %F\n\n[Desktop Action two]\nName=Look\nIcon=eye\nExec=sh -c \"look \\\"$1\\\"\" x %f\n";

    fn kinds(k: &[&str]) -> Vec<Vec<String>> {
        k.iter().map(|k| vec![k.to_string()]).collect()
    }

    #[test]
    fn a_menu_shows_for_its_types_only() {
        let read = |k: &[&str], n| read(Path::new("/x/a.desktop"), MENU, &kinds(k), n, true, "nl_NL.UTF-8");
        let s = read(&["audio/x-wav"], 1).unwrap();
        assert_eq!(s.submenu.as_deref(), Some("Gereedschap"));
        let names: Vec<Option<&str>> = s.actions.iter().map(|a| a.as_ref().map(|a| a.name.as_str())).collect();
        assert_eq!(names, [Some("Afspelen"), None, Some("Look")]);
        assert!(read(&["image/png", "audio/x-wav"], 2).is_some());
        assert!(read(&["image/png", "text/plain"], 2).is_none(), "every item must be of its types");
        assert!(read(&["image/png"], 3).is_none(), "at most two");
        assert!(read(&["inode/directory"], 1).is_none());
    }

    #[test]
    fn files_and_everything() {
        let w = |t: &str| vec![t.to_string()];
        let folder = w("inode/directory");
        assert!(is_for(&w("all/all"), &folder) && !is_for(&w("all/allfiles"), &folder) && is_for(&w("application/octet-stream"), &w("audio/x-wav")));
        assert!(is_for(&w("text/plain"), &["text/x-rust".into(), "text/plain".into()]));
    }

    #[test]
    fn what_a_menu_requires_is_looked_at() {
        let with = |line: &str, writable| {
            let text = MENU.replacen("Type=Service", &format!("Type=Service\n{line}"), 1);
            read(Path::new("/x/a.desktop"), &text, &kinds(&["image/png"]), 1, writable, "").is_some()
        };
        assert!(with("X-KDE-Require=Write", true) && !with("X-KDE-Require=Write", false));
        assert!(!with("X-KDE-ShowIfExecutable=no-such-program-here", true) && with("TryExec=sh", true));
        assert!(!with("X-KDE-Protocol=trash", true) && with("X-KDE-Protocols=file,smb", true));
        assert!(!with("X-KDE-RequiredNumberOfUrls=2,3", true) && !with("NoDisplay=true", true));
    }

    #[test]
    fn a_users_own_file_must_be_executable() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = std::env::temp_dir().join(format!("rf-servicemenu-{}", std::process::id()));
        let own = d.join("kio/servicemenus");
        std::fs::create_dir_all(&own).unwrap();
        let f = own.join("a.desktop");
        std::fs::write(&f, MENU.replace("audio/x-wav;image/*", "all/all")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        let dirs = Dirs { config: Vec::new(), data: vec![d.clone()] };
        assert!(services(&[d.clone()], &dirs, "").is_empty());
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        let s = services(&[d.clone()], &dirs, "");
        assert_eq!(s.len(), 1);
        let two = s[0].actions[2].as_ref().unwrap();
        assert_eq!(command_lines(two, &[PathBuf::from("/a b")]), [["sh", "-c", "look \"$1\"", "x", "/a b"]]);
        let _ = std::fs::remove_dir_all(d);
    }
}
