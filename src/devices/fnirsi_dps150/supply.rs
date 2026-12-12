//! The DPS-150 behind the supply contract: its `INFO`, `connect`, the contract on
//! `FnirsiDps150` itself, and the one conversion of its snapshot into `SupplyData`.

use std::io;
use std::time::Duration;

use crate::devices::fnirsi_dps150::driver::{
    BRIGHTNESS_MAX, Bounds, CURRENT_LIMIT, DeviceError, FnirsiDps150, LVP_LIMIT, OTP_LIMIT,
    POWER_LIMIT, VOLTAGE_LIMIT, VOLUME_MAX,
};
use crate::devices::fnirsi_dps150::model::{
    Identity, MemoryPreset, PRESET_COUNT, RegulationMode, Snapshot,
};
use crate::kinds::supply::{
    ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, Regulation,
    SettingKind, SettingSpec, SettingValue, SupplyData, SupplyDriver, SupplyError, SupplyField,
    SupplyInfo, Totals, Write, Written, recall_cut_short, recall_order,
};

const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
    FieldFormat {
        resolution,
        step,
        decimals,
    }
}

const fn row(label: &'static str) -> InfoRow {
    InfoRow { label, cut: false }
}

/// A text the supply reports: it may be cut and shows in full on hover.
const fn reported(label: &'static str) -> InfoRow {
    InfoRow { label, cut: true }
}

/// The value of a row whose reply did not come at connect.
const UNKNOWN: &str = "unknown";

/// The settings of the Settings section, in the order of `SupplyData::settings`: OTP and LVP in
/// the steps of FNIRSI's Windows app, the display's brightness, the beeper's volume, and energy
/// and charge metering. Their indices are `OTP` to `METERING`.
const SETTINGS: [SettingSpec; 5] = [
    SettingSpec {
        key: "otp",
        label: "OTP",
        kind: SettingKind::Number {
            unit: "\u{00B0}C",
            decimals: 0,
            step: 1.0,
            min: 0.0,
            max: OTP_LIMIT as f64,
        },
    },
    SettingSpec {
        key: "lvp",
        label: "LVP",
        kind: SettingKind::Number {
            unit: "V",
            decimals: 2,
            step: 0.01,
            min: 0.0,
            max: LVP_LIMIT as f64,
        },
    },
    SettingSpec {
        key: "brightness",
        label: "Brightness",
        kind: SettingKind::Level {
            max: BRIGHTNESS_MAX,
        },
    },
    SettingSpec {
        key: "volume",
        label: "Volume",
        kind: SettingKind::Level { max: VOLUME_MAX },
    },
    SettingSpec {
        key: "metering",
        label: "Metering",
        kind: SettingKind::Toggle,
    },
];
const OTP: usize = 0;
const LVP: usize = 1;
const BRIGHTNESS: usize = 2;
const VOLUME: usize = 3;
const METERING: usize = 4;

pub const INFO: SupplyInfo = SupplyInfo {
    limits: Limits {
        voltage: VOLTAGE_LIMIT as f64,
        current: CURRENT_LIMIT as f64,
        power: POWER_LIMIT as f64,
        ovp: Some(VOLTAGE_LIMIT as f64),
    },
    limits_reported: true,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.1, 1.0, 1),
    ],
    missing: &[],
    readout_decimals: [3, 3, 3],
    slots: PRESET_COUNT,
    has_regulation: true,
    has_totals: true,
    has_buzzer: false,
    has_trips: true,
    protection_rows: &[],
    // Three rows, so that the column holds them under the Settings section at the smallest
    // window; the header shows the model and the limits.
    device_rows: &[
        reported("Firmware"),
        row("Input voltage"),
        row("Temperature"),
    ],
    settings: &SETTINGS,
    connection: &[
        Param {
            key: "port",
            label: "Port",
            kind: ParamKind::Port,
            beside: false,
        },
        Param {
            key: "timeout_ms",
            label: "Timeout",
            kind: ParamKind::Number {
                default: 1_000,
                min: 200,
                max: 5_000,
                speed: 10.0,
                suffix: " ms",
            },
            beside: false,
        },
    ],
    // The Artery AT32 CDC bridge, which the IPS3608 and other devices share: Connect checks
    // the model.
    usb_ids: Some((0x2E3C, 0x5740)),
    // The hint shows while connected; whether the front panel locks meanwhile is not known.
    connection_hint: None,
    note: None,
};

impl From<DeviceError> for SupplyError {
    fn from(error: DeviceError) -> Self {
        Self(error.to_string())
    }
}

/// Opens the serial port and the PC session, as `FnirsiDps150::connect` does.
pub fn connect(values: &ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> {
    let timeout = values
        .number("timeout_ms")
        .ok_or_else(|| SupplyError("no value for timeout_ms".to_string()))?;
    let device = FnirsiDps150::connect(values.port.clone(), Duration::from_millis(timeout))?;
    Ok(Box::new(device))
}

/// A full read reads the state dump; a fast one takes what the supply pushed since and reads the
/// dump only after a write or when no reading came for a while (`FnirsiDps150::read_live`). A
/// fast read with nothing pushed since the read before repeats it (`FnirsiDps150::repeated`):
/// the worker polls every 0.5 s, and a DPS-150 at the bench pushed six readings in 4 s.
impl<P: io::Read + io::Write + Send> SupplyDriver for FnirsiDps150<P> {
    fn read(&mut self, depth: Depth) -> Result<SupplyData, SupplyError> {
        let snapshot = match depth {
            Depth::Fast => self.read_live()?,
            Depth::Full => self.read_snapshot()?,
        };
        Ok(supply_data(self.identity(), &snapshot))
    }

    fn repeats(&self) -> bool {
        self.repeated()
    }

    fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
        Ok(match write {
            Write::Output(on) => {
                self.set_output_enabled(on)?;
                Written::Done
            }
            Write::Set(field, value) => {
                let value = value as f32;
                let written = match field {
                    SupplyField::Voltage => self.set_voltage_setpoint(value)?,
                    SupplyField::Current => self.set_current_setpoint(value)?,
                    SupplyField::Ovp => self.set_ovp(value)?,
                    SupplyField::Ocp => self.set_ocp(value)?,
                    SupplyField::Opp => self.set_opp(value)?,
                };
                Written::Value(f64::from(written))
            }
            Write::Store {
                slot,
                voltage,
                current,
            } => {
                let preset = MemoryPreset {
                    voltage: voltage as f32,
                    current: current as f32,
                };
                self.set_preset(slot, &preset)?;
                Written::Done
            }
            Write::Recall(slot) => {
                // The presets and the present current setpoint come from a state dump; that
                // decides which of the two goes out first (`recall_order`).
                let snapshot = self.read_snapshot()?;
                let index = usize::from(slot);
                let preset = *snapshot
                    .presets
                    .get(index)
                    .ok_or(DeviceError::NoPreset { number: index + 1 })?;
                let present = f64::from(snapshot.current_setpoint);
                let [first, second] = recall_order(f64::from(preset.current), present);
                let set = |device: &mut Self, field| match field {
                    SupplyField::Voltage => device.set_voltage_setpoint(preset.voltage),
                    _ => device.set_current_setpoint(preset.current),
                };
                let written = set(self, first)?;
                let other = set(self, second).map_err(|error| {
                    recall_cut_short(slot, first, f64::from(written), &error.into())
                })?;
                let (voltage, current) = match first {
                    SupplyField::Voltage => (written, other),
                    _ => (other, written),
                };
                Written::Preset {
                    voltage: f64::from(voltage),
                    current: f64::from(current),
                }
            }
            Write::Buzzer(_) => {
                return Err(SupplyError(
                    "The DPS-150 has no buzzer the driver can switch".to_string(),
                ));
            }
            // None of them touches the output.
            Write::Setting { index, value } => match index {
                OTP => Written::Value(f64::from(self.set_otp(value as f32)?)),
                LVP => Written::Value(f64::from(self.set_lvp(value as f32)?)),
                BRIGHTNESS => {
                    let level = level(index, value)?;
                    Written::Value(f64::from(self.set_brightness(level)?))
                }
                VOLUME => {
                    let level = level(index, value)?;
                    Written::Value(f64::from(self.set_volume(level)?))
                }
                METERING => {
                    self.set_metering(on(index, value)?)?;
                    Written::Done
                }
                _ => return Err(SupplyError(format!("The DPS-150 has no setting {index}"))),
            },
        })
    }
}

/// `value` as the level of the setting `index`: a whole number from 0, at most 255; the driver
/// lowers it to the setting's maximum.
fn level(index: usize, value: f64) -> Result<u8, SupplyError> {
    if value.is_finite() && value >= 0.0 && value.fract() == 0.0 {
        Ok(value.min(f64::from(u8::MAX)) as u8)
    } else {
        let label = SETTINGS[index].label;
        Err(SupplyError(format!(
            "invalid {label} value {value}: expected a whole number from 0"
        )))
    }
}

/// `value` as the state of the toggle `index`: 1.0 on, 0.0 off.
fn on(index: usize, value: f64) -> Result<bool, SupplyError> {
    if value == 1.0 || value == 0.0 {
        Ok(value == 1.0)
    } else {
        let label = SETTINGS[index].label;
        Err(SupplyError(format!(
            "invalid {label} value {value}: expected 1 for on or 0 for off"
        )))
    }
}

/// What the driver writes at most to the setpoints, to OPP and to OVP, from the snapshot: the
/// rating, lowered to what the supply reports (`Bounds::of`). OVP goes up to its own maximum in
/// the dump's tail, not to the most voltage the supply gives now (its input less 0.2 V).
pub(crate) fn limits(snapshot: &Snapshot) -> Limits {
    let bounds = Bounds::of(snapshot);
    Limits {
        voltage: f64::from(bounds.voltage),
        current: f64::from(bounds.current),
        power: f64::from(bounds.opp),
        ovp: Some(f64::from(bounds.ovp)),
    }
}

/// The snapshot in the shape of the supply kind, with what the supply said of itself at connect.
pub(crate) fn supply_data(identity: &Identity, snapshot: &Snapshot) -> SupplyData {
    let trips = if snapshot.protection.is_ok() {
        Vec::new()
    } else {
        vec![snapshot.protection.to_string()]
    };
    let regulation = match snapshot.regulation {
        RegulationMode::ConstantVoltage => Regulation::Cv,
        RegulationMode::ConstantCurrent => Regulation::Cc,
        mode @ RegulationMode::Unknown(_) => Regulation::Unknown(mode.to_string()),
    };
    SupplyData {
        output_on: snapshot.output_enabled,
        voltage: f64::from(snapshot.voltage_output),
        current: f64::from(snapshot.current_output),
        power: f64::from(snapshot.power_output),
        values: [
            snapshot.voltage_setpoint,
            snapshot.current_setpoint,
            snapshot.ovp,
            snapshot.ocp,
            snapshot.opp,
        ]
        .map(f64::from),
        presets: snapshot
            .presets
            .iter()
            .map(|preset| (f64::from(preset.voltage), f64::from(preset.current)))
            .collect(),
        trips,
        regulation: Some(regulation),
        limits: limits(snapshot),
        totals: Some(Totals {
            energy_wh: f64::from(snapshot.energy_wh),
            charge_ah: f64::from(snapshot.charge_ah),
        }),
        buzzer: None,
        protection_values: Vec::new(),
        device_values: vec![
            versions(identity),
            format!("{:.2} V", snapshot.input_voltage),
            format!("{:.1} \u{00B0}C", snapshot.temperature),
        ],
        settings: settings(snapshot),
    }
}

/// The values of `SETTINGS` from the snapshot, OTP and LVP with the maxima of the dump's tail.
fn settings(snapshot: &Snapshot) -> Vec<SettingValue> {
    let maxima = snapshot.maxima;
    let value = |value: f32, max: Option<f32>| SettingValue {
        value: f64::from(value),
        max: max.map(f64::from),
    };
    let level = |level: u8| SettingValue {
        value: f64::from(level),
        max: None,
    };
    let on = if snapshot.metering_enabled { 1.0 } else { 0.0 };
    vec![
        value(snapshot.otp, maxima.otp),
        value(snapshot.lvp, maxima.lvp),
        level(snapshot.brightness),
        level(snapshot.volume),
        SettingValue {
            value: on,
            max: None,
        },
    ]
}

/// The firmware version with the hardware version after it, as the supply gave them at connect:
/// "V1.2, hardware V1.0"; "unknown" for a version without a reply.
fn versions(identity: &Identity) -> String {
    let firmware = identity.firmware.as_deref().unwrap_or(UNKNOWN);
    match &identity.hardware {
        Some(hardware) => format!("{firmware}, hardware {hardware}"),
        None => firmware.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{INFO, limits, supply_data};
    use crate::devices::fnirsi_dps150::demo;
    use crate::devices::fnirsi_dps150::fake::{fake_device, host_frames, snapshot};
    use crate::devices::fnirsi_dps150::model::{Identity, Maxima, Snapshot, dps150_dump_bytes};
    use crate::kinds::supply::{
        Depth, FieldFormat, InfoRow, Limits, MAX_SLOTS, Param, ParamKind, Regulation, SettingKind,
        SettingSpec, SettingValue, SupplyDriver, SupplyField, Write, Written,
    };
    use crate::ui::console::supply::{header, side};
    use crate::ui::console::testing::Bench;

    const ID: &str = "fnirsi-dps150";

    /// What the contract sends for a connect, a write, a recall and a store, each with the
    /// worker's read after it, and a disconnect, as the driver's frames are today (pasted from
    /// its first run and checked against the registers of `model.rs` and the codec of
    /// `src/protocol/fnirsi.rs`). A fast read sends nothing unless a write went out since the
    /// last dump.
    const DPS150_FRAMES: &[u8] = &[
        // Connect: the session, the model, the versions and the address, then the dump
        0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02, // open session
        0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF, // read model
        0xF1, 0xA1, 0xDF, 0x01, 0x00, 0xE0, // read hardware version
        0xF1, 0xA1, 0xE0, 0x01, 0x00, 0xE1, // read firmware version
        0xF1, 0xA1, 0xE1, 0x01, 0x00, 0xE2, // read address
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // A poll: nothing
        // SetVoltage(5.1), then a fast read, the dump after a write
        0xF1, 0xB1, 0xC1, 0x04, 0x33, 0x33, 0xA3, 0x40, 0x0E, // write voltage setpoint 5.1
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // RecallPreset(M3): the dump, set V and I, then the dump
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x10, 0x41, 0x16, // write voltage setpoint 9.0
        0xF1, 0xB1, 0xC2, 0x04, 0x00, 0x00, 0x00, 0x40, 0x06, // write current setpoint 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // SavePreset(M4, 12.0 V / 2.0 A), then the dump
        0xF1, 0xB1, 0xCB, 0x04, 0x00, 0x00, 0x40, 0x41, 0x50, // write M4 voltage 12.0
        0xF1, 0xB1, 0xCC, 0x04, 0x00, 0x00, 0x00, 0x40, 0x10, // write M4 current 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // Disconnect: dropping the driver closes the session
        0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01, // close session
    ];

    #[test]
    fn the_dps150_contract_sends_the_pinned_frames() {
        let (mut device, line) = fake_device();
        device.open_session().unwrap();
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);

        supply.read(Depth::Full).unwrap();
        supply.read(Depth::Fast).unwrap();
        supply.write(Write::Set(SupplyField::Voltage, 5.1)).unwrap();
        let data = supply.read(Depth::Fast).unwrap();
        assert_eq!(data.value(SupplyField::Voltage), f64::from(5.1_f32));
        let recalled = supply.write(Write::Recall(2)).unwrap();
        supply.read(Depth::Full).unwrap();
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        supply.write(store).unwrap();
        let data = supply.read(Depth::Full).unwrap();
        assert_eq!(data.presets[3], (12.0, 2.0));
        drop(supply);

        assert_eq!(line.written(), DPS150_FRAMES);
        // M3 of the fake.
        let preset = Written::Preset {
            voltage: 9.0,
            current: 2.0,
        };
        assert_eq!(recalled, preset);
    }

    #[test]
    fn writes_are_clamped_and_reported() {
        let (mut device, line) = fake_device();
        device.open_session().unwrap();
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);
        supply.read(Depth::Full).unwrap();
        // The fake reports 19.9 V and 5.1 A; maxima of 31 V, 5.2 A and 160 W, above the rating.
        let amps = f64::from(5.1_f32);
        for (field, asked, reported) in [
            (SupplyField::Voltage, 5.1, f64::from(5.1_f32)),
            (SupplyField::Voltage, 25.0, f64::from(19.9_f32)),
            (SupplyField::Current, 6.0, amps),
            (SupplyField::Ovp, 31.0, 30.0),
            (SupplyField::Ocp, 6.0, amps),
            (SupplyField::Opp, 400.0, 150.0),
            (SupplyField::Opp, 0.0, 0.0),
        ] {
            let write = supply.write(Write::Set(field, asked)).unwrap();
            assert_eq!(write, Written::Value(reported), "{field:?} {asked}");
            let data = supply.read(Depth::Fast).unwrap();
            assert_eq!(data.value(field), reported, "{field:?} {asked}");
        }

        // A value no supply takes is refused and changes nothing.
        let before = supply.read(Depth::Full).unwrap();
        let sent = line.written().len();
        for bad in [-0.1, -0.0, f64::NAN, f64::INFINITY] {
            assert!(supply.write(Write::Set(SupplyField::Voltage, bad)).is_err());
            for (voltage, current) in [(5.0, bad), (bad, 1.0)] {
                let store = Write::Store {
                    slot: 0,
                    voltage,
                    current,
                };
                assert!(supply.write(store).is_err(), "{voltage} V {current} A");
            }
        }
        let after = line.written().len();
        assert_eq!(after, sent);
        assert_eq!(supply.read(Depth::Full).unwrap(), before);

        // A preset is clamped as well; a slot the supply does not have is refused.
        let store = Write::Store {
            slot: 5,
            voltage: 35.0,
            current: 2.0,
        };
        assert_eq!(supply.write(store).unwrap(), Written::Done);
        let presets = supply.read(Depth::Full).unwrap().presets;
        assert_eq!(presets[5], (f64::from(19.9_f32), 2.0));
        let store = Write::Store {
            slot: 6,
            voltage: 1.0,
            current: 1.0,
        };
        assert!(supply.write(store).is_err());
        let error = supply.write(Write::Recall(6)).unwrap_err();
        assert_eq!(error.to_string(), "the DPS-150 has no preset M7");

        // No buzzer: an error, and nothing is sent.
        let sent = line.written().len();
        let error = supply.write(Write::Buzzer(true)).unwrap_err();
        assert_eq!(
            error.to_string(),
            "The DPS-150 has no buzzer the driver can switch"
        );
        let after = line.written().len();
        assert_eq!(after, sent);
    }

    /// A recall writes the voltage and the current setpoints from the preset, never the output;
    /// the current first when it lowers it.
    #[test]
    fn a_recall_sets_voltage_and_current_only() {
        for (present, first) in [(3.0, 0xC2), (1.0, 0xC1)] {
            let (device, line) = fake_device();
            {
                let mut supply = line.lock();
                supply.state.output_enabled = true;
                supply.state.current_setpoint = present;
            }
            let mut supply: Box<dyn SupplyDriver> = Box::new(device);
            let before = supply.read(Depth::Full).unwrap();
            line.lock().written.clear();

            let recalled = supply.write(Write::Recall(2)).unwrap();
            let preset = Written::Preset {
                voltage: 9.0,
                current: 2.0,
            };
            assert_eq!(recalled, preset, "{present} A before");
            let after = supply.read(Depth::Full).unwrap();
            assert_eq!(after.values[..2], [9.0, 2.0], "{present} A before");
            assert_eq!(after.values[2..], before.values[2..], "{present} A before");
            assert!(after.output_on, "{present} A before");
            assert_eq!(after.presets, before.presets);

            let writes: Vec<u8> = host_frames(&line.written())
                .into_iter()
                .filter(|(kind, _, _)| *kind == 0xB1)
                .map(|(_, register, _)| register)
                .collect();
            let second = if first == 0xC1 { 0xC2 } else { 0xC1 };
            assert_eq!(writes, [first, second], "{present} A before");
        }
    }

    #[test]
    fn the_limits_are_the_rating_lowered_by_what_the_supply_reports() {
        let mut reported = snapshot();
        let lowered = Limits {
            voltage: f64::from(19.9_f32),
            current: f64::from(5.1_f32),
            power: 150.0,
            ovp: Some(30.0),
        };
        assert_eq!(limits(&reported), lowered);
        reported.maxima = Maxima {
            opp: Some(120.0),
            ..reported.maxima
        };
        reported.max_current = 3.0;
        assert_eq!(limits(&reported).current, 3.0);
        assert_eq!(limits(&reported).power, 120.0);
        // OVP goes up to its own maximum in the tail, above the most voltage given now.
        reported.maxima.ovp = Some(25.0);
        assert_eq!(limits(&reported).ovp, Some(25.0));
        assert!(limits(&reported).voltage < 25.0);
        // Nothing reported, zero or not a number: the rating, `INFO.limits`.
        reported.max_voltage = 0.0;
        reported.max_current = f32::NAN;
        reported.maxima = Maxima::default();
        assert_eq!(limits(&reported), INFO.limits);
    }

    #[test]
    fn the_data_fits_the_info() {
        let demo = demo::demo();
        let identity = Identity {
            model: "DPS-150".to_string(),
            ..Identity::default()
        };
        for (what, data) in [
            ("connected", supply_data(&identity, &snapshot())),
            ("demo", demo.data),
            ("wide", demo.wide),
        ] {
            assert_eq!(data.presets.len(), INFO.slots, "{what}");
            let protection = data.protection_values.len();
            assert_eq!(protection, INFO.protection_rows.len(), "{what}");
            let device = data.device_values.len();
            assert_eq!(device, INFO.device_rows.len(), "{what}");
            assert_eq!(data.settings.len(), INFO.settings.len(), "{what}");
            assert_eq!(data.regulation.is_some(), INFO.has_regulation, "{what}");
            assert_eq!(data.totals.is_some(), INFO.has_totals, "{what}");
            assert_eq!(data.buzzer.is_some(), INFO.has_buzzer, "{what}");
            let limits = data.limits;
            assert!(limits.voltage <= INFO.limits.voltage, "{what}");
            assert!(limits.current <= INFO.limits.current, "{what}");
            assert!(limits.power <= INFO.limits.power, "{what}");
        }
        // A version the supply did not give reads "unknown"; the hardware's is left out then.
        let data = supply_data(&identity, &snapshot());
        assert_eq!(data.device_values[0], "unknown");
        let only_hardware = Identity {
            hardware: Some("V1.0".to_string()),
            ..identity.clone()
        };
        let data = supply_data(&only_hardware, &snapshot());
        assert_eq!(data.device_values[0], "unknown, hardware V1.0");
        let only_firmware = Identity {
            firmware: Some("V1.2".to_string()),
            ..identity
        };
        let data = supply_data(&only_firmware, &snapshot());
        assert_eq!(data.device_values[0], "V1.2");
    }

    /// The settings as the snapshot holds them: OTP and LVP with the maxima of the dump's tail,
    /// which the page takes as their maxima, brightness and volume as levels, metering as 1 or 0.
    #[test]
    fn the_settings_are_the_snapshots_with_the_maxima_of_the_dumps_tail() {
        let mut reported = snapshot();
        let value = |value, max| SettingValue { value, max };
        let expected = [
            value(80.0, Some(99.0)),
            value(4.5, Some(25.0)),
            value(10.0, None),
            value(5.0, None),
            value(0.0, None),
        ];
        let identity = Identity::default();
        assert_eq!(supply_data(&identity, &reported).settings, expected);

        // A dump without its tail has no maxima: the page keeps the rating's.
        reported.maxima = Maxima::default();
        reported.metering_enabled = true;
        let settings = supply_data(&identity, &reported).settings;
        assert_eq!((settings[0].max, settings[1].max), (None, None));
        assert_eq!(settings[4].value, 1.0);
        // The maximum the page allows: the lower of the setting's own and the one reported.
        let otp = INFO.settings[0].field_spec(Some(99.0)).unwrap();
        assert_eq!(
            (otp.min, otp.max, otp.step, otp.decimals),
            (0.0, 99.0, 1.0, 0)
        );
        let lvp = INFO.settings[1].field_spec(Some(31.0)).unwrap();
        assert_eq!((lvp.max, lvp.step, lvp.resolution), (30.0, 0.01, 0.01));
    }

    /// The settings of a dump read from a DPS-150 at the bench, and the maxima the page takes
    /// from its tail: OTP up to 99, LVP up to 30.
    #[test]
    fn the_settings_of_the_dump_captured_from_dps150() {
        let snapshot = Snapshot::from_dump(&dps150_dump_bytes()).unwrap();
        let data = supply_data(&Identity::default(), &snapshot);
        let value = |value, max| SettingValue { value, max };
        let expected = [
            value(80.0, Some(99.0)),
            value(5.0, Some(30.0)),
            value(10.0, None),
            value(10.0, None),
            value(0.0, None),
        ];
        assert_eq!(data.settings, expected);
        let specs: Vec<_> = (0..2)
            .map(|index| INFO.settings[index].field_spec(data.settings[index].max))
            .map(|spec| spec.map(|spec| spec.max))
            .collect();
        assert_eq!(specs, [Some(99.0), Some(30.0)]);
        // The setpoints go up to the most it gives now, its input less 0.2 V.
        let limits = data.limits;
        assert!((limits.voltage - 19.9604).abs() < 1e-4, "{limits:?}");
        assert_eq!((limits.current, limits.power), (f64::from(5.1_f32), 150.0));
    }

    /// Each setting goes to its own register, clamped as the driver clamps it, and is read back;
    /// none writes the output. An index the supply lacks and a value no setting takes are
    /// refused and send nothing.
    #[test]
    fn each_setting_writes_its_register_and_never_the_output() {
        let (mut device, line) = fake_device();
        device.open_session().unwrap();
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);
        supply.read(Depth::Full).unwrap();
        let setting = |index, value| Write::Setting { index, value };
        for (index, asked, written, register, read_back) in [
            (0, 70.0, Written::Value(70.0), 0xD4, 70.0),
            // Above the OTP maximum of 99 the fake's dump reports.
            (0, 120.0, Written::Value(99.0), 0xD4, 99.0),
            (
                1,
                4.5,
                Written::Value(f64::from(4.5_f32)),
                0xD5,
                f64::from(4.5_f32),
            ),
            (2, 8.0, Written::Value(8.0), 0xD6, 8.0),
            (3, 3.0, Written::Value(3.0), 0xD7, 3.0),
            (4, 1.0, Written::Done, 0xD8, 1.0),
            (4, 0.0, Written::Done, 0xD8, 0.0),
        ] {
            let what = format!("setting {index} at {asked}");
            line.lock().written.clear();
            assert_eq!(
                supply.write(setting(index, asked)).unwrap(),
                written,
                "{what}"
            );
            let frames = host_frames(&line.written());
            let writes: Vec<u8> = frames
                .iter()
                .filter(|(kind, _, _)| *kind == 0xB1)
                .map(|(_, register, _)| *register)
                .collect();
            assert_eq!(writes, [register], "{what}");
            let data = supply.read(Depth::Fast).unwrap();
            assert_eq!(data.settings[index].value, read_back, "{what}");
            assert!(!data.output_on, "{what}");
        }

        line.lock().written.clear();
        for (index, value, error) in [
            (5, 1.0, "The DPS-150 has no setting 5"),
            (
                2,
                2.5,
                "invalid Brightness value 2.5: expected a whole number from 0",
            ),
            (
                3,
                -1.0,
                "invalid Volume value -1: expected a whole number from 0",
            ),
            (
                4,
                0.5,
                "invalid Metering value 0.5: expected 1 for on or 0 for off",
            ),
            (
                0,
                f64::NAN,
                "invalid otp value NaN: expected a finite, non-negative number",
            ),
        ] {
            let refused = supply.write(setting(index, value)).unwrap_err();
            assert_eq!(refused.to_string(), error);
        }
        assert!(line.written().is_empty(), "{:02X?}", line.written());
    }

    #[test]
    fn the_info_holds_the_dps150s_values() {
        let limits = Limits {
            voltage: 30.0,
            current: f64::from(5.1_f32),
            power: 150.0,
            ovp: Some(30.0),
        };
        assert_eq!(INFO.limits, limits);
        let format = |resolution, step, decimals| FieldFormat {
            resolution,
            step,
            decimals,
        };
        assert_eq!(
            INFO.fields,
            [
                format(0.01, 0.1, 2),
                format(0.001, 0.01, 3),
                format(0.01, 0.1, 2),
                format(0.001, 0.01, 3),
                format(0.1, 1.0, 1),
            ]
        );
        assert_eq!(INFO.readout_decimals, [3, 3, 3]);
        assert_eq!((INFO.slots, MAX_SLOTS), (6, 6));
        let flags = (INFO.limits_reported, INFO.has_regulation, INFO.has_totals);
        assert_eq!(
            (flags, INFO.has_buzzer, INFO.has_trips),
            ((true, true, true), false, true)
        );
        assert!(INFO.missing.is_empty());
        assert!(INFO.protection_rows.is_empty());
        let row = |label, cut| InfoRow { label, cut };
        assert_eq!(
            INFO.device_rows,
            [
                row("Firmware", true),
                row("Input voltage", false),
                row("Temperature", false),
            ]
        );
        let number = |unit, decimals, step, max| SettingKind::Number {
            unit,
            decimals,
            step,
            min: 0.0,
            max,
        };
        let setting = |key, label, kind| SettingSpec { key, label, kind };
        assert_eq!(
            INFO.settings,
            [
                setting("otp", "OTP", number("\u{00B0}C", 0, 1.0, 100.0)),
                setting("lvp", "LVP", number("V", 2, 0.01, 30.0)),
                setting("brightness", "Brightness", SettingKind::Level { max: 15 }),
                setting("volume", "Volume", SettingKind::Level { max: 15 }),
                setting("metering", "Metering", SettingKind::Toggle),
            ]
        );
        let timeout = ParamKind::Number {
            default: 1_000,
            min: 200,
            max: 5_000,
            speed: 10.0,
            suffix: " ms",
        };
        let param = |key, label, kind| Param {
            key,
            label,
            kind,
            beside: false,
        };
        assert_eq!(
            INFO.connection,
            [
                param("port", "Port", ParamKind::Port),
                param("timeout_ms", "Timeout", timeout),
            ]
        );
        assert_eq!(INFO.usb_ids, Some((0x2E3C, 0x5740)));
        assert_eq!((INFO.connection_hint, INFO.note), (None, None));
    }

    /// The page draws the rows of the contract from the demo's data: the versions, the input
    /// voltage and the temperature under Device, no row under Protection but OVP, OCP and OPP,
    /// and OTP, LVP, the brightness, the volume and the metering in the Settings section; the
    /// header names the maker and the limits.
    #[test]
    fn the_page_shows_the_versions_input_and_temperature_under_device() {
        let bench = Bench::supply(ID, [1440.0, 900.0], &[]);
        let inst = bench.inst(ID);
        let data = inst.data.clone().expect("the demo's data");
        assert_eq!(data, demo::demo().data);
        assert!(side::protection_rows(inst).is_empty());
        let settings: Vec<_> = (0..INFO.settings.len())
            .map(|index| inst.setting_value(index))
            .collect();
        let expected = [80.0, 15.0, 10.0, 5.0, 1.0].map(Some);
        assert_eq!(settings, expected);
        let rows = side::device_rows(inst);
        let shown: Vec<(&str, String)> = rows
            .iter()
            .map(|row| (row.label, row.value.clone()))
            .collect();
        let expected = [
            ("Firmware", "V1.2, hardware V1.0"),
            ("Input voltage", "20.10 V"),
            ("Temperature", "28.6 \u{00B0}C"),
        ]
        .map(|(label, value)| (label, value.to_string()));
        assert_eq!(shown, expected);
        assert_eq!(header::model(inst).sub, "FNIRSI, 19.9 V / 5.1 A");
        assert_eq!(data.regulation, Some(Regulation::Cv));
    }
}
