//! What the desktop shows and does for the program over D-Bus: the tray icon, the progress on the taskbar button and the keys that
//! work in every program. This crate has no D-Bus library, so the calls are passed on as an [`Ask`] to the thread in rf-app
//! (linux_desktop.rs) that has one; what the desktop says comes back through `tray::event` and `hotkey::pressed`.

use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, Sender, channel};

use parking_lot::Mutex;

pub enum Ask {
    Tray(Option<tray::Labels>),
    /// Another icon file for the tray, or our own again.
    TrayIcon(Option<String>),
    Progress(taskbar_progress::State),
    /// The key of this number, in Qt's code, or none.
    Key(usize, Option<i32>),
    /// Lets go of every key, and answers when that is done.
    ReleaseKeys(Sender<()>),
}

struct Line {
    to: Mutex<Sender<Ask>>,
    from: Mutex<Option<Receiver<Ask>>>,
}

static LINE: LazyLock<Line> = LazyLock::new(|| {
    let (to, from) = channel();
    Line { to: Mutex::new(to), from: Mutex::new(Some(from)) }
});

fn ask(a: Ask) {
    let _ = LINE.to.lock().send(a);
}

/// What was asked and will be asked: for the one thread that does it, so `None` the second time.
pub fn asks() -> Option<Receiver<Ask>> {
    LINE.from.lock().take()
}

pub mod tray {
    use super::{Ask, Mutex, ask};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TrayEvent {
        Open,
        NewWindow,
        Settings,
        Quit,
    }

    #[derive(Debug, Clone, Default)]
    pub struct Labels {
        pub tooltip: String,
        pub open: String,
        pub new_window: String,
        pub settings: String,
        pub quit: String,
    }

    static HANDLER: Mutex<Option<Box<dyn Fn(TrayEvent) + Send>>> = Mutex::new(None);

    pub fn set_handler(f: impl Fn(TrayEvent) + Send + 'static) {
        *HANDLER.lock() = Some(Box::new(f));
    }
    /// A click on the icon or its menu.
    pub fn event(e: TrayEvent) {
        if let Some(f) = HANDLER.lock().as_ref() {
            f(e);
        }
    }
    pub fn show(labels: Labels) {
        ask(Ask::Tray(Some(labels)));
    }
    pub fn hide() {
        ask(Ask::Tray(None));
    }
    pub fn set_icon_file(file: Option<&str>) {
        ask(Ask::TrayIcon(file.filter(|f| !f.is_empty()).map(str::to_string)));
    }
    pub fn set_icon_resource(_id: u16) {}
    pub fn notify(title: &str, body: &str) {
        let Ok(mut child) = std::process::Command::new("notify-send").args(["--app-name=RustyFiles", "--icon=rustyfiles", title, body]).spawn() else { return };
        // (waited for, or it stays in the process list as long as we run)
        std::thread::spawn(move || child.wait());
    }
}

pub mod taskbar_progress {
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum State {
        None,
        Busy,
        Normal(f32),
        Paused(f32),
        Error(f32),
    }
    /// The desktop knows the program and not its windows, so the first argument says nothing here.
    pub fn set(_hwnd: isize, state: State) {
        super::ask(super::Ask::Progress(state));
    }
}

pub mod hotkey {
    use super::{Ask, Mutex, ask};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum HotkeyError {
        Invalid,
        Taken,
    }
    impl std::fmt::Display for HotkeyError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }
    impl std::error::Error for HotkeyError {}

    /// How many keys there can be: the quick search and the stop of a USB drive.
    pub const KEYS: usize = 2;

    struct Key {
        handler: Option<Box<dyn Fn() + Send>>,
        taken: bool,
    }
    static KEY: [Mutex<Key>; KEYS] = [const { Mutex::new(Key { handler: None, taken: false }) }; KEYS];

    pub fn set_handler(f: impl Fn() + Send + 'static) {
        KEY[0].lock().handler = Some(Box::new(f));
    }
    pub fn set_second_handler(f: impl Fn() + Send + 'static) {
        KEY[1].lock().handler = Some(Box::new(f));
    }
    pub fn set(keys: Option<&str>) -> Result<(), HotkeyError> {
        hold(0, keys)
    }
    pub fn set_second(keys: Option<&str>) -> Result<(), HotkeyError> {
        hold(1, keys)
    }

    /// Asks for the key and does not wait: the desktop's answer is in [`refused`] a moment later.
    fn hold(n: usize, keys: Option<&str>) -> Result<(), HotkeyError> {
        KEY[n].lock().taken = false;
        let key = keys.map(|k| qt_key(k).ok_or(HotkeyError::Invalid)).transpose();
        ask(Ask::Key(n, key.clone().ok().flatten()));
        key.map(drop)
    }

    /// Whether the desktop did not give key `n`: another program or the desktop itself has it.
    pub fn refused(n: usize) -> Option<HotkeyError> {
        KEY[n].lock().taken.then_some(HotkeyError::Taken)
    }
    pub fn answer(n: usize, given: bool) {
        KEY[n].lock().taken = !given;
    }
    pub fn pressed(n: usize) {
        if let Some(key) = KEY.get(n).map(|k| k.lock())
            && let Some(f) = key.handler.as_ref()
        {
            f();
        }
    }

    /// Before the program ends: a key that is still held would do nothing in any program until the next sign-in.
    pub fn release() {
        let (tx, rx) = std::sync::mpsc::channel();
        ask(Ask::ReleaseKeys(tx));
        let _ = rx.recv_timeout(std::time::Duration::from_secs(1));
    }

    /// "win-space" as Qt writes it in one number. A key without Ctrl, Alt, Shift or Win would be lost to every other program, so
    /// that is no answer.
    pub fn qt_key(keys: &str) -> Option<i32> {
        let keys = keys.trim().to_lowercase();
        let (mods, key) = match keys.strip_suffix("--") {
            Some(m) => (m, "-"),
            None => keys.rsplit_once('-')?,
        };
        let mut code = 0;
        for m in mods.split('-') {
            code |= match m {
                "shift" => 0x0200_0000,
                "ctrl" => 0x0400_0000,
                "alt" => 0x0800_0000,
                "win" | "super" | "cmd" => 0x1000_0000,
                _ => return None,
            };
        }
        let key = match key {
            "space" => 0x20,
            "tab" => 0x0100_0001,
            "backspace" => 0x0100_0003,
            "enter" => 0x0100_0004,
            "insert" => 0x0100_0006,
            "delete" => 0x0100_0007,
            "home" => 0x0100_0010,
            "end" => 0x0100_0011,
            "left" => 0x0100_0012,
            "up" => 0x0100_0013,
            "right" => 0x0100_0014,
            "down" => 0x0100_0015,
            "pageup" => 0x0100_0016,
            "pagedown" => 0x0100_0017,
            k => match k.strip_prefix('f').and_then(|n| n.parse::<i32>().ok()) {
                Some(n @ 1..=24) => 0x0100_002F + n,
                _ => {
                    let mut c = k.chars();
                    let one = c.next().filter(|_| c.next().is_none())?;
                    one.to_uppercase().next()? as i32
                }
            },
        };
        Some(code | key)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn keys_are_written_as_qt_does() {
            assert_eq!(qt_key("win-space"), Some(0x1000_0020));
            assert_eq!(qt_key("ctrl-shift-f"), Some(0x0600_0046));
            assert_eq!(qt_key("alt-f12"), Some(0x0800_0000 | 0x0100_003B));
            assert_eq!(qt_key("ctrl--"), Some(0x0400_002D));
            for wrong in ["space", "f5", "hyper-a", "ctrl-escape", ""] {
                assert_eq!(qt_key(wrong), None, "{wrong}");
            }
        }
    }
}
