//! Load/save Settings as JSON under the config dir.

use crate::{CoreError, Result, Settings};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn settings_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

pub fn load_settings(config_dir: &Path) -> Result<Settings> {
    let path = settings_path(config_dir);
    if !path.exists() {
        return Ok(Settings::default());
    }
    let data = fs::read_to_string(&path).map_err(|e| CoreError::Other(e.to_string()))?;
    serde_json::from_str(&data).map_err(|e| CoreError::Other(e.to_string()))
}

pub fn save_settings(config_dir: &Path, settings: &Settings) -> Result<()> {
    fs::create_dir_all(config_dir).map_err(|e| CoreError::Other(e.to_string()))?;
    let path = settings_path(config_dir);
    let data =
        serde_json::to_string_pretty(settings).map_err(|e| CoreError::Other(e.to_string()))?;
    let temp = config_dir.join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| CoreError::Other(e.to_string()))?;
    let write = file
        .write_all(data.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = write.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|e| CoreError::Other(e.to_string()))
}
