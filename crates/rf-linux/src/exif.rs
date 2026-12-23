//! The few things of a photo's EXIF note that are used here: the camera, the time, and which way up the photo is, which can also be
//! changed without touching the picture. The note is a small TIFF file: a header and tables of entries that point into it.

/// Make and model of the camera, when the photo was taken (as written, "2026:12:23 20:15:00") and the orientation, 1 to 8.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub make: Option<String>,
    pub model: Option<String>,
    pub taken: Option<String>,
    pub orientation: Option<u16>,
}

const MAKE: u16 = 0x010F;
const MODEL: u16 = 0x0110;
const ORIENTATION: u16 = 0x0112;
const DATE: u16 = 0x0132;
const EXIF_TABLE: u16 = 0x8769;
const TAKEN: u16 = 0x9003;

struct Tiff<'a> {
    d: &'a [u8],
    little: bool,
}

impl<'a> Tiff<'a> {
    fn new(d: &'a [u8]) -> Option<Self> {
        let little = match d.get(..4)? {
            b"II\x2A\0" => true,
            b"MM\0\x2A" => false,
            _ => return None,
        };
        Some(Self { d, little })
    }
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    fn bytes16(&self, v: u16) -> [u8; 2] {
        if self.little { v.to_le_bytes() } else { v.to_be_bytes() }
    }
    fn bytes32(&self, v: u32) -> [u8; 4] {
        if self.little { v.to_le_bytes() } else { v.to_be_bytes() }
    }
    /// Where the entry for `tag` stands in the table at `table`.
    fn entry(&self, table: usize, tag: u16) -> Option<usize> {
        let n = usize::from(self.u16(table)?);
        (0..n).map(|i| table + 2 + i * 12).find(|&at| self.u16(at) == Some(tag))
    }
    fn text(&self, table: usize, tag: u16) -> Option<String> {
        let at = self.entry(table, tag)?;
        let n = self.u32(at + 4)? as usize;
        // (up to four bytes stand in the entry itself, more where it points)
        let from = if n <= 4 { at + 8 } else { self.u32(at + 8)? as usize };
        let raw = self.d.get(from..from.checked_add(n.min(200))?)?;
        let s = String::from_utf8_lossy(raw.split(|b| *b == 0).next()?).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// Reads a note as [`rf_convert::read_exif`] gives it.
pub fn read(note: &[u8]) -> Notes {
    let note = note.strip_prefix(b"Exif\0\0").unwrap_or(note);
    let Some(t) = Tiff::new(note) else { return Notes::default() };
    let Some(first) = t.u32(4).map(|v| v as usize) else { return Notes::default() };
    let more = t.entry(first, EXIF_TABLE).and_then(|at| t.u32(at + 8)).map(|v| v as usize);
    Notes {
        make: t.text(first, MAKE),
        model: t.text(first, MODEL),
        taken: more.and_then(|m| t.text(m, TAKEN)).or_else(|| t.text(first, DATE)),
        orientation: t.entry(first, ORIENTATION).and_then(|at| t.u16(at + 8)).filter(|o| (1..=8).contains(o)),
    }
}

/// `note` with the orientation `o`. When it has none, its first table is written again at the end with one more entry: everything
/// else stays where it is, so nothing that points somewhere is broken.
fn with_orientation(note: &[u8], o: u16) -> Option<Vec<u8>> {
    let t = Tiff::new(note)?;
    let first = t.u32(4)? as usize;
    let mut out = note.to_vec();
    if let Some(at) = t.entry(first, ORIENTATION) {
        out.get_mut(at + 8..at + 10)?.copy_from_slice(&t.bytes16(o));
        return Some(out);
    }
    let n = usize::from(t.u16(first)?);
    let entries = note.get(first + 2..first + 2 + n * 12)?;
    let next = note.get(first + 2 + n * 12..first + 6 + n * 12)?;
    let before = entries.chunks(12).take_while(|e| t.u16(first + 2 + (e.as_ptr() as usize - entries.as_ptr() as usize)).is_some_and(|tag| tag < ORIENTATION)).count();
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let table = u32::try_from(out.len()).ok()?;
    out.extend(t.bytes16(u16::try_from(n + 1).ok()?));
    out.extend_from_slice(&entries[..before * 12]);
    out.extend(entry(&t, o));
    out.extend_from_slice(&entries[before * 12..]);
    out.extend_from_slice(next);
    out[4..8].copy_from_slice(&t.bytes32(table));
    Some(out)
}

/// The orientation's entry: one short number.
fn entry(t: &Tiff<'_>, o: u16) -> Vec<u8> {
    let mut e = Vec::with_capacity(12);
    e.extend(t.bytes16(ORIENTATION));
    e.extend(t.bytes16(3));
    e.extend(t.bytes32(1));
    e.extend(t.bytes16(o));
    e.extend([0, 0]);
    e
}

/// A JPEG file with its orientation set to `o`; the picture's own bytes are not touched. `None`: this is no JPEG that can be read.
pub fn set_jpeg_orientation(jpeg: &[u8], o: u16) -> Option<Vec<u8>> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    // (a new note goes to the front, behind the JFIF one, which has to be the first)
    let mut place = 2;
    while let [0xFF, kind, hi, lo] = *jpeg.get(at..at + 4)? {
        let end = at + 2 + usize::from(u16::from_be_bytes([hi, lo]));
        // the notes stand before the picture's tables; 0xDA is where its data starts
        if kind == 0xDA {
            break;
        }
        let body = jpeg.get(at + 4..end)?;
        if kind == 0xE0 && at == 2 {
            place = end;
        }
        if kind == 0xE1
            && let Some(note) = body.strip_prefix(b"Exif\0\0")
        {
            // (a note that cannot be read is left alone, and so is the photo)
            return splice(jpeg, at..end, &with_orientation(note, o)?);
        }
        at = end;
    }
    let mut note = b"MM\0\x2A\0\0\0\x08\0\x01".to_vec();
    note.extend(entry(&Tiff { d: &[], little: false }, o));
    note.extend([0; 4]);
    splice(jpeg, place..place, &note)
}

fn splice(jpeg: &[u8], range: std::ops::Range<usize>, note: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(note.len() + 8).ok()?;
    let mut out = jpeg[..range.start].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend(len.to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(note);
    out.extend_from_slice(&jpeg[range.end..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note in either byte order: the camera, a table with the time, and no orientation.
    fn note(little: bool) -> Vec<u8> {
        let t = Tiff { d: &[], little };
        let mut d = if little { b"II\x2A\0".to_vec() } else { b"MM\0\x2A".to_vec() };
        d.extend(t.bytes32(8));
        let put = |d: &mut Vec<u8>, tag: u16, kind: u16, n: u32, v: u32| {
            d.extend(t.bytes16(tag));
            d.extend(t.bytes16(kind));
            d.extend(t.bytes32(n));
            d.extend(t.bytes32(v));
        };
        // 8: three entries (2 + 36 + 4), 50: "Camera X\0", 60: a table of one, 78: the time
        d.extend(t.bytes16(3));
        d.extend(t.bytes16(MAKE));
        d.extend(t.bytes16(2));
        d.extend(t.bytes32(4));
        d.extend(b"Ace\0");
        put(&mut d, MODEL, 2, 9, 50);
        put(&mut d, EXIF_TABLE, 4, 1, 60);
        d.extend([0; 4]);
        d.extend(b"Camera X\0\0");
        d.extend(t.bytes16(1));
        put(&mut d, TAKEN, 2, 20, 78);
        d.extend([0; 4]);
        d.extend(b"2026:12:23 20:15:00\0");
        d
    }

    #[test]
    fn the_notes_are_read_and_turned_in_both_byte_orders() {
        for little in [false, true] {
            let raw = note(little);
            let mut want = Notes { make: Some("Ace".into()), model: Some("Camera X".into()), taken: Some("2026:12:23 20:15:00".into()), orientation: None };
            assert_eq!(read(&raw), want);
            let six = with_orientation(&raw, 6).unwrap();
            want.orientation = Some(6);
            assert_eq!(read(&six), want, "an entry is added and the rest is still found");
            let eight = with_orientation(&six, 8).unwrap();
            assert_eq!((eight.len(), read(&eight).orientation), (six.len(), Some(8)), "and changed in place");
        }
        assert_eq!(read(b"no note"), Notes::default());
        assert_eq!(read(b"II\x2A\0\xFF\xFF\xFF\xFF"), Notes::default(), "a table past the end");
    }

    #[test]
    fn a_jpeg_keeps_its_picture() {
        let mut jpg = Vec::new();
        image::RgbImage::from_fn(16, 8, |x, y| image::Rgb([x as u8 * 9, y as u8 * 9, 7])).write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        let turned = set_jpeg_orientation(&jpg, 6).unwrap();
        assert_eq!(image::load_from_memory(&turned).unwrap(), image::load_from_memory(&jpg).unwrap());
        // the note is taken out again: byte for byte the file it was
        let back = turned.windows(6).position(|w| w == b"Exif\0\0").unwrap() - 4;
        let mut same = turned.clone();
        same.drain(back..back + 2 + usize::from(u16::from_be_bytes([turned[back + 2], turned[back + 3]])));
        assert_eq!(same, jpg);
        assert_eq!(set_jpeg_orientation(&turned, 3).unwrap().len(), turned.len(), "one note, not two");
        assert!(set_jpeg_orientation(b"\x89PNG", 6).is_none());
        assert!(set_jpeg_orientation(&jpg[..20], 6).is_none(), "cut short");
    }
}
