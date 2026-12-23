//! The details columns that a file answers itself: length, artist, camera and the rest. Windows has a property system for this
//! (rf-win's propcols.rs); here the files are read, each kind by the reader that is in the program already. The names are Windows'
//! own, because the settings and the shared part of the program know the columns by them.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use rf_core::propcols::{PropCell, PropKind, PropValue};

use crate::tr::tr;

pub const COMMENT: &str = "System.Comment";
pub const LINK_TARGET: &str = "System.Link.TargetParsingPath";

#[derive(Debug, Clone)]
pub struct PropInfo {
    pub canonical: String,
    pub display: String,
    pub kind: PropKind,
    pub default_width: u16,
    pub multiple: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    Viewable,
    Column,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFail {
    Timeout,
    Unavailable,
    OnlineOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchEnd {
    Finished,
    Cancelled,
    Stalled,
}

pub trait PropSource: Send + Sync {
    fn read(&self, path: &Path, names: &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail>;
}

/// Every column there is, with its Turkish name and its width.
const ALL: &[(&str, &str, PropKind, u16)] = &[
    ("System.Image.Dimensions", "Boyutlar", PropKind::Text, 110),
    ("System.Image.BitDepth", "Bit derinliği", PropKind::Number, 90),
    ("System.Photo.DateTaken", "Çekim tarihi", PropKind::DateTime, 140),
    ("System.Photo.CameraModel", "Kamera modeli", PropKind::Text, 140),
    ("System.Photo.CameraManufacturer", "Kamera üreticisi", PropKind::Text, 140),
    ("System.Music.Artist", "Sanatçı", PropKind::Text, 160),
    ("System.Music.AlbumTitle", "Albüm", PropKind::Text, 160),
    ("System.Title", "Başlık", PropKind::Text, 180),
    ("System.Music.TrackNumber", "Parça numarası", PropKind::Number, 80),
    ("System.Media.Duration", "Süre", PropKind::Number, 90),
    ("System.Audio.EncodingBitrate", "Bit hızı", PropKind::Number, 90),
    ("System.Music.Genre", "Müzik türü", PropKind::Text, 120),
    ("System.Media.Year", "Yıl", PropKind::Number, 70),
    ("System.Video.FrameWidth", "Kare genişliği", PropKind::Number, 100),
    ("System.Video.FrameHeight", "Kare yüksekliği", PropKind::Number, 100),
    ("System.Video.FrameRate", "Kare hızı", PropKind::Number, 90),
    ("System.Video.TotalBitrate", "Toplam bit hızı", PropKind::Number, 110),
    ("System.Author", "Yazar", PropKind::Text, 150),
    ("System.Document.PageCount", "Sayfa sayısı", PropKind::Number, 80),
    ("System.Document.WordCount", "Sözcük sayısı", PropKind::Number, 90),
    (COMMENT, "Açıklama", PropKind::Text, 200),
    (LINK_TARGET, "Bağlantı hedefi", PropKind::Text, 220),
];

fn info(p: &(&'static str, &'static str, PropKind, u16)) -> PropInfo {
    PropInfo { canonical: p.0.into(), display: tr(p.1).into(), kind: p.2, default_width: p.3, multiple: false }
}

pub fn list_properties(_which: Listing) -> Vec<PropInfo> {
    let mut all: Vec<PropInfo> = ALL.iter().map(info).collect();
    all.sort_by_key(|p| p.display.to_lowercase());
    all
}

pub fn describe(names: &[Arc<str>]) -> Vec<Option<PropInfo>> {
    names.iter().map(|n| ALL.iter().find(|p| *p.0 == **n).map(info)).collect()
}

/// What was found in one file.
#[derive(Default)]
struct Found(Vec<(&'static str, PropCell)>);

impl Found {
    fn text(&mut self, name: &'static str, v: Option<String>) {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            self.0.push((name, PropCell::new(&v, PropValue::text(&v))));
        }
    }
    fn number(&mut self, name: &'static str, v: Option<u64>, text: impl Fn(u64) -> String) {
        if let Some(v) = v {
            self.0.push((name, PropCell::new(&text(v), PropValue::Int(v.min(i64::MAX as u64) as i64))));
        }
    }
    fn plain(&mut self, name: &'static str, v: Option<u32>) {
        self.number(name, v.map(u64::from), |v| v.to_string());
    }
    /// `ticks` of 100 ns, Windows' unit, which the status bar's sum counts in too.
    fn duration(&mut self, ticks: Option<u64>) {
        self.number("System.Media.Duration", ticks, |t| {
            let s = rf_core::format::duration_secs_from_100ns(t).unwrap_or(0);
            format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        });
    }
}

/// The time a camera writes, "2026:12:23 20:15:00" on the clock where the photo was taken, as Unix milliseconds.
fn taken_ms(s: &str) -> Option<i64> {
    use chrono::TimeZone as _;
    let t = chrono::NaiveDateTime::parse_from_str(s.get(..19)?, "%Y:%m:%d %H:%M:%S").ok()?;
    chrono::Local.from_local_datetime(&t).earliest().map(|t| t.timestamp_millis())
}

fn picture(path: &Path, f: &mut Found) {
    use image::ImageDecoder as _;
    if let Ok(d) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(image::ImageError::from).and_then(|r| r.into_decoder()) {
        let (w, h) = d.dimensions();
        f.text("System.Image.Dimensions", Some(format!("{w} x {h}")));
        f.plain("System.Image.BitDepth", Some(u32::from(d.original_color_type().bits_per_pixel())));
    }
    let Some(note) = rf_convert::read_exif(path) else { return };
    let n = crate::exif::read(&note);
    f.text("System.Photo.CameraManufacturer", n.make);
    f.text("System.Photo.CameraModel", n.model);
    if let Some(ms) = n.taken.as_deref().and_then(taken_ms) {
        f.0.push(("System.Photo.DateTaken", PropCell::new(&rf_core::format::datetime(ms), PropValue::Int(ms))));
    }
}

fn sound(path: &Path, f: &mut Found) {
    let Some(t) = rf_convert::tags::read(path) else { return };
    f.text("System.Music.Artist", t.artist);
    f.text("System.Music.AlbumTitle", t.album);
    f.text("System.Title", t.title);
    f.text("System.Music.Genre", t.genre);
    f.text(COMMENT, t.comment);
    f.plain("System.Music.TrackNumber", t.track);
    f.plain("System.Media.Year", t.year);
    f.duration(t.duration.map(|d| (d.as_nanos() / 100) as u64));
    f.number("System.Audio.EncodingBitrate", t.bitrate_kbps.map(|k| u64::from(k) * 1000), |b| format!("{} kbps", b / 1000));
}

fn video(path: &Path, f: &mut Found) {
    let p = rf_core::media_duration::probe(path);
    f.duration(p.duration_100ns);
    f.plain("System.Video.FrameWidth", p.width);
    f.plain("System.Video.FrameHeight", p.height);
    f.number("System.Video.FrameRate", p.frame_rate_milli.map(u64::from), |m| {
        let t = format!("{}.{:03}", m / 1000, m % 1000);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    });
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    let rate = p.duration_100ns.filter(|t| *t > 0).map(|t| (u128::from(size) * 80_000_000 / u128::from(t)) as u64);
    f.number("System.Video.TotalBitrate", rate, |b| format!("{} kbps", b.saturating_add(500) / 1000));
}

/// The first element called `name` of a small XML file inside `zip`, as text.
fn xml_texts(zip: &mut zip::ZipArchive<std::fs::File>, file: &str, names: &[&str]) -> Vec<Option<String>> {
    use std::io::Read as _;
    let mut s = String::new();
    // (an honest one is a few kilobytes)
    let read = zip.by_name(file).ok().and_then(|f| f.take(1 << 20).read_to_string(&mut s).ok());
    let doc = read.and_then(|_| roxmltree::Document::parse(&s).ok());
    names
        .iter()
        .map(|n| doc.as_ref()?.descendants().find(|e| e.tag_name().name() == *n)?.text().map(|t| t.trim().to_string()))
        .collect()
}

fn document(path: &Path, ext: &str, f: &mut Found) {
    let number = |s: &Option<String>| s.as_deref().and_then(|s| s.parse::<u32>().ok());
    if ext == "pdf" {
        let Ok(path) = std::path::absolute(path) else { return };
        let Ok(out) = std::process::Command::new("pdfinfo").arg(path).stderr(std::process::Stdio::null()).output() else { return };
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let line = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
        f.text("System.Title", line("Title:"));
        f.text("System.Author", line("Author:"));
        f.plain("System.Document.PageCount", number(&line("Pages:")));
        return;
    }
    let Some(mut zip) = std::fs::File::open(path).ok().and_then(|z| zip::ZipArchive::new(z).ok()) else { return };
    if ext.starts_with('o') {
        let mut t = xml_texts(&mut zip, "meta.xml", &["title", "initial-creator", "creator"]).into_iter();
        f.text("System.Title", t.next().flatten());
        let first = t.next().flatten();
        f.text("System.Author", first.or(t.next().flatten()));
        return;
    }
    let mut t = xml_texts(&mut zip, "docProps/core.xml", &["title", "creator"]).into_iter();
    f.text("System.Title", t.next().flatten());
    f.text("System.Author", t.next().flatten());
    let n = xml_texts(&mut zip, "docProps/app.xml", &["Pages", "Slides", "Words"]);
    f.plain("System.Document.PageCount", number(&n[0]).or(number(&n[1])));
    f.plain("System.Document.WordCount", number(&n[2]));
}

/// Reads the files.
pub struct SystemSource;

impl SystemSource {
    pub fn new(_limit: Duration) -> Self {
        Self
    }
    pub fn with_flags(_limit: Duration, _flags: i32) -> Self {
        Self
    }
}

impl PropSource for SystemSource {
    fn read(&self, path: &Path, names: &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail> {
        let mut f = Found::default();
        if names.iter().any(|n| **n == *LINK_TARGET) {
            f.text(LINK_TARGET, std::fs::read_link(path).ok().map(|t| t.to_string_lossy().into_owned()));
        }
        // (a pipe or a device would keep the reader waiting for ever)
        if std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "qoi" => picture(path, &mut f),
                "mp3" | "flac" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "aif" | "aiff" | "ape" | "wv" | "mpc" | "spx" => sound(path, &mut f),
                "mp4" | "m4v" | "mov" | "3gp" | "3g2" | "mkv" | "webm" | "mka" => video(path, &mut f),
                "pdf" | "docx" | "docm" | "xlsx" | "xlsm" | "pptx" | "pptm" | "odt" | "ods" | "odp" => document(path, &ext, &mut f),
                _ => {}
            }
        }
        Ok(names.iter().map(|n| f.0.iter().find(|(k, _)| **k == **n).map_or_else(PropCell::empty, |(_, c)| c.clone())).collect())
    }
}

/// Reads `names` for each job's file, one after another, and hands every answer to `on_result` (the job's tag first). Stops between
/// files when `cancel` is set.
pub fn read_batch<T>(
    src: &dyn PropSource,
    jobs: impl IntoIterator<Item = (T, PathBuf)>,
    names: &[Arc<str>],
    cancel: &AtomicBool,
    mut on_result: impl FnMut(T, Result<Vec<PropCell>, ReadFail>),
) -> BatchEnd {
    for (tag, path) in jobs {
        if cancel.load(Ordering::Relaxed) {
            return BatchEnd::Cancelled;
        }
        on_result(tag, src.read(&path, names));
    }
    BatchEnd::Finished
}

/// A file to read: where it is and the size and time it has now (the cache key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueJob {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: i64,
}

/// What came of a queued job.
pub struct Done {
    pub job: QueueJob,
    pub names: Arc<[Arc<str>]>,
    pub result: Result<Vec<PropCell>, ReadFail>,
}

#[derive(Default)]
struct QueueState {
    jobs: VecDeque<QueueJob>,
    names: Option<Arc<[Arc<str>]>>,
    quit: bool,
    running: bool,
    /// The file being read now (a new request does not queue it a second time).
    current: Option<PathBuf>,
}

type Shared = Arc<(Mutex<QueueState>, Condvar)>;

/// The files the visible rows of a list want, read one after another on a thread of its own. A new request replaces what has not
/// started yet (rows that scrolled away are not read). The thread starts with the first job and ends when the queue is dropped.
pub struct ReadQueue {
    src: Arc<dyn PropSource>,
    sink: Arc<dyn Fn(Done) + Send + Sync>,
    shared: Shared,
}

impl ReadQueue {
    /// `sink` gets every answer, on the queue's thread.
    pub fn new(src: Arc<dyn PropSource>, sink: impl Fn(Done) + Send + Sync + 'static) -> Self {
        Self { src, sink: Arc::new(sink), shared: Shared::default() }
    }

    /// Replaces the waiting jobs.
    pub fn replace(&self, names: Arc<[Arc<str>]>, jobs: Vec<QueueJob>) {
        let mut st = self.shared.0.lock();
        st.names = Some(names);
        let current = st.current.clone();
        st.jobs = jobs.into_iter().filter(|j| Some(&j.path) != current.as_ref()).collect();
        if st.running || st.jobs.is_empty() {
            self.shared.1.notify_one();
            return;
        }
        let (src, sink, shared) = (self.src.clone(), self.sink.clone(), self.shared.clone());
        st.running = std::thread::Builder::new().name("rf-propread".into()).spawn(move || run_queue(src, sink, shared)).is_ok();
    }

    /// Drops every waiting job.
    pub fn clear(&self) {
        self.shared.0.lock().jobs.clear();
    }

    /// Jobs waiting (the one being read is not counted).
    pub fn waiting(&self) -> usize {
        self.shared.0.lock().jobs.len()
    }

    pub fn paused(&self) -> bool {
        false
    }
}

impl Drop for ReadQueue {
    fn drop(&mut self) {
        let mut st = self.shared.0.lock();
        st.quit = true;
        st.jobs.clear();
        self.shared.1.notify_all();
    }
}

fn run_queue(src: Arc<dyn PropSource>, sink: Arc<dyn Fn(Done) + Send + Sync>, shared: Shared) {
    loop {
        let (job, names) = {
            let mut st = shared.0.lock();
            loop {
                if !st.quit
                    && let Some(names) = st.names.clone()
                    && let Some(j) = st.jobs.pop_front()
                {
                    st.current = Some(j.path.clone());
                    break (j, names);
                }
                // idle: wait for work, and leave for good when nobody asks for a minute
                if st.quit || (shared.1.wait_for(&mut st, Duration::from_secs(60)).timed_out() && st.jobs.is_empty()) {
                    st.running = false;
                    return;
                }
            }
        };
        let result = src.read(&job.path, &names);
        sink(Done { job, names, result });
        shared.0.lock().current = None;
    }
}

/// A source made of a closure, for tests: counts its calls.
pub struct FakeSource {
    answer: Box<FakeAnswer>,
    pub calls: std::sync::atomic::AtomicUsize,
}

type FakeAnswer = dyn Fn(&Path, &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail> + Send + Sync;

impl FakeSource {
    pub fn new(answer: impl Fn(&Path, &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail> + Send + Sync + 'static) -> Self {
        Self { answer: Box::new(answer), calls: Default::default() }
    }
}

impl PropSource for FakeSource {
    fn read(&self, path: &Path, names: &[Arc<str>]) -> Result<Vec<PropCell>, ReadFail> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.answer)(path, names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(p: &Path, names: &[&str]) -> Vec<String> {
        let names: Vec<Arc<str>> = names.iter().map(|n| Arc::from(*n)).collect();
        SystemSource.read(p, &names).unwrap().iter().map(|c| c.text.to_string()).collect()
    }

    #[test]
    fn files_say_what_they_are() {
        let d = std::env::temp_dir().join(format!("rf-props-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let png = d.join("a.png");
        image::RgbImage::new(30, 20).save(&png).unwrap();
        assert_eq!(read(&png, &["System.Image.Dimensions", "System.Music.Artist", "System.Image.BitDepth"]), ["30 x 20", "", "24"]);

        // two seconds of sound
        let wav = d.join("a.wav");
        let mut s = rf_convert::audio::WavSink::new(std::fs::File::create(&wav).unwrap(), 44_100, 2, 16).unwrap();
        rf_convert::audio::PcmSink::write(&mut s, &vec![0.1; 44_100 * 4]).unwrap();
        rf_convert::audio::PcmSink::finish(Box::new(s)).unwrap();
        assert_eq!(read(&wav, &["System.Media.Duration", "System.Audio.EncodingBitrate"]), ["00:00:02", "1411 kbps"]);

        let docx = d.join("a.docx");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&docx).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("docProps/core.xml", "<p xmlns:dc='x'><dc:title>Night Drive</dc:title><dc:creator>Ace</dc:creator></p>"),
            ("docProps/app.xml", "<Properties><Pages>3</Pages><Words>120</Words></Properties>"),
        ] {
            use std::io::Write as _;
            z.start_file(name, o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        assert_eq!(read(&docx, &["System.Title", "System.Author", "System.Document.PageCount", "System.Document.WordCount"]), ["Night Drive", "Ace", "3", "120"]);

        let link = d.join("link");
        std::os::unix::fs::symlink("a.png", &link).unwrap();
        assert_eq!(read(&link, &[LINK_TARGET]), ["a.png"]);
        std::fs::write(d.join("broken.mp3"), b"nothing").unwrap();
        assert_eq!(read(&d.join("broken.mp3"), &["System.Music.Artist"]), [""]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_camera_time_is_read_as_the_clock_said_it() {
        use chrono::TimeZone as _;
        let ms = taken_ms("2026:12:23 20:15:00").unwrap();
        assert_eq!(chrono::Local.timestamp_millis_opt(ms).unwrap().format("%Y-%m-%d %H:%M").to_string(), "2026-12-23 20:15");
        assert_eq!(taken_ms("0000:00:00 00:00:00"), None);
    }

    #[test]
    fn every_offered_column_is_known() {
        for (_, names) in rf_core::propcols::COMMON {
            let names: Vec<Arc<str>> = names.iter().map(|n| Arc::from(*n)).collect();
            assert!(describe(&names).iter().all(Option::is_some));
        }
    }

    #[test]
    fn the_queue_reads_what_is_wanted_last() {
        let (tx, rx) = std::sync::mpsc::channel();
        let q = ReadQueue::new(Arc::new(FakeSource::new(|_, n| Ok(vec![PropCell::empty(); n.len()]))), move |d| tx.send(d.job.path).unwrap());
        let job = |n: &str| QueueJob { path: n.into(), size: 1, modified_ms: 0 };
        q.replace(Arc::from(vec![Arc::from("System.Title")]), vec![job("a"), job("b")]);
        let got: Vec<_> = (0..2).map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        assert_eq!(got, [PathBuf::from("a"), PathBuf::from("b")]);
        q.replace(Arc::from(vec![Arc::from("System.Title")]), vec![job("c")]);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), PathBuf::from("c"));
    }
}
