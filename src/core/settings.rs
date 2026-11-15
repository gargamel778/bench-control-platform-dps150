//! Persistent application settings.
//!
//! The settings layer is intentionally small and TOML-based so contributors can
//! evolve the schema without introducing a database or migration framework.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use crate::devices::rigol::model::{
    MeasurementSlotConfig, default_measurement_slots, normalize_measurement_slots,
};

const SETTINGS_FILE_NAME: &str = "settings.toml";

fn default_rigol_waveform_rate_hz() -> u8 {
    4
}

fn default_fnirsi_timeout_ms() -> u64 {
    1000
}

fn default_selected_tab() -> String {
    "Rigol".to_string()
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
    /// The page that was open, by the name builds before the device list know
    /// (`Rigol`, `Overview`, `Hanmatek`, `Fnirsi`, `Fnb58`, `Logs`): such a build
    /// drops the whole file on any other value. The app maps it to a page.
    #[serde(default = "default_selected_tab")]
    pub selected_tab: String,
    /// The page that was open, by device id or `logs`; read before `selected_tab`. Not written
    /// before a page is opened.
    #[serde(default)]
    pub tab: Option<String>,
    /// The devices that get a tab, by id, in tab order (at most five); without it the starter
    /// list. The app reads it and writes it back as read; one that is not a list of strings is
    /// left out (`active_ids`), with a warning line from `left_out`.
    #[serde(default, deserialize_with = "active_ids")]
    pub active_devices: Option<Vec<String>>,
    pub export_dir: Option<PathBuf>,
    /// A table `[devices.<id>]` per supply, which its instrument reads and writes; the tables of
    /// other ids are kept as read. Not written while empty. An entry that is not a table is left
    /// out, and so is a `devices` that is not one (`device_tables`), with a warning line from
    /// `left_out`.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "device_tables"
    )]
    pub devices: BTreeMap<String, toml::Table>,
}

/// The ids of the value of `active_devices`: none unless it is a list of strings.
fn ids_of(value: &toml::Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    items
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

/// `active_devices` as the settings keep it; see [`ids_of`].
fn active_ids<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    Ok(ids_of(&toml::Value::deserialize(deserializer)?))
}

/// `devices` as the settings keep it: its entries that are tables; none unless it is a table.
fn device_tables<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, toml::Table>, D::Error> {
    let toml::Value::Table(devices) = toml::Value::deserialize(deserializer)? else {
        return Ok(BTreeMap::new());
    };
    let tables = devices.into_iter().filter_map(|(id, value)| match value {
        toml::Value::Table(table) => Some((id, table)),
        _ => None,
    });
    Ok(tables.collect())
}

/// A line for the Logs page for each value of the file `table` that the settings leave out for
/// its type ([`active_ids`], [`device_tables`]).
fn left_out(table: &toml::Table) -> Vec<String> {
    let line = |key: &str, what: &str| format!("{key} in settings.toml: left out, not {what}");
    let mut lines = Vec::new();
    if let Some(value) = table.get("active_devices")
        && ids_of(value).is_none()
    {
        lines.push(line("active_devices", "a list of device ids"));
    }
    match table.get("devices") {
        Some(toml::Value::Table(devices)) => {
            for (id, value) in devices {
                if !value.is_table() {
                    lines.push(line(&format!("devices.{id}"), "a table"));
                }
            }
        }
        Some(_) => lines.push(line("devices", "a table")),
        None => {}
    }
    lines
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
            selected_tab: default_selected_tab(),
            tab: None,
            active_devices: None,
            export_dir: None,
            devices: BTreeMap::new(),
        }
    }
}

impl AppSettings {
    pub fn normalized(mut self) -> Self {
        self.rigol_measurement_slots = normalize_measurement_slots(&self.rigol_measurement_slots);
        self
    }

    /// The value of the flat supply key `key` (`hanmatek_port`, `hanmatek_baud`,
    /// `hanmatek_slave`, `hanmatek_timeout_ms`, `fnirsi_port`, `fnirsi_timeout_ms`); `None` for
    /// any other key. A device entry maps its connection keys onto these (`Legacy::keys`).
    pub fn flat_value(&self, key: &str) -> Option<toml::Value> {
        let text = |text: &str| Some(toml::Value::String(text.to_string()));
        let number = |number: u64| i64::try_from(number).ok().map(toml::Value::Integer);
        match key {
            "hanmatek_port" => text(&self.hanmatek_port),
            "hanmatek_baud" => number(u64::from(self.hanmatek_baud)),
            "hanmatek_slave" => number(u64::from(self.hanmatek_slave)),
            "hanmatek_timeout_ms" => number(self.hanmatek_timeout_ms),
            "fnirsi_port" => text(&self.fnirsi_port),
            "fnirsi_timeout_ms" => number(self.fnirsi_timeout_ms),
            _ => None,
        }
    }

    /// Writes `value` into the flat supply key `key` (those of `flat_value`) if it fits the
    /// key's type; returns whether it did. Any other key or value leaves the settings as they are.
    pub fn set_flat_value(&mut self, key: &str, value: &toml::Value) -> bool {
        fn text(field: &mut String, value: &toml::Value) -> bool {
            let Some(text) = value.as_str() else {
                return false;
            };
            *field = text.to_string();
            true
        }
        fn number<N: TryFrom<i64>>(field: &mut N, value: &toml::Value) -> bool {
            let Some(number) = value
                .as_integer()
                .and_then(|number| N::try_from(number).ok())
            else {
                return false;
            };
            *field = number;
            true
        }
        match key {
            "hanmatek_port" => text(&mut self.hanmatek_port, value),
            "hanmatek_baud" => number(&mut self.hanmatek_baud, value),
            "hanmatek_slave" => number(&mut self.hanmatek_slave, value),
            "hanmatek_timeout_ms" => number(&mut self.hanmatek_timeout_ms, value),
            "fnirsi_port" => text(&mut self.fnirsi_port, value),
            "fnirsi_timeout_ms" => number(&mut self.fnirsi_timeout_ms, value),
            _ => false,
        }
    }
}

/// The settings folder in the system's configuration directory.
const FOLDER: &str = "benchControlPlatform";

/// The settings folder of the project's old name, homeControlPlatform. Its
/// `settings.toml` is never written; every start outside demo mode that finds
/// no `settings.toml` in [`FOLDER`] copies it there.
const OLD_FOLDER: &str = "homeControlPlatform";

#[cfg(not(test))]
pub fn settings_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join(FOLDER).join(SETTINGS_FILE_NAME))
}

/// The settings file of [`OLD_FOLDER`], which a start outside demo mode
/// copies when [`FOLDER`] has none.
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

/// The settings and the warnings of [`read_settings`].
pub fn load_settings() -> Result<(AppSettings, Vec<String>), String> {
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

pub fn load_settings_from_path(path: &Path) -> Result<(AppSettings, Vec<String>), String> {
    if !path.exists() {
        return Ok((AppSettings::default().normalized(), Vec::new()));
    }

    let contents = std::fs::read_to_string(path)
        .map_err(|error| format!("failed to read settings: {error}"))?;
    read_settings(&contents)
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

/// The settings of the file `contents` and a line for the Logs page for each value left out for
/// its type: an `active_devices` that is not a list of strings, a `devices` that is not a table
/// and each entry of `devices` that is not one. A value of the wrong type under any other
/// top-level key fails the whole file; inside a device table it loads.
pub fn read_settings(contents: &str) -> Result<(AppSettings, Vec<String>), String> {
    let settings = deserialize_settings(contents)?;
    // The text once more as a table, for the lines: the settings themselves come from the text,
    // as before, so that the errors keep their place in the file and a datetime in a device
    // table stays one.
    let table: toml::Table = contents
        .parse()
        .map_err(|error| format!("failed to parse settings: {error}"))?;
    Ok((settings, left_out(&table)))
}

/// The settings of the file `contents`, without the lines of [`read_settings`].
pub fn deserialize_settings(contents: &str) -> Result<AppSettings, String> {
    toml::from_str::<AppSettings>(contents)
        .map(|settings| settings.normalized())
        .map_err(|error| format!("failed to parse settings: {error}"))
}

pub fn serialize_settings(settings: &AppSettings) -> Result<String, String> {
    toml::to_string_pretty(settings)
        .map_err(|error| format!("failed to serialize settings: {error}"))
}

/// Test builds only: the settings type of a build of `20a0397`, from before the device list, to
/// load what this build writes. A verbatim copy of that commit's `AppSettings` and `AppTab`
/// (`git show 20a0397:src/core/settings.rs`, `.../types.rs`); only the names differ.
#[cfg(test)]
pub(crate) mod frozen {
    use std::path::PathBuf;

    use serde::{Deserialize, Serialize};

    use crate::devices::rigol::model::{MeasurementSlotConfig, default_measurement_slots};

    fn default_rigol_waveform_rate_hz() -> u8 {
        4
    }

    fn default_fnirsi_timeout_ms() -> u64 {
        1000
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SettingsAt20a0397 {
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
        pub selected_tab: TabAt20a0397,
        pub export_dir: Option<PathBuf>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub enum TabAt20a0397 {
        #[serde(alias = "Overview")]
        Rigol,
        Hanmatek,
        Fnirsi,
        Fnb58,
        Logs,
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        AppSettings, copy_settings_once, deserialize_settings, old_settings_path, read_settings,
        serialize_settings, settings_path,
    };
    use crate::devices::rigol::model::{MeasurementKind, MeasurementSlotConfig};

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
            selected_tab: "Fnirsi".to_string(),
            tab: Some("fnirsi-ips3608".to_string()),
            active_devices: Some(vec![
                "fnirsi-ips3608".to_string(),
                "rigol-dho924s".to_string(),
            ]),
            export_dir: Some("/tmp".into()),
            devices: [(
                "fnirsi-ips3608".to_string(),
                r#"port = "/dev/cu.usbmodemXXXX"
timeout_ms = 800"#
                    .parse()
                    .unwrap(),
            )]
            .into(),
        };

        let encoded = serialize_settings(&settings).unwrap();
        let decoded = deserialize_settings(&encoded).unwrap();

        assert_eq!(decoded, settings);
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

    #[test]
    fn every_old_name_of_selected_tab_loads_as_it_is_stored() {
        let file = |tab: &str| {
            format!(
                r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "{tab}"
"#
            )
        };
        // The names a build before the device list writes; the app turns each into its page
        // (`tab_from_settings`), `Overview` into the oscilloscope's.
        for name in ["Rigol", "Overview", "Hanmatek", "Fnirsi", "Fnb58", "Logs"] {
            let settings = deserialize_settings(&file(name)).unwrap();
            assert_eq!(settings.selected_tab, name);
        }
    }

    #[test]
    fn a_file_without_selected_tab_loads() {
        // A build of before needs the key; this one takes the default.
        let file = r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
"#;
        let settings = deserialize_settings(file).unwrap();
        assert_eq!(settings.rigol_host, "192.0.2.10");
        assert_eq!(settings.selected_tab, "Rigol");
    }

    #[test]
    fn a_settings_file_with_the_old_layout_keys_still_loads() {
        // Cut down from a file that `serialize_settings` wrote while the settings still had
        // the layout keys and `ui_mode`; the file loaded there.
        let file = r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 3000
hanmatek_port = ""
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 400
selected_tab = "Fnb58"
ui_mode = "Classic"

[card_layouts.rigol.cards.rigol_trigger]
x = 1060.0
y = 180.0
w = 360.0
h = 160.0
collapsed = false

[layout_profiles]
active = 0

[[layout_profiles.slots]]
name = "Profile 1"
"#;
        let settings = deserialize_settings(file).unwrap();
        assert_eq!(settings.rigol_host, "192.0.2.10");
        assert_eq!(settings.selected_tab, "Fnb58");
    }

    #[test]
    fn the_six_flat_supply_keys_are_read_and_written_by_name() {
        use toml::Value;
        let text = |text: &str| Value::String(text.to_string());
        let mut settings = AppSettings::default();
        let defaults = [
            ("hanmatek_port", text("")),
            ("hanmatek_baud", Value::Integer(9_600)),
            ("hanmatek_slave", Value::Integer(1)),
            ("hanmatek_timeout_ms", Value::Integer(400)),
            ("fnirsi_port", text("")),
            ("fnirsi_timeout_ms", Value::Integer(1_000)),
        ];
        for (key, value) in &defaults {
            assert_eq!(settings.flat_value(key).as_ref(), Some(value), "{key}");
        }
        assert_eq!(settings.flat_value("rigol_host"), None);
        assert_eq!(settings.flat_value("baud"), None);

        let changed = [
            ("hanmatek_port", text("/dev/cu.usbserial-77")),
            ("hanmatek_baud", Value::Integer(19_200)),
            ("hanmatek_slave", Value::Integer(247)),
            ("hanmatek_timeout_ms", Value::Integer(650)),
            ("fnirsi_port", text("/dev/cu.usbmodem99")),
            ("fnirsi_timeout_ms", Value::Integer(1_500)),
        ];
        for (key, value) in &changed {
            assert!(settings.set_flat_value(key, value), "{key}");
            assert_eq!(settings.flat_value(key).as_ref(), Some(value), "{key}");
        }
        let expected = AppSettings {
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 247,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            ..AppSettings::default()
        };
        assert_eq!(settings, expected);

        // A value that does not fit the key's type leaves it as it is, and so does another key.
        for (key, value) in [
            ("hanmatek_slave", Value::Integer(300)),
            ("hanmatek_baud", Value::Integer(-1)),
            ("hanmatek_baud", text("fast")),
            ("hanmatek_timeout_ms", Value::Integer(-650)),
            ("fnirsi_timeout_ms", Value::Float(1.5)),
            ("hanmatek_port", Value::Integer(5)),
            ("fnirsi_port", Value::Boolean(true)),
            ("rigol_host", text("192.0.2.10")),
            ("rigol_port", Value::Integer(5025)),
        ] {
            assert!(!settings.set_flat_value(key, &value), "{key} {value}");
        }
        assert_eq!(settings, expected);
    }

    #[test]
    fn a_file_written_now_has_every_key_an_older_build_needs() {
        // A build from between the rename and this task reads the same folder (design 7.5).
        let text = serialize_settings(&AppSettings::default()).unwrap();
        let table: toml::Table = text.parse().unwrap();
        for key in [
            "rigol_host",
            "rigol_port",
            "rigol_timeout_ms",
            "hanmatek_port",
            "hanmatek_baud",
            "hanmatek_slave",
            "hanmatek_timeout_ms",
            "selected_tab",
        ] {
            assert!(table.contains_key(key), "{key}");
        }
        let tab = table["selected_tab"].as_str().unwrap();
        assert!(
            ["Overview", "Rigol", "Hanmatek", "Fnirsi", "Fnb58", "Logs"].contains(&tab),
            "{tab}"
        );
    }

    #[test]
    fn the_frozen_copy_reads_selected_tab_as_a_build_of_20a0397() {
        use super::frozen::{SettingsAt20a0397, TabAt20a0397};
        let file = |tab: &str| {
            format!(
                "rigol_host = \"\"\nrigol_port = 5555\nrigol_timeout_ms = 3000\n\
                 hanmatek_port = \"\"\nhanmatek_baud = 9600\nhanmatek_slave = 1\n\
                 hanmatek_timeout_ms = 400\nselected_tab = \"{tab}\"\n"
            )
        };
        let load = |tab: &str| toml::from_str::<SettingsAt20a0397>(&file(tab));
        for (name, tab) in [
            ("Rigol", TabAt20a0397::Rigol),
            ("Overview", TabAt20a0397::Rigol),
            ("Hanmatek", TabAt20a0397::Hanmatek),
            ("Fnirsi", TabAt20a0397::Fnirsi),
            ("Fnb58", TabAt20a0397::Fnb58),
            ("Logs", TabAt20a0397::Logs),
        ] {
            assert_eq!(load(name).unwrap().selected_tab, tab, "{name}");
        }
        // Such a build drops the whole file on any other value.
        for name in ["fnirsi-ips3608", "logs", ""] {
            assert!(load(name).is_err(), "{name}");
        }
    }

    #[test]
    fn device_tables_come_after_the_flat_keys_and_none_is_written_without_one() {
        let text = serialize_settings(&AppSettings::default()).unwrap();
        assert!(!text.contains("devices"), "{text}");
        assert!(deserialize_settings(&text).unwrap().devices.is_empty());

        let mut settings = AppSettings::default();
        let table: toml::Table = "port = \"/dev/cu.x\"\nbaud = 9600\n".parse().unwrap();
        settings
            .devices
            .insert("hanmatek-hm310t".to_string(), table);
        let text = serialize_settings(&settings).unwrap();
        let header = text.find("\n[devices.hanmatek-hm310t]\n").expect(&text);
        assert!(text.find("hanmatek_port = ").unwrap() < header, "{text}");
        assert!(text.find("selected_tab = ").unwrap() < header, "{text}");
        assert_eq!(deserialize_settings(&text).unwrap(), settings);
    }

    /// The `active_devices` line of [`FLAT`].
    const ACTIVE: &str = r#"active_devices = ["fnirsi-ips3608", "rigol-dho924s"]"#;

    /// The flat keys of a file, each well-formed and none at its default.
    const FLAT: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5025
rigol_timeout_ms = 2800
rigol_measurement_slots = [
  { channel = 1, kind = "Frequency" },
  { channel = 2, kind = "Vpp" },
  { channel = 3, kind = "DutyCycle" },
  { channel = 4, kind = "RiseTime" },
]
rigol_waveform_rate_hz = 8
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
fnirsi_port = "/dev/cu.usbmodem99"
fnirsi_timeout_ms = 1500
selected_tab = "Fnirsi"
tab = "fnirsi-ips3608"
active_devices = ["fnirsi-ips3608", "rigol-dho924s"]
export_dir = "/tmp/exports"
"#;

    /// The device table of the file.
    const HM_TABLE: &str = r#"
[devices.hanmatek-hm310t]
port = "/dev/cu.usbserial-88"
baud = 38400
"#;

    /// The settings [`FLAT`] and [`HM_TABLE`] hold.
    fn of_the_file() -> AppSettings {
        let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
        AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: vec![
                slot(1, MeasurementKind::Frequency),
                slot(2, MeasurementKind::Vpp),
                slot(3, MeasurementKind::DutyCycle),
                slot(4, MeasurementKind::RiseTime),
            ],
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1500,
            selected_tab: "Fnirsi".to_string(),
            tab: Some("fnirsi-ips3608".to_string()),
            active_devices: Some(vec![
                "fnirsi-ips3608".to_string(),
                "rigol-dho924s".to_string(),
            ]),
            export_dir: Some("/tmp/exports".into()),
            devices: [(
                "hanmatek-hm310t".to_string(),
                "port = \"/dev/cu.usbserial-88\"\nbaud = 38400\n"
                    .parse()
                    .unwrap(),
            )]
            .into(),
        }
    }

    #[test]
    fn a_file_with_an_unlock_loads_in_a_build_of_today() {
        use super::frozen::{SettingsAt20a0397, TabAt20a0397};
        let unlock = "\n[devices.acme-ps3005]\nunlocked = \"profile 0123456789abcdef\"\n";
        let file = format!("{FLAT}{HM_TABLE}{unlock}");
        // This build reads the unlock into the supply's table and writes it back as it is.
        let (settings, warnings) = read_settings(&file).unwrap();
        assert_eq!(warnings, Vec::<String>::new());
        let table = &settings.devices["acme-ps3005"];
        let mark = table["unlocked"].as_str();
        assert_eq!(mark, Some("profile 0123456789abcdef"));
        let written = serialize_settings(&settings).unwrap();
        assert!(written.contains(unlock), "{written}");
        // A build of `20a0397` loads both files with the values of the flat keys.
        let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
        let expected = SettingsAt20a0397 {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: vec![
                slot(1, MeasurementKind::Frequency),
                slot(2, MeasurementKind::Vpp),
                slot(3, MeasurementKind::DutyCycle),
                slot(4, MeasurementKind::RiseTime),
            ],
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1500,
            selected_tab: TabAt20a0397::Fnirsi,
            export_dir: Some("/tmp/exports".into()),
        };
        for text in [file.as_str(), written.as_str()] {
            let old: SettingsAt20a0397 = toml::from_str(text).unwrap();
            assert_eq!(old, expected, "{text}");
        }
    }

    #[test]
    fn a_well_formed_file_loads_without_a_warning() {
        let file = format!("{FLAT}{HM_TABLE}");
        assert_eq!(read_settings(&file), Ok((of_the_file(), Vec::new())));
    }

    #[test]
    fn a_mistyped_active_devices_is_left_out_with_a_warning() {
        let warning = "active_devices in settings.toml: left out, not a list of device ids";
        for mistyped in [
            r#"active_devices = "fnirsi-ips3608""#,
            r#"active_devices = ["fnirsi-ips3608", 5]"#,
        ] {
            let file = format!("{FLAT}{HM_TABLE}").replace(ACTIVE, mistyped);
            assert!(file.contains(mistyped), "{file}");
            let (settings, warnings) = read_settings(&file).expect(mistyped);
            let expected = AppSettings {
                active_devices: None,
                ..of_the_file()
            };
            assert_eq!(settings, expected, "{mistyped}");
            assert_eq!(warnings, [warning], "{mistyped}");
            // A save does not write it back.
            let written = serialize_settings(&settings).unwrap();
            assert!(!written.contains("active_devices"), "{written}");
        }
    }

    #[test]
    fn a_device_entry_that_is_not_a_table_is_left_out_with_a_warning() {
        let file = format!("devices.fnirsi-ips3608 = 5\n{FLAT}{HM_TABLE}");
        let (settings, warnings) = read_settings(&file).unwrap();
        assert_eq!(settings, of_the_file());
        assert_eq!(
            warnings,
            ["devices.fnirsi-ips3608 in settings.toml: left out, not a table"]
        );
        // A save writes the HM310T's table alone.
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        let ids: Vec<&String> = written["devices"].as_table().unwrap().keys().collect();
        assert_eq!(ids, ["hanmatek-hm310t"]);
    }

    #[test]
    fn devices_that_is_not_a_table_is_left_out_with_a_warning() {
        let file = format!("devices = 5\n{FLAT}");
        let (settings, warnings) = read_settings(&file).unwrap();
        let expected = AppSettings {
            devices: Default::default(),
            ..of_the_file()
        };
        assert_eq!(settings, expected);
        assert_eq!(
            warnings,
            ["devices in settings.toml: left out, not a table"]
        );
        // A save writes no `devices`.
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        assert!(!written.contains_key("devices"), "{written}");
    }

    #[test]
    fn a_mistyped_value_of_any_other_key_still_fails_the_load() {
        let file = format!("{FLAT}{HM_TABLE}");
        for (key, mistyped) in [
            ("rigol_port = 5025", r#"rigol_port = "5025""#),
            ("hanmatek_slave = 7", "hanmatek_slave = 300"),
            (r#"tab = "fnirsi-ips3608""#, "tab = 5"),
        ] {
            let file = file.replace(key, mistyped);
            assert!(file.contains(mistyped), "{file}");
            let error = read_settings(&file).unwrap_err();
            assert!(error.starts_with("failed to parse settings: "), "{error}");
            // Also beside a mistyped `active_devices`.
            let file = file.replace(ACTIVE, "active_devices = 5");
            assert!(file.contains("active_devices = 5"), "{file}");
            assert!(read_settings(&file).is_err(), "{mistyped}");
        }
    }
}
