//! PDF pages for DirectLook on Linux, through poppler's programs: `pdfinfo` for the pages and `pdftoppm` for a picture of one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::thumbs::Bgra;

pub const MAX_WIDTH: u32 = 4096;

/// A page that takes longer is given up, so that a hostile file does not keep a processor busy.
const LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Eq)]
pub enum PdfError {
    Password,
    Unreadable,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PdfError::Password => "the PDF is protected with a password",
            PdfError::Unreadable => "not readable as a PDF",
        })
    }
}

impl std::error::Error for PdfError {}

pub fn end_process_after_use(_code: i32) {}

pub struct Pdf {
    path: PathBuf,
    /// Page sizes in DIPs (1/96 inch), as shown.
    sizes: Vec<(f32, f32)>,
}

impl Pdf {
    pub fn open(path: &Path, _password: Option<&str>) -> anyhow::Result<Pdf> {
        let path = std::path::absolute(path)?;
        // (a last page past the end is taken as the end)
        let mut cmd = Command::new("pdfinfo");
        cmd.args(["-f", "1", "-l", "1000000"]).arg(&path);
        match run(cmd) {
            Ok(out) => Ok(Pdf { sizes: page_sizes(&String::from_utf8_lossy(&out)), path }),
            Err(Failed::Said(e)) if e.contains("Incorrect password") => Err(PdfError::Password.into()),
            Err(Failed::Said(e)) => {
                log::warn!("pdfinfo {}: {}", path.display(), e.trim());
                Err(PdfError::Unreadable.into())
            }
            Err(Failed::NotRun(e)) => Err(e),
        }
    }

    pub fn page_count(&self) -> u32 {
        self.sizes.len() as u32
    }

    pub fn page_size(&self, index: u32) -> anyhow::Result<(f32, f32)> {
        self.sizes.get(index as usize).copied().ok_or_else(|| anyhow::anyhow!("no page {index}"))
    }

    /// Page `index` (0-based), `width` pixels wide, on white.
    pub fn render(&self, index: u32, width: u32) -> anyhow::Result<Bgra> {
        let page = (index + 1).to_string();
        let mut cmd = Command::new("pdftoppm");
        // (without a name for the output, the picture comes on stdout; the crop box is what pdfinfo gives the size of)
        cmd.args(["-f", &page, "-l", &page, "-singlefile", "-cropbox", "-scale-to-x", &width.clamp(1, MAX_WIDTH).to_string(), "-scale-to-y", "-1"]);
        cmd.arg(&self.path);
        let out = run(cmd).map_err(|e| match e {
            Failed::Said(e) => anyhow::anyhow!("pdftoppm: {}", e.trim()),
            Failed::NotRun(e) => e,
        })?;
        ppm(&out).ok_or_else(|| anyhow::anyhow!("pdftoppm gave no picture"))
    }
}

enum Failed {
    /// It ran and failed, with this on stderr.
    Said(String),
    NotRun(anyhow::Error),
}

/// What `cmd` prints. Both outputs are read while it runs, because a full pipe would stop it.
fn run(mut cmd: Command) -> Result<Vec<u8>, Failed> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let not_run = |e: std::io::Error| Failed::NotRun(anyhow::anyhow!("{name}: {e}"));
    let mut child = cmd.env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(not_run)?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if began.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(5)),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failed::NotRun(other.err().map_or_else(|| anyhow::anyhow!("{name} took too long"), Into::into)));
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if status.success() { Ok(out) } else { Err(Failed::Said(String::from_utf8_lossy(&err).into_owned())) }
}

/// The page sizes in what `pdfinfo -f 1 -l N` prints (`Page    1 size: 595.28 x 841.89 pts (A4)`, `Page    1 rot:  90`), in DIPs,
/// with the turn applied. Pure.
fn page_sizes(text: &str) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.strip_prefix("Page ").and_then(|l| l.split_once(':')) else { continue };
        let mut words = value.split_whitespace();
        if key.ends_with(" size") {
            let w = words.next().and_then(|w| w.parse::<f32>().ok());
            let h = words.nth(1).and_then(|h| h.parse::<f32>().ok());
            // (pages are counted by these lines: one that cannot be read is taken as A4)
            let (w, h) = w.zip(h).filter(|(w, h)| *w > 0.0 && *h > 0.0).unwrap_or((595.0, 842.0));
            out.push((w * 96.0 / 72.0, h * 96.0 / 72.0));
        } else if key.ends_with(" rot")
            && matches!(words.next(), Some("90" | "270"))
            && let Some(s) = out.last_mut()
        {
            *s = (s.1, s.0);
        }
    }
    out
}

/// A binary PPM (`P6`, width, height, 255, then RGB) as BGRA. Pure.
fn ppm(data: &[u8]) -> Option<Bgra> {
    let mut at = 0;
    let mut word = || {
        let start = at + data[at..].iter().position(|b| !b.is_ascii_whitespace())?;
        let end = start + data[start..].iter().position(|b| b.is_ascii_whitespace())?;
        at = end + 1;
        std::str::from_utf8(&data[start..end]).ok()
    };
    if word()? != "P6" {
        return None;
    }
    let (width, height): (u32, u32) = (word()?.parse().ok()?, word()?.parse().ok()?);
    if word()? != "255" {
        return None;
    }
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(3)?;
    let rgb = data.get(at..)?.get(..len)?;
    let data = rgb.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    Some(Bgra { width, height, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_sizes_are_read_and_turned() {
        let text = "Title:  Page 3 size: odd\nPages:  2\nPage    1 size:  612 x 792 pts (letter)\nPage    1 rot:   0\nPage    2 size:  300 x 600 pts\nPage    2 rot:   90\nFile size:  10 bytes\n";
        assert_eq!(page_sizes(text), [(816.0, 1056.0), (800.0, 400.0)]);
        assert!(page_sizes("Pages: 0\n").is_empty());
    }

    #[test]
    fn a_ppm_becomes_bgra() {
        let b = ppm(b"P6\n2 1\n255\n\x01\x02\x03\n\x05\x06").unwrap();
        assert_eq!((b.width, b.height, b.data), (2, 1, vec![3, 2, 1, 255, 6, 5, 10, 255]));
        assert!(ppm(b"P6\n2 2\n255\n\x01").is_none(), "cut off");
        assert!(ppm(b"").is_none());
    }

    /// With poppler installed only (the package brings it).
    #[test]
    fn a_page_is_drawn_and_a_damaged_file_is_told() {
        if Command::new("pdfinfo").arg("-v").output().is_err() {
            return;
        }
        let d = std::env::temp_dir().join(format!("rf-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.pdf");
        // (no cross-reference table: poppler rebuilds it)
        std::fs::write(&p, "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>endobj\n4 0 obj<</Length 28>>stream\n1 0 0 rg 0 0 200 100 re f   \nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n").unwrap();
        let pdf = Pdf::open(&p, None).unwrap();
        assert_eq!(pdf.page_count(), 1);
        let b = pdf.render(0, 400).unwrap();
        assert_eq!((b.width, b.height), (400, 200));
        let mid = (100 * 400 + 200) * 4;
        assert_eq!(b.data[mid..mid + 4], [0, 0, 255, 255]);
        std::fs::write(&p, "no pdf").unwrap();
        assert_eq!(Pdf::open(&p, None).err().and_then(|e| e.downcast::<PdfError>().ok()), Some(PdfError::Unreadable));
        let _ = std::fs::remove_dir_all(d);
    }
}
