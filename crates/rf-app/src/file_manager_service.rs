//! "Show in folder" on Linux: the D-Bus service `org.freedesktop.FileManager1`, which browsers, download lists and DAWs call to open
//! a folder with a file selected.
//!
//! D-Bus starts `rustyfiles --file-manager-service` at the first call. The file manager that the user chose for folders is asked
//! each time, so changing it needs no other entry: RustyFiles opens its own window, for another one that takes `--select` that
//! program is started, and for the rest `xdg-open` opens the folder. The process ends by itself after a quiet while.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ashpd::zbus;

pub const ARG: &str = "--file-manager-service";
const NAME: &str = "org.freedesktop.FileManager1";
/// How long the process waits for another call.
const QUIET: Duration = Duration::from_secs(20);

/// What one call starts: a program and its arguments.
#[derive(Debug, PartialEq)]
struct Start {
    program: PathBuf,
    args: Vec<PathBuf>,
}

/// The program that shows folders: us, one of those that take `--select <file>...`, or whatever `xdg-open` picks.
fn starts(chosen: &str, me: &Path, items: &[PathBuf], select: bool) -> Vec<Start> {
    let ours = chosen.is_empty() || chosen == rf_win::default_fm::DESKTOP_ID;
    let other = match chosen {
        "org.kde.dolphin.desktop" => Some("dolphin"),
        "org.gnome.Nautilus.desktop" => Some("nautilus"),
        _ => None,
    };
    if !select {
        let program = if ours { me } else { Path::new("xdg-open") };
        return items.iter().map(|dir| Start { program: program.into(), args: vec![dir.clone()] }).collect();
    }
    if let Some(program) = other {
        return vec![Start { program: program.into(), args: std::iter::once("--select".into()).chain(items.iter().cloned()).collect() }];
    }
    // one window or tab per folder, on the first of its files that was named
    let mut folders: Vec<&Path> = Vec::new();
    let mut out = Vec::new();
    for item in items {
        let Some(dir) = item.parent().filter(|d| !folders.contains(d)) else { continue };
        folders.push(dir);
        out.push(if ours {
            Start { program: me.into(), args: vec!["--select".into(), item.clone()] }
        } else {
            Start { program: "xdg-open".into(), args: vec![dir.into()] }
        });
    }
    out
}

struct FileManager {
    /// When the last call came, in ms after the start of the process.
    last: std::sync::Arc<AtomicU64>,
    began: Instant,
}

impl FileManager {
    fn show(&self, uris: Vec<String>, select: bool) {
        self.last.store(self.began.elapsed().as_millis() as u64, Ordering::Relaxed);
        let items: Vec<PathBuf> = uris.iter().filter_map(|u| rf_win::recent::file_uri_path(u)).collect();
        // on a thread: `xdg-mime` takes a moment, and the caller waits for the answer of its call
        std::thread::spawn(move || {
            let Ok(me) = std::env::current_exe() else { return };
            for start in starts(&rf_win::default_fm::chosen().unwrap_or_default(), &me, &items, select) {
                match Command::new(&start.program).args(&start.args).spawn() {
                    // (waited for, or it stays in the process list as long as we run)
                    Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
                    Err(e) => log::warn!("show in folder: {}: {e}", start.program.display()),
                }
            }
        });
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1", crate = "ashpd::zbus")]
impl FileManager {
    fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        self.show(uris, false);
    }

    fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        self.show(uris, true);
    }

    /// (there is no way to open a Properties window from outside: the item is shown in its folder)
    fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
        self.show(uris, true);
    }
}

pub fn run() -> i32 {
    env_logger::Builder::new().parse_filters("warn").init();
    let last = std::sync::Arc::new(AtomicU64::new(0));
    let began = Instant::now();
    let service = FileManager { last: last.clone(), began };
    let connection = futures::executor::block_on(async {
        zbus::connection::Builder::session().name(NAME).serve_at("/org/freedesktop/FileManager1", service).build().await
    });
    let connection = match connection {
        Ok(c) => c,
        Err(e) => {
            log::warn!("show in folder: {e}");
            return 1;
        }
    };
    loop {
        let quiet = began.elapsed().saturating_sub(Duration::from_millis(last.load(Ordering::Relaxed)));
        let Some(left) = QUIET.checked_sub(quiet).filter(|left| !left.is_zero()) else { break };
        std::thread::sleep(left);
    }
    // (the name first: a call from now on starts a new process)
    let _ = futures::executor::block_on(connection.release_name(NAME));
    std::thread::sleep(Duration::from_millis(500));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(p: &[&str]) -> Vec<PathBuf> {
        p.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn the_chosen_file_manager_shows_the_file() {
        let me = Path::new("/bin/rf");
        let start = |program: &str, args: &[&str]| Start { program: program.into(), args: paths(args) };
        let items = paths(&["/a/1", "/a/2", "/b/3"]);
        let ours = vec![start("/bin/rf", &["--select", "/a/1"]), start("/bin/rf", &["--select", "/b/3"])];
        assert_eq!(starts(rf_win::default_fm::DESKTOP_ID, me, &items, true), ours);
        assert_eq!(starts("", me, &items, true), ours, "nothing chosen");
        assert_eq!(starts("org.kde.dolphin.desktop", me, &items, true), vec![start("dolphin", &["--select", "/a/1", "/a/2", "/b/3"])]);
        assert_eq!(starts("pcmanfm.desktop", me, &items, true), vec![start("xdg-open", &["/a"]), start("xdg-open", &["/b"])]);
        assert_eq!(starts("org.kde.dolphin.desktop", me, &paths(&["/a"]), false), vec![start("xdg-open", &["/a"])]);
        assert_eq!(starts(rf_win::default_fm::DESKTOP_ID, me, &paths(&["/a"]), false), vec![start("/bin/rf", &["/a"])]);
    }
}
