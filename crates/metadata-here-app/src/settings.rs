//! What the person chose last time, kept in a small JSON file in the user's config folder.
//!
//! A missing, unreadable or newer file never blocks the app: it starts with the defaults.

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Where cleaned copies go. Mirrors the clean dialog's three choices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Beside,
    Replace,
    Folder(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub output: Output,
    /// With "replace the original": first copy it to `name.original.ext`.
    pub keep_backup: bool,
    pub keep_color_profile: bool,
    pub keep_orientation: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { output: Output::Beside, keep_backup: true, keep_color_profile: false, keep_orientation: true }
    }
}

impl Settings {
    pub fn default_path() -> Option<PathBuf> {
        ProjectDirs::from("here", "metadata", "metadata.here").map(|dirs| dirs.config_dir().join("settings.json"))
    }

    /// Reads the file, or returns the defaults when it is missing or not understood.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).expect("settings serialize");
        // Written beside, then moved, so a crash never leaves half a file.
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, json)?;
        fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/settings.json");
        let chosen = Settings {
            output: Output::Folder(PathBuf::from("C:/clean")),
            keep_backup: false,
            keep_color_profile: true,
            keep_orientation: false,
        };
        chosen.save(&path).unwrap();
        assert_eq!(Settings::load(&path), chosen);
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(&dir.path().join("none.json")), Settings::default());
        let broken = dir.path().join("broken.json");
        fs::write(&broken, "{ not json").unwrap();
        assert_eq!(Settings::load(&broken), Settings::default());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        fs::write(&path, r#"{"keep_color_profile": true, "from_the_future": 1}"#).unwrap();
        let loaded = Settings::load(&path);
        assert!(loaded.keep_color_profile);
        assert_eq!(loaded.output, Output::Beside);
    }
}
