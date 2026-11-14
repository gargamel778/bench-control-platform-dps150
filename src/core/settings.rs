//! Persistent application settings.
//!
//! The settings layer is intentionally small and TOML-based so contributors can
//! evolve the schema without introducing a database or migration framework.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::types::{AppTab, UiMode};
use crate::devices::rigol::model::{
    MeasurementSlotConfig, default_measurement_slots, normalize_measurement_slots,
};
use crate::ui::card_layout::{CardLayouts, LayoutProfiles};

const SETTINGS_FILE_NAME: &str = "settings.toml";

fn default_rigol_waveform_rate_hz() -> u8 {
    4
}

fn default_fnirsi_timeout_ms() -> u64 {
    1000
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub rigol_host: String,
    pub rigol_port: u16,
    pub rigol_timeout_ms: u64,
    #[serde(default = "default_measurement_slots")]
    pub rigol_measurement_slots: Vec<MeasurementSlotConfig>,
    #[serde(default = "default_rigol_waveform_rate_hz")]
    pub rigol_waveform_rate_hz: u8,
    pub hanmatek_port: String,
    pub hanmatek_baud: u32,
    pub hanmatek_slave: u8,
    pub hanmatek_timeout_ms: u64,
    #[serde(default)]
    pub fnirsi_port: String,
    #[serde(default = "default_fnirsi_timeout_ms")]
    pub fnirsi_timeout_ms: u64,
    pub selected_tab: AppTab,
    pub export_dir: Option<PathBuf>,
    #[serde(default = "CardLayouts::factory_default")]
    pub card_layouts: CardLayouts,
    #[serde(default)]
    pub layout_profiles: LayoutProfiles,
    #[serde(default)]
    pub ui_mode: UiMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            rigol_host: String::new(),
            rigol_port: 5555,
            rigol_timeout_ms: 3000,
            rigol_measurement_slots: default_measurement_slots(),
            rigol_waveform_rate_hz: default_rigol_waveform_rate_hz(),
            hanmatek_port: String::new(),
            hanmatek_baud: 9_600,
            hanmatek_slave: 1,
            hanmatek_timeout_ms: 400,
            fnirsi_port: String::new(),
            fnirsi_timeout_ms: default_fnirsi_timeout_ms(),
            selected_tab: AppTab::Overview,
            export_dir: None,
            card_layouts: CardLayouts::factory_default(),
            layout_profiles: LayoutProfiles::default(),
            ui_mode: UiMode::default(),
        }
    }
}

impl AppSettings {
    pub fn normalized(mut self) -> Self {
        self.rigol_measurement_slots = normalize_measurement_slots(&self.rigol_measurement_slots);
        self
    }
}

/// The settings folder in the system's configuration directory.
const FOLDER: &str = "benchControlPlatform";

/// The settings folder of the project's old name, homeControlPlatform. Its
/// `settings.toml` is copied once into [`FOLDER`] and never written.
const OLD_FOLDER: &str = "homeControlPlatform";

#[cfg(not(test))]
pub fn settings_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join(FOLDER).join(SETTINGS_FILE_NAME))
}

/// The settings file of [`OLD_FOLDER`], which the first start copies.
#[cfg(not(test))]
pub fn old_settings_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join(OLD_FOLDER).join(SETTINGS_FILE_NAME))
}

#[cfg(not(test))]
fn config_dir() -> Result<PathBuf, String> {
    dirs::config_dir().ok_or_else(|| "app config directory is unavailable".to_string())
}

/// Test builds keep their settings in a directory of their own under the
/// system's temporary directory, one per test process, so no test can read or
/// overwrite the owner's settings file.
#[cfg(test)]
pub fn settings_path() -> Result<PathBuf, String> {
    Ok(std::env::temp_dir()
        .join(format!("{FOLDER}-test-{}", std::process::id()))
        .join(SETTINGS_FILE_NAME))
}

/// The old settings folder of a test build, under the system's temporary
/// directory like [`settings_path`].
#[cfg(test)]
pub fn old_settings_path() -> Result<PathBuf, String> {
    Ok(std::env::temp_dir()
        .join(format!("{OLD_FOLDER}-old-test-{}", std::process::id()))
        .join(SETTINGS_FILE_NAME))
}

/// Copies the settings file `old` to `new` when `new` does not exist and `old`
/// does; returns whether it copied. `old` is only read. The copy is written to
/// `settings.toml.tmp` next to `new` and then renamed, so `new` is either
/// complete or absent; on an error the temporary file is removed.
pub fn copy_settings_once(old: &Path, new: &Path) -> Result<bool, String> {
    if new.exists() || !old.exists() {
        return Ok(false);
    }
    let tmp_path = new.with_extension("toml.tmp");
    let copy = || -> std::io::Result<()> {
        if let Some(parent) = new.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(old, &tmp_path)?;
        std::fs::rename(&tmp_path, new)
    };
    match copy() {
        Ok(()) => Ok(true),
        Err(error) => {
            let _ = std::fs::remove_file(&tmp_path);
            Err(error.to_string())
        }
    }
}

pub fn load_settings() -> Result<AppSettings, String> {
    let path = settings_path()?;
    load_settings_from_path(&path)
}

/// Writes settings atomically by using a temporary file and rename step.
///
/// The extra replace logic helps on platforms where renaming over an existing
/// file may fail.
pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path()?;
    save_settings_to_path(&path, settings)
}

pub fn load_settings_from_path(path: &Path) -> Result<AppSettings, String> {
    if !path.exists() {
        return Ok(AppSettings::default().normalized());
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
    toml::from_str::<AppSettings>(contents)
        .map(|settings| settings.normalized())
        .map_err(|error| format!("failed to parse settings: {error}"))
}

pub fn serialize_settings(settings: &AppSettings) -> Result<String, String> {
    toml::to_string_pretty(settings)
        .map_err(|error| format!("failed to serialize settings: {error}"))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        AppSettings, copy_settings_once, deserialize_settings, old_settings_path,
        serialize_settings, settings_path,
    };
    use crate::core::types::{AppTab, UiMode};
    use crate::devices::rigol::model::{MeasurementKind, MeasurementSlotConfig};
    use crate::ui::card_layout::{CardLayouts, LayoutProfiles};

    /// A directory `<system temp>/bcp-test-<process id>-settings-<name>`, created empty (removed
    /// first if a crashed run left it), removed with its content on drop, also when the test
    /// fails. Built with `std` only, so that `core` does not depend on `ui`, not even in tests.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("bcp-test-{}-settings-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_old_settings_are_copied_when_the_new_folder_has_none() {
        let dir = TestDir::new("copied");
        let old = dir.path().join("old").join("settings.toml");
        let new = dir.path().join("new").join("settings.toml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "rigol_host = \"192.0.2.10\"\n").unwrap();

        assert_eq!(copy_settings_once(&old, &new), Ok(true));
        assert_eq!(
            std::fs::read_to_string(&new).unwrap(),
            "rigol_host = \"192.0.2.10\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(&old).unwrap(),
            "rigol_host = \"192.0.2.10\"\n"
        );
        let old_entries: Vec<_> = std::fs::read_dir(old.parent().unwrap()).unwrap().collect();
        assert_eq!(old_entries.len(), 1, "nothing was added to the old folder");
        assert!(!new.with_extension("toml.tmp").exists());
    }

    #[test]
    fn existing_new_settings_are_never_overwritten() {
        let dir = TestDir::new("overwritten");
        let old = dir.path().join("old").join("settings.toml");
        let new = dir.path().join("new").join("settings.toml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::write(&old, "a").unwrap();
        std::fs::write(&new, "b").unwrap();

        assert_eq!(copy_settings_once(&old, &new), Ok(false));
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "a");
    }

    #[test]
    fn nothing_is_copied_without_old_settings() {
        let dir = TestDir::new("without-old");
        let old = dir.path().join("old").join("settings.toml");
        let new = dir.path().join("new").join("settings.toml");

        assert_eq!(copy_settings_once(&old, &new), Ok(false));
        assert!(!new.exists());
        assert!(!new.parent().unwrap().exists());
    }

    #[test]
    fn a_failed_copy_leaves_both_folders_as_they_were() {
        let dir = TestDir::new("failed");
        let old = dir.path().join("old").join("settings.toml");
        let new = dir.path().join("new").join("settings.toml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "rigol_host = \"192.0.2.10\"\n").unwrap();
        std::fs::write(dir.path().join("new"), "x").unwrap();

        assert!(copy_settings_once(&old, &new).is_err());
        assert_eq!(
            std::fs::read_to_string(&old).unwrap(),
            "rigol_host = \"192.0.2.10\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("new")).unwrap(),
            "x"
        );
    }

    #[test]
    fn a_test_build_never_points_at_a_real_config_folder() {
        let temp = std::env::temp_dir();
        assert!(settings_path().unwrap().starts_with(&temp));
        assert!(old_settings_path().unwrap().starts_with(&temp));
    }

    #[test]
    fn settings_round_trip() {
        let settings = AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5555,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: vec![
                MeasurementSlotConfig {
                    channel: 1,
                    kind: MeasurementKind::Frequency,
                },
                MeasurementSlotConfig {
                    channel: 2,
                    kind: MeasurementKind::Vpp,
                },
                MeasurementSlotConfig {
                    channel: 3,
                    kind: MeasurementKind::DutyCycle,
                },
                MeasurementSlotConfig {
                    channel: 4,
                    kind: MeasurementKind::RiseTime,
                },
            ],
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-XXXX".to_string(),
            hanmatek_baud: 9_600,
            hanmatek_slave: 1,
            hanmatek_timeout_ms: 450,
            fnirsi_port: "/dev/cu.usbmodemXXXX".to_string(),
            fnirsi_timeout_ms: 800,
            selected_tab: AppTab::Fnirsi,
            export_dir: Some("/tmp".into()),
            card_layouts: CardLayouts::factory_default(),
            layout_profiles: LayoutProfiles::default(),
            ui_mode: UiMode::New,
        };

        let encoded = serialize_settings(&settings).unwrap();
        let decoded = deserialize_settings(&encoded).unwrap();

        assert_eq!(decoded, settings);
    }

    #[test]
    fn ui_mode_defaults_when_missing_and_round_trips() {
        let old_file = r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#;
        assert_eq!(
            deserialize_settings(old_file).unwrap().ui_mode,
            UiMode::default()
        );
        assert_eq!(UiMode::default(), UiMode::New);

        let mut settings = AppSettings::default();
        for mode in [UiMode::Classic, UiMode::New] {
            settings.ui_mode = mode;
            let text = serialize_settings(&settings).unwrap();
            assert_eq!(deserialize_settings(&text).unwrap().ui_mode, mode);
        }
        settings.ui_mode = UiMode::Classic;
        assert!(
            serialize_settings(&settings)
                .unwrap()
                .contains("ui_mode = \"Classic\"")
        );
    }

    #[test]
    fn ui_mode_reads_the_lowercase_spellings_of_the_start_option() {
        // `BCP_UI` takes `classic` and `new`; a hand-edited file may use them.
        let file = |ui_mode: &str| {
            format!(
                r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
ui_mode = "{ui_mode}"
"#
            )
        };
        let read = |ui_mode: &str| deserialize_settings(&file(ui_mode)).map(|s| s.ui_mode);

        assert_eq!(read("classic"), Ok(UiMode::Classic));
        assert_eq!(read("new"), Ok(UiMode::New));
        assert_eq!(read("Classic"), Ok(UiMode::Classic));
        assert_eq!(read("New"), Ok(UiMode::New));
    }

    #[test]
    fn settings_upgrade_missing_measurement_slots() {
        let decoded = deserialize_settings(
            r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#,
        )
        .unwrap();

        assert_eq!(decoded.rigol_measurement_slots.len(), 4);
        assert_eq!(
            decoded.rigol_measurement_slots[0].kind,
            MeasurementKind::Frequency
        );
    }

    #[test]
    fn settings_normalize_partial_measurement_slots() {
        let decoded = deserialize_settings(
            r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
rigol_measurement_slots = [
  { channel = 2, kind = "Vmax" },
  { channel = 7, kind = "Period" },
]
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#,
        )
        .unwrap();

        assert_eq!(decoded.rigol_measurement_slots.len(), 4);
        assert_eq!(decoded.rigol_measurement_slots[0].channel, 2);
        assert_eq!(
            decoded.rigol_measurement_slots[0].kind,
            MeasurementKind::Vmax
        );
        assert_eq!(decoded.rigol_measurement_slots[1].channel, 1);
        assert_eq!(
            decoded.rigol_measurement_slots[1].kind,
            MeasurementKind::Period
        );
    }

    #[test]
    fn settings_upgrade_missing_waveform_rate() {
        let decoded = deserialize_settings(
            r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Rigol"
"#,
        )
        .unwrap();

        assert_eq!(decoded.rigol_waveform_rate_hz, 4);
        assert_eq!(decoded.fnirsi_port, "");
        assert_eq!(decoded.fnirsi_timeout_ms, 1000);
    }
}
