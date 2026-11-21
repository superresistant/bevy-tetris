//! Persistence: one JSON file (`<config dir>/bevy_tetris/save.json`) holding
//! key bindings and solo records.
//!
//! Every write is a read-modify-write of the whole file followed by an atomic
//! rename, so several running instances (e.g. local versus) never corrupt it
//! and records merge with `max`/`min` instead of clobbering each other.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::game_config::KeyBindings;
use crate::score::Records;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct SaveData {
    pub key_bindings: KeyBindings,
    #[serde(flatten)]
    pub records: Records,
}

/// Location of the save file. `None` disables persistence (no home dir).
#[derive(Resource, Debug, Clone)]
pub struct SaveFile {
    path: Option<PathBuf>,
}

impl SaveFile {
    pub fn default_location() -> Self {
        let path = directories::ProjectDirs::from("", "", "bevy_tetris")
            .map(|dirs| dirs.config_dir().join("save.json"));
        Self { path }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: Some(path.into()) }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Missing file -> defaults. Unreadable file -> moved aside to
    /// `save.json.corrupt` (so it is never silently overwritten) and defaults.
    pub fn load(&self) -> SaveData {
        let Some(path) = &self.path else {
            return SaveData::default();
        };
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SaveData::default(),
            Err(e) => {
                warn!("cannot read save file {}: {e}", path.display());
                return SaveData::default();
            }
        };
        match serde_json::from_str(&text) {
            Ok(data) => data,
            Err(e) => {
                let aside = path.with_extension("json.corrupt");
                warn!("corrupt save file {} ({e}); moved to {}", path.display(), aside.display());
                let _ = std::fs::rename(path, &aside);
                SaveData::default()
            }
        }
    }

    /// Re-reads the file, applies `change`, writes it back atomically.
    pub fn update(&self, change: impl FnOnce(&mut SaveData)) {
        let Some(path) = &self.path else {
            return;
        };
        let mut data = self.load();
        change(&mut data);
        if let Err(e) = write_atomic(path, &data) {
            error!("failed to write save file {}: {e}", path.display());
        }
    }
}

fn write_atomic(path: &Path, data: &SaveData) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    let json = serde_json::to_string_pretty(data).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("bevy_tetris_save_test_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("save.json")
    }

    #[test]
    fn missing_file_loads_defaults() {
        let save = SaveFile::at(temp_file("missing"));
        assert_eq!(save.load(), SaveData::default());
    }

    #[test]
    fn update_roundtrips_and_merges() {
        let path = temp_file("roundtrip");
        let save = SaveFile::at(&path);
        save.update(|d| d.records.high_score = d.records.high_score.max(500));
        save.update(|d| d.records.high_score = d.records.high_score.max(300));
        save.update(|d| d.records.fastest_line_clear = Some(1.5));
        let data = save.load();
        assert_eq!(data.records.high_score, 500);
        assert_eq!(data.records.fastest_line_clear, Some(1.5));
        assert_eq!(data.key_bindings, KeyBindings::default());
    }

    #[test]
    fn partial_file_fills_missing_fields() {
        let path = temp_file("partial");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"high_score": 42}"#).unwrap();
        let data = SaveFile::at(&path).load();
        assert_eq!(data.records.high_score, 42);
        assert_eq!(data.key_bindings, KeyBindings::default());
    }

    #[test]
    fn corrupt_file_is_moved_aside_not_overwritten() {
        let path = temp_file("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{not json").unwrap();
        let save = SaveFile::at(&path);
        assert_eq!(save.load(), SaveData::default());
        let aside = path.with_extension("json.corrupt");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{not json");
        assert!(!path.exists());
    }
}
