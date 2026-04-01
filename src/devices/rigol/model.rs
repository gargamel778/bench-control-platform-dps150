use std::fmt;
use std::time::Duration;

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

#[derive(Debug, Clone)]
pub struct MeasurementResult {
    pub item: String,
    pub channel: u8,
    pub value: f64,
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
    pub source: Field<String>,
    pub level_volts: Field<f64>,
    pub mode: Field<String>,
}

#[derive(Debug, Clone)]
pub struct ChannelSnapshot {
    pub channel: u8,
    pub enabled: Field<bool>,
    pub scale_volts: Field<f64>,
    pub offset_volts: Field<f64>,
    pub coupling: Field<String>,
    pub probe_ratio: Field<f64>,
}

#[derive(Debug, Clone)]
pub struct RigolMeasurements {
    pub frequency_ch1: Field<MeasurementResult>,
    pub vpp_ch1: Field<MeasurementResult>,
    pub vrms_ch1: Field<MeasurementResult>,
}

#[derive(Debug, Clone)]
pub struct RigolSnapshot {
    pub identity: Option<InstrumentIdentity>,
    pub run_state: Field<RunState>,
    pub acquire_type: Field<AcquireType>,
    pub timebase: TimebaseSnapshot,
    pub channels: Vec<ChannelSnapshot>,
    pub trigger: TriggerSnapshot,
    pub measurements: RigolMeasurements,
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
