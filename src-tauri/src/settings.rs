//! User settings, stored as `settings.json` in the app data folder.

use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders the user added in Tidy. The policy only allows paths inside these.
    pub folders: Vec<PathBuf>,
    /// The GGUF model file Tidy runs, once one is chosen or downloaded.
    pub model_path: Option<PathBuf>,
    pub crash_reports: bool,
    pub history_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            model_path: None,
            crash_reports: false,
            history_days: 90,
        }
    }
}

impl Settings {
    pub fn load(file: &Path) -> Self {
        fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Write to a temporary file first, so a crash never leaves half a file.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults_missing_fields() {
        let dir = std::env::temp_dir().join(format!("tidy-settings-{}", std::process::id()));
        let file = dir.join("settings.json");
        let mut s = Settings::load(&file);
        assert_eq!(s.history_days, 90);
        s.folders.push(PathBuf::from("/tmp/x"));
        s.save(&file).unwrap();
        fs::write(&file, br#"{"folders":["/tmp/y"]}"#).unwrap();
        let loaded = Settings::load(&file);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded.folders, vec![PathBuf::from("/tmp/y")]);
        assert!(!loaded.crash_reports);
    }
}
