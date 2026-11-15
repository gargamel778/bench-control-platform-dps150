//! The HM310T behind the supply contract: its `INFO`, `connect` and
//! `Hm310tSupply`, and the one conversion of its snapshot into `SupplyData`.

use std::time::Duration;

use crate::devices::hanmatek::driver::{CURRENT_LIMIT, DeviceError, HanmatekHm310t, VOLTAGE_LIMIT};
use crate::devices::hanmatek::model::{HanmatekSnapshot, MemoryPreset, PRESET_COUNT};
use crate::kinds::supply::{
    ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, SupplyData,
    SupplyDriver, SupplyError, SupplyField, SupplyInfo, Write, Written,
};
use crate::transport::serial::Transport;

const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
    FieldFormat {
        resolution,
        step,
        decimals,
    }
}

const fn number(default: u64, min: u64, max: u64, speed: f64, suffix: &'static str) -> ParamKind {
    ParamKind::Number {
        default,
        min,
        max,
        speed,
        suffix,
    }
}

pub const INFO: SupplyInfo = SupplyInfo {
    limits: Limits {
        voltage: VOLTAGE_LIMIT as f64,
        current: CURRENT_LIMIT as f64,
        power: (VOLTAGE_LIMIT * CURRENT_LIMIT) as f64,
    },
    limits_reported: false,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.01, 0.1, 2),
        format(0.01, 0.01, 2),
        format(0.01, 1.0, 2),
    ],
    missing: &[],
    readout_decimals: [2, 3, 3],
    slots: PRESET_COUNT,
    has_regulation: false,
    has_totals: false,
    has_buzzer: true,
    has_trips: true,
    protection_rows: &[],
    device_rows: &[
        InfoRow {
            label: "Model",
            cut: false,
        },
        InfoRow {
            label: "Comm address",
            cut: false,
        },
    ],
    connection: &[
        Param {
            key: "port",
            label: "Port",
            kind: ParamKind::Port,
            beside: false,
        },
        Param {
            key: "baud",
            label: "Baud",
            kind: number(9_600, 1_200, 115_200, 1.0, ""),
            beside: false,
        },
        Param {
            key: "slave",
            label: "Slave",
            kind: number(1, 1, 247, 1.0, ""),
            beside: true,
        },
        Param {
            key: "timeout_ms",
            label: "Timeout",
            kind: number(400, 100, 5_000, 10.0, " ms"),
            beside: false,
        },
    ],
    usb_ids: None,
    connection_hint: None,
    note: Some("HM310T: OPP and protection decoding are provisional"),
};

impl From<DeviceError> for SupplyError {
    fn from(error: DeviceError) -> Self {
        Self(error.to_string())
    }
}

/// Opens the serial port and reads the output register, as
/// `HanmatekHm310t::connect` does.
pub fn connect(values: &ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> {
    let baud = connection_number(values, "baud")?;
    let slave = connection_number(values, "slave")?;
    let timeout = Duration::from_millis(connection_number(values, "timeout_ms")?);
    let device = HanmatekHm310t::connect(values.port.clone(), baud, slave, timeout)?;
    Ok(Box::new(Hm310tSupply::new(device)))
}

/// The number `key` of `values` as an `N`; an error if it is missing or does not fit.
fn connection_number<N: TryFrom<u64>>(
    values: &ConnectionValues,
    key: &str,
) -> Result<N, SupplyError> {
    let value = values
        .number(key)
        .ok_or_else(|| SupplyError(format!("no value for {key}")))?;
    N::try_from(value).map_err(|_| SupplyError(format!("{key} {value} is out of range")))
}

/// The HM310T's driver and what a full read caches: model, buzzer and presets, which change only
/// on a write. A fast read uses the cache; a failed full read keeps the old one.
pub struct Hm310tSupply<T: Transport> {
    device: HanmatekHm310t<T>,
    cache: Option<Cache>,
}

#[derive(Debug, Clone)]
struct Cache {
    model_id: u16,
    buzzer_enabled: Option<bool>,
    presets: [MemoryPreset; PRESET_COUNT],
}

impl<T: Transport> Hm310tSupply<T> {
    /// Over a driver that is already connected.
    pub fn new(device: HanmatekHm310t<T>) -> Self {
        Self {
            device,
            cache: None,
        }
    }

    /// A fast read without a cache reads fully.
    fn snapshot(&mut self, depth: Depth) -> Result<HanmatekSnapshot, DeviceError> {
        let device = &mut self.device;
        let cache = match (depth, &self.cache) {
            (Depth::Fast, Some(cache)) => cache.clone(),
            _ => Cache {
                model_id: device.get_model()?,
                buzzer_enabled: device.try_get_buzzer(),
                presets: device.get_all_presets()?,
            },
        };
        let snapshot = HanmatekSnapshot {
            output_enabled: device.is_output_enabled()?,
            voltage_setpoint: device.get_voltage_setpoint()?,
            current_setpoint: device.get_current_setpoint()?,
            voltage_display: device.get_voltage_display()?,
            current_display: device.get_current_display()?,
            power_display: device.get_power_display()?,
            protection_status: device.get_protection_status()?,
            communication_address: device.get_comm_address()?,
            ovp: device.get_ovp()?,
            ocp: device.get_ocp()?,
            opp: device.get_opp()?,
            model_id: cache.model_id,
            buzzer_enabled: cache.buzzer_enabled,
            presets: cache.presets,
        };
        self.cache = Some(cache);
        Ok(snapshot)
    }
}

impl<T: Transport + Send> SupplyDriver for Hm310tSupply<T> {
    fn read(&mut self, depth: Depth) -> Result<SupplyData, SupplyError> {
        Ok(supply_data(&self.snapshot(depth)?))
    }

    fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
        let device = &mut self.device;
        Ok(match write {
            Write::Output(on) => {
                device.set_output_enabled(on)?;
                Written::Done
            }
            Write::Set(field, value) => {
                let value = value as f32;
                match field {
                    SupplyField::Voltage => {
                        device.set_voltage_setpoint(value)?;
                    }
                    SupplyField::Current => {
                        device.set_current_setpoint(value)?;
                    }
                    SupplyField::Ovp => {
                        device.set_ovp(value)?;
                    }
                    SupplyField::Ocp => {
                        device.set_ocp(value)?;
                    }
                    SupplyField::Opp => device.set_opp(value)?,
                }
                // The driver clamps to the limits of `INFO`, which are its own.
                let max = INFO.field_spec(field, INFO.limits).max;
                Written::Value(f64::from(value).min(max))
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
                device.set_preset(slot, &preset)?;
                Written::Done
            }
            Write::Recall(slot) => {
                let preset = device.get_preset(slot)?;
                device.set_voltage_setpoint(preset.voltage)?;
                device.set_current_setpoint(preset.current)?;
                Written::Preset {
                    voltage: f64::from(preset.voltage),
                    current: f64::from(preset.current),
                }
            }
            Write::Buzzer(on) => {
                device.set_buzzer(on)?;
                Written::Done
            }
        })
    }
}

/// The snapshot in the shape of the supply kind.
pub(crate) fn supply_data(snapshot: &HanmatekSnapshot) -> SupplyData {
    SupplyData {
        output_on: snapshot.output_enabled,
        voltage: f64::from(snapshot.voltage_display),
        current: f64::from(snapshot.current_display),
        power: f64::from(snapshot.power_display),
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
        trips: snapshot
            .protection_status
            .active_labels()
            .into_iter()
            .map(str::to_string)
            .collect(),
        regulation: None,
        limits: INFO.limits,
        totals: None,
        buzzer: snapshot.buzzer_enabled,
        protection_values: Vec::new(),
        device_values: vec![
            snapshot.model_id.to_string(),
            snapshot.communication_address.to_string(),
        ],
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::devices::hanmatek::driver::HanmatekHm310t;
    use crate::devices::hanmatek::model::MemoryPreset;
    use crate::protocol::modbus::FakeModbusDevice;

    type Device = HanmatekHm310t<FakeModbusDevice>;

    /// Today's demo snapshot (`snapshot` in `src/devices/hanmatek/demo.rs`) as the
    /// contents of the HM310T's registers (`driver.rs`).
    pub(crate) const DEMO_REGISTERS: &[(u16, u16)] = &[
        (0x0001, 1),    // output on
        (0x0002, 0),    // protection status OK
        (0x0003, 3010), // model
        (0x0010, 1200), // voltage display 12.00 V
        (0x0011, 482),  // current display 0.482 A
        (0x0012, 0),    // power display, high word
        (0x0013, 5784), // power display, low word: 5.784 W
        (0x0020, 1300), // OVP 13.00 V
        (0x0021, 250),  // OCP 2.50 A
        (0x0022, 0),    // OPP, high word
        (0x0023, 6000), // OPP, low word: 60.00 W
        (0x0030, 1200), // voltage setpoint 12.00 V
        (0x0031, 2000), // current setpoint 2.000 A
        (0x1000, 330),  // M1 3.30 V
        (0x1001, 1000), // M1 1.000 A
        (0x1010, 500),  // M2 5.00 V
        (0x1011, 2000), // M2 2.000 A
        (0x1020, 900),  // M3 9.00 V
        (0x1021, 1000), // M3 1.000 A
        (0x1030, 1200), // M4 12.00 V
        (0x1031, 2000), // M4 2.000 A
        (0x1040, 1500), // M5 15.00 V
        (0x1041, 1500), // M5 1.500 A
        (0x1050, 2400), // M6 24.00 V
        (0x1051, 1000), // M6 1.000 A
        (0x8804, 1),    // buzzer on
        (0x9999, 1),    // communication address
    ];

    /// The requests of `hm310t_requests_are_pinned`, as today's driver sends them
    /// (pasted from its first run, checked against the register map of `driver.rs`).
    pub(crate) const HM310T_REQUESTS: &[&[u8]] = &[
        // Connect: the probe of `HanmatekHm310t::connect`
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        // The full read: model, buzzer, M1 to M6, then the snapshot
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // One poll: the snapshot
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetVoltage(12.1), then the snapshot
        &[0x01, 0x06, 0x00, 0x30, 0x04, 0xBA, 0x0A, 0xB6], // write voltage setpoint = 1210
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetOpp(61.0): high word, low word, then the snapshot
        &[0x01, 0x06, 0x00, 0x22, 0x00, 0x00, 0x29, 0xC0], // write OPP high word = 0
        &[0x01, 0x06, 0x00, 0x23, 0x17, 0xD4, 0x77, 0xAF], // write OPP low word = 6100
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SavePreset(M4, 12.0 V / 2.0 A), then the full read
        &[0x01, 0x06, 0x10, 0x30, 0x04, 0xB0, 0x8E, 0x71], // write M4 voltage = 1200
        &[0x01, 0x06, 0x10, 0x31, 0x07, 0xD0, 0xDF, 0x69], // write M4 current = 2000
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // RecallPreset(M3): read M3, set V and I, then the full read
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x06, 0x00, 0x30, 0x03, 0x84, 0x89, 0x56], // write voltage setpoint = 900
        &[0x01, 0x06, 0x00, 0x31, 0x03, 0xE8, 0xD8, 0xBB], // write current setpoint = 1000
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetBuzzer(false), then the full read
        &[0x01, 0x06, 0x88, 0x04, 0x00, 0x00, 0xE3, 0xAB], // write buzzer = 0
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
    ];

    /// `read_snapshot` of the HM310T's own worker (its `runtime.rs` until the
    /// shared supply worker): every poll and the read-back after an output or
    /// value write.
    fn fast(device: &mut Device) {
        device.is_output_enabled().unwrap();
        device.get_voltage_setpoint().unwrap();
        device.get_current_setpoint().unwrap();
        device.get_voltage_display().unwrap();
        device.get_current_display().unwrap();
        device.get_power_display().unwrap();
        device.get_protection_status().unwrap();
        device.get_comm_address().unwrap();
        device.get_ovp().unwrap();
        device.get_ocp().unwrap();
        device.get_opp().unwrap();
    }

    /// `DeviceExtras::read` of that worker, then `read_snapshot`: on connect, on
    /// Refresh and after a preset or buzzer write.
    fn full(device: &mut Device) {
        device.get_model().unwrap();
        device.try_get_buzzer().unwrap();
        device.get_all_presets().unwrap();
        fast(device);
    }

    /// The driver calls of that worker, in its order: Connect (the probe of
    /// `HanmatekHm310t::connect`, then the full read), one poll (`worker_loop`),
    /// SetVoltage and SetOpp with the read-back of `with_device`, then
    /// SavePreset, RecallPreset and SetBuzzer with that of
    /// `with_device_refresh_extras`.
    #[test]
    fn hm310t_requests_are_pinned() {
        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let log = Arc::clone(&fake.log);
        let mut device = HanmatekHm310t::new(fake, 1, Duration::from_millis(250));

        device.is_output_enabled().unwrap();
        full(&mut device);
        fast(&mut device);
        device.set_voltage_setpoint(12.1).unwrap();
        fast(&mut device);
        device.set_opp(61.0).unwrap();
        fast(&mut device);
        let store = MemoryPreset {
            voltage: 12.0,
            current: 2.0,
        };
        device.set_preset(3, &store).unwrap();
        full(&mut device);
        let recalled = device.get_preset(2).unwrap();
        device.set_voltage_setpoint(recalled.voltage).unwrap();
        device.set_current_setpoint(recalled.current).unwrap();
        full(&mut device);
        device.set_buzzer(false).unwrap();
        full(&mut device);

        let log = log.lock().unwrap();
        println!("{:02X?}", *log);
        assert_eq!(*log, HM310T_REQUESTS);
    }
}

#[cfg(test)]
mod contract {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::tests::{DEMO_REGISTERS, HM310T_REQUESTS};
    use super::{Hm310tSupply, INFO};
    use crate::core::settings::AppSettings;
    use crate::devices::hanmatek::driver::HanmatekHm310t;
    use crate::devices::hanmatek::model::HanmatekSnapshot;
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, until_data,
    };
    use crate::kinds::supply::{
        ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, SupplyData,
        SupplyDriver, SupplyField, Write, Written,
    };
    use crate::protocol::modbus::FakeModbusDevice;

    const TIMEOUT: Duration = Duration::from_millis(250);

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;

    /// An HM310T over `DEMO_REGISTERS` behind the contract, after the probe
    /// of `connect`, and the log of its requests.
    fn connected() -> (Box<dyn SupplyDriver>, Log) {
        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let log = Arc::clone(&fake.log);
        let mut device = HanmatekHm310t::new(fake, 1, TIMEOUT);
        device.is_output_enabled().unwrap();
        (Box::new(Hm310tSupply::new(device)), log)
    }

    /// Task 3's sequence of `hm310t_requests_are_pinned`, as the contract's
    /// reads and writes: the full read after connect, one poll, two values
    /// with a fast read back, then store, recall and buzzer with a full one.
    #[test]
    fn the_hm310t_contract_sends_the_pinned_requests() {
        let (mut supply, log) = connected();

        supply.read(Depth::Full).unwrap();
        supply.read(Depth::Fast).unwrap();
        supply
            .write(Write::Set(SupplyField::Voltage, 12.1))
            .unwrap();
        supply.read(Depth::Fast).unwrap();
        supply.write(Write::Set(SupplyField::Opp, 61.0)).unwrap();
        supply.read(Depth::Fast).unwrap();
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        supply.write(store).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Recall(2)).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Buzzer(false)).unwrap();
        supply.read(Depth::Full).unwrap();

        assert_eq!(*log.lock().unwrap(), HM310T_REQUESTS);
    }

    /// The same sequence through the one supply worker: Connect, one poll, then each write
    /// right after the last event of the command before it. A command restarts the 500 ms
    /// wait, so no other poll falls between them.
    #[test]
    fn the_hm310t_sends_the_pinned_requests_through_the_worker() {
        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let log = Arc::clone(&fake.log);
        let fake = Mutex::new(Some(fake));
        let connector: Connector = Box::new(move |_: &ConnectionValues| {
            let fake = fake.lock().unwrap().take().expect("one connect");
            let mut device = HanmatekHm310t::new(fake, 1, TIMEOUT);
            // The probe of `HanmatekHm310t::connect`.
            device.is_output_enabled()?;
            Ok(Box::new(Hm310tSupply::new(device)) as Box<dyn SupplyDriver>)
        });
        let handle = SupplyHandle::spawn("HM310T", &INFO, connector, Arc::new(|| {}));

        handle.send(SupplyCommand::Connect(INFO.defaults()));
        let connected = until_data(&handle);
        assert_eq!(connected.len(), 3, "{connected:?}");
        // The poll.
        assert_eq!(until_data(&handle).len(), 1);
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        let mut notices = Vec::new();
        for write in [
            Write::Set(SupplyField::Voltage, 12.1),
            Write::Set(SupplyField::Opp, 61.0),
            store,
            Write::Recall(2),
            Write::Buzzer(false),
        ] {
            handle.send(SupplyCommand::Write(write));
            notices.extend(until_data(&handle));
        }
        drop(handle);

        assert_eq!(*log.lock().unwrap(), HM310T_REQUESTS);
        let notice = |text: &str| SupplyEvent::Notice(text.to_string());
        let notices: Vec<_> = notices
            .into_iter()
            .filter(|event| matches!(event, SupplyEvent::Notice(_)))
            .collect();
        assert_eq!(
            notices,
            [
                notice("Voltage setpoint applied: 12.10 V"),
                notice("OPP applied: 61.00 W"),
                notice("Preset M4 saved: 12.00 V / 2.000 A"),
                notice("Preset M3 recalled: 9.00 V / 1.000 A"),
                notice("Buzzer disabled"),
            ]
        );
    }

    /// The writes Task 3's sequence leaves out: the output on and off, then current, OVP and
    /// OCP, once through the contract and once through the driver's own methods, each on a
    /// fake with the same registers and without a read. Each value goes to a register and
    /// a number of its own (current /1000, OVP and OCP /100), so a swapped field or a wrong
    /// output value changes the requests.
    #[test]
    fn the_hm310t_contract_writes_what_the_driver_methods_write() {
        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let contract_log = Arc::clone(&fake.log);
        let device = HanmatekHm310t::new(fake, 1, TIMEOUT);
        let mut supply: Box<dyn SupplyDriver> = Box::new(Hm310tSupply::new(device));
        for write in [
            Write::Output(true),
            Write::Output(false),
            Write::Set(SupplyField::Current, 1.234),
            Write::Set(SupplyField::Ovp, 14.5),
            Write::Set(SupplyField::Ocp, 2.75),
        ] {
            supply.write(write).unwrap();
        }

        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let driver_log = Arc::clone(&fake.log);
        let mut device = HanmatekHm310t::new(fake, 1, TIMEOUT);
        device.set_output_enabled(true).unwrap();
        device.set_output_enabled(false).unwrap();
        device.set_current_setpoint(1.234).unwrap();
        device.set_ovp(14.5).unwrap();
        device.set_ocp(2.75).unwrap();

        // Copied out of the logs, so that a failed assert holds no lock.
        let requests = contract_log.lock().unwrap().clone();
        let driver = driver_log.lock().unwrap().clone();
        assert_eq!(requests, driver);
        // Five single-register writes (function code 0x06), so that two empty logs cannot pass.
        let writes: Vec<_> = requests
            .iter()
            .map(|request| (request[1], u16::from_be_bytes([request[2], request[3]])))
            .collect();
        assert_eq!(
            writes,
            [
                (0x06, 0x0001),
                (0x06, 0x0001),
                (0x06, 0x0031),
                (0x06, 0x0020),
                (0x06, 0x0021),
            ]
        );
    }

    #[test]
    fn the_hm310t_reads_what_the_page_got_before() {
        let (mut supply, _) = connected();
        let data = supply.read(Depth::Full).unwrap();

        // What the page showed of `DEMO_REGISTERS`: the demo snapshot of
        // `src/devices/hanmatek/demo.rs` (`snapshot`), as the f32 the driver reads.
        let f = f64::from;
        let presets = [
            (3.3_f32, 1.0_f32),
            (5.0, 2.0),
            (9.0, 1.0),
            (12.0, 2.0),
            (15.0, 1.5),
            (24.0, 1.0),
        ];
        let expected = SupplyData {
            output_on: true,
            voltage: f(12.0_f32),
            current: f(0.482_f32),
            power: f(5.784_f32),
            values: [12.0_f32, 2.0, 13.0, 2.5, 60.0].map(f64::from),
            presets: presets.map(|(volts, amps)| (f(volts), f(amps))).to_vec(),
            trips: Vec::new(),
            regulation: None,
            limits: Limits {
                voltage: 30.0,
                current: 10.0,
                power: 300.0,
            },
            totals: None,
            buzzer: Some(true),
            protection_values: Vec::new(),
            device_values: vec!["3010".to_string(), "1".to_string()],
        };
        assert_eq!(data, expected);

        // The HM310T's own worker: `DeviceExtras::read`, then `read_snapshot`
        // with its getters in its order.
        let fake = FakeModbusDevice::new(1, DEMO_REGISTERS);
        let mut device = HanmatekHm310t::new(fake, 1, TIMEOUT);
        let model_id = device.get_model().unwrap();
        let buzzer_enabled = device.try_get_buzzer();
        let presets = device.get_all_presets().unwrap();
        let snapshot = HanmatekSnapshot {
            output_enabled: device.is_output_enabled().unwrap(),
            voltage_setpoint: device.get_voltage_setpoint().unwrap(),
            current_setpoint: device.get_current_setpoint().unwrap(),
            voltage_display: device.get_voltage_display().unwrap(),
            current_display: device.get_current_display().unwrap(),
            power_display: device.get_power_display().unwrap(),
            protection_status: device.get_protection_status().unwrap(),
            communication_address: device.get_comm_address().unwrap(),
            ovp: device.get_ovp().unwrap(),
            ocp: device.get_ocp().unwrap(),
            opp: device.get_opp().unwrap(),
            model_id,
            buzzer_enabled,
            presets,
        };
        let page = super::supply_data(&snapshot);

        assert_eq!(data.output_on, page.output_on);
        let readings = |data: &SupplyData| (data.voltage, data.current, data.power);
        assert_eq!(readings(&data), readings(&page));
        assert_eq!(data.values, page.values);
        assert_eq!(data.presets, page.presets);
        assert_eq!(data.trips, page.trips);
        assert_eq!(data.regulation, None);
        assert_eq!(page.regulation, None);
        assert_eq!(data.limits, page.limits);
        assert_eq!(data.buzzer, Some(true));
        assert_eq!(data.device_values, ["3010", "1"]);
        assert_eq!(data, page);
    }

    #[test]
    fn writes_report_the_value_written() {
        let (mut supply, _) = connected();
        supply.read(Depth::Full).unwrap();
        let set = |field, value| Write::Set(field, value);

        let written = supply.write(set(SupplyField::Voltage, 12.1)).unwrap();
        assert_eq!(written, Written::Value(f64::from(12.1_f32)));
        // Above a limit, the value the driver clamps to.
        let written = supply.write(set(SupplyField::Voltage, 40.0)).unwrap();
        assert_eq!(written, Written::Value(30.0));
        let written = supply.write(set(SupplyField::Ocp, 12.0)).unwrap();
        assert_eq!(written, Written::Value(10.0));
        let written = supply.write(set(SupplyField::Opp, 400.0)).unwrap();
        assert_eq!(written, Written::Value(300.0));
        // A recall reports the preset of its slot: M3 holds 9.00 V / 1.000 A.
        let preset = Written::Preset {
            voltage: 9.0,
            current: 1.0,
        };
        assert_eq!(supply.write(Write::Recall(2)).unwrap(), preset);
        assert_eq!(supply.write(Write::Output(false)).unwrap(), Written::Done);
        assert_eq!(supply.write(Write::Buzzer(true)).unwrap(), Written::Done);
        let store = Write::Store {
            slot: 0,
            voltage: 5.0,
            current: 1.0,
        };
        assert_eq!(supply.write(store).unwrap(), Written::Done);
        // A value the driver rejects is an error with its text.
        let error = supply.write(set(SupplyField::Current, -0.1)).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid current value -0.1: expected a finite, non-negative number"
        );
    }

    #[test]
    fn the_info_holds_todays_values() {
        let limits = Limits {
            voltage: 30.0,
            current: 10.0,
            power: 300.0,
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
                format(0.01, 0.01, 2),
                format(0.01, 1.0, 2),
            ]
        );
        assert_eq!(INFO.readout_decimals, [2, 3, 3]);
        assert_eq!(INFO.slots, 6);
        let flags = (INFO.limits_reported, INFO.has_regulation, INFO.has_totals);
        assert_eq!((flags, INFO.has_buzzer), ((false, false, false), true));
        assert!(INFO.protection_rows.is_empty());
        let row = |label| InfoRow { label, cut: false };
        assert_eq!(INFO.device_rows, [row("Model"), row("Comm address")]);
        let param = |key, label, kind, beside| Param {
            key,
            label,
            kind,
            beside,
        };
        let number = |default, min, max, speed, suffix| ParamKind::Number {
            default,
            min,
            max,
            speed,
            suffix,
        };
        assert_eq!(
            INFO.connection,
            [
                param("port", "Port", ParamKind::Port, false),
                param(
                    "baud",
                    "Baud",
                    number(9_600, 1_200, 115_200, 1.0, ""),
                    false
                ),
                param("slave", "Slave", number(1, 1, 247, 1.0, ""), true),
                param(
                    "timeout_ms",
                    "Timeout",
                    number(400, 100, 5_000, 10.0, " ms"),
                    false
                ),
            ]
        );
        assert!(INFO.has_port());
        assert_eq!(INFO.usb_ids, None);
        assert_eq!(INFO.connection_hint, None);
        assert_eq!(
            INFO.note,
            Some("HM310T: OPP and protection decoding are provisional")
        );
        // The defaults are those of today's settings.
        let settings = AppSettings::default();
        let defaults = INFO.defaults();
        assert_eq!(defaults.port, settings.hanmatek_port);
        assert_eq!(
            defaults.number("baud"),
            Some(u64::from(settings.hanmatek_baud))
        );
        assert_eq!(
            defaults.number("slave"),
            Some(u64::from(settings.hanmatek_slave))
        );
        assert_eq!(
            defaults.number("timeout_ms"),
            Some(settings.hanmatek_timeout_ms)
        );
    }
}
