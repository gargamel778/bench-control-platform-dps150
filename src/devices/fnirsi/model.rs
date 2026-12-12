//! FNIRSI IPS3608 snapshot types.

use std::fmt;

use crate::protocol::fnirsi::read_f32;

/// Number of memory preset slots on the device.
pub const PRESET_COUNT: usize = 6;

/// A single memory preset slot (M1–M6) stored on the device.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemoryPreset {
    pub voltage: f32,
    pub current: f32,
}

/// Protection trip state reported by the device (`0` means no trip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectionState(u8);

impl ProtectionState {
    pub fn new(raw: u8) -> Self {
        Self(raw)
    }

    pub fn is_ok(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Display for ProtectionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => write!(f, "OK"),
            1 => write!(f, "OVP"),
            2 => write!(f, "OCP"),
            3 => write!(f, "OPP"),
            4 => write!(f, "OTP"),
            5 => write!(f, "LVP"),
            6 => write!(f, "REP"),
            code => write!(f, "code {code}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegulationMode {
    ConstantCurrent,
    ConstantVoltage,
    Unknown(u8),
}

impl RegulationMode {
    pub fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::ConstantCurrent,
            1 => Self::ConstantVoltage,
            other => Self::Unknown(other),
        }
    }
}

impl fmt::Display for RegulationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConstantCurrent => write!(f, "CC"),
            Self::ConstantVoltage => write!(f, "CV"),
            Self::Unknown(raw) => write!(f, "mode {raw}"),
        }
    }
}

// Offsets into the `0xFF` state dump payload (139 bytes on firmware seen so far).
const DUMP_INPUT_VOLTAGE: usize = 0;
const DUMP_VOLTAGE_SETPOINT: usize = 4;
const DUMP_CURRENT_SETPOINT: usize = 8;
const DUMP_VOLTAGE_OUTPUT: usize = 12;
const DUMP_CURRENT_OUTPUT: usize = 16;
const DUMP_POWER_OUTPUT: usize = 20;
const DUMP_TEMPERATURE: usize = 24;
const DUMP_PRESETS: usize = 28;
const DUMP_OVP: usize = 76;
const DUMP_OCP: usize = 80;
const DUMP_OPP: usize = 84;
const DUMP_OTP: usize = 88;
const DUMP_LVP: usize = 92;
const DUMP_BRIGHTNESS: usize = 96;
const DUMP_VOLUME: usize = 97;
const DUMP_METERING: usize = 98;
const DUMP_CAPACITY_AH: usize = 99;
const DUMP_ENERGY_WH: usize = 103;
const DUMP_OUTPUT: usize = 107;
const DUMP_PROTECTION: usize = 108;
const DUMP_MODE: usize = 109;
const DUMP_MAX_VOLTAGE: usize = 111;
const DUMP_MAX_CURRENT: usize = 115;
pub const DUMP_MIN_LEN: usize = DUMP_MAX_CURRENT + 4;

/// Snapshot of the values shown on the IPS3608 page.
#[derive(Debug, Clone, PartialEq)]
pub struct FnirsiSnapshot {
    pub model: String,
    /// Internal supply rail feeding the regulator (48 V on the IPS3608).
    pub input_voltage: f32,
    pub voltage_setpoint: f32,
    pub current_setpoint: f32,
    pub voltage_output: f32,
    pub current_output: f32,
    pub power_output: f32,
    pub temperature: f32,
    pub presets: [MemoryPreset; PRESET_COUNT],
    pub ovp: f32,
    pub ocp: f32,
    pub opp: f32,
    pub otp: f32,
    pub lvp: f32,
    pub brightness: u8,
    pub volume: u8,
    pub metering_enabled: bool,
    pub capacity_ah: f32,
    pub energy_wh: f32,
    pub output_enabled: bool,
    pub protection: ProtectionState,
    pub regulation_mode: RegulationMode,
    pub max_voltage: f32,
    pub max_current: f32,
}

impl FnirsiSnapshot {
    /// Decodes the `0xFF` full-state dump. Returns `None` if it is too short.
    pub fn from_dump(model: String, data: &[u8]) -> Option<Self> {
        if data.len() < DUMP_MIN_LEN {
            return None;
        }
        let f = |offset| read_f32(data, offset).unwrap_or_default();
        let presets = std::array::from_fn(|slot| MemoryPreset {
            voltage: f(DUMP_PRESETS + slot * 8),
            current: f(DUMP_PRESETS + slot * 8 + 4),
        });

        Some(Self {
            model,
            input_voltage: f(DUMP_INPUT_VOLTAGE),
            voltage_setpoint: f(DUMP_VOLTAGE_SETPOINT),
            current_setpoint: f(DUMP_CURRENT_SETPOINT),
            voltage_output: f(DUMP_VOLTAGE_OUTPUT),
            current_output: f(DUMP_CURRENT_OUTPUT),
            power_output: f(DUMP_POWER_OUTPUT),
            temperature: f(DUMP_TEMPERATURE),
            presets,
            ovp: f(DUMP_OVP),
            ocp: f(DUMP_OCP),
            opp: f(DUMP_OPP),
            otp: f(DUMP_OTP),
            lvp: f(DUMP_LVP),
            brightness: data[DUMP_BRIGHTNESS],
            volume: data[DUMP_VOLUME],
            metering_enabled: data[DUMP_METERING] != 0,
            capacity_ah: f(DUMP_CAPACITY_AH),
            energy_wh: f(DUMP_ENERGY_WH),
            output_enabled: data[DUMP_OUTPUT] != 0,
            protection: ProtectionState::new(data[DUMP_PROTECTION]),
            regulation_mode: RegulationMode::from_raw(data[DUMP_MODE]),
            max_voltage: f(DUMP_MAX_VOLTAGE),
            max_current: f(DUMP_MAX_CURRENT),
        })
    }
}

/// Whether the model name `model` is an IPS3608's: in upper case, without blanks and `\0`, it
/// starts with `IPS`. Other supplies on its USB id, the DPS-150 among them, answer with their own.
pub fn is_ips3608(model: &str) -> bool {
    let normalized: String = model
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\0')
        .flat_map(char::to_uppercase)
        .collect();
    normalized.starts_with("IPS")
}

#[cfg(test)]
pub(crate) const SAMPLE_DUMP: &str = "\
00 00 40 42 00 00 80 3f 0b d7 a3 3c 00 00 00 00 00 00 00 00 00 00 00 00 8a 5b f7 41 \
00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 \
00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 10 42 33 33 03 41 \
9a 99 93 43 00 00 70 42 00 00 20 42 0e 02 01 28 62 ab 3a d3 ee ba 3b 00 00 01 01 00 \
00 10 42 33 33 03 41 00 00 10 42 33 33 03 41 00 00 90 43 00 00 c6 42 00 00 40 42";

#[cfg(test)]
pub(crate) fn sample_dump_bytes() -> Vec<u8> {
    SAMPLE_DUMP
        .split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{FnirsiSnapshot, RegulationMode, is_ips3608, sample_dump_bytes};

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn decodes_dump_captured_from_ips3608() {
        let data = sample_dump_bytes();
        assert_eq!(data.len(), 139);
        let snapshot = FnirsiSnapshot::from_dump("IPS3608".to_string(), &data).unwrap();

        assert!(close(snapshot.input_voltage, 48.0));
        assert!(close(snapshot.voltage_setpoint, 1.0));
        assert!(close(snapshot.current_setpoint, 0.02));
        assert!(close(snapshot.temperature, 30.92));
        assert!(close(snapshot.presets[5].voltage, 5.0));
        assert!(close(snapshot.presets[5].current, 1.0));
        assert!(close(snapshot.ovp, 36.0));
        assert!(close(snapshot.ocp, 8.2));
        assert!(close(snapshot.opp, 295.2));
        assert!(close(snapshot.otp, 60.0));
        assert!(close(snapshot.lvp, 40.0));
        assert_eq!(snapshot.brightness, 14);
        assert_eq!(snapshot.volume, 2);
        assert!(snapshot.metering_enabled);
        assert!(close(snapshot.capacity_ah, 0.0013));
        assert!(close(snapshot.energy_wh, 0.0057));
        assert!(!snapshot.output_enabled);
        assert!(snapshot.protection.is_ok());
        assert_eq!(snapshot.regulation_mode, RegulationMode::ConstantVoltage);
        assert!(close(snapshot.max_voltage, 36.0));
        assert!(close(snapshot.max_current, 8.2));
    }

    #[test]
    fn rejects_short_dump() {
        assert!(FnirsiSnapshot::from_dump(String::new(), &[0; 100]).is_none());
    }

    #[test]
    fn only_an_ips_model_is_an_ips3608() {
        for model in ["IPS3608", "ips3608", " IPS3608\0\0"] {
            assert!(is_ips3608(model), "{model:?}");
        }
        for model in ["DPS-150", "DPS150", "", "\0"] {
            assert!(!is_ips3608(model), "{model:?}");
        }
    }
}
