//! The preview pane's player on Linux: sound and video by rf-player. One file plays at a time, as on Windows, where the system's
//! player draws a video in a window of its own over the pane. Wayland has no such windows, so the pane asks for the pictures here
//! ([`media_frame`]) and draws them itself.
//!
//! A play is asked for on the preview thread (`sta::run_preview`) and the pane can be closed before the file is open, so each play
//! belongs to a window ([`begin_show`]) and is thrown away when that window has let go of it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};

use parking_lot::Mutex;
use rf_player::{AudioSink, NullSink, Player};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MediaState {
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
}

/// One picture of the video, ready to draw.
pub struct MediaFrame {
    /// Its time in the file, to tell a new picture from the one that is shown.
    pub pts: f64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

struct Loaded {
    owner: isize,
    path: PathBuf,
    player: Player,
    /// The video's shape (its pixels may not be square).
    shape: Option<(f32, f32)>,
    /// The size of the box it is drawn in, in screen pixels.
    room: (u32, u32),
}

/// The window the player belongs to; 0 when no window wants it.
static OWNER: AtomicIsize = AtomicIsize::new(0);
static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

pub fn is_playable(path: &Path) -> bool {
    rf_player::can_open(path)
}

/// The window `owner` takes the player.
pub fn begin_show(owner: isize) -> u64 {
    OWNER.store(owner, Ordering::SeqCst);
    0
}

/// No window wants the player any more: it stops at once, and a file still being opened is not played.
pub fn detach_for_hide() {
    OWNER.store(0, Ordering::SeqCst);
    *LOADED.lock() = None;
}

/// The same, when `owner` is the window that has the player.
pub fn hide_for_owner(owner: isize) {
    if OWNER.compare_exchange(owner, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        *LOADED.lock() = None;
    }
}

/// Ends what a window that has let go left behind. (What a window has asked for since stays.)
pub fn hide() {
    let mut loaded = LOADED.lock();
    if loaded.as_ref().is_some_and(|l| l.owner != OWNER.load(Ordering::SeqCst)) {
        *loaded = None;
    }
}

/// Lets go of these files, and of everything in these folders, before they are moved or deleted.
pub fn release_paths(paths: &[PathBuf], _limit: std::time::Duration) -> bool {
    let mut loaded = LOADED.lock();
    if loaded.as_ref().is_some_and(|l| paths.iter().any(|p| l.path.starts_with(p))) {
        *loaded = None;
    }
    true
}

fn sink() -> Box<dyn AudioSink> {
    if std::env::var_os("RUSTYFILES_MUTE").is_some() {
        return Box::new(NullSink::new(48_000, 2));
    }
    rf_player::wasapi_sink().unwrap_or_else(|e| {
        log::warn!("preview sound: {e:#}");
        Box::new(NullSink::new(48_000, 2))
    })
}

fn room(rect: Option<[i32; 4]>) -> (u32, u32) {
    rect.map_or((0, 0), |r| ((r[2] - r[0]).max(0) as u32, (r[3] - r[1]).max(0) as u32))
}

pub fn media_play(owner: isize, path: &Path, rect: Option<[i32; 4]>) {
    media_play_from(owner, path, rect, None);
}

/// Plays `path`, or goes on with it when it is the file that is open. `from`: the second it starts at.
pub fn media_play_from(owner: isize, path: &Path, rect: Option<[i32; 4]>, from: Option<f64>) {
    play_through(owner, path, rect, from, sink);
}

fn play_through(owner: isize, path: &Path, rect: Option<[i32; 4]>, from: Option<f64>, sink: impl Fn() -> Box<dyn AudioSink>) {
    {
        let mut loaded = LOADED.lock();
        if let Some(l) = loaded.as_mut().filter(|l| l.owner == owner && l.path == path) {
            if let Some(t) = from {
                l.player.seek(t);
            }
            l.player.play();
            return;
        }
        // (the file before this one is silent while this one is opened)
        *loaded = None;
    }
    let media = match rf_player::open(path) {
        Ok(m) => m,
        Err(e) => return log::warn!("preview: {}: {e:#}", path.display()),
    };
    let shape = media.info().video.as_ref().map(|v| {
        let par = if v.par.1 > 0 { v.par.0 as f32 / v.par.1 as f32 } else { 1.0 };
        ((v.width as f32 * par).max(1.0), (v.height as f32).max(1.0))
    });
    let mut player = Player::new(media, sink());
    if let Some(t) = from {
        player.seek(t);
    }
    let mut loaded = LOADED.lock();
    if OWNER.load(Ordering::SeqCst) != owner {
        return; // the pane was closed while the file was opened
    }
    player.play();
    *loaded = Some(Loaded { owner, path: path.to_path_buf(), player, shape, room: room(rect) });
}

pub fn media_pause() {
    if let Some(l) = LOADED.lock().as_mut() {
        l.player.pause();
    }
}

/// To this share (0 to 1) of the file.
pub fn media_seek(fraction: f64) {
    if let Some(l) = LOADED.lock().as_mut() {
        let len = l.player.state().duration;
        l.player.seek(len * fraction);
    }
}

pub fn media_reposition(rect: [i32; 4]) {
    if let Some(l) = LOADED.lock().as_mut() {
        l.room = room(Some(rect));
    }
}

pub fn media_state() -> Option<MediaState> {
    let s = LOADED.lock().as_ref()?.player.state();
    Some(MediaState { playing: s.playing, position: s.position, duration: s.duration })
}

/// The largest size with the shape `shape` inside `room`.
fn fit(shape: (f32, f32), room: (u32, u32)) -> (u32, u32) {
    let scale = (room.0 as f32 / shape.0).min(room.1 as f32 / shape.1);
    ((shape.0 * scale).round().max(1.0) as u32, (shape.1 * scale).round().max(1.0) as u32)
}

/// The picture to show now, `None` when it is still the one of the time `shown` (or there is none). Slow: not for the interface's
/// thread.
pub fn media_frame(shown: f64) -> Option<MediaFrame> {
    let (frame, (width, height)) = {
        let loaded = LOADED.lock();
        let l = loaded.as_ref()?;
        if l.room.0 == 0 || l.room.1 == 0 {
            return None;
        }
        (l.player.current_frame()?, fit(l.shape?, l.room))
    };
    (frame.pts != shown).then(|| MediaFrame { pts: frame.pts, width, height, bgra: rf_player::to_bgra(&frame, width, height) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_convert::audio::{PcmSink, WavSink};

    #[test]
    fn a_video_keeps_its_shape() {
        assert_eq!(fit((1920.0, 1080.0), (320, 320)), (320, 180));
        assert_eq!(fit((1080.0, 1920.0), (320, 320)), (180, 320));
    }

    /// One test, because there is one player.
    #[test]
    fn a_file_plays_until_its_window_lets_go() {
        let dir = std::env::temp_dir().join(format!("rf-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("tone.wav");
        let mut s = WavSink::new(std::fs::File::create(&wav).unwrap(), 48_000, 2, 16).unwrap();
        s.write(&vec![0.1; 48_000 * 2 * 4]).unwrap();
        Box::new(s).finish().unwrap();
        let play = |owner, from| play_through(owner, &wav, None, from, || Box::new(NullSink::new(48_000, 2)));

        // a window that let go before the file was open
        begin_show(1);
        hide_for_owner(1);
        play(1, None);
        assert!(media_state().is_none());

        begin_show(1);
        play(1, Some(1.0));
        let st = media_state().unwrap();
        assert!(st.playing && st.position >= 1.0, "{st:?}");
        assert!((st.duration - 4.0).abs() < 0.1, "{st:?}");
        media_pause();
        assert!(!media_state().unwrap().playing);
        media_seek(0.5);
        play(1, None);
        let st = media_state().unwrap();
        assert!(st.playing && st.position >= 1.9, "it goes on where it was: {st:?}");

        // another window's pane closes: this one plays on
        hide_for_owner(2);
        hide();
        assert!(media_state().is_some());
        // the folder it is in is about to be deleted
        release_paths(&[dir.clone()], std::time::Duration::ZERO);
        assert!(media_state().is_none());
        play(1, None);
        detach_for_hide();
        assert!(media_state().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
