//! Converts one audio file on Linux: WAV and FLAC by rf-convert's own writers, MP3 by its own encoder. The same steps as on Windows
//! (rf-win's convert_audio.rs), without the system's encoders. The AAC of an `.m4a` file is made by ffmpeg, when it is there.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use rf_convert::audio::{AudioReader, FlacSink, PcmSink, WavSink, copy_tags, create_new_in, output_bits, plain_output, transcode};
use rf_convert::mp3::{Mp3Encoder, RATES};
use rf_convert::{AudioFormat, AudioOptions};

/// The rate of an MP3 made from sound at `want`: the same when an MP3 can have it, else the one it is a simple fraction or a
/// multiple of.
fn mp3_rate(want: u32) -> u32 {
    if RATES.contains(&want) {
        want
    } else if want % 11_025 == 0 {
        44_100
    } else {
        48_000
    }
}

/// An MP3 file. The stream stays in memory until its end, because its first frame carries a checksum of all of it.
struct Mp3Sink {
    encoder: Mp3Encoder,
    channels: usize,
    stream: Vec<u8>,
    planar: Vec<Vec<f32>>,
    file: File,
}

impl PcmSink for Mp3Sink {
    fn write(&mut self, interleaved: &[f32]) -> anyhow::Result<()> {
        for (c, plane) in self.planar.iter_mut().enumerate() {
            plane.clear();
            plane.extend(interleaved.iter().skip(c).step_by(self.channels));
        }
        let planes: Vec<&[f32]> = self.planar.iter().map(Vec::as_slice).collect();
        self.stream.extend(self.encoder.encode(&planes));
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> anyhow::Result<()> {
        let rest = self.encoder.finish();
        self.stream.extend(rest);
        self.encoder.info(&mut self.stream);
        self.file.write_all(&self.stream)?;
        Ok(())
    }
}

/// Converts `source` to `format` next to it. `on_dest` is told the new file's name as soon as it exists (a caller that has to kill
/// the process removes it). `progress(0..=1)`; `cancel()` is asked between blocks. Gives the new file, or `None` when it was
/// cancelled. A file that was cancelled or failed is removed.
pub fn convert_file(
    source: &Path,
    format: AudioFormat,
    options: &AudioOptions,
    on_dest: &dyn Fn(&Path),
    progress: &mut dyn FnMut(f32),
    cancel: &dyn Fn() -> bool,
) -> anyhow::Result<Option<PathBuf>> {
    anyhow::ensure!(format != AudioFormat::M4a || crate::convert_video::available(), "an M4A file needs ffmpeg");
    let reader = AudioReader::open(source)?;
    let bits = output_bits(options, reader.bits_per_sample);
    let (mut rate, channels) = plain_output(reader.sample_rate, reader.channels, format, options);
    if format == AudioFormat::Mp3 {
        rate = mp3_rate(rate);
    }
    let dir = source.parent().with_context(|| format!("{} has no folder", source.display()))?;
    let (file, dest) = create_new_in(dir, &rf_convert::target_name(source, format.ext()))?;
    on_dest(&dest);
    let made = (|| {
        let sink: Box<dyn PcmSink> = match format {
            AudioFormat::Wav => Box::new(WavSink::new(BufWriter::new(file), rate, channels, bits)?),
            AudioFormat::Flac => Box::new(FlacSink::new(BufWriter::new(file), rate, channels, bits)?),
            AudioFormat::M4a => Box::new(crate::convert_video::AacSink::new(&dest, rate, channels, options.bitrate_kbps)?),
            _ => {
                let n = usize::from(channels);
                let encoder = Mp3Encoder::new(rate, n, options.bitrate_kbps)?;
                Box::new(Mp3Sink { encoder, channels: n, stream: Vec::new(), planar: vec![Vec::new(); n], file })
            }
        };
        transcode(reader, rate, channels, sink, progress, cancel)
    })();
    if !matches!(made, Ok(true)) {
        let _ = std::fs::remove_file(&dest);
        return made.map(|_| None);
    }
    // (a source with odd tags is still converted: the sound is what was asked for)
    if options.keep_tags
        && let Err(e) = copy_tags(source, &dest, format)
    {
        log::warn!("convert audio: {}: {e:#}", source.display());
    }
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two seconds of a tone in `dir`.
    fn tone(dir: &Path, rate: u32) -> PathBuf {
        let wav = dir.join(format!("tone{rate}.wav"));
        let mut s = WavSink::new(File::create(&wav).unwrap(), rate, 2, 16).unwrap();
        let samples: Vec<f32> = (0..rate * 2)
            .flat_map(|i| {
                let x = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.4;
                [x, x]
            })
            .collect();
        s.write(&samples).unwrap();
        Box::new(s).finish().unwrap();
        wav
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-convert-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_wav_becomes_flac_mp3_and_wav() {
        let d = scratch("formats");
        for (from, format, rate) in [(44_100, AudioFormat::Flac, 44_100), (96_000, AudioFormat::Flac, 96_000), (44_100, AudioFormat::Mp3, 44_100), (96_000, AudioFormat::Mp3, 48_000), (44_100, AudioFormat::Wav, 44_100), (44_100, AudioFormat::M4a, 44_100)] {
            if format == AudioFormat::M4a && !crate::convert_video::available() {
                continue;
            }
            let wav = tone(&d, from);
            let mut last = 0.0;
            let made = convert_file(&wav, format, &AudioOptions::default(), &|_| {}, &mut |p| last = p, &|| false).unwrap().unwrap();
            assert_eq!(last, 1.0);
            assert_ne!(made, wav, "the source is never replaced");
            let mut r = AudioReader::open(&made).unwrap();
            assert_eq!((r.sample_rate, r.channels), (rate, 2), "{}", made.display());
            // as long and as loud as it was
            let (mut frames, mut loudest) = (0usize, 0.0f32);
            while let Some(b) = r.next_block().unwrap() {
                frames += b.len() / 2;
                loudest = b.iter().fold(loudest, |m, x| m.max(x.abs()));
            }
            let secs = frames as f32 / rate as f32;
            assert!((1.95..2.1).contains(&secs), "{}: {secs} s", made.display());
            assert!((0.35..0.45).contains(&loudest), "{}: {loudest}", made.display());
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_cancel_and_a_refusal_leave_nothing() {
        let d = scratch("cancel");
        let wav = tone(&d, 44_100);
        let go = |f, stop: bool| convert_file(&wav, f, &AudioOptions::default(), &|_| {}, &mut |_| {}, &|| stop);
        assert!(go(AudioFormat::Mp3, true).unwrap().is_none());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }
}
