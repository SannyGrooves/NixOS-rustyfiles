//! Defaults that the system sets for every user (Linux): `rustyfiles/settings.toml` in the folders of `$XDG_CONFIG_DIRS`, or in
//! `/etc/xdg` when that is not set. A distribution uses it to choose another look without touching anybody's own file.
//!
//! The file has the form of the user's settings.toml and may name any setting. It is only read. A value in the user's own file wins,
//! and as long as such a file is there a save writes only what the user changed, so a later change of the system's file still reaches
//! every setting that the user left alone.

/// The texts of the system's files, the least important first.
#[cfg(target_os = "linux")]
pub fn texts() -> Vec<String> {
    texts_in(&std::env::var("XDG_CONFIG_DIRS").unwrap_or_default())
}

#[cfg(not(target_os = "linux"))]
pub fn texts() -> Vec<String> {
    Vec::new()
}

/// [`texts`] for a given `XDG_CONFIG_DIRS` (the most important folder comes first there).
#[cfg(target_os = "linux")]
fn texts_in(dirs: &str) -> Vec<String> {
    let dirs = if dirs.is_empty() { "/etc/xdg" } else { dirs };
    dirs.split(':')
        .rev()
        // (the specification has relative folders ignored)
        .filter(|d| d.starts_with('/'))
        .filter_map(|d| std::fs::read_to_string(std::path::Path::new(d).join("rustyfiles").join("settings.toml")).ok())
        .collect()
}

/// Before a save where the system has defaults and the user has no file yet: an empty file, so that the save puts only the user's
/// changes in it. Without a file the whole of the settings would be written (merge.rs), the system's values among them, and those
/// would then stay the user's for good.
pub fn start_user_file(path: &std::path::Path, baseline: &toml::Table, mine: &toml::Table) {
    if crate::merge::changes(baseline, mine).is_empty() {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // (`create_new`: a file that another process has just written stays as it is)
    let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(path);
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use crate::Settings;

    #[test]
    fn the_first_folder_wins_and_the_user_wins_over_both() {
        let root = std::env::temp_dir().join(format!("rf-system-defaults-{}", std::process::id()));
        for (dir, text) in [("a", "windows_file_explorer_theme = true\n"), ("b", "windows_file_explorer_theme = false\nrun_in_background = false\na_setting_of_another_version = 1\n")] {
            let dir = root.join(dir).join("rustyfiles");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("settings.toml"), text).unwrap();
        }
        let dirs = format!("{0}/a:{0}/b:{0}/missing:relative", root.display());
        let texts = super::texts_in(&dirs);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(texts.len(), 2);

        let shipped = Settings::with_defaults_from(&texts);
        assert!(shipped.windows_file_explorer_theme, "the first folder is the most important");
        assert!(!shipped.run_in_background);

        let user = Settings::parse_over(&shipped, "run_in_background = true\n").unwrap();
        assert!(user.run_in_background, "the user's own value");
        assert!(user.windows_file_explorer_theme, "what the user left alone");
    }

    #[test]
    fn a_broken_system_file_changes_nothing() {
        let s = Settings::with_defaults_from(&["not toml at all [".to_string()]);
        assert_eq!(toml::Table::try_from(&s).unwrap(), toml::Table::try_from(Settings::default()).unwrap());
    }

    #[test]
    fn a_first_save_holds_only_what_the_user_changed() {
        let dir = std::env::temp_dir().join(format!("rf-first-save-{}", std::process::id()));
        let file = dir.join("settings.toml");
        let shipped = Settings::with_defaults_from(&["windows_file_explorer_theme = true\n".to_string()]);
        let base = toml::Table::try_from(&shipped).unwrap();

        super::start_user_file(&file, &base, &base);
        assert!(!file.exists(), "nothing changed, nothing written");

        let mine = Settings { run_in_background: false, ..shipped };
        let mine = toml::Table::try_from(&mine).unwrap();
        super::start_user_file(&file, &base, &mine);
        crate::merge::save_with(&file, &base, &mine);
        let text = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(text.trim(), "run_in_background = false");
    }
}
