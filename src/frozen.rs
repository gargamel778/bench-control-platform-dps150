//! Test only: the settings types of the earlier builds that must load what this build writes, and
//! the tests that load a written file into them. Each type is a verbatim copy of that build's
//! settings type with its helpers; only the names differ. A file this build saves keeps every key
//! such a build needs, with the values the instruments hold.

use crate::app::instrument::Instrument;
use crate::core::settings::{AppSettings, read_settings, serialize_settings};
use crate::devices::find;
use crate::devices::rigol::model::{
    MeasurementKind, MeasurementSlotConfig, default_measurement_slots,
};
use crate::devices::rigol::{self, demo};
use crate::ui::console::scope::instrument::{ScopeInstrument, ScopeSettings};
use crate::ui::console::supply::instrument::SupplyInstrument;
use crate::ui::console::testing::{HM, IPS};

pub(crate) use at_20a0397::{SettingsAt20a0397, TabAt20a0397};
pub(crate) use at_080::SettingsAt080;

/// The settings type of a build of 0.8.0: `AppSettings` of `42c3f75`
/// (`git show 42c3f75:src/core/settings.rs`), with its helpers. A build of 0.7.0 (`990a45b`)
/// has the same type, so it stands for that build too.
mod at_080 {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde::{Deserialize, Deserializer, Serialize};

    use crate::devices::rigol::model::{MeasurementSlotConfig, default_measurement_slots};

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
    pub struct SettingsAt080 {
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
    fn active_ids<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<String>>, D::Error> {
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
}

/// The settings type of a build of `20a0397` (0.6.0), from before the device list and its
/// tables: a verbatim copy of that commit's `AppSettings` and `AppTab`
/// (`git show 20a0397:src/core/settings.rs`, `.../types.rs`).
mod at_20a0397 {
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

/// What a build of 0.8.0 writes (its `serialize_settings`, `toml::to_string_pretty`) for
/// `settings_of_0_8_0()`: every key with a value other than its default, the supplies' tables
/// and no table of the scope.
pub(crate) const FILE_OF_0_8_0: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5025
rigol_timeout_ms = 2800
rigol_waveform_rate_hz = 8
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
fnirsi_port = "/dev/cu.usbmodem99"
fnirsi_timeout_ms = 1500
selected_tab = "Rigol"
tab = "rigol-dho924s"
active_devices = [
    "rigol-dho924s",
    "hanmatek-hm310t",
    "fnirsi-ips3608",
]
export_dir = "/tmp/bench-exports"

[[rigol_measurement_slots]]
channel = 2
kind = "Frequency"

[[rigol_measurement_slots]]
channel = 3
kind = "Vpp"

[[rigol_measurement_slots]]
channel = 4
kind = "DutyCycle"

[[rigol_measurement_slots]]
channel = 1
kind = "RiseTime"

[devices.fnirsi-ips3608]
port = "/dev/cu.usbmodem99"
timeout_ms = 1500

[devices.hanmatek-hm310t]
baud = 19200
port = "/dev/cu.usbserial-77"
slave = 7
timeout_ms = 650
"#;

/// The scope's table that a save of this build adds to [`FILE_OF_0_8_0`], with the scope's values
/// of that file: after its last line, as `rigol-dho924s` comes after the supplies' ids.
pub(crate) const SCOPE_TABLE_OF_0_8_0: &str = r#"
[devices.rigol-dho924s]
host = "192.0.2.10"
port = 5025
timeout_ms = 2800
waveform_rate_hz = 8

[[devices.rigol-dho924s.measurement_slots]]
channel = 2
kind = "Frequency"

[[devices.rigol-dho924s.measurement_slots]]
channel = 3
kind = "Vpp"

[[devices.rigol-dho924s.measurement_slots]]
channel = 4
kind = "DutyCycle"

[[devices.rigol-dho924s.measurement_slots]]
channel = 1
kind = "RiseTime"
"#;

/// The scope's measurement slots of [`FILE_OF_0_8_0`], none at its default.
pub(crate) fn slots_of_0_8_0() -> Vec<MeasurementSlotConfig> {
    let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
    vec![
        slot(2, MeasurementKind::Frequency),
        slot(3, MeasurementKind::Vpp),
        slot(4, MeasurementKind::DutyCycle),
        slot(1, MeasurementKind::RiseTime),
    ]
}

/// The values of [`FILE_OF_0_8_0`] in the type of 0.8.0.
pub(crate) fn settings_of_0_8_0() -> SettingsAt080 {
    let table = |text: &str| -> toml::Table { text.parse().unwrap() };
    let ips = table("port = \"/dev/cu.usbmodem99\"\ntimeout_ms = 1500\n");
    let hm = table("port = \"/dev/cu.usbserial-77\"\nbaud = 19200\nslave = 7\ntimeout_ms = 650\n");
    let ids = ["rigol-dho924s", HM, IPS].map(str::to_string);
    SettingsAt080 {
        rigol_host: "192.0.2.10".to_string(),
        rigol_port: 5025,
        rigol_timeout_ms: 2800,
        rigol_measurement_slots: slots_of_0_8_0(),
        rigol_waveform_rate_hz: 8,
        hanmatek_port: "/dev/cu.usbserial-77".to_string(),
        hanmatek_baud: 19_200,
        hanmatek_slave: 7,
        hanmatek_timeout_ms: 650,
        fnirsi_port: "/dev/cu.usbmodem99".to_string(),
        fnirsi_timeout_ms: 1_500,
        selected_tab: "Rigol".to_string(),
        tab: Some("rigol-dho924s".to_string()),
        active_devices: Some(ids.to_vec()),
        export_dir: Some("/tmp/bench-exports".into()),
        devices: [(IPS.to_string(), ips), (HM.to_string(), hm)].into(),
    }
}

/// Values of the scope that no file of these tests holds, as a user sets them on its page.
pub(crate) fn changed_scope_settings() -> ScopeSettings {
    ScopeSettings {
        host: "192.0.2.20".to_string(),
        port: 5026,
        timeout_ms: 2900,
        measurement_slots: demo::wide_measurement_slots(),
        waveform_rate_hz: 12,
    }
}

/// The slot list `slots` as the settings keep it.
fn slots_value(slots: &[MeasurementSlotConfig]) -> toml::Value {
    toml::Value::try_from(slots).unwrap()
}

#[test]
fn the_file_of_0_8_0_is_the_text_such_a_build_writes() {
    let written = toml::to_string_pretty(&settings_of_0_8_0()).unwrap();
    assert_eq!(written, FILE_OF_0_8_0);
    let loaded: SettingsAt080 = toml::from_str(FILE_OF_0_8_0).unwrap();
    assert_eq!(loaded, settings_of_0_8_0());
}

#[test]
fn the_frozen_copy_reads_selected_tab_as_a_build_of_20a0397() {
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

/// A save of this build: the file of 0.8.0 loaded, every active instrument with its values from
/// it, the scope's changed on its page, then each stores its values. The settings it holds and
/// the text it writes.
fn a_save_of_this_build() -> (AppSettings, String) {
    let (mut settings, warnings) = read_settings(FILE_OF_0_8_0).unwrap();
    assert_eq!(warnings, Vec::<String>::new());
    let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
    scope.load_settings(&settings);
    scope.settings = changed_scope_settings();
    let mut supplies = Vec::new();
    for id in [HM, IPS] {
        let mut supply = SupplyInstrument::new(find(id).unwrap(), None);
        supply.load_settings(&settings);
        supplies.push(supply);
    }
    scope.store_settings(&mut settings);
    for supply in &supplies {
        supply.store_settings(&mut settings);
    }
    let text = serialize_settings(&settings).unwrap();
    assert!(text.contains("\n[devices.rigol-dho924s]\n"), "{text}");
    (settings, text)
}

#[test]
fn a_file_the_new_build_writes_loads_in_a_build_of_0_8_0() {
    let (settings, text) = a_save_of_this_build();

    // A build of 0.8.0 loads it with the value of every field this build holds, the tables
    // included; each field named, so that a new one fails to build here.
    let old: SettingsAt080 = toml::from_str(&text).unwrap();
    let AppSettings {
        rigol_host,
        rigol_port,
        rigol_timeout_ms,
        rigol_measurement_slots,
        rigol_waveform_rate_hz,
        hanmatek_port,
        hanmatek_baud,
        hanmatek_slave,
        hanmatek_timeout_ms,
        fnirsi_port,
        fnirsi_timeout_ms,
        selected_tab,
        tab,
        active_devices,
        export_dir,
        devices,
    } = settings;
    let slots: Vec<MeasurementSlotConfig> = rigol_measurement_slots.unwrap().try_into().unwrap();
    let expected = SettingsAt080 {
        rigol_host,
        rigol_port,
        rigol_timeout_ms,
        rigol_measurement_slots: slots,
        rigol_waveform_rate_hz,
        hanmatek_port,
        hanmatek_baud,
        hanmatek_slave,
        hanmatek_timeout_ms,
        fnirsi_port,
        fnirsi_timeout_ms,
        selected_tab,
        tab,
        active_devices,
        export_dir,
        devices,
    };
    assert_eq!(old, expected);
    // The scope's values are those it holds, in the flat keys such a build reads.
    let changed = changed_scope_settings();
    let in_old = (
        old.rigol_host.as_str(),
        old.rigol_port,
        old.rigol_timeout_ms,
        &old.rigol_measurement_slots,
        old.rigol_waveform_rate_hz,
    );
    let held = (
        changed.host.as_str(),
        changed.port,
        changed.timeout_ms,
        &changed.measurement_slots,
        changed.waveform_rate_hz,
    );
    assert_eq!(in_old, held);
    // The supplies' too, as the file of 0.8.0 had them.
    let of_0_8_0 = settings_of_0_8_0();
    assert_eq!(old.devices[HM], of_0_8_0.devices[HM]);
    assert_eq!(old.devices[IPS], of_0_8_0.devices[IPS]);
    assert_eq!(old.hanmatek_port, of_0_8_0.hanmatek_port);
    assert_eq!(old.fnirsi_timeout_ms, of_0_8_0.fnirsi_timeout_ms);
}

#[test]
fn a_build_of_0_8_0_writes_back_the_file_of_this_build_as_it_is() {
    // A build of 0.8.0 loads the file this build writes and saves it unchanged: the scope's
    // table included, as the manual says.
    let (settings, text) = a_save_of_this_build();
    let old: SettingsAt080 = toml::from_str(&text).unwrap();
    let written = toml::to_string_pretty(&old).unwrap();
    assert_eq!(written, text);
    // This build reads it back as the settings it saved, without a warning.
    let (again, warnings) = read_settings(&written).unwrap();
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(again, settings);
}

/// The slot list of [`FLAT`].
const FLAT_SLOTS: &str = r#"rigol_measurement_slots = [
  { channel = 1, kind = "Frequency" },
  { channel = 2, kind = "Vpp" },
  { channel = 3, kind = "DutyCycle" },
  { channel = 4, kind = "RiseTime" },
]
"#;

/// The flat keys of a file, each well-formed and none at its default; its slot list is
/// [`FLAT_SLOTS`].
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

#[test]
fn a_file_the_new_build_writes_loads_in_a_build_of_20a0397() {
    let unlock = "\n[devices.acme-ps3005]\nunlocked = \"profile 0123456789abcdef\"\n";
    let file = format!("{FLAT}{HM_TABLE}{unlock}");
    assert!(file.contains(FLAT_SLOTS), "{file}");
    // This build reads the unlock into the supply's table and writes it back as it is; the
    // scope adds its table.
    let (mut settings, warnings) = read_settings(&file).unwrap();
    assert_eq!(warnings, Vec::<String>::new());
    let table = &settings.devices["acme-ps3005"];
    let mark = table["unlocked"].as_str();
    assert_eq!(mark, Some("profile 0123456789abcdef"));
    let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
    scope.load_settings(&settings);
    scope.store_settings(&mut settings);
    let written = serialize_settings(&settings).unwrap();
    assert!(written.contains(unlock), "{written}");
    assert!(written.contains("\n[devices.rigol-dho924s]\n"), "{written}");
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

    // The values the scope holds reach the flat keys such a build reads.
    scope.settings = changed_scope_settings();
    scope.store_settings(&mut settings);
    let written = serialize_settings(&settings).unwrap();
    let old: SettingsAt20a0397 = toml::from_str(&written).unwrap();
    let changed = changed_scope_settings();
    let expected = SettingsAt20a0397 {
        rigol_host: changed.host,
        rigol_port: changed.port,
        rigol_timeout_ms: changed.timeout_ms,
        rigol_measurement_slots: changed.measurement_slots,
        rigol_waveform_rate_hz: changed.waveform_rate_hz,
        ..expected
    };
    assert_eq!(old, expected);
}

#[test]
fn a_mistyped_slot_list_loads_now_and_the_next_save_repairs_it() {
    let file = format!("{FLAT}{HM_TABLE}").replace(FLAT_SLOTS, "rigol_measurement_slots = 5\n");
    assert!(file.contains("rigol_measurement_slots = 5\n"), "{file}");
    // A build of 0.8.0 drops the whole file for it, and so did this one before the scope's table.
    assert!(toml::from_str::<SettingsAt080>(&file).is_err());
    // Now the file loads, the value kept as read.
    let (mut settings, warnings) = read_settings(&file).unwrap();
    assert_eq!(warnings, Vec::<String>::new());
    assert_eq!(
        settings.rigol_measurement_slots,
        Some(toml::Value::Integer(5))
    );
    // The scope takes the next value, here the default slots (no table), and the others from
    // their flat keys.
    let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
    scope.load_settings(&settings);
    let expected = ScopeSettings {
        host: "192.0.2.10".to_string(),
        port: 5025,
        timeout_ms: 2800,
        measurement_slots: default_measurement_slots(),
        waveform_rate_hz: 8,
    };
    assert_eq!(scope.settings, expected);
    // The next save writes its slots into the flat key, and a build of 0.8.0 loads the file again.
    scope.store_settings(&mut settings);
    let slots = slots_value(&default_measurement_slots());
    assert_eq!(settings.rigol_measurement_slots, Some(slots));
    let written = serialize_settings(&settings).unwrap();
    let old: SettingsAt080 = toml::from_str(&written).unwrap();
    assert_eq!(old.rigol_measurement_slots, default_measurement_slots());
    assert_eq!(old.rigol_host, "192.0.2.10");
    assert_eq!(old.hanmatek_port, "/dev/cu.usbserial-77");
}
