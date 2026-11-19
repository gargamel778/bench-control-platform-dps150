//! Rigol domain models and waveform helpers.
//!
//! The types here are intentionally UI-friendly snapshots rather than direct
//! protocol frames so the runtime can surface partial-read failures without
//! collapsing the entire page state.

use std::fmt;
use std::time::{Duration, SystemTime};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerSlope {
    Rising,
    Falling,
    Either,
    Unknown,
}

impl fmt::Display for TriggerSlope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rising => write!(f, "Rising"),
            Self::Falling => write!(f, "Falling"),
            Self::Either => write!(f, "Either"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandwidthLimit {
    Off,
    Mhz20,
    Unknown,
}

impl fmt::Display for BandwidthLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => write!(f, "Full"),
            Self::Mhz20 => write!(f, "20 MHz"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryDepth {
    Auto,
    K1,
    K10,
    K100,
    M1,
    M10,
    M25,
    M50,
    Unknown,
}

impl fmt::Display for MemoryDepth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "Auto"),
            Self::K1 => write!(f, "1k"),
            Self::K10 => write!(f, "10k"),
            Self::K100 => write!(f, "100k"),
            Self::M1 => write!(f, "1M"),
            Self::M10 => write!(f, "10M"),
            Self::M25 => write!(f, "25M"),
            Self::M50 => write!(f, "50M"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeasurementKind {
    // Timing
    Frequency,
    Period,
    RiseTime,
    FallTime,
    PositiveWidth,
    NegativeWidth,
    DutyCycle,
    NegativeDuty,
    TvMax,
    TvMin,
    // Voltage
    Vpp,
    Vrms,
    PeriodicVrms,
    Vmax,
    Vmin,
    Vtop,
    Vbase,
    Vamp,
    /// Average voltage. The PDF uses "VAVG" as the SCPI item name, which maps to
    /// the arithmetic mean of the waveform voltage (not to be confused with the
    /// "ACRMs" item which measures RMS of the AC component only).
    Vavg,
    Variance,
    Overshoot,
    Preshoot,
    // Count
    PositivePulses,
    NegativePulses,
    PositiveEdges,
    NegativeEdges,
    // Other
    PositiveSlewRate,
    NegativeSlewRate,
    Area,
    PeriodArea,
}

impl MeasurementKind {
    pub const ALL: &'static [MeasurementKind] = &[
        // Timing
        MeasurementKind::Frequency,
        MeasurementKind::Period,
        MeasurementKind::RiseTime,
        MeasurementKind::FallTime,
        MeasurementKind::PositiveWidth,
        MeasurementKind::NegativeWidth,
        MeasurementKind::DutyCycle,
        MeasurementKind::NegativeDuty,
        MeasurementKind::TvMax,
        MeasurementKind::TvMin,
        // Voltage
        MeasurementKind::Vpp,
        MeasurementKind::Vrms,
        MeasurementKind::PeriodicVrms,
        MeasurementKind::Vmax,
        MeasurementKind::Vmin,
        MeasurementKind::Vtop,
        MeasurementKind::Vbase,
        MeasurementKind::Vamp,
        MeasurementKind::Vavg,
        MeasurementKind::Variance,
        MeasurementKind::Overshoot,
        MeasurementKind::Preshoot,
        // Count
        MeasurementKind::PositivePulses,
        MeasurementKind::NegativePulses,
        MeasurementKind::PositiveEdges,
        MeasurementKind::NegativeEdges,
        // Other
        MeasurementKind::PositiveSlewRate,
        MeasurementKind::NegativeSlewRate,
        MeasurementKind::Area,
        MeasurementKind::PeriodArea,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Frequency => "Frequency",
            Self::Period => "Period",
            Self::RiseTime => "Rise Time",
            Self::FallTime => "Fall Time",
            Self::PositiveWidth => "+Width",
            Self::NegativeWidth => "-Width",
            Self::DutyCycle => "+Duty",
            Self::NegativeDuty => "-Duty",
            Self::TvMax => "Tvmax",
            Self::TvMin => "Tvmin",
            Self::Vpp => "Vpp",
            Self::Vrms => "VRMS",
            Self::PeriodicVrms => "Per.VRMS",
            Self::Vmax => "Vmax",
            Self::Vmin => "Vmin",
            Self::Vtop => "Vtop",
            Self::Vbase => "Vbase",
            Self::Vamp => "Vamp",
            Self::Vavg => "Vavg",
            Self::Variance => "Variance",
            Self::Overshoot => "Overshoot",
            Self::Preshoot => "Preshoot",
            Self::PositivePulses => "+Pulses",
            Self::NegativePulses => "-Pulses",
            Self::PositiveEdges => "+Edges",
            Self::NegativeEdges => "-Edges",
            Self::PositiveSlewRate => "+Slew Rate",
            Self::NegativeSlewRate => "-Slew Rate",
            Self::Area => "Area",
            Self::PeriodArea => "Period Area",
        }
    }

    pub fn scpi_name(self) -> &'static str {
        match self {
            Self::Frequency => "FREQuency",
            Self::Period => "PERiod",
            Self::RiseTime => "RTIMe",
            Self::FallTime => "FTIMe",
            Self::PositiveWidth => "PWIDth",
            Self::NegativeWidth => "NWIDth",
            Self::DutyCycle => "PDUTy",
            Self::NegativeDuty => "NDUTy",
            Self::TvMax => "TVMAX",
            Self::TvMin => "TVMIN",
            Self::Vpp => "VPP",
            Self::Vrms => "VRMS",
            Self::PeriodicVrms => "PVRMs",
            Self::Vmax => "VMAX",
            Self::Vmin => "VMIN",
            Self::Vtop => "VTOP",
            Self::Vbase => "VBASe",
            Self::Vamp => "VAMP",
            Self::Vavg => "VAVG",
            Self::Variance => "VARiance",
            Self::Overshoot => "OVERshoot",
            Self::Preshoot => "PREShoot",
            Self::PositivePulses => "PPULses",
            Self::NegativePulses => "NPULses",
            Self::PositiveEdges => "PEDGes",
            Self::NegativeEdges => "NEDGes",
            Self::PositiveSlewRate => "PSLewrate",
            Self::NegativeSlewRate => "NSLewrate",
            Self::Area => "MARea",
            Self::PeriodArea => "MPARea",
        }
    }

    /// The scope answers `:MEASure:ITEM?` for these four items as a ratio (0.5 for a duty of
    /// 50 %), and the app keeps them in percent: the driver multiplies by 100. Compared against
    /// the scope's Result panel for +Duty, Overshoot and Preshoot; see
    /// `docs/devices/rigol-dho924s.md`.
    pub fn is_answered_as_ratio(self) -> bool {
        matches!(
            self,
            Self::DutyCycle | Self::NegativeDuty | Self::Overshoot | Self::Preshoot
        )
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
pub struct RigolWaveform {
    pub channel: u8,
    pub points: Vec<[f64; 2]>,
    pub sample_count: usize,
    pub x_increment: f64,
    pub y_increment: f64,
    pub x_origin: f64,
    pub y_origin: f64,
    #[allow(dead_code)]
    pub fetched_at: SystemTime,
}

impl RigolWaveform {
    pub fn time_range(&self) -> Option<(f64, f64)> {
        let start = self.points.first().map(|point| point[0])?;
        let end = self.points.last().map(|point| point[0])?;
        Some((start, end))
    }

    pub fn voltage_range(&self) -> Option<(f64, f64)> {
        let mut iter = self.points.iter().map(|point| point[1]);
        let first = iter.next()?;
        let (min, max) = iter.fold((first, first), |(min, max), value| {
            (min.min(value), max.max(value))
        });
        Some((min, max))
    }
}

#[derive(Debug, Clone)]
pub struct Field<T> {
    pub value: Option<T>,
    pub error: Option<String>,
}

impl<T> Field<T> {
    /// Wraps a successful read while preserving the same shape as error results.
    pub fn ok(value: T) -> Self {
        Self {
            value: Some(value),
            error: None,
        }
    }

    /// Records a per-field read failure without aborting the entire snapshot.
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
    pub slope: Field<TriggerSlope>,
}

#[derive(Debug, Clone)]
pub struct ChannelSnapshot {
    pub channel: u8,
    pub enabled: Field<bool>,
    pub scale_volts: Field<f64>,
    pub offset_volts: Field<f64>,
    pub coupling: Field<ChannelCoupling>,
    pub probe_ratio: Field<f64>,
    pub bandwidth_limit: Field<BandwidthLimit>,
    pub inverted: Field<bool>,
}

#[derive(Debug, Clone)]
pub struct RigolSnapshot {
    pub identity: Option<InstrumentIdentity>,
    pub run_state: Field<RunState>,
    pub acquire_type: Field<AcquireType>,
    pub memory_depth: Field<MemoryDepth>,
    pub sample_rate: Field<f64>,
    pub averages: Field<u32>,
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

/// Normalizes persisted measurement slots to a fixed-length, valid channel list.
///
/// This lets the app accept older settings files and partially invalid manual
/// edits without special migration code.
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

/// Vertical scale range of the DHO900 series at a 1x probe (datasheet:
/// 500 uV/div to 10 V/div). Both ends scale with the probe ratio.
pub const MIN_VOLTS_PER_DIV: f64 = 500e-6;
pub const MAX_VOLTS_PER_DIV: f64 = 10.0;

/// Timebase range of the DHO900 series used for stepping: 1 ns/div to
/// 1000 s/div. A step outside the scope's real range is rejected by the
/// scope and the readback keeps the old value.
pub const MIN_SECONDS_PER_DIV: f64 = 1e-9;
pub const MAX_SECONDS_PER_DIV: f64 = 1000.0;

/// Step an edge trigger level in tenths of a division of the trigger
/// channel, snapped to that grid. The level stays on screen: within 5
/// divisions of the screen centre, which shows `-offset`.
pub fn step_trigger_level(current: f64, steps: i32, volts_per_div: f64, offset: f64) -> f64 {
    if !current.is_finite() || !volts_per_div.is_finite() || volts_per_div <= 0.0 {
        return current;
    }
    let step = volts_per_div / 10.0;
    let next = ((current / step).round() + f64::from(steps)) * step;
    let center = -offset;
    next.clamp(center - 5.0 * volts_per_div, center + 5.0 * volts_per_div)
}

/// Step a scale through the 1-2-5 sequence (..., 10 mV, 20 mV, 50 mV,
/// 100 mV, ...). Positive `steps` go coarser. A scale between two sequence
/// values counts its neighbour in the step direction as the first step.
/// The result is clamped to `min..=max`.
pub fn step_scale_125(current: f64, steps: i32, min: f64, max: f64) -> f64 {
    if !current.is_finite() || current <= 0.0 || steps == 0 {
        return current;
    }
    const MANTISSAS: [f64; 3] = [1.0, 2.0, 5.0];
    let value_at = |index: i64| {
        MANTISSAS[index.rem_euclid(3) as usize] * 10f64.powi(index.div_euclid(3) as i32)
    };
    let tolerance = current * 1e-6;

    // Largest sequence index whose value is not above `current`.
    let mut floor = current.log10().floor() as i64 * 3;
    while value_at(floor + 1) <= current + tolerance {
        floor += 1;
    }
    while value_at(floor) > current + tolerance {
        floor -= 1;
    }
    let on_sequence = (value_at(floor) - current).abs() <= tolerance;

    let target = if steps > 0 || on_sequence {
        floor + i64::from(steps)
    } else {
        floor + 1 + i64::from(steps)
    };
    value_at(target).clamp(min, max)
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
        MeasurementKind::Frequency => format_frequency(value),
        MeasurementKind::Period
        | MeasurementKind::RiseTime
        | MeasurementKind::FallTime
        | MeasurementKind::PositiveWidth
        | MeasurementKind::NegativeWidth
        | MeasurementKind::TvMax
        | MeasurementKind::TvMin => format_time(value),
        MeasurementKind::DutyCycle
        | MeasurementKind::NegativeDuty
        | MeasurementKind::Overshoot
        | MeasurementKind::Preshoot => {
            format!("{} %", trim_numeric(format!("{value:.3}")))
        }
        MeasurementKind::Vpp
        | MeasurementKind::Vrms
        | MeasurementKind::PeriodicVrms
        | MeasurementKind::Vmax
        | MeasurementKind::Vmin
        | MeasurementKind::Vtop
        | MeasurementKind::Vbase
        | MeasurementKind::Vamp
        | MeasurementKind::Vavg
        | MeasurementKind::Variance => format_voltage(value),
        MeasurementKind::PositivePulses
        | MeasurementKind::NegativePulses
        | MeasurementKind::PositiveEdges
        | MeasurementKind::NegativeEdges => {
            format!("{}", value as u64)
        }
        MeasurementKind::PositiveSlewRate | MeasurementKind::NegativeSlewRate => {
            format_slew_rate(value)
        }
        MeasurementKind::Area | MeasurementKind::PeriodArea => {
            format!("{} V*s", trim_numeric(format!("{value:.6e}")))
        }
    }
}

fn format_frequency(value: f64) -> String {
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

fn format_voltage(value: f64) -> String {
    if value.abs() >= 1.0 {
        format!("{} V", trim_numeric(format!("{value:.4}")))
    } else if value.abs() >= 1e-3 {
        format!("{} mV", trim_numeric(format!("{:.4}", value * 1e3)))
    } else {
        format!("{} uV", trim_numeric(format!("{:.4}", value * 1e6)))
    }
}

fn format_slew_rate(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e9 {
        format!("{} GV/s", trim_numeric(format!("{:.3}", value / 1e9)))
    } else if abs >= 1e6 {
        format!("{} MV/s", trim_numeric(format!("{:.3}", value / 1e6)))
    } else if abs >= 1e3 {
        format!("{} kV/s", trim_numeric(format!("{:.3}", value / 1e3)))
    } else {
        format!("{} V/s", trim_numeric(format!("{value:.3}")))
    }
}

pub fn format_sample_rate(value: f64) -> String {
    if value >= 1e9 {
        format!("{} GSa/s", trim_numeric(format!("{:.3}", value / 1e9)))
    } else if value >= 1e6 {
        format!("{} MSa/s", trim_numeric(format!("{:.3}", value / 1e6)))
    } else if value >= 1e3 {
        format!("{} kSa/s", trim_numeric(format!("{:.3}", value / 1e3)))
    } else {
        format!("{} Sa/s", trim_numeric(format!("{value:.3}")))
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

pub fn decode_waveform_points(preamble: &WaveformPreamble, raw: &[u8]) -> Vec<[f64; 2]> {
    raw.iter()
        .enumerate()
        .map(|(index, sample)| {
            let time = preamble.x_origin + index as f64 * preamble.x_increment;
            let voltage =
                (*sample as f64 - preamble.y_origin - preamble.y_reference) * preamble.y_increment;
            [time, voltage]
        })
        .collect()
}

/// Reduces large waveforms to a bounded plot size while preserving endpoints.
///
/// The current algorithm is intentionally simple and deterministic so the UI can
/// render quickly without introducing a more complex resampling dependency.
pub fn downsample_waveform_points(points: &[[f64; 2]], max_points: usize) -> Vec<[f64; 2]> {
    if points.len() <= max_points || max_points < 3 {
        return points.to_vec();
    }

    let last_index = points.len() - 1;
    let interior_target = max_points - 2;
    let stride = (points.len() - 2) as f64 / interior_target as f64;

    let mut downsampled = Vec::with_capacity(max_points);
    downsampled.push(points[0]);

    for slot in 0..interior_target {
        let index = 1 + ((slot as f64 * stride).round() as usize).min(last_index - 1);
        if downsampled.last().copied() != Some(points[index]) {
            downsampled.push(points[index]);
        }
    }

    if downsampled.last().copied() != Some(points[last_index]) {
        downsampled.push(points[last_index]);
    }

    downsampled
}

/// Builds a plot-ready waveform object from the raw SCPI byte stream.
pub fn build_waveform(
    channel: u8,
    preamble: &WaveformPreamble,
    raw: &[u8],
    max_points: usize,
) -> RigolWaveform {
    let decoded = decode_waveform_points(preamble, raw);
    let points = downsample_waveform_points(&decoded, max_points);
    RigolWaveform {
        channel,
        sample_count: raw.len(),
        x_increment: preamble.x_increment,
        y_increment: preamble.y_increment,
        x_origin: preamble.x_origin,
        y_origin: preamble.y_origin,
        points,
        fetched_at: SystemTime::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_VOLTS_PER_DIV, MIN_VOLTS_PER_DIV, MeasurementKind, WaveformPreamble, build_waveform,
        decode_waveform_points, downsample_waveform_points, format_compact_number,
        format_measurement_value, step_scale_125, step_trigger_level,
    };

    #[test]
    fn trigger_level_steps_snap_to_tenth_division() {
        // 200 mV/div: 20 mV steps.
        assert_close(step_trigger_level(0.150293, 1, 0.2, 0.0), 0.18);
        assert_close(step_trigger_level(0.150293, -1, 0.2, 0.0), 0.14);
        assert_close(step_trigger_level(0.16, -3, 0.2, 0.0), 0.1);
    }

    #[test]
    fn trigger_level_stays_on_screen() {
        // 5 divisions of 200 mV around the centre; offset +0.5 V puts the
        // centre at -0.5 V.
        assert_close(step_trigger_level(0.98, 5, 0.2, 0.0), 1.0);
        assert_close(step_trigger_level(-1.4, -5, 0.2, 0.5), -1.5);
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= expected.abs() * 1e-9,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn scale_steps_follow_1_2_5_sequence() {
        let step = |v: f64, s: i32| step_scale_125(v, s, MIN_VOLTS_PER_DIV, MAX_VOLTS_PER_DIV);
        assert_close(step(0.05, 1), 0.1);
        assert_close(step(0.05, -1), 0.02);
        assert_close(step(0.1, 1), 0.2);
        assert_close(step(0.2, -1), 0.1);
        assert_close(step(1.0, -1), 0.5);
        assert_close(step(0.01, 3), 0.1);
        assert_close(step(0.01, -3), 0.001);
    }

    #[test]
    fn scale_between_sequence_values_steps_to_neighbour() {
        let step = |v: f64, s: i32| step_scale_125(v, s, MIN_VOLTS_PER_DIV, MAX_VOLTS_PER_DIV);
        assert_close(step(0.035, 1), 0.05);
        assert_close(step(0.035, -1), 0.02);
        assert_close(step(0.035, 2), 0.1);
    }

    #[test]
    fn scale_steps_clamp_to_range() {
        let step = |v: f64, s: i32| step_scale_125(v, s, MIN_VOLTS_PER_DIV, MAX_VOLTS_PER_DIV);
        assert_close(step(MIN_VOLTS_PER_DIV, -1), MIN_VOLTS_PER_DIV);
        assert_close(step(MAX_VOLTS_PER_DIV, 1), MAX_VOLTS_PER_DIV);
        // A 10x probe moves the range up a decade.
        assert_close(
            step_scale_125(0.005, -1, 10.0 * MIN_VOLTS_PER_DIV, 100.0),
            0.005,
        );
        assert_close(
            step_scale_125(50.0, 1, 0.005, 10.0 * MAX_VOLTS_PER_DIV),
            100.0,
        );
    }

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

    fn preamble() -> WaveformPreamble {
        WaveformPreamble {
            format: 0,
            wave_type: 0,
            points: 6,
            count: 1,
            x_increment: 0.5,
            x_origin: 0.0,
            x_reference: 0.0,
            y_increment: 0.1,
            y_origin: 0.0,
            y_reference: 127.0,
        }
    }

    #[test]
    fn decodes_waveform_points_from_preamble_and_bytes() {
        let points = decode_waveform_points(&preamble(), &[127, 128, 129]);
        assert_eq!(points[0], [0.0, 0.0]);
        assert_eq!(points[1], [0.5, 0.1]);
        assert_eq!(points[2], [1.0, 0.2]);
    }

    #[test]
    fn downsamples_without_losing_endpoints() {
        let source = vec![
            [0.0, 0.0],
            [1.0, 1.0],
            [2.0, 2.0],
            [3.0, 3.0],
            [4.0, 4.0],
            [5.0, 5.0],
        ];
        let downsampled = downsample_waveform_points(&source, 4);
        assert_eq!(downsampled.first().copied(), Some([0.0, 0.0]));
        assert_eq!(downsampled.last().copied(), Some([5.0, 5.0]));
        assert!(downsampled.len() <= 4);
    }

    #[test]
    fn build_waveform_keeps_sample_count_and_caps_plot_points() {
        let waveform = build_waveform(2, &preamble(), &[127, 128, 129, 130, 131, 132], 4);
        assert_eq!(waveform.channel, 2);
        assert_eq!(waveform.sample_count, 6);
        assert!(waveform.points.len() <= 4);
    }

    #[test]
    fn decodes_waveform_with_nonzero_y_origin() {
        // Simulates a channel with vertical offset: y_origin = VerticalOffset / y_increment.
        // Per the PDF formula: voltage = (raw - y_origin - y_reference) * y_increment
        let p = WaveformPreamble {
            format: 0,
            wave_type: 0,
            points: 3,
            count: 1,
            x_increment: 1e-6,
            x_origin: 0.0,
            x_reference: 0.0,
            y_increment: 0.01,
            y_origin: 20.0,
            y_reference: 127.0,
        };
        let points = decode_waveform_points(&p, &[147, 148, 127]);
        // sample 147: (147 - 20 - 127) * 0.01 = 0.0
        assert!((points[0][1] - 0.0).abs() < 1e-12);
        // sample 148: (148 - 20 - 127) * 0.01 = 0.01
        assert!((points[1][1] - 0.01).abs() < 1e-12);
        // sample 127: (127 - 20 - 127) * 0.01 = -0.20
        assert!((points[2][1] - (-0.20)).abs() < 1e-12);
    }
}
