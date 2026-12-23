//! Converts one video on Linux with ffmpeg, a program of its own: Windows' Media Foundation does this work in rf-win's
//! convert_video.rs. This runs in the helper process (`rf_app::convert_video_helper`); ffmpeg is a child of that process and ends
//! with it, so a stop, which kills the helper, stops the work too.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use rf_convert::video::{self, VideoJob, VideoOptions, VideoQuality, VideoTarget};

/// What the work tells its caller.
pub trait Reporter {
    /// How far the file is (0 to 1). `false` stops the work.
    fn progress(&mut self, done: f64) -> bool;
    fn note(&mut self, what: &str);
}

/// The stop of a conversion the caller asked for.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Stopped {}

/// The containers ffmpeg may take the source for (its own names for them, one of each family is enough). A file is opened by what
/// is in it, not by its name, and a playlist named like a video would have it read other files.
const CONTAINERS: &str = "mov,matroska,avi,asf,mpeg,mpegts,mpegvideo,mxf,wtv";

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// Whether ffmpeg is there at all. Without it nothing here works, and the menu offers nothing.
pub fn available() -> bool {
    static HERE: OnceLock<bool> = OnceLock::new();
    *HERE.get_or_init(|| on_path("ffmpeg") && on_path("ffprobe"))
}

/// `name` started so that it ends when this thread does, whatever ends it.
fn tool(name: &str) -> Command {
    use std::os::unix::process::CommandExt as _;
    let mut c = Command::new(name);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: prctl is a plain system call, which is all that may run between fork and exec.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    c
}

/// A path as ffmpeg takes it: `file:` keeps a name with a colon in it from being read as another protocol.
fn file_arg(p: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(p);
    s
}

/// The encoders of the installed ffmpeg that not every build has.
pub fn encoders() -> rf_convert::Encoders {
    if !available() {
        return rf_convert::Encoders::default();
    }
    let text = tool("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    encoders_in(&text)
}

/// The encoders in ffmpeg's list: the name is the second word of a line.
fn encoders_in(list: &str) -> rf_convert::Encoders {
    let has = |name: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
    rf_convert::Encoders { hevc: has("libx265"), av1: has("libsvtav1"), mp3: has("libmp3lame") }
}

/// [`encoders`] without waiting: the answer once known, none until then (the first call starts the asking on a thread of its own).
pub fn encoders_cached() -> rf_convert::Encoders {
    static KNOWN: OnceLock<rf_convert::Encoders> = OnceLock::new();
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new().name("rf-ffmpeg-encoders".into()).spawn(|| KNOWN.set(encoders()));
    });
    KNOWN.get().copied().unwrap_or_default()
}

/// This process, and the ffmpeg it starts, give way to the rest of the computer.
pub fn lower_priority() {
    // SAFETY: a plain system call
    unsafe {
        libc::nice(10);
    }
}

pub fn default_options() -> VideoOptions {
    VideoOptions::default()
}

/// What ffprobe says about a file.
#[derive(Debug, Default, PartialEq)]
struct Facts {
    secs: f64,
    picture: bool,
    sound: bool,
}

fn probe(source: &Path) -> Result<Facts> {
    let out = tool("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file", "-format_whitelist", CONTAINERS])
        .args(["-show_entries", "format=duration:stream=codec_type:stream_disposition=attached_pic", "-of", "default=nw=1"])
        .arg(file_arg(source))
        .output()
        .context("ffprobe does not start")?;
    anyhow::ensure!(out.status.success(), "{}", last_line(&String::from_utf8_lossy(&out.stderr)));
    Ok(facts_in(&String::from_utf8_lossy(&out.stdout)))
}

fn facts_in(text: &str) -> Facts {
    let mut f = Facts::default();
    let mut kind = "";
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        match key {
            "codec_type" => {
                kind = value;
                f.sound |= value == "audio";
            }
            // (a cover is a picture stream too, and no video)
            "DISPOSITION:attached_pic" => f.picture |= kind == "video" && value == "0",
            "duration" => f.secs = value.parse().unwrap_or(0.0),
            _ => {}
        }
    }
    f
}

/// The last thing a program complained about, which with ffmpeg is the reason it stopped.
fn last_line(text: &str) -> String {
    text.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("ffmpeg failed").to_string()
}

/// The size filter of a video whose shortest side may be `limit` pixels, as [`video::fit_short_side`] counts it: never bigger, both
/// sides even. ffmpeg fills in the size, because it is the one that knows it after turning a picture that was filmed upright.
fn short_side_filter(limit: Option<u32>) -> String {
    match limit.filter(|l| *l >= 2) {
        Some(l) => format!("scale=w='2*max(1,round(iw*min(1,{l}/min(iw,ih))/2))':h='2*max(1,round(ih*min(1,{l}/min(iw,ih))/2))'"),
        None => "scale=w='2*max(1,trunc(iw/2))':h='2*max(1,trunc(ih/2))'".into(),
    }
}

fn quality_pick<T: Copy>(q: VideoQuality, low: T, medium: T, high: T) -> T {
    match q {
        VideoQuality::Low => low,
        VideoQuality::Medium => medium,
        VideoQuality::High => high,
    }
}

/// ffmpeg's arguments between the source and the new file.
fn output_args(target: VideoTarget, o: &VideoOptions, secs: f64) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut add = |words: &str| a.extend(words.split(' ').map(String::from));
    let q = o.quality;
    let aac = video::aac_bytes_per_sec(q) * 8;
    match target {
        VideoTarget::Mp4H264 | VideoTarget::Mp4Hevc | VideoTarget::Mp4Av1 => {
            add("-map 0:V:0 -map 0:a:0? -sn -dn");
            match target {
                VideoTarget::Mp4H264 => add(&format!("-c:v libx264 -preset medium -crf {}", quality_pick(q, 28, 23, 18))),
                // (Apple's players take HEVC only under this tag)
                VideoTarget::Mp4Hevc => add(&format!("-c:v libx265 -preset medium -tag:v hvc1 -x265-params log-level=error -crf {}", quality_pick(q, 31, 26, 21))),
                _ => add(&format!("-c:v libsvtav1 -preset 8 -crf {}", quality_pick(q, 42, 33, 25))),
            }
            add(&format!("-pix_fmt yuv420p -c:a aac -b:a {aac} -movflags +faststart -f mp4 -vf"));
            a.push(short_side_filter(o.short_side));
        }
        VideoTarget::M4a => add(&format!("-map 0:a:0 -vn -sn -dn -c:a aac -b:a {aac} -f ipod")),
        VideoTarget::Mp3 => add(&format!("-map 0:a:0 -vn -sn -dn -c:a libmp3lame -b:a {} -f mp3", video::mp3_bytes_per_sec(q) * 8)),
        VideoTarget::Wav => add("-map 0:a:0 -vn -sn -dn -c:a pcm_s16le -f wav"),
        VideoTarget::Gif => {
            add("-map 0:V:0 -an -sn -dn -loop 0 -f gif -vf");
            let side = o.gif_side.max(16);
            // A palette for each picture, as on Windows. One for the whole film would keep every picture in memory until its end.
            a.push(format!(
                "fps={:.4},scale=w='max(1,round(iw*min(1,{side}/max(iw,ih))))':h='max(1,round(ih*min(1,{side}/max(iw,ih))))':flags=lanczos,split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1",
                video::gif_fps(o.fps, secs)
            ));
        }
        VideoTarget::FramePng | VideoTarget::FrameJpeg => {
            add("-map 0:V:0 -an -sn -dn -update 1 -f image2");
            if target == VideoTarget::FramePng {
                add("-c:v png");
            } else {
                add(&format!("-c:v mjpeg -pix_fmt yuvj420p -q:v {}", quality_pick(q, 8, 3, 1)));
            }
            // (a still needs no even sides, so it keeps the video's own size unless a smaller one was asked for)
            if o.short_side.is_some() {
                a.extend(["-vf".into(), short_side_filter(o.short_side)]);
            }
        }
    }
    a
}

/// Where the reading starts for one picture, and how many pictures are taken: at a time past the end, all of the last seconds, each
/// over the one before, so that the last one stays.
fn frame_start(at: f64, secs: f64) -> Vec<String> {
    let words: Vec<String> = if at <= 0.0 {
        Vec::new()
    } else if secs > 0.0 && at >= secs - 0.05 {
        vec!["-sseof".into(), "-3".into()]
    } else {
        vec!["-ss".into(), format!("{at:.3}")]
    };
    words
}

/// Waits for `child` with its progress told, and gives the reason when it fails.
fn follow(child: &mut Child, secs: f64, rep: &mut dyn Reporter) -> Result<()> {
    let mut err = child.stderr.take().context("no pipe")?;
    // (read beside the progress: a pipe that nobody empties would stop ffmpeg)
    let complaints = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    for line in BufReader::new(child.stdout.take().context("no pipe")?).lines() {
        let Ok(line) = line else { break };
        // microseconds, also under the name that says milliseconds; "N/A" before the first picture
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok())
            && secs > 0.0
            && !rep.progress((us / 1e6 / secs).clamp(0.0, 1.0))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Stopped.into());
        }
    }
    let status = child.wait()?;
    let said = complaints.join().unwrap_or_default();
    anyhow::ensure!(status.success(), "{}", last_line(&said));
    Ok(())
}

/// Does `job`: reads `job.source`, writes `job.dest` (an existing, empty file made by the caller). On an error the caller removes the
/// file. [`Stopped`] (downcast it) is the end the reporter asked for.
pub fn run(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let facts = probe(&job.source)?;
    if job.target.is_audio() {
        anyhow::ensure!(facts.sound, "the video has no sound");
    } else {
        anyhow::ensure!(facts.picture, "the file has no video");
    }
    let mut c = tool("ffmpeg");
    c.args(["-hide_banner", "-v", "error", "-nostdin", "-nostats", "-y", "-progress", "pipe:1"]);
    c.args(["-protocol_whitelist", "file,pipe", "-format_whitelist", CONTAINERS]);
    let mut last_second = false;
    if job.target.is_frame() {
        let start = frame_start(job.options.at_secs, facts.secs);
        last_second = start.first().is_some_and(|w| w == "-sseof");
        c.args(start);
    }
    c.arg("-i").arg(file_arg(&job.source));
    if job.target.is_frame() && !last_second {
        c.args(["-frames:v", "1"]);
    }
    c.args(output_args(job.target, &job.options, facts.secs)).arg(file_arg(&job.dest));
    let mut child = c.spawn().context("ffmpeg does not start")?;
    follow(&mut child, if job.target.is_frame() { 0.0 } else { facts.secs }, rep)?;
    // (ffmpeg calls it a success when no picture came out)
    anyhow::ensure!(std::fs::metadata(&job.dest)?.len() > 0, "nothing came out of the video");
    Ok(())
}

/// Sound as it comes, made into the AAC of an `.m4a` file by ffmpeg: the sink of convert_audio.rs for the one format that rf-convert
/// has no encoder for.
pub(crate) struct AacSink {
    child: Child,
    bytes: Vec<u8>,
}

impl AacSink {
    pub(crate) fn new(dest: &PathBuf, rate: u32, channels: u16, kbps: u32) -> Result<Self> {
        let mut c = tool("ffmpeg");
        c.stdin(Stdio::piped()).stdout(Stdio::null());
        c.args(["-hide_banner", "-v", "error", "-nostats", "-y", "-f", "f32le"]);
        c.args(["-ar", &rate.to_string(), "-ac", &channels.to_string(), "-i", "pipe:0"]);
        c.args(["-c:a", "aac", "-b:a", &format!("{kbps}k"), "-f", "ipod"]).arg(file_arg(dest));
        Ok(Self { child: c.spawn().context("ffmpeg does not start")?, bytes: Vec::new() })
    }

    fn why(&mut self) -> anyhow::Error {
        let mut said = String::new();
        if let Some(e) = &mut self.child.stderr {
            let _ = e.read_to_string(&mut said);
        }
        anyhow::anyhow!("{}", last_line(&said))
    }
}

impl rf_convert::audio::PcmSink for AacSink {
    fn write(&mut self, interleaved: &[f32]) -> Result<()> {
        use std::io::Write as _;
        self.bytes.clear();
        self.bytes.extend(interleaved.iter().flat_map(|s| s.to_le_bytes()));
        let sent = self.child.stdin.as_mut().context("no pipe")?.write_all(&self.bytes);
        sent.map_err(|_| self.why())
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        // its end of the sound, and only then its answer
        drop(self.child.stdin.take());
        let why = self.why();
        if self.child.wait()?.success() { Ok(()) } else { Err(why) }
    }
}

impl Drop for AacSink {
    fn drop(&mut self) {
        // (a cancelled conversion: nothing is left running; after `finish` it has ended already)
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Heard(Vec<f64>);
    impl Reporter for Heard {
        fn progress(&mut self, done: f64) -> bool {
            self.0.push(done);
            true
        }
        fn note(&mut self, _: &str) {}
    }

    #[test]
    fn the_answers_of_ffmpeg_are_read() {
        let e = encoders_in(" V....D libx264              H.264\n V....D libx265  HEVC\n A....D aac   AAC (codec aac)\n A....D libmp3lame  MP3\n");
        assert_eq!(e, rf_convert::Encoders { hevc: true, av1: false, mp3: true });
        let f = facts_in("codec_type=video\nDISPOSITION:attached_pic=0\ncodec_type=audio\nDISPOSITION:attached_pic=0\nduration=12.5\n");
        assert_eq!(f, Facts { secs: 12.5, picture: true, sound: true });
        let cover = facts_in("codec_type=audio\nDISPOSITION:attached_pic=0\ncodec_type=video\nDISPOSITION:attached_pic=1\nduration=N/A\n");
        assert_eq!(cover, Facts { secs: 0.0, picture: false, sound: true });
        assert_eq!(last_line("one\ntwo\n\n"), "two");
    }

    #[test]
    fn a_picture_past_the_end_is_the_last_one() {
        assert!(frame_start(0.0, 10.0).is_empty());
        assert_eq!(frame_start(5.0, 10.0), ["-ss", "5.000"]);
        assert_eq!(frame_start(30.0, 10.0), ["-sseof", "-3"]);
        assert_eq!(frame_start(5.0, 0.0), ["-ss", "5.000"], "a length nobody knows");
    }

    /// Every target from a real video, made and read back by ffmpeg. Without ffmpeg there is nothing to try.
    #[test]
    fn a_video_becomes_every_target() {
        if !available() {
            eprintln!("skipped: no ffmpeg");
            return;
        }
        let d = std::env::temp_dir().join(format!("rf-video-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // (a colon and a space in the name, and an odd size)
        let src = d.join("a: b.mkv");
        let made = tool("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=641x361:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2"])
            .args(["-c:v", "mpeg4", "-c:a", "pcm_s16le", "-f", "matroska"])
            .arg(file_arg(&src))
            .status()
            .unwrap();
        assert!(made.success());
        let have = encoders();
        for target in video::video_targets(["mkv"], have) {
            let dest = video::reserve_new(&d, &format!("out-{}.{}", target.key(), target.ext())).unwrap();
            let options = VideoOptions { short_side: Some(180), gif_side: 160, at_secs: 30.0, ..Default::default() };
            let mut heard = Heard(Vec::new());
            run(&VideoJob { source: src.clone(), dest: dest.clone(), target, options }, &mut heard).unwrap_or_else(|e| panic!("{target:?}: {e:#}"));
            if target.is_frame() {
                assert_eq!(image::image_dimensions(&dest).unwrap(), (320, 180), "{target:?}");
                continue;
            }
            assert!(heard.0.iter().any(|p| *p > 0.5), "{target:?} told its progress");
            let out = tool("ffprobe").args(["-v", "error", "-show_entries", "format=duration:stream=codec_name,width,height", "-of", "default=nw=1"]).arg(&dest).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let secs: f64 = text.lines().find_map(|l| l.strip_prefix("duration=")).unwrap().parse().unwrap();
            assert!((1.8..2.3).contains(&secs), "{target:?}: {secs}");
            if target.ext() == "mp4" {
                assert!(text.contains("width=320") && text.contains("height=180") && text.contains("codec_name=aac"), "{target:?}: {text}");
            }
            if target == VideoTarget::Gif {
                assert!(text.contains("width=160") && text.contains("height=90"), "{text}");
            }
        }
        // a playlist that is named like a video is not followed, and a video without sound says so
        let fake = d.join("list.mp4");
        std::fs::write(&fake, "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n").unwrap();
        let job = |source: &Path, target| VideoJob { source: source.into(), dest: d.join("none.wav"), target, options: VideoOptions::default() };
        assert!(run(&job(&fake, VideoTarget::Wav), &mut Heard(Vec::new())).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
}
