//! Sound on Linux: PipeWire's own `pw-cat` plays what is written to its input. That needs no sound library in this program, and
//! `pw-cat` comes with every PipeWire.
//!
//! A pipe does not say what was heard, so the position is counted by the clock. It cannot run ahead of the sound by much: at most
//! [`QUEUE_MS`] is handed over at a time. Pausing and seeking end `pw-cat`, because what is in the pipe would play on; the part
//! that was not heard yet is kept here, and goes to the next one.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::AudioSink;

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// The most sound that waits to be heard.
const QUEUE_MS: u64 = 200;
/// From starting `pw-cat` until its first sample is heard, about: its start and the latency asked for below.
const START_DELAY: Duration = Duration::from_millis(80);

/// A running player and the thread that writes to it (a full pipe makes a write wait, and the caller must not).
struct Running {
    child: Child,
    data: mpsc::Sender<Vec<u8>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct PipeSink {
    program: PathBuf,
    args: Vec<String>,
    running: Option<Running>,
    volume: f32,
    /// Frames taken in, and frames heard when the clock last started or stopped.
    written: u64,
    base: u64,
    /// When frame `base` is heard; `None` while paused.
    since: Option<Instant>,
    /// Samples taken in and maybe not heard yet, without the volume; it ends at frame `written`.
    unheard: VecDeque<f32>,
}

/// The default output through `pw-cat`. An error when PipeWire's program is not there.
pub fn open() -> anyhow::Result<Box<dyn AudioSink>> {
    let program = std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join("pw-cat")).find(|f| f.is_file()))
        .ok_or_else(|| anyhow::anyhow!("pw-cat (PipeWire) was not found"))?;
    let args = ["--playback", "--raw", "--format=f32", "--rate=48000", "--channels=2", "--latency=40ms", "--media-role=Music", "-"];
    Ok(Box::new(PipeSink::new(program, args.map(String::from).to_vec())))
}

impl PipeSink {
    fn new(program: PathBuf, args: Vec<String>) -> PipeSink {
        PipeSink { program, args, running: None, volume: 1.0, written: 0, base: 0, since: None, unheard: VecDeque::new() }
    }

    fn heard(&self) -> u64 {
        // (`since` may lie ahead: nothing is heard until then)
        let run = self.since.map_or(0, |t| (Instant::now().saturating_duration_since(t).as_secs_f64() * f64::from(RATE)) as u64);
        (self.base + run).min(self.written)
    }

    fn forget_heard(&mut self) {
        let keep = (self.written - self.heard()) as usize * usize::from(CHANNELS);
        let gone = self.unheard.len().saturating_sub(keep);
        self.unheard.drain(..gone);
    }

    fn start(&mut self) {
        let child = Command::new(&self.program).args(&self.args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        self.running = child.ok().and_then(|mut child| {
            let mut stdin = child.stdin.take()?;
            let (data, rx) = mpsc::channel::<Vec<u8>>();
            std::thread::Builder::new()
                .name("audio-out".into())
                // (ends when the sender is dropped, or when the player has gone and the pipe is broken)
                .spawn(move || while rx.recv().is_ok_and(|d| stdin.write_all(&d).is_ok()) {})
                .ok()?;
            Some(Running { child, data })
        });
        self.since = Some(Instant::now() + START_DELAY);
        let waiting: Vec<f32> = self.unheard.iter().copied().collect();
        self.send(&waiting);
    }

    fn send(&self, samples: &[f32]) {
        if let Some(r) = &self.running
            && !samples.is_empty()
        {
            let _ = r.data.send(samples.iter().flat_map(|s| (s * self.volume).to_le_bytes()).collect());
        }
    }

    fn stop(&mut self) {
        self.base = self.heard();
        self.since = None;
        self.running = None;
    }
}

impl AudioSink for PipeSink {
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> u16 {
        CHANNELS
    }
    fn write(&mut self, interleaved: &[f32]) -> usize {
        let heard = self.heard();
        let room = (u64::from(RATE) * QUEUE_MS / 1000).saturating_sub(self.written - heard);
        let n = ((interleaved.len() / usize::from(CHANNELS)) as u64).min(room);
        if n == 0 {
            return 0;
        }
        if self.since.is_some_and(|t| t <= Instant::now()) && heard == self.written {
            // everything was heard and the player waited: the clock starts again with the new sound
            self.base = self.written;
            self.since = Some(Instant::now());
        }
        self.forget_heard();
        let new = &interleaved[..n as usize * usize::from(CHANNELS)];
        self.unheard.extend(new);
        self.written += n;
        if self.since.is_some() {
            self.send(new);
        }
        n as usize
    }
    fn played_frames(&self) -> u64 {
        self.heard()
    }
    fn pause(&mut self, on: bool) {
        if on {
            self.stop();
            self.forget_heard();
        } else if self.since.is_none() {
            self.start();
        }
    }
    fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
    }
    fn flush(&mut self) {
        let playing = self.since.is_some();
        self.stop();
        self.written = self.base;
        self.unheard.clear();
        if playing {
            self.start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player that takes everything and plays nothing.
    fn sink() -> PipeSink {
        PipeSink::new("sh".into(), vec!["-c".into(), "cat >/dev/null".into()])
    }

    #[test]
    fn it_takes_a_short_queue_and_counts_what_was_heard() {
        let mut s = sink();
        let second = vec![0.0f32; RATE as usize * 2];
        assert_eq!(s.write(&second) as u64, u64::from(RATE) * QUEUE_MS / 1000);
        assert_eq!(s.write(&second), 0, "full");
        assert_eq!(s.played_frames(), 0, "paused at first");
        s.pause(false);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(s.played_frames(), s.written, "never ahead of what was written");
        assert!(s.write(&second) > 0);
    }

    #[test]
    fn a_pause_keeps_the_unheard_part_and_ends_the_player() {
        let mut s = sink();
        s.write(&vec![0.5f32; RATE as usize * 2]);
        s.pause(false);
        std::thread::sleep(Duration::from_millis(150));
        s.pause(true);
        let heard = s.played_frames();
        assert!(heard > 0 && heard < s.written);
        assert_eq!(s.unheard.len() as u64, (s.written - heard) * 2);
        assert!(s.running.is_none());
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(s.played_frames(), heard);
    }

    #[test]
    fn a_seek_drops_the_queue_and_the_count_stays() {
        let mut s = sink();
        s.write(&vec![0.5f32; 4800]);
        s.pause(false);
        std::thread::sleep(Duration::from_millis(110));
        let before = s.played_frames();
        s.flush();
        assert!(s.played_frames() >= before);
        assert_eq!(s.written, s.played_frames());
        assert!(s.unheard.is_empty() && s.running.is_some());
    }
}
