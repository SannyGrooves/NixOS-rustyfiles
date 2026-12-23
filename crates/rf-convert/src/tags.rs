//! What a sound file says about itself (its tags and the numbers of its stream), for the details columns on Linux.

use std::path::Path;
use std::time::Duration;

/// The tags of a sound file. A field is `None` when the file does not carry it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioTags {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub genre: Option<String>,
    pub comment: Option<String>,
    pub track: Option<u32>,
    pub year: Option<u32>,
    pub duration: Option<Duration>,
    /// Of the sound, in kbit/s.
    pub bitrate_kbps: Option<u32>,
}

/// Reads the tags of `path`; `None` when it is no sound file that is known here.
pub fn read(path: &Path) -> Option<AudioTags> {
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::{Accessor, ItemKey};
    let file = lofty::read_from_path(path).ok()?;
    let p = file.properties();
    let mut out = AudioTags {
        duration: Some(p.duration()).filter(|d| !d.is_zero()),
        bitrate_kbps: p.audio_bitrate().or(p.overall_bitrate()).filter(|b| *b > 0),
        ..Default::default()
    };
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        let text = |t: Option<std::borrow::Cow<'_, str>>| t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        out.artist = text(tag.artist());
        out.album = text(tag.album());
        out.title = text(tag.title());
        out.genre = text(tag.genre());
        out.comment = text(tag.comment());
        out.track = tag.track();
        // ("2026", "2026-12-23": the year is the first four figures, whichever of the two notes holds it)
        out.year = [ItemKey::Year, ItemKey::RecordingDate, ItemKey::ReleaseDate].into_iter().find_map(|k| tag.get_string(k)?.get(..4)?.parse().ok());
    }
    Some(out)
}
