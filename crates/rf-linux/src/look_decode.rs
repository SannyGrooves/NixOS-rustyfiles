//! Pictures for DirectLook on Linux, with the `image` crate: at their own size, turned as their EXIF says, animations included.
//! Camera RAW and SVG are not read here.

use std::io::Cursor;
use std::path::Path;

use image::{AnimationDecoder, ImageDecoder};

use crate::thumbnails::{fit, to_bgra};
use crate::thumbs::Bgra;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodedSource {
    Image,
    WindowsCodec,
    EmbeddedJpeg,
    ShellThumbnail,
    ShellImage,
}

pub struct Decoded {
    pub source: DecodedSource,
    pub frames: Vec<(Bgra, u32)>,
    /// Always 1: the frames are turned already.
    pub orientation: u8,
    pub exif: Vec<(String, String)>,
    /// The picture's own size, turned, before it was made smaller.
    pub width: u32,
    pub height: u32,
}

/// The same bounds as on Windows (rf-win, `look/decode.rs`): a small file must not be able to ask for all the memory.
const MAX_FRAMES: usize = 4096;
const MAX_FRAME_BYTES: usize = 768 << 20;

pub fn is_raw(_ext: &str) -> bool {
    false
}

pub fn decode_raw_preview(_path: &Path, _max_side: u32) -> Option<Decoded> {
    None
}

pub fn decode_raw_detail(_path: &Path, _max_side: u32, _preview_orientation: u8, _preview_size: (u32, u32)) -> anyhow::Result<Decoded> {
    anyhow::bail!("RAW decode not implemented on Linux yet")
}

/// Whether two pictures have the same shape, within a hundredth: a larger one of another shape is cut differently.
pub fn same_raw_aspect((w, h): (u32, u32), (nw, nh): (u32, u32)) -> bool {
    let a = u64::from(nw) * u64::from(h);
    let b = u64::from(w) * u64::from(nh);
    a != 0 && b != 0 && a.abs_diff(b) <= a.max(b) / 100
}

/// The size of the picture as it is shown, from its header alone.
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    use image::metadata::Orientation as O;
    let mut d = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = d.dimensions();
    let turned = matches!(d.orientation(), Ok(O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH));
    Some(if turned { (h, w) } else { (w, h) })
}

pub fn decode_full(path: &Path, max_side: u32) -> anyhow::Result<Decoded> {
    let bytes = std::fs::read(path)?;
    let reader = image::ImageReader::new(Cursor::new(&bytes[..])).with_guessed_format()?;
    if let Some((frames, (width, height))) = reader.format().and_then(|f| animated(&bytes, f, max_side)) {
        return Ok(Decoded { source: DecodedSource::Image, frames, orientation: 1, exif: Vec::new(), width, height });
    }
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let (width, height) = (img.width(), img.height());
    let frame = to_bgra(&fit(img.into_rgba8(), max_side));
    Ok(Decoded { source: DecodedSource::Image, frames: vec![(frame, 0)], orientation: 1, exif: Vec::new(), width, height })
}

pub fn decode_picture(path: &Path, max_side: u32) -> anyhow::Result<Decoded> {
    decode_full(path, max_side)
}

type Animation = (Vec<(Bgra, u32)>, (u32, u32));

/// The frames of an animated GIF, PNG or WebP; `None` for a picture that does not move.
fn animated(bytes: &[u8], format: image::ImageFormat, max_side: u32) -> Option<Animation> {
    use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
    let limits = image::Limits::default;
    let frames = match format {
        image::ImageFormat::Gif => {
            let mut d = GifDecoder::new(Cursor::new(bytes)).ok()?;
            d.set_limits(limits()).ok()?;
            d.into_frames()
        }
        image::ImageFormat::Png => {
            let d = PngDecoder::with_limits(Cursor::new(bytes), limits()).ok()?;
            if !d.is_apng().ok()? {
                return None;
            }
            d.apng().ok()?.into_frames()
        }
        image::ImageFormat::WebP => {
            let mut d = WebPDecoder::new(Cursor::new(bytes)).ok()?;
            if !d.has_animation() {
                return None;
            }
            d.set_limits(limits()).ok()?;
            d.into_frames()
        }
        _ => return None,
    };
    let mut out = Vec::new();
    let mut size = (0, 0);
    let mut kept = 0usize;
    for f in frames {
        // (a file that breaks off plays as far as it can be read)
        let Ok(f) = f else { break };
        let (n, d) = f.delay().numer_denom_ms();
        let ms = if d == 0 { 100 } else { (n / d).max(20) };
        let buffer = f.into_buffer();
        size = buffer.dimensions();
        let frame = to_bgra(&fit(buffer, max_side));
        kept = kept.saturating_add(frame.data.len());
        out.push((frame, ms));
        if out.len() >= MAX_FRAMES || kept >= MAX_FRAME_BYTES {
            break;
        }
    }
    (out.len() > 1).then_some((out, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rf-look-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_picture_comes_at_its_own_size_in_bgra() {
        let d = scratch("full");
        let p = d.join("a.png");
        image::RgbaImage::from_pixel(1200, 700, image::Rgba([10, 20, 30, 255])).save(&p).unwrap();
        assert_eq!(dimensions(&p), Some((1200, 700)));
        let full = decode_full(&p, 8192).unwrap();
        assert_eq!((full.width, full.height, full.frames.len()), (1200, 700, 1));
        assert_eq!((full.frames[0].0.width, &full.frames[0].0.data[..4]), (1200, &[30u8, 20, 10, 255][..]));
        let small = decode_full(&p, 600).unwrap();
        assert_eq!((small.width, small.frames[0].0.width, small.frames[0].0.height), (1200, 600, 350));
        std::fs::write(&p, b"no picture").unwrap();
        assert!(decode_full(&p, 8192).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_photo_is_turned_as_its_exif_says() {
        let d = scratch("exif");
        let p = d.join("a.jpg");
        let mut jpg = Vec::new();
        image::RgbImage::new(40, 20).write_to(&mut Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        // an EXIF block of one field, Orientation = 6 (turn 90 degrees), right after the start of the file
        let exif = b"\xFF\xE1\x00\x22Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        jpg.splice(2..2, exif.iter().copied());
        std::fs::write(&p, jpg).unwrap();
        assert_eq!(dimensions(&p), Some((20, 40)));
        let full = decode_full(&p, 8192).unwrap();
        assert_eq!((full.width, full.height), (20, 40));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_animation_keeps_its_frames() {
        let d = scratch("gif");
        let p = d.join("a.gif");
        let mut enc = image::codecs::gif::GifEncoder::new(std::fs::File::create(&p).unwrap());
        for v in [0u8, 255] {
            enc.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(8, 6, image::Rgba([v, v, v, 255])))).unwrap();
        }
        drop(enc);
        let a = decode_full(&p, 8192).unwrap();
        assert_eq!((a.frames.len(), a.width, a.height), (2, 8, 6));
        let _ = std::fs::remove_dir_all(d);
    }
}
