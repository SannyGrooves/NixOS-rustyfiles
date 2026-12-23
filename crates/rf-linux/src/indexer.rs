//! Keeps a [`crate::nameindex::Index`] of each chosen drive ready. A saved one is usable at once; it is brought up to date at the
//! start, when somebody searches, and otherwise now and then. Nothing on a drive is held open, so it can always be ejected.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex, RwLock};

use crate::nameindex::Index;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Building,
    Ready,
    Failed,
}

struct Slot {
    root: PathBuf,
    file: PathBuf,
    index: RwLock<Option<Index>>,
    state: AtomicU8,
    /// Entries and bytes, counted when it changes: the settings page asks for them while it is drawn.
    size: Mutex<(usize, usize)>,
    progress: AtomicUsize,
    /// When it was last compared with the disk.
    fresh: Mutex<Option<Instant>>,
    freshened: Condvar,
}

struct Service {
    slots: Vec<Arc<Slot>>,
    cancel: Arc<AtomicBool>,
    /// Set when a search wants the drives looked at again.
    asked: Arc<(Mutex<bool>, Condvar)>,
    thread: std::thread::JoinHandle<()>,
}

static SERVICE: Mutex<Option<Service>> = Mutex::new(None);

/// How old what the index knows may be when somebody searches.
const FRESH: Duration = Duration::from_secs(10);
/// How often it is brought up to date with nobody searching.
const NOW_AND_THEN: Duration = Duration::from_secs(20 * 60);
/// How long a search in a folder waits for that. Longer than most disks need; after it the answer is what is known.
const WAIT: Duration = Duration::from_millis(600);

/// Starts indexing `roots`, with the saved indexes in `dir`. What ran before is ended.
pub fn start(roots: Vec<PathBuf>, dir: PathBuf) {
    stop();
    use std::os::unix::fs::DirBuilderExt as _;
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
    let slots: Vec<Arc<Slot>> = roots
        .into_iter()
        .map(|root| {
            let file = dir.join(format!("{:08x}.names", crc32fast::hash(root.as_os_str().as_encoded_bytes())));
            let state = AtomicU8::new(State::Building as u8);
            Arc::new(Slot { root, file, index: RwLock::new(None), state, size: Default::default(), progress: Default::default(), fresh: Default::default(), freshened: Default::default() })
        })
        .collect();
    let (cancel, asked) = (Arc::new(AtomicBool::new(false)), Arc::new((Mutex::new(false), Condvar::new())));
    let mine = (slots.clone(), cancel.clone(), asked.clone());
    let Ok(thread) = std::thread::Builder::new().name("rf-index".into()).spawn(move || run(&mine.0, &mine.1, &mine.2)) else { return };
    *SERVICE.lock() = Some(Service { slots, cancel, asked, thread });
}

pub fn stop() {
    let Some(s) = SERVICE.lock().take() else { return };
    s.cancel.store(true, Ordering::Relaxed);
    s.asked.1.notify_all();
    let _ = s.thread.join();
}

pub fn running() -> bool {
    SERVICE.lock().is_some()
}

fn run(slots: &[Arc<Slot>], cancel: &AtomicBool, asked: &(Mutex<bool>, Condvar)) {
    for slot in slots {
        if let Some(ix) = Index::load(&slot.file, &slot.root) {
            slot.ready(ix);
        }
    }
    let mut saved = Instant::now();
    let mut unsaved = false;
    while !cancel.load(Ordering::Relaxed) {
        // (looked up each time: a drive can have been mounted in the meantime)
        let mounts: HashSet<PathBuf> = mounts().into_iter().map(|m| m.0).collect();
        for slot in slots {
            unsaved |= slot.update(&mounts, cancel);
        }
        if unsaved && saved.elapsed() > Duration::from_secs(600) {
            save(slots);
            (saved, unsaved) = (Instant::now(), false);
        }
        let mut now = asked.0.lock();
        if !*now && !cancel.load(Ordering::Relaxed) {
            asked.1.wait_for(&mut now, NOW_AND_THEN);
        }
        *now = false;
    }
    if unsaved {
        save(slots);
    }
}

fn save(slots: &[Arc<Slot>]) {
    for slot in slots {
        if let Some(ix) = slot.index.read().as_ref()
            && let Err(e) = ix.save(&slot.file)
        {
            log::warn!("index of {}: not saved: {e}", slot.root.display());
        }
    }
}

impl Slot {
    fn ready(&self, ix: Index) {
        *self.size.lock() = (ix.len(), ix.memory());
        *self.index.write() = Some(ix);
        self.state.store(State::Ready as u8, Ordering::Relaxed);
    }

    /// Builds the index or brings it up to date; whether that changed it.
    fn update(&self, mounts: &HashSet<PathBuf>, cancel: &AtomicBool) -> bool {
        // a drive that was taken out leaves an empty folder or none: what is known of it is kept for when it is back
        if !self.root.is_dir() || (self.root != Path::new("/") && !mounts.contains(&self.root) && self.index.read().is_some() && std::fs::read_dir(&self.root).is_ok_and(|mut d| d.next().is_none())) {
            if self.index.read().is_none() {
                self.state.store(State::Failed as u8, Ordering::Relaxed);
            }
            return false;
        }
        let began = Instant::now();
        let known = self.index.read().is_some();
        let changed = if known {
            let changes = self.index.read().as_ref().map(|ix| ix.changed(mounts, cancel));
            match changes.filter(|c| !c.is_empty()) {
                Some(c) => {
                    let mut g = self.index.write();
                    if let Some(ix) = g.as_mut() {
                        ix.apply(c);
                        *self.size.lock() = (ix.len(), ix.memory());
                    }
                    true
                }
                None => false,
            }
        } else {
            self.progress.store(0, Ordering::Relaxed);
            let ix = Index::build(&self.root, mounts, cancel, &self.progress);
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            self.ready(ix);
            if let Some(ix) = self.index.read().as_ref() {
                let _ = ix.save(&self.file).inspect_err(|e| log::warn!("index of {}: not saved: {e}", self.root.display()));
            }
            false
        };
        if !cancel.load(Ordering::Relaxed) {
            log::info!("index of {}: {} entries, {} in {:?}", self.root.display(), self.size.lock().0, if known { "looked at again" } else { "built" }, began.elapsed());
            *self.fresh.lock() = Some(Instant::now());
            self.freshened.notify_all();
        }
        changed
    }
}

/// The index that covers `under`, if it is ready. Asks for a new look at the disk, and waits a moment for it when `wait`.
fn slot_for(under: &Path, wait: bool) -> Option<Arc<Slot>> {
    let slot = {
        let g = SERVICE.lock();
        let s = g.as_ref()?;
        let slot = s.slots.iter().filter(|s| under.starts_with(&s.root)).max_by_key(|s| s.root.as_os_str().len())?.clone();
        if slot.fresh.lock().is_none_or(|t| t.elapsed() > FRESH) {
            *s.asked.0.lock() = true;
            s.asked.1.notify_all();
        }
        slot
    };
    if slot.state.load(Ordering::Relaxed) != State::Ready as u8 {
        return None;
    }
    if wait {
        let mut fresh = slot.fresh.lock();
        let until = Instant::now() + WAIT;
        while fresh.is_none_or(|t| t.elapsed() > FRESH) && !slot.freshened.wait_until(&mut fresh, until).timed_out() {}
        drop(fresh);
    }
    Some(slot)
}

pub fn search(pattern: &str, under: &Path, include_hidden: bool, max: usize) -> Option<Vec<PathBuf>> {
    slot_for(under, true)?.index.try_read_for(WAIT)?.as_ref()?.search(pattern, under, include_hidden, max)
}

/// [`search`] with the drives that are mounted under the folder too. `None` when there is one without an index: the disk is walked
/// then, or its files would be missing without a word.
pub fn search_below(pattern: &str, under: &Path, include_hidden: bool, max: usize) -> Option<Vec<PathBuf>> {
    let mut out = search(pattern, under, include_hidden, max)?;
    let mounts = mounts();
    let hidden = |m: &Path| {
        let below = m.strip_prefix(under).unwrap_or(m);
        (!include_hidden && below.iter().any(|p| p.as_encoded_bytes().starts_with(b"."))) || m.ancestors().take_while(|a| *a != under).any(crate::nameindex::skipped)
    };
    for (mount, _) in mounts.iter().filter(|(m, files)| *files && m != under && m.starts_with(under) && !hidden(m)) {
        let slot = slot_for(mount, false).filter(|s| s.root == *mount)?;
        out.extend(slot.index.try_read_for(WAIT)?.as_ref()?.search(pattern, mount, include_hidden, max.saturating_sub(out.len()))?);
    }
    Some(out)
}

pub fn search_ranked(pattern: &str, under: &Path, include_hidden: bool, max: usize, rank: &(dyn Fn(&str) -> Option<i32> + Sync)) -> Option<Vec<(i32, PathBuf)>> {
    let hits = search_ranked_entries(pattern, under, include_hidden, false, max, rank)?;
    Some(hits.into_iter().map(|(score, path, _)| (score, path)).collect())
}

pub fn search_ranked_entries(pattern: &str, under: &Path, include_hidden: bool, dirs_only: bool, max: usize, rank: &(dyn Fn(&str) -> Option<i32> + Sync)) -> Option<Vec<(i32, PathBuf, bool)>> {
    slot_for(under, false)?.index.try_read_for(WAIT)?.as_ref()?.search_ranked(pattern, under, include_hidden, dirs_only, max, rank)
}

/// (root, state, entries, bytes in memory) per root.
pub fn status() -> Vec<(PathBuf, State, usize, usize)> {
    let state = |s: &Slot| match s.state.load(Ordering::Relaxed) {
        x if x == State::Ready as u8 => State::Ready,
        x if x == State::Failed as u8 => State::Failed,
        _ => State::Building,
    };
    let of = |s: &Arc<Slot>| {
        let (n, mem) = *s.size.lock();
        (s.root.clone(), state(s), n, mem)
    };
    SERVICE.lock().iter().flat_map(|s| &s.slots).map(of).collect()
}

/// Entries read so far by the first walk of each root.
pub fn entries_so_far() -> Vec<(PathBuf, usize)> {
    SERVICE.lock().iter().flat_map(|s| &s.slots).map(|s| (s.root.clone(), s.progress.load(Ordering::Relaxed))).collect()
}

/// (nothing on a drive is held open)
pub fn release_drive(_letter: char) -> usize {
    0
}

/// The drives indexed without being picked: those built in. A disk that turns only when asked for: walking one can be heard.
pub fn local_roots(hard_drives: bool) -> Vec<PathBuf> {
    use crate::drives::{DriveKind, list_drives, seek_penalty};
    let wanted = |d: &crate::drives::Drive| d.kind == DriveKind::Fixed && !d.external && !d.no_media && !crate::nameindex::skipped(&d.root);
    list_drives().into_iter().filter(wanted).map(|d| d.root).filter(|r| hard_drives || seek_penalty(r) != Some(true)).collect()
}

pub fn network_roots() -> Vec<PathBuf> {
    use crate::drives::{DriveKind, list_drives};
    list_drives().into_iter().filter(|d| d.kind == DriveKind::Network).map(|d| d.root).collect()
}

/// The drives picked in Settings. A drive has no letter here: it is known by the folder it is mounted in.
pub fn roots_for_letters(roots: &[String]) -> Vec<PathBuf> {
    let there: HashSet<PathBuf> = mounts().into_iter().map(|m| m.0).collect();
    roots.iter().map(PathBuf::from).filter(|r| there.contains(r)).collect()
}

/// Every place something is mounted, and whether it holds files of the user (the kernel's own file systems do not).
fn mounts() -> Vec<(PathBuf, bool)> {
    parse_mounts(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
}

fn parse_mounts(text: &str) -> Vec<(PathBuf, bool)> {
    const FILES: &[&str] = &["ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "zfs", "bcachefs", "jfs", "ntfs", "ntfs3", "exfat", "vfat", "fuseblk", "hfsplus", "udf", "iso9660", "nfs", "nfs4", "cifs", "smb3", "9p"];
    let line = |l: &str| {
        let (left, right) = l.split_once(" - ")?;
        let fs = right.split(' ').next()?;
        // (GVfs's and the portal's folders stand in /run, which is left out anyway)
        let files = FILES.contains(&fs) || (fs.starts_with("fuse.") && !matches!(fs, "fuse.portal" | "fuse.gvfsd-fuse"));
        Some((PathBuf::from(unescape(left.split(' ').nth(4)?)), files))
    };
    text.lines().filter_map(line).collect()
}

/// The kernel writes a space in a name as `\040`.
fn unescape(s: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt as _;
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let code = (b[i] == b'\\').then(|| s.get(i + 1..i + 4).and_then(|o| u8::from_str_radix(o, 8).ok())).flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 4 } else { 1 };
    }
    std::ffi::OsString::from_vec(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_are_read_with_their_names() {
        let text = "36 35 98:0 / /mnt/my\\040disk rw shared:1 - ext4 /dev/sda1 rw\n40 35 0:5 / /proc rw - proc proc rw\n41 35 0:6 / /home/a/box rw - fuse.rclone r rw\n";
        assert_eq!(parse_mounts(text), [("/mnt/my disk".into(), true), ("/proc".into(), false), ("/home/a/box".into(), true)]);
    }

    #[test]
    fn a_search_sees_what_was_made_after_the_index() {
        let d = std::env::temp_dir().join(format!("rf-indexer-{}", std::process::id()));
        let (tree, saved) = (d.join("tree"), d.join("saved"));
        std::fs::create_dir_all(tree.join("in")).unwrap();
        std::fs::write(tree.join("in/one.wav"), b"").unwrap();
        start(vec![tree.clone()], saved.clone());
        let until = Instant::now() + Duration::from_secs(10);
        while status()[0].1 != State::Ready && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(search("wav", &tree, false, 10).unwrap(), [tree.join("in/one.wav")]);
        assert_eq!(search("wav", Path::new("/somewhere"), false, 10), None);
        stop();
        assert!(!running() && std::fs::read_dir(&saved).unwrap().count() == 1);
        // the saved one is there at once, and the search waits for the look at the disk that follows
        std::fs::write(tree.join("in/two.wav"), b"").unwrap();
        start(vec![tree.clone()], saved);
        while status()[0].1 != State::Ready && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(search("wav", &tree, false, 10).unwrap().len(), 2);
        assert_eq!(status()[0].2, 3);
        stop();
        let _ = std::fs::remove_dir_all(d);
    }
}
