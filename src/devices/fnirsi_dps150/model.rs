//! The DPS-150's values and their decoding, no I/O: its register map, the state dump of register
//! `0xFF` (`Snapshot`), the values it pushes on its own (`Live`), what it reports of itself at
//! connect (`Identity`), and its protection and regulation codes.

use std::fmt;

use crate::protocol::fnirsi::read_f32;

// The register map, from the community reference and FNIRSI's Windows app. Floats are
// little-endian float32 in V, A, W and degrees C; the others one byte.
/// Input voltage, pushed.
pub const REG_INPUT_VOLTAGE: u8 = 0xC0;
pub const REG_VOLTAGE_SETPOINT: u8 = 0xC1;
pub const REG_CURRENT_SETPOINT: u8 = 0xC2;
/// Measured voltage, current and power, three floats, pushed every 0.6 to 0.8 s at the bench.
pub const REG_MEASURED: u8 = 0xC3;
/// Temperature, pushed.
pub const REG_TEMPERATURE: u8 = 0xC4;
/// M1 voltage; each preset is a voltage and a current register, M1 to M6 up to `0xD0`.
pub const REG_PRESET_BASE: u8 = 0xC5;
pub const REG_OVP: u8 = 0xD1;
pub const REG_OCP: u8 = 0xD2;
pub const REG_OPP: u8 = 0xD3;
pub const REG_OTP: u8 = 0xD4;
pub const REG_LVP: u8 = 0xD5;
pub const REG_BRIGHTNESS: u8 = 0xD6;
pub const REG_VOLUME: u8 = 0xD7;
/// Energy and charge metering on or off.
pub const REG_METERING: u8 = 0xD8;
/// Charge, pushed while metering and the output are on.
pub const REG_CHARGE: u8 = 0xD9;
/// Energy, pushed while metering and the output are on.
pub const REG_ENERGY: u8 = 0xDA;
/// Output on or off, pushed when it changes.
pub const REG_OUTPUT: u8 = 0xDB;
/// Protection code, pushed when it changes.
pub const REG_PROTECTION: u8 = 0xDC;
/// Regulation mode, pushed when it changes.
pub const REG_REGULATION: u8 = 0xDD;
/// Model name, ASCII.
pub const REG_MODEL: u8 = 0xDE;
/// Hardware version, ASCII.
pub const REG_HARDWARE: u8 = 0xDF;
/// Firmware version, ASCII.
pub const REG_FIRMWARE: u8 = 0xE0;
/// Device address, one byte.
pub const REG_ADDRESS: u8 = 0xE1;
/// The most voltage the supply gives now, pushed; about the input voltage less 0.2 V.
pub const REG_MAX_VOLTAGE: u8 = 0xE2;
/// The most current the supply gives now, pushed.
pub const REG_MAX_CURRENT: u8 = 0xE3;
/// The full state dump, read only on request.
pub const REG_STATE_DUMP: u8 = 0xFF;

/// Number of memory preset slots on the device.
pub const PRESET_COUNT: usize = 6;

/// A single memory preset slot (M1 to M6) stored on the device.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemoryPreset {
    pub voltage: f32,
    pub current: f32,
}

/// Protection trip state reported by the device (`0` means no trip). Codes 1 to 5 are those both
/// sources name; 6, "REP" in the community reference only, shows as a code.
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

// Offsets into the `0xFF` state dump payload (139 bytes on the firmware seen so far).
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
const DUMP_CHARGE_AH: usize = 99;
const DUMP_ENERGY_WH: usize = 103;
const DUMP_OUTPUT: usize = 107;
const DUMP_PROTECTION: usize = 108;
const DUMP_REGULATION: usize = 109;
const DUMP_MAX_VOLTAGE: usize = 111;
const DUMP_MAX_CURRENT: usize = 115;
// The tail: the most each protection takes, which FNIRSI's Windows app uses as the maxima of its
// protection fields.
const DUMP_OVP_MAX: usize = 119;
const DUMP_OCP_MAX: usize = 123;
const DUMP_OPP_MAX: usize = 127;
const DUMP_OTP_MAX: usize = 131;
const DUMP_LVP_MAX: usize = 135;
/// A dump shorter than this is refused; one without the tail has no maxima.
pub const DUMP_MIN_LEN: usize = DUMP_MAX_CURRENT + 4;
/// The dump's length on the firmware seen so far, the tail included.
pub const DUMP_LEN: usize = DUMP_LVP_MAX + 4;

/// The most each protection takes, from the tail of the state dump: `None` where the dump has
/// no tail or the value is not a positive number.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Maxima {
    pub ovp: Option<f32>,
    pub ocp: Option<f32>,
    pub opp: Option<f32>,
    pub otp: Option<f32>,
    pub lvp: Option<f32>,
}

/// The state dump of register `0xFF`: everything the page shows but the identity.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The supply's input, a USB-PD charger or a DC adapter.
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
    pub charge_ah: f32,
    pub energy_wh: f32,
    pub output_enabled: bool,
    pub protection: ProtectionState,
    pub regulation: RegulationMode,
    /// The most voltage and current the supply gives now, as it reports them.
    pub max_voltage: f32,
    pub max_current: f32,
    pub maxima: Maxima,
}

/// A float of the dump's tail, if the dump has it and it is a positive number.
fn positive(data: &[u8], offset: usize) -> Option<f32> {
    read_f32(data, offset).filter(|value| value.is_finite() && *value > 0.0)
}

impl Snapshot {
    /// Decodes the `0xFF` full-state dump. Returns `None` if it is too short.
    pub fn from_dump(data: &[u8]) -> Option<Self> {
        if data.len() < DUMP_MIN_LEN {
            return None;
        }
        if data.len() != DUMP_LEN {
            // Another firmware, perhaps: worth a line for whoever reads the debug log.
            tracing::debug!(len = data.len(), "DPS-150 state dump of another length");
        }
        let f = |offset| read_f32(data, offset).unwrap_or_default();
        let presets = std::array::from_fn(|slot| MemoryPreset {
            voltage: f(DUMP_PRESETS + slot * 8),
            current: f(DUMP_PRESETS + slot * 8 + 4),
        });
        Some(Self {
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
            charge_ah: f(DUMP_CHARGE_AH),
            energy_wh: f(DUMP_ENERGY_WH),
            output_enabled: data[DUMP_OUTPUT] != 0,
            protection: ProtectionState::new(data[DUMP_PROTECTION]),
            regulation: RegulationMode::from_raw(data[DUMP_REGULATION]),
            max_voltage: f(DUMP_MAX_VOLTAGE),
            max_current: f(DUMP_MAX_CURRENT),
            maxima: Maxima {
                ovp: positive(data, DUMP_OVP_MAX),
                ocp: positive(data, DUMP_OCP_MAX),
                opp: positive(data, DUMP_OPP_MAX),
                otp: positive(data, DUMP_OTP_MAX),
                lvp: positive(data, DUMP_LVP_MAX),
            },
        })
    }

    /// The dump that decodes to `self`, `DUMP_LEN` bytes, byte 110 zero; a maximum of `None` is
    /// written as 0. The fake supply of the tests answers with it.
    #[cfg(test)]
    pub(crate) fn to_dump(&self) -> Vec<u8> {
        let mut data = vec![0_u8; DUMP_LEN];
        let mut put = |offset: usize, value: f32| {
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(DUMP_INPUT_VOLTAGE, self.input_voltage);
        put(DUMP_VOLTAGE_SETPOINT, self.voltage_setpoint);
        put(DUMP_CURRENT_SETPOINT, self.current_setpoint);
        put(DUMP_VOLTAGE_OUTPUT, self.voltage_output);
        put(DUMP_CURRENT_OUTPUT, self.current_output);
        put(DUMP_POWER_OUTPUT, self.power_output);
        put(DUMP_TEMPERATURE, self.temperature);
        for (slot, preset) in self.presets.iter().enumerate() {
            put(DUMP_PRESETS + slot * 8, preset.voltage);
            put(DUMP_PRESETS + slot * 8 + 4, preset.current);
        }
        put(DUMP_OVP, self.ovp);
        put(DUMP_OCP, self.ocp);
        put(DUMP_OPP, self.opp);
        put(DUMP_OTP, self.otp);
        put(DUMP_LVP, self.lvp);
        put(DUMP_CHARGE_AH, self.charge_ah);
        put(DUMP_ENERGY_WH, self.energy_wh);
        put(DUMP_MAX_VOLTAGE, self.max_voltage);
        put(DUMP_MAX_CURRENT, self.max_current);
        let maxima = self.maxima;
        put(DUMP_OVP_MAX, maxima.ovp.unwrap_or_default());
        put(DUMP_OCP_MAX, maxima.ocp.unwrap_or_default());
        put(DUMP_OPP_MAX, maxima.opp.unwrap_or_default());
        put(DUMP_OTP_MAX, maxima.otp.unwrap_or_default());
        put(DUMP_LVP_MAX, maxima.lvp.unwrap_or_default());
        data[DUMP_BRIGHTNESS] = self.brightness;
        data[DUMP_VOLUME] = self.volume;
        data[DUMP_METERING] = u8::from(self.metering_enabled);
        data[DUMP_OUTPUT] = u8::from(self.output_enabled);
        data[DUMP_PROTECTION] = self.protection.0;
        data[DUMP_REGULATION] = match self.regulation {
            RegulationMode::ConstantCurrent => 0,
            RegulationMode::ConstantVoltage => 1,
            RegulationMode::Unknown(raw) => raw,
        };
        data
    }
}

/// The values the supply pushes on its own, each the last that came since the last state dump;
/// `None` where none came.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub input_voltage: Option<f32>,
    /// Voltage, current and power.
    pub measured: Option<[f32; 3]>,
    pub temperature: Option<f32>,
    pub charge_ah: Option<f32>,
    pub energy_wh: Option<f32>,
    pub output_enabled: Option<bool>,
    pub protection: Option<ProtectionState>,
    pub regulation: Option<RegulationMode>,
    pub max_voltage: Option<f32>,
    pub max_current: Option<f32>,
}

impl Live {
    /// Keeps the value of a frame of `register` with `data`, if the register is one the supply
    /// pushes and the data has its length; false for any other frame.
    pub fn take(&mut self, register: u8, data: &[u8]) -> bool {
        /// `value` into `slot`, if there is one: a frame too short for its value changes nothing.
        fn keep<T>(slot: &mut Option<T>, value: Option<T>) -> bool {
            let kept = value.is_some();
            if kept {
                *slot = value;
            }
            kept
        }
        let float = read_f32(data, 0);
        let byte = data.first().copied();
        match register {
            REG_INPUT_VOLTAGE => keep(&mut self.input_voltage, float),
            REG_MEASURED => {
                let triple = match (float, read_f32(data, 4), read_f32(data, 8)) {
                    (Some(voltage), Some(current), Some(power)) => Some([voltage, current, power]),
                    _ => None,
                };
                keep(&mut self.measured, triple)
            }
            REG_TEMPERATURE => keep(&mut self.temperature, float),
            REG_CHARGE => keep(&mut self.charge_ah, float),
            REG_ENERGY => keep(&mut self.energy_wh, float),
            REG_OUTPUT => keep(&mut self.output_enabled, byte.map(|byte| byte != 0)),
            REG_PROTECTION => keep(&mut self.protection, byte.map(ProtectionState::new)),
            REG_REGULATION => keep(&mut self.regulation, byte.map(RegulationMode::from_raw)),
            REG_MAX_VOLTAGE => keep(&mut self.max_voltage, float),
            REG_MAX_CURRENT => keep(&mut self.max_current, float),
            _ => false,
        }
    }

    /// `snapshot` with each value that came since in place of its own.
    pub fn over(&self, snapshot: &Snapshot) -> Snapshot {
        let [voltage_output, current_output, power_output] = self.measured.unwrap_or([
            snapshot.voltage_output,
            snapshot.current_output,
            snapshot.power_output,
        ]);
        Snapshot {
            input_voltage: self.input_voltage.unwrap_or(snapshot.input_voltage),
            voltage_output,
            current_output,
            power_output,
            temperature: self.temperature.unwrap_or(snapshot.temperature),
            charge_ah: self.charge_ah.unwrap_or(snapshot.charge_ah),
            energy_wh: self.energy_wh.unwrap_or(snapshot.energy_wh),
            output_enabled: self.output_enabled.unwrap_or(snapshot.output_enabled),
            protection: self.protection.unwrap_or(snapshot.protection),
            regulation: self.regulation.unwrap_or(snapshot.regulation),
            max_voltage: self.max_voltage.unwrap_or(snapshot.max_voltage),
            max_current: self.max_current.unwrap_or(snapshot.max_current),
            ..snapshot.clone()
        }
    }
}

/// What the supply says of itself at connect; `None` where it gave no reply in time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Identity {
    pub model: String,
    pub hardware: Option<String>,
    pub firmware: Option<String>,
    pub address: Option<u8>,
}

/// The text of a reply: its bytes as ASCII, NULs and blanks at either end dropped.
pub fn text(data: &[u8]) -> String {
    let text = String::from_utf8_lossy(data);
    text.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

/// Whether the model name `model` is a DPS-150's: in upper case, without blanks, `-` and `_`, it
/// starts with `DPS150`.
pub fn is_dps150(model: &str) -> bool {
    let normalized: String = model
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '\0'))
        .flat_map(char::to_uppercase)
        .collect();
    normalized.starts_with("DPS150")
}

/// A state dump captured from an IPS3608, the same frame format and dump layout; its tail reads
/// 36, 8.2, 288, 99 and 48.
#[cfg(test)]
pub(crate) const IPS3608_DUMP: &str = "\
00 00 40 42 00 00 80 3f 0b d7 a3 3c 00 00 00 00 00 00 00 00 00 00 00 00 8a 5b f7 41 \
00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 \
00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 10 42 33 33 03 41 \
9a 99 93 43 00 00 70 42 00 00 20 42 0e 02 01 28 62 ab 3a d3 ee ba 3b 00 00 01 01 00 \
00 10 42 33 33 03 41 00 00 10 42 33 33 03 41 00 00 90 43 00 00 c6 42 00 00 40 42";

#[cfg(test)]
pub(crate) fn ips3608_dump_bytes() -> Vec<u8> {
    bytes(IPS3608_DUMP)
}

/// A state dump read from a DPS-150 (hardware V1.0, firmware V1.2) with its output off, on a
/// 20.16 V input: 12 V and 5.1 A set, OVP 30 V, OCP 5.1 A, OPP 150 W, OTP 80, LVP 5 V,
/// brightness and volume 10, metering off, CV, byte 110 at 1; its tail reads 30, 5.1, 150, 99
/// and 30.
#[cfg(test)]
pub(crate) const DPS150_DUMP: &str = "\
7c 48 a1 41 00 00 40 41 33 33 a3 40 00 00 00 00 00 00 00 00 00 00 00 00 31 5d f6 41 \
00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 40 41 \
00 00 00 40 00 00 a0 40 00 00 80 3f 00 00 a0 40 00 00 80 3f 00 00 f0 41 33 33 a3 40 \
00 00 16 43 00 00 a0 42 00 00 a0 40 0a 0a 00 00 00 00 00 00 00 00 00 00 00 01 01 e2 \
ae 9f 41 33 33 a3 40 00 00 f0 41 33 33 a3 40 00 00 16 43 00 00 c6 42 00 00 f0 41";

#[cfg(test)]
pub(crate) fn dps150_dump_bytes() -> Vec<u8> {
    bytes(DPS150_DUMP)
}

/// The bytes of a dump written as hex pairs.
#[cfg(test)]
fn bytes(hex: &str) -> Vec<u8> {
    hex.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::fnirsi::FrameParser;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn decodes_the_dump_layout_captured_from_ips3608() {
        let data = ips3608_dump_bytes();
        assert_eq!(data.len(), DUMP_LEN);
        let snapshot = Snapshot::from_dump(&data).unwrap();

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
        assert_eq!((snapshot.brightness, snapshot.volume), (14, 2));
        assert!(snapshot.metering_enabled);
        assert!(close(snapshot.charge_ah, 0.0013));
        assert!(close(snapshot.energy_wh, 0.0057));
        assert!(!snapshot.output_enabled);
        assert!(snapshot.protection.is_ok());
        assert_eq!(snapshot.regulation, RegulationMode::ConstantVoltage);
        assert!(close(snapshot.max_voltage, 36.0));
        assert!(close(snapshot.max_current, 8.2));
        // The tail: the maxima of OVP, OCP, OPP, OTP and LVP.
        let maxima = snapshot.maxima;
        let tail = [maxima.ovp, maxima.ocp, maxima.opp, maxima.otp, maxima.lvp];
        let expected = [36.0, 8.2, 288.0, 99.0, 48.0];
        for (got, want) in tail.into_iter().zip(expected) {
            assert!(got.is_some_and(|got| close(got, want)), "{tail:?}");
        }
    }

    /// The dump of a DPS-150 at the bench, read with its output off: it pins the layout and the
    /// length, 139 bytes, not the unit or the scale of a value, which nobody compared with a
    /// reference.
    #[test]
    fn decodes_the_dump_captured_from_dps150() {
        let data = dps150_dump_bytes();
        assert_eq!(data.len(), DUMP_LEN);
        let snapshot = Snapshot::from_dump(&data).unwrap();

        assert!(close(snapshot.input_voltage, 20.1604));
        assert!(close(snapshot.voltage_setpoint, 12.0));
        assert!(close(snapshot.current_setpoint, 5.1));
        let output = [
            snapshot.voltage_output,
            snapshot.current_output,
            snapshot.power_output,
        ];
        assert_eq!(output, [0.0; 3]);
        assert!(close(snapshot.temperature, 30.7955));
        let presets: Vec<(f32, f32)> = snapshot
            .presets
            .iter()
            .map(|preset| (preset.voltage, preset.current))
            .collect();
        let expected = [
            (5.0, 1.0),
            (5.0, 1.0),
            (5.0, 1.0),
            (12.0, 2.0),
            (5.0, 1.0),
            (5.0, 1.0),
        ];
        assert_eq!(presets, expected);
        assert!(close(snapshot.ovp, 30.0));
        assert!(close(snapshot.ocp, 5.1));
        assert!(close(snapshot.opp, 150.0));
        assert!(close(snapshot.otp, 80.0));
        assert!(close(snapshot.lvp, 5.0));
        assert_eq!((snapshot.brightness, snapshot.volume), (10, 10));
        assert!(!snapshot.metering_enabled);
        assert_eq!((snapshot.charge_ah, snapshot.energy_wh), (0.0, 0.0));
        assert!(!snapshot.output_enabled);
        assert!(snapshot.protection.is_ok());
        assert_eq!(snapshot.regulation, RegulationMode::ConstantVoltage);
        // The most voltage it gives now: its input less 0.2 V.
        assert!(close(snapshot.max_voltage, 19.9604));
        assert!(close(snapshot.max_current, 5.1));
        let maxima = snapshot.maxima;
        let tail = [maxima.ovp, maxima.ocp, maxima.opp, maxima.otp, maxima.lvp];
        let expected = [30.0, 5.1, 150.0, 99.0, 30.0];
        for (got, want) in tail.into_iter().zip(expected) {
            assert!(got.is_some_and(|got| close(got, want)), "{tail:?}");
        }
    }

    #[test]
    fn rejects_short_dump() {
        assert!(Snapshot::from_dump(&[0; DUMP_MIN_LEN - 1]).is_none());
    }

    #[test]
    fn a_dump_without_its_tail_or_with_zeros_there_has_no_maxima() {
        let data = ips3608_dump_bytes();
        let short = Snapshot::from_dump(&data[..DUMP_MIN_LEN]).unwrap();
        assert_eq!(short.maxima, Maxima::default());
        assert!(close(short.max_current, 8.2));

        let mut zeros = data.clone();
        zeros[DUMP_OVP_MAX..DUMP_OVP_MAX + 4].copy_from_slice(&0.0_f32.to_le_bytes());
        zeros[DUMP_OCP_MAX..DUMP_OCP_MAX + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        zeros[DUMP_OPP_MAX..DUMP_OPP_MAX + 4].copy_from_slice(&(-1.0_f32).to_le_bytes());
        let maxima = Snapshot::from_dump(&zeros).unwrap().maxima;
        assert_eq!((maxima.ovp, maxima.ocp, maxima.opp), (None, None, None));
        assert!(maxima.otp.is_some() && maxima.lvp.is_some());
    }

    #[test]
    fn a_snapshot_goes_into_a_dump_and_back() {
        let mut snapshot = Snapshot::from_dump(&ips3608_dump_bytes()).unwrap();
        snapshot.protection = ProtectionState::new(4);
        snapshot.regulation = RegulationMode::ConstantCurrent;
        snapshot.output_enabled = true;
        let dump = snapshot.to_dump();
        assert_eq!(dump.len(), DUMP_LEN);
        assert_eq!(Snapshot::from_dump(&dump), Some(snapshot));
    }

    #[test]
    fn names_the_codes_both_sources_give_and_shows_others_as_numbers() {
        let labels: Vec<String> = (0..=7)
            .map(|code| ProtectionState::new(code).to_string())
            .collect();
        let expected = ["OK", "OVP", "OCP", "OPP", "OTP", "LVP", "code 6", "code 7"];
        assert_eq!(labels, expected);
        assert_eq!(RegulationMode::from_raw(0).to_string(), "CC");
        assert_eq!(RegulationMode::from_raw(1).to_string(), "CV");
        assert_eq!(RegulationMode::from_raw(2).to_string(), "mode 2");
    }

    /// The energy frame of the community reference's example of metering, through the codec.
    #[test]
    fn takes_pushed_energy_as_the_community_reference_documents() {
        let mut parser = FrameParser::default();
        parser.push(&[0xF0, 0xA1, 0xDA, 0x04, 0xCF, 0xAE, 0x28, 0x35, 0xB8]);
        let frame = parser.next_frame().unwrap();
        let mut live = Live::default();
        assert!(live.take(frame.register, &frame.data));
        let energy = f32::from_le_bytes([0xCF, 0xAE, 0x28, 0x35]);
        assert_eq!(live.energy_wh, Some(energy));
        // The charge frame of the same example has a checksum that does not add up (0x82, the
        // example says 0x81): the codec drops it.
        parser.push(&[0xF0, 0xA1, 0xD9, 0x04, 0x9B, 0xD6, 0x34, 0x00, 0x81]);
        assert_eq!(parser.next_frame(), None);
    }

    #[test]
    fn pushed_values_take_the_place_of_the_dumps() {
        let snapshot = Snapshot::from_dump(&ips3608_dump_bytes()).unwrap();
        let mut live = Live::default();
        assert_eq!(live.over(&snapshot), snapshot);

        let floats = |values: &[f32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect()
        };
        for (register, data) in [
            (REG_INPUT_VOLTAGE, floats(&[20.1])),
            (REG_MEASURED, floats(&[5.0, 0.5, 2.5])),
            (REG_TEMPERATURE, floats(&[33.5])),
            (REG_CHARGE, floats(&[0.25])),
            (REG_ENERGY, floats(&[1.25])),
            (REG_OUTPUT, vec![1]),
            (REG_PROTECTION, vec![2]),
            (REG_REGULATION, vec![0]),
            (REG_MAX_VOLTAGE, floats(&[19.9])),
            (REG_MAX_CURRENT, floats(&[5.1])),
        ] {
            assert!(live.take(register, &data), "{register:#04x}");
        }
        // Not a pushed value, or too short for one: nothing changes.
        let before = live.clone();
        assert!(!live.take(REG_VOLTAGE_SETPOINT, &floats(&[12.0])));
        assert!(!live.take(REG_MEASURED, &floats(&[1.0, 2.0])));
        assert!(!live.take(REG_INPUT_VOLTAGE, &[0x00, 0x00]));
        assert!(!live.take(REG_PROTECTION, &[]));
        assert!(!live.take(REG_STATE_DUMP, &ips3608_dump_bytes()));
        assert_eq!(live, before);

        let merged = live.over(&snapshot);
        let expected = Snapshot {
            input_voltage: 20.1,
            voltage_output: 5.0,
            current_output: 0.5,
            power_output: 2.5,
            temperature: 33.5,
            charge_ah: 0.25,
            energy_wh: 1.25,
            output_enabled: true,
            protection: ProtectionState::new(2),
            regulation: RegulationMode::ConstantCurrent,
            max_voltage: 19.9,
            max_current: 5.1,
            ..snapshot.clone()
        };
        assert_eq!(merged, expected);
        // The setpoints, presets and protection values stay the dump's.
        assert_eq!(merged.voltage_setpoint, snapshot.voltage_setpoint);
        assert_eq!(merged.presets, snapshot.presets);
    }

    #[test]
    fn a_reply_is_ascii_without_nuls_or_blanks_at_its_ends() {
        assert_eq!(text(b"DPS-150"), "DPS-150");
        assert_eq!(text(b" V1.2\0\0"), "V1.2");
        assert_eq!(text(b""), "");
    }

    /// The model a DPS-150 with hardware V1.0 and firmware V1.2 gave at the bench (`0xDE`).
    #[test]
    fn accepts_the_model_captured_from_dps150() {
        assert!(is_dps150(&text(b"DPS-150")));
    }

    #[test]
    fn a_dps150_is_known_by_its_model_in_any_spelling() {
        for model in [
            "DPS-150",
            "DPS150",
            "dps-150",
            "DPS 150",
            "DPS_150",
            "DPS-150 V2",
        ] {
            assert!(is_dps150(model), "{model}");
        }
        for model in ["IPS3608", "DPS-15", "", "XDPS-150", "DPS-3005"] {
            assert!(!is_dps150(model), "{model}");
        }
    }
}
