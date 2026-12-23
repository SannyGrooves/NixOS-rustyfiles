//! Copied and cut files on the desktop's clipboard, in the form KDE's and other file managers use: `text/uri-list`, and KDE's own
//! mark for a cut.
//!
//! WHY A CONNECTION OF ITS OWN. GPUI's Linux clipboard holds text and pictures only. The "data control" protocol, made for
//! clipboard programs, gives any connection the clipboard without a window of its own. It has two names: KDE Plasma and newer
//! compositors know `ext_data_control_v1`, older ones the wlroots protocol it came from. Where neither is known (X11, GNOME) the
//! files stay in this process: Copy, Cut and Paste then work between RustyFiles' own folders and windows only.

use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use parking_lot::Mutex;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy as _, QueueHandle};

use crate::fileops::Transfer;

pub enum Content {
    Png(Vec<u8>),
    Rgba { w: u32, h: u32, rgba: Vec<u8> },
    Text(String),
}

const URI_LIST: &str = "text/uri-list";
/// KDE's mark: "1" for files that were cut.
const KDE_CUT: &str = "application/x-kde-cutselection";
/// How long another program gets to hand over the names of its files.
const ANSWER: Duration = Duration::from_secs(3);
/// More than this is no list of files.
const MOST: usize = 64 << 20;

/// What RustyFiles put on the clipboard and still has there.
struct Own {
    /// Tells it from what RustyFiles put there before.
    id: u32,
    files: Vec<PathBuf>,
    kind: Transfer,
}

struct Clip {
    own: Option<Own>,
    /// What another program has there, when it holds files.
    offer: Option<Arc<dyn Offer>>,
}

static CLIP: Mutex<Clip> = Mutex::new(Clip { own: None, offer: None });
/// Goes up when the clipboard changes, whoever changed it.
static SEQUENCE: AtomicU32 = AtomicU32::new(1);

fn changed() -> u32 {
    SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1
}

/// A type only this process offers, to know its own files when the desktop shows them to it.
fn mark() -> String {
    format!("application/x-rustyfiles-{}", std::process::id())
}

/// Something on the clipboard, as either protocol gives it.
trait Offer: Send + Sync {
    fn receive(&self, mime: &str, fd: BorrowedFd<'_>);
    fn destroy(&self);
}

/// The clipboard, as either protocol gives it.
trait Control: Send + Sync {
    /// Offers these types; the program that pastes is sent what `Payload` has for the one it picks.
    fn set(&self, payload: Payload);
    fn clear(&self);
}

struct Payload {
    id: u32,
    types: Vec<(String, Vec<u8>)>,
}

impl Payload {
    fn new(id: u32, files: &[PathBuf], kind: Transfer) -> Self {
        let uris: String = files.iter().map(|p| crate::fileactions::file_uri(p) + "\r\n").collect();
        // (pasted into a text field or a terminal: the paths)
        let text = files.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
        let mut types = vec![(URI_LIST.into(), uris.into_bytes()), ("text/plain;charset=utf-8".into(), text.into_bytes()), (mark(), Vec::new())];
        if kind == Transfer::Move {
            types.push((KDE_CUT.into(), b"1".to_vec()));
        }
        Self { id, types }
    }

    /// Writes the asked type on a thread of its own: the other program reads as slowly as it likes.
    fn send(&self, mime: &str, fd: std::os::fd::OwnedFd) {
        if let Some((_, data)) = self.types.iter().find(|(m, _)| m == mime) {
            let data = data.clone();
            std::thread::spawn(move || {
                let _ = std::fs::File::from(fd).write_all(&data);
            });
        }
    }

    /// Another program took the clipboard over.
    fn replaced(&self) {
        let mut clip = CLIP.lock();
        if clip.own.as_ref().is_some_and(|o| o.id == self.id) {
            clip.own = None;
            changed();
        }
    }
}

/// The clipboard now holds `offer`, of these types (`None`: it is empty).
fn selected(offer: Option<(Arc<dyn Offer>, Vec<String>)>) {
    let ours = offer.as_ref().is_some_and(|(_, types)| types.contains(&mark()));
    let offer = offer.and_then(|(o, types)| {
        if !ours && types.iter().any(|t| t == URI_LIST) {
            return Some(o);
        }
        o.destroy();
        None
    });
    let old = std::mem::replace(&mut CLIP.lock().offer, offer);
    // (own files are counted when they are put there and when they are replaced)
    if !ours {
        changed();
    }
    if let Some(old) = old {
        old.destroy();
    }
}

struct Events;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Events {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for Events {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// The two protocols differ in their names only.
macro_rules! data_control {
    ($module:ident, $protocol:path, $manager_mod:ident::$Manager:ident, $device_mod:ident::$Device:ident, $source_mod:ident::$Source:ident, $offer_mod:ident::$Offer:ident) => {
        mod $module {
            use super::*;
            use $protocol::{$device_mod, $device_mod::$Device, $manager_mod, $manager_mod::$Manager, $offer_mod, $offer_mod::$Offer, $source_mod, $source_mod::$Source};

            type Types = Mutex<Vec<String>>;

            struct Clipboard {
                manager: $Manager,
                device: $Device,
                queue: QueueHandle<Events>,
            }

            pub(super) fn start(globals: &GlobalList, queue: &QueueHandle<Events>, seat: &wl_seat::WlSeat) -> Option<Box<dyn Control>> {
                let manager: $Manager = globals.bind(queue, 1..=1, ()).ok()?;
                let device = manager.get_data_device(seat, queue, ());
                Some(Box::new(Clipboard { manager, device, queue: queue.clone() }))
            }

            impl Control for Clipboard {
                fn set(&self, payload: Payload) {
                    let types: Vec<String> = payload.types.iter().map(|(t, _)| t.clone()).collect();
                    let source = self.manager.create_data_source(&self.queue, payload);
                    types.into_iter().for_each(|t| source.offer(t));
                    self.device.set_selection(Some(&source));
                }

                fn clear(&self) {
                    self.device.set_selection(None);
                }
            }

            impl Offer for $Offer {
                fn receive(&self, mime: &str, fd: BorrowedFd<'_>) {
                    $Offer::receive(self, mime.to_string(), fd);
                }

                fn destroy(&self) {
                    $Offer::destroy(self);
                }
            }

            impl Dispatch<$Manager, ()> for Events {
                fn event(_: &mut Self, _: &$Manager, _: $manager_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
            }

            impl Dispatch<$Device, ()> for Events {
                fn event(_: &mut Self, _: &$Device, event: $device_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    match event {
                        $device_mod::Event::Selection { id } => selected(id.map(|o| {
                            let types = o.data::<Types>().map(|t| t.lock().clone()).unwrap_or_default();
                            (Arc::new(o) as Arc<dyn Offer>, types)
                        })),
                        // (what is selected with the mouse, for the middle button)
                        $device_mod::Event::PrimarySelection { id: Some(o) } => $Offer::destroy(&o),
                        _ => {}
                    }
                }

                wayland_client::event_created_child!(Events, $Device, [
                    $device_mod::EVT_DATA_OFFER_OPCODE => ($Offer, Types::default()),
                ]);
            }

            impl Dispatch<$Offer, Types> for Events {
                fn event(_: &mut Self, _: &$Offer, event: $offer_mod::Event, types: &Types, _: &Connection, _: &QueueHandle<Self>) {
                    if let $offer_mod::Event::Offer { mime_type } = event {
                        types.lock().push(mime_type);
                    }
                }
            }

            impl Dispatch<$Source, Payload> for Events {
                fn event(_: &mut Self, source: &$Source, event: $source_mod::Event, payload: &Payload, _: &Connection, _: &QueueHandle<Self>) {
                    match event {
                        $source_mod::Event::Send { mime_type, fd } => payload.send(&mime_type, fd),
                        $source_mod::Event::Cancelled => {
                            payload.replaced();
                            source.destroy();
                        }
                        _ => {}
                    }
                }
            }
        }
    };
}

data_control!(
    ext,
    wayland_protocols::ext::data_control::v1::client,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_source_v1::ExtDataControlSourceV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1
);
data_control!(
    wlr,
    wayland_protocols_wlr::data_control::v1::client,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1
);

struct Desktop {
    connection: Connection,
    control: Box<dyn Control>,
}

/// The desktop's clipboard, connected to when it is first asked about. `None` where files cannot be put on it.
fn desktop() -> Option<&'static Desktop> {
    static DESKTOP: OnceLock<Option<Desktop>> = OnceLock::new();
    DESKTOP
        .get_or_init(|| connect().map_err(|e| log::info!("clipboard: files stay in RustyFiles: {e:#}")).ok())
        .as_ref()
}

fn connect() -> anyhow::Result<Desktop> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut events) = registry_queue_init::<Events>(&connection)?;
    let queue = events.handle();
    let seat: wl_seat::WlSeat = globals.bind(&queue, 1..=1, ())?;
    let control = ext::start(&globals, &queue, &seat)
        .or_else(|| wlr::start(&globals, &queue, &seat))
        .context("the desktop has no data control protocol")?;
    // what is on the clipboard now is told before the first question about it is answered
    events.roundtrip(&mut Events)?;
    std::thread::Builder::new().name("rf-clipboard".into()).spawn(move || {
        // (sleeps until the clipboard changes)
        let end = loop {
            if let Err(e) = events.blocking_dispatch(&mut Events) {
                break e;
            }
        };
        log::warn!("clipboard: {end}");
        CLIP.lock().offer = None;
    })?;
    Ok(Desktop { connection, control })
}

pub fn sequence() -> u32 {
    desktop();
    SEQUENCE.load(Ordering::Relaxed)
}

pub fn clear(_owner: isize) -> anyhow::Result<()> {
    CLIP.lock().own = None;
    changed();
    if let Some(d) = desktop() {
        d.control.clear();
        d.connection.flush()?;
    }
    Ok(())
}

pub fn set_files(owner: isize, paths: &[PathBuf], kind: Transfer) -> anyhow::Result<()> {
    if paths.is_empty() {
        return clear(owner);
    }
    let desktop = desktop();
    let id = changed();
    CLIP.lock().own = Some(Own { id, files: paths.to_vec(), kind });
    if let Some(d) = desktop {
        d.control.set(Payload::new(id, paths, kind));
        d.connection.flush()?;
    }
    Ok(())
}

pub fn has_files() -> bool {
    desktop();
    let clip = CLIP.lock();
    clip.own.is_some() || clip.offer.is_some()
}

pub fn can_paste() -> bool {
    has_files()
}

/// The files on the clipboard. Waits for the program that put them there: not for the interface's thread.
pub fn get_files(_owner: isize) -> anyhow::Result<Option<(Vec<PathBuf>, Transfer)>> {
    let Some(d) = desktop() else { return Ok(CLIP.lock().own.as_ref().map(|o| (o.files.clone(), o.kind))) };
    let offer = {
        let clip = CLIP.lock();
        if let Some(o) = &clip.own {
            return Ok(Some((o.files.clone(), o.kind)));
        }
        clip.offer.clone()
    };
    let Some(offer) = offer else { return Ok(None) };
    let files = files_of(&String::from_utf8_lossy(&receive(d, &*offer, URI_LIST)?));
    if files.is_empty() {
        return Ok(None);
    }
    // (a type that is not offered is answered with nothing)
    let cut = receive(d, &*offer, KDE_CUT)?.first() == Some(&b'1');
    Ok(Some((files, if cut { Transfer::Move } else { Transfer::Copy })))
}

/// The files of a `text/uri-list`: a URI a line, comments after a `#`. What is not a file on this computer is left out.
fn files_of(list: &str) -> Vec<PathBuf> {
    list.lines().filter(|l| !l.starts_with('#')).filter_map(|l| crate::recent::file_uri_path(l.trim())).collect()
}

fn receive(d: &Desktop, offer: &dyn Offer, mime: &str) -> anyhow::Result<Vec<u8>> {
    let (from, to) = std::io::pipe()?;
    offer.receive(mime, to.as_fd());
    d.connection.flush()?;
    // (the other program has its own copy of this end: the data ends when that one closes)
    drop(to);
    read_all(from, ANSWER)
}

/// Everything `from` gives until it is closed, for at most `limit`.
fn read_all(mut from: std::io::PipeReader, limit: Duration) -> anyhow::Result<Vec<u8>> {
    let end = Instant::now() + limit;
    let mut data = Vec::new();
    let mut block = [0u8; 16 << 10];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let mut poll = libc::pollfd { fd: from.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd, and a descriptor that `from` keeps open
        let ready = unsafe { libc::poll(&mut poll, 1, left.as_millis() as libc::c_int) };
        if ready < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        anyhow::ensure!(ready > 0, "the program that has the clipboard does not answer");
        match from.read(&mut block)? {
            0 => return Ok(data),
            n => data.extend_from_slice(&block[..n]),
        }
        anyhow::ensure!(data.len() <= MOST, "too much on the clipboard");
    }
}

pub fn get_content(_owner: isize) -> anyhow::Result<Option<Content>> {
    Ok(None)
}

pub fn set_image(_owner: isize, _w: u32, _h: u32, _rgba: &[u8], _png: &[u8]) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_offered_reads_back_as_the_same_files() {
        let files = [PathBuf::from("/a"), PathBuf::from("/müzik/b c#1.wav")];
        let p = Payload::new(1, &files, Transfer::Move);
        let of = |m: &str| p.types.iter().find(|(t, _)| t == m).map(|(_, d)| String::from_utf8(d.clone()).unwrap());
        assert_eq!(of(URI_LIST).unwrap(), "file:///a\r\nfile:///m%C3%BCzik/b%20c%231.wav\r\n");
        assert_eq!(files_of(&of(URI_LIST).unwrap()), files);
        assert_eq!(of("text/plain;charset=utf-8").unwrap(), "/a\n/müzik/b c#1.wav");
        assert_eq!(of(KDE_CUT).unwrap(), "1");
        assert!(Payload::new(1, &files, Transfer::Copy).types.iter().all(|(t, _)| t != KDE_CUT));
    }

    #[test]
    fn only_files_of_this_computer_are_taken() {
        assert_eq!(files_of("#a comment\nfile:///x\nsmb://nas/y\r\nhttps://a.b/c\n\n"), [PathBuf::from("/x")]);
    }

    #[test]
    fn a_program_that_never_answers_is_given_up_on() {
        let (from, to) = std::io::pipe().unwrap();
        assert!(read_all(from, Duration::from_millis(30)).is_err());
        drop(to);
        let (from, mut to) = std::io::pipe().unwrap();
        to.write_all(b"1").unwrap();
        drop(to);
        assert_eq!(read_all(from, Duration::from_secs(5)).unwrap(), b"1");
    }

    /// One test, because there is one clipboard. (Not the desktop's: a test must not empty that of whoever runs it.)
    #[test]
    fn own_files_stay_until_another_program_copies() {
        let own = |id, kind| CLIP.lock().own = Some(Own { id, files: vec!["/a".into()], kind });
        let has = || CLIP.lock().own.is_some();
        own(7, Transfer::Move);
        let before = SEQUENCE.load(Ordering::Relaxed);
        Payload::new(6, &[], Transfer::Copy).replaced();
        assert!(has() && SEQUENCE.load(Ordering::Relaxed) == before, "an earlier copy of ours ended, not this one");
        Payload::new(7, &[], Transfer::Copy).replaced();
        assert!(!has() && SEQUENCE.load(Ordering::Relaxed) != before);
    }
}
