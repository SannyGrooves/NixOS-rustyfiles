//! The desktop's own sounds, by their freedesktop names, from the sound theme that is installed (KDE's is Ocean). Played by
//! PipeWire's `pw-play`; without it or without a theme there is no sound, as on a Windows with an empty sound scheme.

use std::path::{Path, PathBuf};

/// The themes looked in, in order: KDE's, GNOME's, and the one every desktop falls back to.
const THEMES: &[&str] = &["ocean", "oxygen", "Yaru", "freedesktop"];

/// The file of the first of `names` that a theme under one of `roots` (a `sounds` folder) has.
fn find(roots: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    let files = names.iter().flat_map(|n| THEMES.iter().flat_map(move |t| ["oga", "ogg", "wav"].map(|e| format!("{t}/stereo/{n}.{e}"))));
    files.flat_map(|f| roots.iter().map(move |r| r.join(&f))).find(|p| p.is_file())
}

fn play(names: &'static [&'static str]) {
    if std::env::var_os("RUSTYFILES_MUTE").is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("rf-sound".into()).spawn(move || {
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        let roots: Vec<PathBuf> = dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join("sounds")).collect();
        let Some(file) = find(&roots, names) else { return };
        let quiet = std::process::Stdio::null;
        let _ = std::process::Command::new("pw-play").arg("--media-role=Notification").arg(file).stdin(quiet()).stdout(quiet()).stderr(quiet()).status();
    });
}

pub fn notify() {
    play(&["complete-copy", "complete", "dialog-information"]);
}

pub fn error() {
    play(&["dialog-error", "dialog-warning"]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_name_that_a_theme_has_is_taken() {
        let d = std::env::temp_dir().join(format!("rf-sounds-{}", std::process::id()));
        for f in ["ocean/stereo/dialog-error.oga", "freedesktop/stereo/complete.oga"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), b"").unwrap();
        }
        let roots = [PathBuf::from("/none"), d.clone()];
        assert_eq!(find(&roots, &["complete-copy", "complete"]), Some(d.join("freedesktop/stereo/complete.oga")));
        assert_eq!(find(&roots, &["dialog-error"]), Some(d.join("ocean/stereo/dialog-error.oga")));
        assert_eq!(find(&roots, &["bell"]), None);
        let _ = std::fs::remove_dir_all(d);
    }
}
