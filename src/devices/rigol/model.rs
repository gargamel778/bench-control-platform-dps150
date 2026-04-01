use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RigolConfig {
    pub host: String,
    pub port: u16,
    pub timeout_ms: u64,
}

impl RigolConfig {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentIdentity {
    pub manufacturer: String,
    pub model: String,
    pub serial: String,
    pub firmware: String,
}

impl fmt::Display for InstrumentIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} (SN: {}, FW: {})",
            self.manufacturer, self.model, self.serial, self.firmware
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState {
    Run,
    Stop,
    Single,
    Auto,
    Unknown(String),
}

impl fmt::Display for RunState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run => write!(f, "Run"),
            Self::Stop => write!(f, "Stop"),
            Self::Single => write!(f, "Single"),
            Self::Auto => write!(f, "Auto"),
            Self::Unknown(raw) => write!(f, "{raw}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcquireType {
    Normal,
    Average,
    Peak,
    Ultra,
    HighResolution,
    Unknown(String),
}

impl fmt::Display for AcquireType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => write!(f, "Normal"),
            Self::Average => write!(f, "Average"),
            Self::Peak => write!(f, "Peak"),
            Self::Ultra => write!(f, "Ultra"),
            Self::HighResolution => write!(f, "High Resolution"),
            Self::Unknown(raw) => write!(f, "{raw}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelCoupling {
    Dc,
    Ac,
    Gnd,
    Unknown,
}

impl fmt::Display for ChannelCoupling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dc => write!(f, "DC"),
            Self::Ac => write!(f, "AC"),
            Self::Gnd => write!(f, "GND"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerSource {
    Channel(u8),
    Ext,
    Unknown(String),
}

impl fmt::Display for TriggerSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Channel(channel) => write!(f, "CH{channel}"),
            Self::Ext => write!(f, "EXT"),
            Self::Unknown(raw) => write!(f, "{raw}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerSweep {
    Auto,
    Normal,
    Single,
    Unknown,
}

impl fmt::Display for TriggerSweep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "Auto"),
            Self::Normal => write!(f, "Normal"),
            Self::Single => write!(f, "Single"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeasurementKind {
    Frequency,
    Period,
    Vpp,
    Vrms,
    Vmax,
    Vmin,
    DutyCycle,
    RiseTime,
    FallTime,
}

impl MeasurementKind {
    pub const ALL: [MeasurementKind; 9] = [
        MeasurementKind::Frequency,
        MeasurementKind::Period,
        MeasurementKind::Vpp,
        MeasurementKind::Vrms,
        MeasurementKind::Vmax,
        MeasurementKind::Vmin,
        MeasurementKind::DutyCycle,
        MeasurementKind::RiseTime,
        MeasurementKind::FallTime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Frequency => "Frequency",
            Self::Period => "Period",
            Self::Vpp => "Vpp",
            Self::Vrms => "Vrms",
            Self::Vmax => "Vmax",
            Self::Vmin => "Vmin",
            Self::DutyCycle => "Duty Cycle",
            Self::RiseTime => "Rise Time",
            Self::FallTime => "Fall Time",
        }
    }

    pub fn scpi_name(self) -> &'static str {
        match self {
            Self::Frequency => "FREQuency",
            Self::Period => "PERiod",
            Self::Vpp => "VPP",
            Self::Vrms => "VRMS",
            Self::Vmax => "VMAX",
            Self::Vmin => "VMIN",
            Self::DutyCycle => "PDUTy",
            Self::RiseTime => "RTIMe",
            Self::FallTime => "FTIMe",
        }
    }
}

impl fmt::Display for MeasurementKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasurementSlotConfig {
    pub channel: u8,
    pub kind: MeasurementKind,
}

impl MeasurementSlotConfig {
    pub fn normalized(self, fallback: &MeasurementSlotConfig) -> Self {
        Self {
            channel: if (1..=4).contains(&self.channel) {
                self.channel
            } else {
                fallback.channel
            },
            kind: self.kind,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeasurementResult {
    pub kind: MeasurementKind,
    pub channel: u8,
    pub value: f64,
}

#[derive(Debug, Clone)]
pub struct MeasurementSlotResult {
    pub config: MeasurementSlotConfig,
    pub result: Field<MeasurementResult>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct WaveformPreamble {
    pub format: u32,
    pub wave_type: u32,
    pub points: u32,
    pub count: u32,
    pub x_increment: f64,
    pub x_origin: f64,
    pub x_reference: f64,
    pub y_increment: f64,
    pub y_origin: f64,
    pub y_reference: f64,
}

#[derive(Debug, Clone)]
pub struct Field<T> {
    pub value: Option<T>,
    pub error: Option<String>,
}

impl<T> Field<T> {
    pub fn ok(value: T) -> Self {
        Self {
            value: Some(value),
            error: None,
        }
    }

    pub fn err(error: impl Into<String>) -> Self {
        Self {
            value: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TimebaseSnapshot {
    pub scale_seconds: Field<f64>,
    pub offset_seconds: Field<f64>,
}

#[derive(Debug, Clone)]
pub struct TriggerSnapshot {
    pub source: Field<TriggerSource>,
    pub level_volts: Field<f64>,
    pub sweep_mode: Field<TriggerSweep>,
}

#[derive(Debug, Clone)]
pub struct ChannelSnapshot {
    pub channel: u8,
    pub enabled: Field<bool>,
    pub scale_volts: Field<f64>,
    pub offset_volts: Field<f64>,
    pub coupling: Field<ChannelCoupling>,
    pub probe_ratio: Field<f64>,
}

#[derive(Debug, Clone)]
pub struct RigolSnapshot {
    pub identity: Option<InstrumentIdentity>,
    pub run_state: Field<RunState>,
    pub acquire_type: Field<AcquireType>,
    pub timebase: TimebaseSnapshot,
    pub channels: Vec<ChannelSnapshot>,
    pub trigger: TriggerSnapshot,
    pub measurements: Vec<MeasurementSlotResult>,
}

pub fn default_measurement_slots() -> Vec<MeasurementSlotConfig> {
    vec![
        MeasurementSlotConfig {
            channel: 1,
            kind: MeasurementKind::Frequency,
        },
        MeasurementSlotConfig {
            channel: 1,
            kind: MeasurementKind::Vpp,
        },
        MeasurementSlotConfig {
            channel: 1,
            kind: MeasurementKind::Vrms,
        },
        MeasurementSlotConfig {
            channel: 1,
            kind: MeasurementKind::DutyCycle,
        },
    ]
}

pub fn normalize_measurement_slots(slots: &[MeasurementSlotConfig]) -> Vec<MeasurementSlotConfig> {
    let defaults = default_measurement_slots();
    defaults
        .iter()
        .enumerate()
        .map(|(index, fallback)| {
            slots
                .get(index)
                .cloned()
                .unwrap_or_else(|| fallback.clone())
                .normalized(fallback)
        })
        .collect()
}

pub fn format_time(seconds: f64) -> String {
    let abs = seconds.abs();
    let sign = if seconds < 0.0 { "-" } else { "" };
    if abs >= 1.0 {
        format!("{sign}{abs:.3} s")
    } else if abs >= 1e-3 {
        format!("{sign}{:.3} ms", abs * 1e3)
    } else if abs >= 1e-6 {
        format!("{sign}{:.3} us", abs * 1e6)
    } else {
        format!("{sign}{:.3} ns", abs * 1e9)
    }
}

pub fn format_compact_number(value: f64) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }

    let abs = value.abs();
    if abs == 0.0 {
        return "0".to_string();
    }

    if (1e-4..1e6).contains(&abs) {
        trim_numeric(format!("{value:.6}"))
    } else {
        trim_numeric(format!("{value:.6e}"))
    }
}

pub fn is_invalid_measurement_value(value: f64) -> bool {
    !value.is_finite() || value.abs() >= 9.9e37 * 0.99
}

pub fn format_measurement_value(kind: MeasurementKind, value: f64) -> String {
    if is_invalid_measurement_value(value) {
        return "--".to_string();
    }

    match kind {
        MeasurementKind::Frequency => {
            if value.abs() >= 1e9 {
                format!("{} GHz", trim_numeric(format!("{:.3}", value / 1e9)))
            } else if value.abs() >= 1e6 {
                format!("{} MHz", trim_numeric(format!("{:.3}", value / 1e6)))
            } else if value.abs() >= 1e3 {
                format!("{} kHz", trim_numeric(format!("{:.3}", value / 1e3)))
            } else {
                format!("{} Hz", trim_numeric(format!("{value:.3}")))
            }
        }
        MeasurementKind::Period | MeasurementKind::RiseTime | MeasurementKind::FallTime => {
            format_time(value)
        }
        MeasurementKind::DutyCycle => format!("{} %", trim_numeric(format!("{value:.3}"))),
        MeasurementKind::Vpp
        | MeasurementKind::Vrms
        | MeasurementKind::Vmax
        | MeasurementKind::Vmin => {
            if value.abs() >= 1.0 {
                format!("{} V", trim_numeric(format!("{value:.4}")))
            } else if value.abs() >= 1e-3 {
                format!("{} mV", trim_numeric(format!("{:.4}", value * 1e3)))
            } else {
                format!("{} uV", trim_numeric(format!("{:.4}", value * 1e6)))
            }
        }
    }
}

fn trim_numeric(value: String) -> String {
    if let Some((mantissa, exponent)) = value.split_once('e') {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent = exponent.trim_start_matches('+');
        format!("{mantissa}e{exponent}")
    } else {
        value
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{MeasurementKind, format_compact_number, format_measurement_value};

    #[test]
    fn formats_compact_numbers_for_inputs() {
        assert_eq!(format_compact_number(0.005), "0.005");
        assert_eq!(format_compact_number(0.0), "0");
    }

    #[test]
    fn hides_invalid_measurement_sentinel_values() {
        assert_eq!(
            format_measurement_value(MeasurementKind::Frequency, 9.9e37),
            "--"
        );
    }

    #[test]
    fn formats_measurements_human_readably() {
        assert_eq!(
            format_measurement_value(MeasurementKind::Frequency, 1_250_000.0),
            "1.25 MHz"
        );
        assert_eq!(
            format_measurement_value(MeasurementKind::Vpp, 0.0024),
            "2.4 mV"
        );
    }
}
