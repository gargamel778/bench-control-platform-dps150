use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::types::AppTab;

const SETTINGS_FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub rigol_host: String,
    pub rigol_port: u16,
    pub rigol_timeout_ms: u64,
    pub hanmatek_port: String,
    pub hanmatek_baud: u32,
    pub hanmatek_slave: u8,
    pub hanmatek_timeout_ms: u64,
    pub selected_tab: AppTab,
    pub export_dir: Option<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            rigol_host: String::new(),
            rigol_port: 5555,
            rigol_timeout_ms: 3000,
            hanmatek_port: String::new(),
            hanmatek_baud: 9_600,
            hanmatek_slave: 1,
            hanmatek_timeout_ms: 400,
            selected_tab: AppTab::Overview,
            export_dir: None,
        }
    }
}

pub fn settings_path() -> Result<PathBuf, String> {
    let Some(config_dir) = dirs::config_dir() else {
        return Err("app config directory is unavailable".to_string());
    };
    Ok(config_dir
        .join("homeControlPlatform")
        .join(SETTINGS_FILE_NAME))
}

pub fn load_settings() -> Result<AppSettings, String> {
    let path = settings_path()?;
    load_settings_from_path(&path)
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path()?;
    save_settings_to_path(&path, settings)
}

pub fn load_settings_from_path(path: &Path) -> Result<AppSettings, String> {
    if !path.exists() {
        return Ok(AppSettings::default());
    }

    let contents = std::fs::read_to_string(path)
        .map_err(|error| format!("failed to read settings: {error}"))?;
    deserialize_settings(&contents)
}

pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let contents = serialize_settings(settings)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create settings directory: {error}"))?;
    }

    let tmp_path = path.with_extension("toml.tmp");
    std::fs::write(&tmp_path, contents)
        .map_err(|error| format!("failed to write settings: {error}"))?;
    if let Err(error) = std::fs::rename(&tmp_path, path) {
        if path.exists() {
            std::fs::remove_file(path).map_err(|remove_error| {
                format!("failed to replace settings file: {remove_error}")
            })?;
            std::fs::rename(&tmp_path, path).map_err(|rename_error| {
                format!("failed to replace settings file: {rename_error}")
            })?;
        } else {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("failed to save settings: {error}"));
        }
    }

    Ok(())
}

pub fn deserialize_settings(contents: &str) -> Result<AppSettings, String> {
    toml::from_str(contents).map_err(|error| format!("failed to parse settings: {error}"))
}

pub fn serialize_settings(settings: &AppSettings) -> Result<String, String> {
    toml::to_string_pretty(settings)
        .map_err(|error| format!("failed to serialize settings: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{AppSettings, deserialize_settings, serialize_settings};
    use crate::core::types::AppTab;

    #[test]
    fn settings_round_trip() {
        let settings = AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5555,
            rigol_timeout_ms: 2800,
            hanmatek_port: "/dev/cu.usbserial-XXXX".to_string(),
            hanmatek_baud: 9_600,
            hanmatek_slave: 1,
            hanmatek_timeout_ms: 450,
            selected_tab: AppTab::Hanmatek,
            export_dir: Some("/tmp".into()),
        };

        let encoded = serialize_settings(&settings).unwrap();
        let decoded = deserialize_settings(&encoded).unwrap();

        assert_eq!(decoded, settings);
    }
}
