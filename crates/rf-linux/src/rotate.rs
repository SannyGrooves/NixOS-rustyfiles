//! Turns pictures by 90 degrees. A JPEG gets another orientation in its notes, which loses nothing and is what viewers go by; the
//! formats that are written without loss are written again. The new file takes the old one's place only when it is complete.

use std::io::Write as _;
use std::path::Path;

use anyhow::Context as _;
use image::{DynamicImage, ImageDecoder as _, ImageEncoder as _, ImageFormat};

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_jpeg(p: &Path) -> bool {
    matches!(ext(p).as_str(), "jpg" | "jpeg" | "jfif" | "jpe")
}

/// The formats that can be turned here. WebP and HEIC are not among them: they could only be written again with a loss.
pub fn can_rotate(p: &Path) -> bool {
    is_jpeg(p) || matches!(ext(p).as_str(), "png" | "bmp" | "tif" | "tiff" | "gif")
}

/// Next EXIF orientation after a 90° turn (mirrored variants included), as in rf-win's rotate.rs.
pub fn next_orientation(cur: u16, clockwise: bool) -> u16 {
    // 1 → 6 → 3 → 8 → 1 (plain); 2 → 7 → 4 → 5 → 2 (mirrored)
    const CW: [(u16, u16); 8] = [(1, 6), (6, 3), (3, 8), (8, 1), (2, 7), (7, 4), (4, 5), (5, 2)];
    let cur = if (1..=8).contains(&cur) { cur } else { 1 };
    let turned = if clockwise { CW.iter().find(|(a, _)| *a == cur).map(|(_, b)| *b) } else { CW.iter().find(|(_, b)| *b == cur).map(|(a, _)| *a) };
    turned.unwrap_or(cur)
}

/// Rotates one image by 90° (clockwise or counter-clockwise).
pub fn rotate(path: &Path, clockwise: bool) -> anyhow::Result<()> {
    anyhow::ensure!(can_rotate(path), crate::tr::tr("Bu dosya türü döndürülemez"));
    let old = std::fs::read(path)?;
    let new = if is_jpeg(path) {
        let cur = rf_convert::read_exif(path).and_then(|n| crate::exif::read(&n).orientation).unwrap_or(1);
        crate::exif::set_jpeg_orientation(&old, next_orientation(cur, clockwise)).context("not a JPEG that can be read")?
    } else {
        turned_pixels(&old, clockwise)?
    };
    replace(path, &new).map_err(|e| anyhow::anyhow!(crate::tr::tr("Resim değiştirilemedi: {error}").replace("{error}", &e.to_string())))
}

/// Whether a TIFF holds more than one picture: its first table names a next one.
fn more_pages(d: &[u8]) -> bool {
    let little = d.starts_with(b"II");
    let word = |at: usize, n: usize| -> Option<usize> {
        let b = d.get(at..at + n)?;
        let add = |v: usize, b: &u8| v << 8 | usize::from(*b);
        Some(if little { b.iter().rev().fold(0, add) } else { b.iter().fold(0, add) })
    };
    let next = || word(word(4, 4)? + 2 + word(word(4, 4)?, 2)? * 12, 4);
    next().is_some_and(|n| n != 0)
}

fn turned_pixels(old: &[u8], clockwise: bool) -> anyhow::Result<Vec<u8>> {
    use std::io::Cursor;
    let format = image::guess_format(old)?;
    let animated = match format {
        ImageFormat::Gif => {
            use image::AnimationDecoder as _;
            image::codecs::gif::GifDecoder::new(Cursor::new(old))?.into_frames().take(2).count() > 1
        }
        ImageFormat::Png => image::codecs::png::PngDecoder::new(Cursor::new(old))?.is_apng()?,
        ImageFormat::Tiff => more_pages(old),
        ImageFormat::Bmp => false,
        _ => anyhow::bail!(crate::tr::tr("Bu dosya türü döndürülemez")),
    };
    anyhow::ensure!(!animated, crate::tr::tr("Çok kareli (animasyonlu) resimler döndürülemez"));
    let mut decoder = image::ImageReader::with_format(Cursor::new(old), format).into_decoder()?;
    let profile = decoder.icc_profile().ok().flatten();
    // (a note that says how to turn it is followed here, because the new file does not carry it)
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    let picture = if clockwise { picture.rotate90() } else { picture.rotate270() };
    let mut out = Vec::new();
    match format {
        ImageFormat::Png => {
            let mut e = image::codecs::png::PngEncoder::new(&mut out);
            if let Some(p) = profile {
                let _ = e.set_icc_profile(p);
            }
            picture.write_with_encoder(e)?;
        }
        ImageFormat::Tiff => {
            let mut e = image::codecs::tiff::TiffEncoder::new(Cursor::new(&mut out));
            if let Some(p) = profile {
                let _ = e.set_icc_profile(p);
            }
            picture.write_with_encoder(e)?;
        }
        _ => picture.write_to(&mut Cursor::new(&mut out), format)?,
    }
    Ok(out)
}

/// Puts `new` in the place of `path`, with its permissions. A link stays a link: the file behind it is replaced.
fn replace(path: &Path, new: &[u8]) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".rf-rotate.tmp");
    let tmp = path.with_file_name(name);
    let done = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(new)?;
        f.set_permissions(std::fs::metadata(&path)?.permissions())?;
        f.sync_all()?;
        copy_attributes(&path, &tmp);
        std::fs::rename(&tmp, &path)
    })();
    if let Err(e) = &done
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Copies the extended attributes, where desktops keep a file's tags and stars. What the disk refuses is left out.
fn copy_attributes(from: &Path, to: &Path) {
    use std::os::unix::ffi::OsStrExt as _;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (Ok(from), Ok(to)) = (c(from), c(to)) else { return };
    let mut names = vec![0u8; 64 * 1024];
    // SAFETY: every pointer is to a buffer or a C string that lives through the call, with its own length.
    unsafe {
        let n = libc::listxattr(from.as_ptr(), names.as_mut_ptr().cast(), names.len());
        names.truncate(usize::try_from(n).unwrap_or(0));
        for name in names.split(|b| *b == 0).filter(|n| n.starts_with(b"user.")) {
            let Ok(name) = std::ffi::CString::new(name) else { continue };
            let mut value = vec![0u8; 64 * 1024];
            let n = libc::getxattr(from.as_ptr(), name.as_ptr(), value.as_mut_ptr().cast(), value.len());
            if let Ok(n) = usize::try_from(n) {
                libc::setxattr(to.as_ptr(), name.as_ptr(), value.as_ptr().cast(), n, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_turns_come_back() {
        for start in 1..=8 {
            assert_eq!((0..4).fold(start, |o, _| next_orientation(o, true)), start);
            assert_eq!(next_orientation(next_orientation(start, true), false), start);
        }
        assert_eq!((next_orientation(1, true), next_orientation(1, false)), (6, 8));
    }

    #[test]
    fn pictures_are_turned_and_turned_back() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = std::env::temp_dir().join(format!("rf-rotate-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut picture = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 255, 255, 255]));
        picture.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let picture = DynamicImage::ImageRgba8(picture);
        for name in ["a.png", "a.tif", "a.gif", "a.bmp", "a.jpg"] {
            let p = d.join(name);
            let source = if name == "a.jpg" { DynamicImage::ImageRgb8(picture.to_rgb8()) } else { picture.clone() };
            source.save(&p).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
            let shown = || {
                let mut dec = image::ImageReader::open(&p).unwrap().into_decoder().unwrap();
                let o = dec.orientation().unwrap();
                let mut i = DynamicImage::from_decoder(dec).unwrap();
                i.apply_orientation(o);
                i.to_rgba8()
            };
            let before = shown();
            rotate(&p, true).unwrap();
            let turned = shown();
            assert_eq!(turned.dimensions(), (2, 3), "{name}");
            if name != "a.jpg" {
                // the top left corner is at the top right now
                assert_eq!(turned.get_pixel(1, 0).0, [255, 0, 0, 255], "{name}");
            }
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o640);
            rotate(&p, false).unwrap();
            assert_eq!(shown(), before, "{name}");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 5, "nothing is left beside them");
        // one with two pictures is refused and stays as it was
        let p = d.join("two.gif");
        let mut e = image::codecs::gif::GifEncoder::new(std::fs::File::create(&p).unwrap());
        e.encode_frames((0..2).map(|_| image::Frame::new(picture.to_rgba8()))).unwrap();
        drop(e);
        let old = std::fs::read(&p).unwrap();
        assert!(rotate(&p, true).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), old);
        assert!(!can_rotate(Path::new("a.webp")));
        let _ = std::fs::remove_dir_all(d);
    }
}
