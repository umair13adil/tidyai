//! User settings, stored as `settings.json` in the app data folder.

use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders the user added in TidyAI. The policy only allows paths inside these.
    pub folders: Vec<PathBuf>,
    /// The GGUF model file TidyAI runs, once one is chosen or downloaded.
    pub model_path: Option<PathBuf>,
    /// How long to keep the records Undo needs. Zero keeps them forever.
    pub history_days: u32,
    /// Off if the user wants the model to run on the processor only.
    pub use_gpu: bool,
    /// The folder that was open last, to start there again.
    pub last_folder: Option<PathBuf>,
    /// What the user chose the last time a new name was taken.
    pub skip_clashes: bool,
    /// How the user likes documents to be named. None until they choose.
    pub naming: Option<crate::naming::Style>,
    /// Which files come first in a folder. None until the user chooses.
    pub file_order: Option<crate::files::Order>,
    pub file_view: crate::files::View,
    /// Check picture folders for photos of people, to offer Memories.
    pub offer_memories: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            model_path: None,
            history_days: 90,
            use_gpu: true,
            last_folder: None,
            skip_clashes: false,
            naming: None,
            file_order: None,
            file_view: crate::files::View::default(),
            offer_memories: true,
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

    pub fn save(&self, file: &Path) -> io::Result<()> {
        write_json(self, file)
    }
}

pub fn write_json(value: &impl Serialize, file: &Path) -> io::Result<()> {
    write_file(&serde_json::to_vec_pretty(value)?, file)
}

/// Write to a temporary file first, so a crash never leaves half a file.
pub fn write_file(bytes: &[u8], file: &Path) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, file)
}

/// Early versions kept everything in the roaming profile on Windows. Move it, so
/// history, folders and downloaded models are kept. Does nothing elsewhere.
pub fn move_old_data(old: &Path, new: &Path) {
    if old == new || !old.is_dir() {
        return;
    }
    let _ = fs::create_dir_all(new);
    for name in ["settings.json", "journal", "models"] {
        let (from, to) = (old.join(name), new.join(name));
        if from.exists() && !to.exists() {
            let _ = fs::rename(from, to);
        }
    }
    let file = new.join("settings.json");
    let mut s = Settings::load(&file);
    let moved = s
        .model_path
        .as_deref()
        .and_then(|p| p.strip_prefix(old).ok())
        .map(|rest| new.join(rest))
        .filter(|p| p.is_file());
    if moved.is_some() {
        s.model_path = moved;
        let _ = s.save(&file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_old_data_once() {
        let base = std::env::temp_dir().join(format!("tidy-move-{}", std::process::id()));
        let (old, new) = (base.join("Roaming"), base.join("Local"));
        fs::create_dir_all(old.join("models")).unwrap();
        fs::create_dir_all(old.join("journal").join("run-1")).unwrap();
        fs::write(old.join("models").join("m.gguf"), b"GGUF").unwrap();
        let s = Settings {
            model_path: Some(old.join("models").join("m.gguf")),
            ..Settings::default()
        };
        s.save(&old.join("settings.json")).unwrap();
        move_old_data(&old, &new);
        move_old_data(&old, &new);
        let path = Settings::load(&new.join("settings.json")).model_path;
        let journal = new.join("journal").join("run-1").exists();
        let expected = new.join("models").join("m.gguf");
        let there = expected.is_file();
        fs::remove_dir_all(&base).unwrap();
        assert!(journal && there);
        assert_eq!(path, Some(expected));
    }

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
    }
}
