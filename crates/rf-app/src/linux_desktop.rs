//! The tray icon, the progress on the taskbar button and the keys that work in every program, on a Linux desktop. All three are
//! D-Bus: StatusNotifierItem with its menu (KDE, and GNOME with its extension), the launcher signal that Ubuntu began and KDE's
//! taskbar listens to, and KDE's own KGlobalAccel. A desktop that has one of them not simply does not show it. rf-linux's
//! desktop_bus.rs passes on what the rest of the program asks for.

use std::collections::HashMap;
use std::sync::Arc;

use ashpd::zbus;
use futures::StreamExt as _;
use futures::executor::block_on;
use rf_win::desktop_bus::{Ask, asks, hotkey, taskbar_progress::State, tray};
use zbus::{ObjectPath, OwnedVariant as OwnedValue, Structure, Variant as Value};

const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ACCEL: &str = "org.kde.kglobalaccel";
/// The keys' names in KDE's list of shortcuts, with the text it shows.
const KEYS: [(&str, &str); hotkey::KEYS] = [("quick-search", "Quick search"), ("usb-stop", "Eject a USB drive")];

type Shared = Arc<parking_lot::Mutex<Shown>>;

#[derive(Default)]
struct Shown {
    labels: tray::Labels,
    icon: Option<String>,
}

fn icon_of(shown: &Shared) -> String {
    shown.lock().icon.clone().unwrap_or_else(|| "rustyfiles".into())
}

struct Item(Shared);

#[zbus::interface(name = "org.kde.StatusNotifierItem", crate = "ashpd::zbus")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> String {
        self.0.lock().labels.tooltip.clone()
    }
    #[zbus(property)]
    fn title(&self) -> String {
        self.0.lock().labels.tooltip.clone()
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }
    #[zbus(property)]
    fn icon_name(&self) -> String {
        icon_of(&self.0)
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
        (icon_of(&self.0), Vec::new(), self.0.lock().labels.tooltip.clone(), String::new())
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str_unchecked(MENU)
    }
    fn activate(&self, _x: i32, _y: i32) {
        tray::event(tray::TrayEvent::Open);
    }
    fn secondary_activate(&self, _x: i32, _y: i32) {
        tray::event(tray::TrayEvent::NewWindow);
    }
    fn context_menu(&self, _x: i32, _y: i32) {}
    fn scroll(&self, _delta: i32, _orientation: String) {}
    #[zbus(signal)]
    async fn new_icon(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

/// The menu's rows, by the number that the desktop calls them: the text (none is a line between rows) and what a click does.
fn rows(l: &tray::Labels) -> Vec<(i32, String, Option<tray::TrayEvent>)> {
    use tray::TrayEvent::*;
    let mut out: Vec<_> = [(1, &l.open, Open), (2, &l.new_window, NewWindow), (3, &l.settings, Settings)]
        .into_iter()
        .filter(|(_, t, _)| !t.is_empty())
        .map(|(n, t, e)| (n, t.clone(), Some(e)))
        .collect();
    out.push((4, String::new(), None));
    out.push((5, l.quit.clone(), Some(Quit)));
    out
}

type Props = HashMap<String, OwnedValue>;

fn owned<'a>(v: impl Into<Value<'a>>) -> OwnedValue {
    // (only a file descriptor can fail to be copied, and there is none here)
    v.into().try_into_owned().expect("a plain value")
}

fn props(row: &(i32, String, Option<tray::TrayEvent>)) -> Props {
    match row.2 {
        // (an underscore in a menu text marks the next letter, a doubled one is itself)
        Some(_) => HashMap::from([("label".to_string(), owned(row.1.replace('_', "__")))]),
        None => HashMap::from([("type".to_string(), owned("separator"))]),
    }
}

struct Menu(Shared);

impl Menu {
    fn click(&self, id: i32, kind: &str) {
        if kind != "clicked" {
            return;
        }
        let rows = rows(&self.0.lock().labels);
        if let Some(e) = rows.into_iter().find(|r| r.0 == id).and_then(|r| r.2) {
            tray::event(e);
        }
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu", crate = "ashpd::zbus")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
    fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, (i32, Props, Vec<OwnedValue>)) {
        let rows = rows(&self.0.lock().labels);
        if let Some(row) = rows.iter().find(|r| r.0 == parent) {
            return (1, (parent, props(row), Vec::new()));
        }
        let children = rows.iter().map(|r| owned(Structure::from((r.0, props(r), Vec::<OwnedValue>::new())))).collect();
        (1, (0, HashMap::from([("children-display".to_string(), owned("submenu"))]), children))
    }
    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Props)> {
        rows(&self.0.lock().labels).iter().filter(|r| ids.is_empty() || ids.contains(&r.0)).map(|r| (r.0, props(r))).collect()
    }
    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let rows = rows(&self.0.lock().labels);
        let found = rows.iter().find(|r| r.0 == id).and_then(|r| props(r).remove(&name));
        found.ok_or_else(|| zbus::fdo::Error::InvalidArgs(name))
    }
    fn event(&self, id: i32, kind: String, _data: OwnedValue, _time: u32) {
        self.click(id, &kind);
    }
    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, kind, ..) in &events {
            self.click(*id, kind);
        }
        Vec::new()
    }
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
    #[zbus(signal)]
    async fn layout_updated(emitter: &zbus::object_server::SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

/// The bar's length and whether it is red, or no bar.
fn launcher(state: State) -> Option<(f64, bool)> {
    match state {
        State::None => None,
        // (this signal has no word for "at work, no telling how long")
        State::Busy => Some((0., false)),
        State::Normal(v) | State::Paused(v) => Some((f64::from(v), false)),
        State::Error(v) => Some((f64::from(v), true)),
    }
}

/// Starts the thread, once. It connects at the first thing that needs it, and until then only sleeps.
pub fn start() {
    let Some(asks) = asks() else { return };
    let _ = std::thread::Builder::new().name("rf-desktop".into()).spawn(move || {
        let mut desktop = Desktop::default();
        while let Ok(ask) = asks.recv() {
            if let Err(e) = block_on(desktop.serve(ask)) {
                log::warn!("desktop: {e}");
            }
        }
    });
}

#[derive(Default)]
struct Desktop {
    bus: Option<zbus::Connection>,
    shown: Shared,
    tray: bool,
    keys: [bool; hotkey::KEYS],
    listening: bool,
}

impl Desktop {
    async fn bus(&mut self) -> zbus::Result<zbus::Connection> {
        if self.bus.is_none() {
            self.bus = Some(zbus::Connection::session().await?);
        }
        Ok(self.bus.clone().expect("set above"))
    }

    async fn serve(&mut self, ask: Ask) -> zbus::Result<()> {
        match ask {
            Ask::Tray(Some(labels)) => {
                self.shown.lock().labels = labels;
                self.show_tray().await
            }
            Ask::Tray(None) if self.tray => {
                self.tray = false;
                let bus = self.bus().await?;
                // (the desktop takes the icon away when the name that it is registered under is gone)
                bus.release_name(item_name()).await?;
                bus.object_server().remove::<Item, _>(ITEM).await?;
                bus.object_server().remove::<Menu, _>(MENU).await?;
                Ok(())
            }
            Ask::TrayIcon(file) => {
                self.shown.lock().icon = file;
                if self.tray {
                    let bus = self.bus().await?;
                    Item::new_icon(bus.object_server().interface::<_, Item>(ITEM).await?.signal_emitter()).await?;
                }
                Ok(())
            }
            Ask::Progress(state) => {
                if self.bus.is_none() && state == State::None {
                    return Ok(());
                }
                let bar = launcher(state);
                let (part, urgent) = bar.unwrap_or_default();
                let what = HashMap::from([("progress", Value::from(part)), ("progress-visible", bar.is_some().into()), ("urgent", urgent.into())]);
                let app = format!("application://{}", rf_win::default_fm::DESKTOP_ID);
                self.bus().await?.emit_signal(None::<&str>, "/com/rustyfiles/linux", "com.canonical.Unity.LauncherEntry", "Update", &(app, what)).await
            }
            Ask::Key(n, Some(key)) => {
                let r = self.hold(n, key).await;
                // (without KDE's service there is no key, and nothing the user could do about it with another one)
                hotkey::answer(n, !matches!(r, Ok(false)));
                r.map(drop)
            }
            Ask::Key(n, None) => self.let_go(n).await,
            Ask::ReleaseKeys(done) => {
                for n in 0..self.keys.len() {
                    let _ = self.let_go(n).await;
                }
                let _ = done.send(());
                Ok(())
            }
            Ask::Tray(None) => Ok(()),
        }
    }

    async fn show_tray(&mut self) -> zbus::Result<()> {
        let bus = self.bus().await?;
        if self.tray {
            let server = bus.object_server();
            Menu::layout_updated(server.interface::<_, Menu>(MENU).await?.signal_emitter(), 2, 0).await?;
            return Item::new_icon(server.interface::<_, Item>(ITEM).await?.signal_emitter()).await;
        }
        bus.object_server().at(ITEM, Item(self.shown.clone())).await?;
        bus.object_server().at(MENU, Menu(self.shown.clone())).await?;
        bus.request_name(item_name()).await?;
        self.tray = true;
        // The taskbar may start after us, or again: it has to be told then. The thread lives as long as the connection.
        let mut owners = zbus::fdo::DBusProxy::new(&bus).await?.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await?;
        let again = bus.clone();
        static WATCHING: std::sync::Once = std::sync::Once::new();
        WATCHING.call_once(|| {
            std::thread::spawn(move || {
                while let Some(change) = block_on(owners.next()) {
                    if change.args().is_ok_and(|a| a.new_owner().is_some()) {
                        let _ = block_on(register(&again));
                    }
                }
            });
        });
        register(&bus).await
    }

    fn action(n: usize) -> [&'static str; 4] {
        ["rustyfiles", KEYS[n].0, "RustyFiles", KEYS[n].1]
    }

    /// Asks KDE for the key; `false` when something else has it.
    async fn hold(&mut self, n: usize, key: i32) -> zbus::Result<bool> {
        let bus = self.bus().await?;
        let action = Self::action(n);
        accel(&bus, "doRegister", &(&action[..],)).await?;
        self.listen(&bus).await?;
        // 2: it is there now, 4: with this key, and not the one KDE remembers from before
        let answer = accel(&bus, "setShortcutKeys", &(&action[..], vec![(vec![key, 0, 0, 0],)], 6u32)).await?;
        let given: Vec<(Vec<i32>,)> = answer.body().deserialize()?;
        self.keys[n] = given.iter().any(|(k,)| k.first() == Some(&key));
        Ok(self.keys[n])
    }

    async fn let_go(&mut self, n: usize) -> zbus::Result<()> {
        if std::mem::take(&mut self.keys[n]) {
            accel(&self.bus().await?, "setInactive", &(&Self::action(n)[..],)).await?;
        }
        Ok(())
    }

    /// Hears the presses, from the first key on.
    async fn listen(&mut self, bus: &zbus::Connection) -> zbus::Result<()> {
        if self.listening {
            return Ok(());
        }
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(ACCEL)
            .interface("org.kde.kglobalaccel.Component")
            .member("globalShortcutPressed")
            .build()?;
        let mut presses = zbus::MessageStream::for_match_rule(rule, bus, None).await?;
        self.listening = true;
        std::thread::spawn(move || {
            while let Some(m) = block_on(presses.next()) {
                let Ok(m) = m else { continue };
                if let Ok((who, what, _when)) = m.body().deserialize::<(String, String, i64)>()
                    && who == "rustyfiles"
                    && let Some(n) = KEYS.iter().position(|k| k.0 == what)
                {
                    hotkey::pressed(n);
                }
            }
        });
        Ok(())
    }
}

async fn accel<B: serde::Serialize + zbus::zvariant::DynamicType>(bus: &zbus::Connection, method: &str, body: &B) -> zbus::Result<zbus::Message> {
    bus.call_method(Some(ACCEL), "/kglobalaccel", Some("org.kde.KGlobalAccel"), method, body).await
}

fn item_name() -> String {
    format!("org.kde.StatusNotifierItem-{}-1", std::process::id())
}

async fn register(bus: &zbus::Connection) -> zbus::Result<()> {
    bus.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(item_name(),)).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_leaves_out_what_has_no_text() {
        let l = tray::Labels { tooltip: "x".into(), open: "Open".into(), quit: "Quit_now".into(), ..Default::default() };
        let rows = rows(&l);
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 4, 5]);
        assert_eq!(props(&rows[2])["label"], owned("Quit__now"));
        assert_eq!(props(&rows[1])["type"], owned("separator"));
    }

    #[test]
    fn a_failure_is_red_and_an_end_takes_the_bar_away() {
        assert_eq!(launcher(State::Error(0.5)), Some((0.5, true)));
        assert_eq!(launcher(State::None), None);
    }
}
