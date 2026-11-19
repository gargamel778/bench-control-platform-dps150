//! The shared types of the supply kind: what a supply reports, what the app
//! asks of it, and what a supply is (`SupplyInfo`).

use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SupplyField {
    Voltage,
    Current,
    Ovp,
    Ocp,
    Opp,
}

impl SupplyField {
    pub const ALL: [SupplyField; 5] = [
        SupplyField::Voltage,
        SupplyField::Current,
        SupplyField::Ovp,
        SupplyField::Ocp,
        SupplyField::Opp,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Voltage => 0,
            Self::Current => 1,
            Self::Ovp => 2,
            Self::Ocp => 3,
            Self::Opp => 4,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Voltage => "voltage",
            Self::Current => "current",
            Self::Ovp => "ovp",
            Self::Ocp => "ocp",
            Self::Opp => "opp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Voltage => "voltage setpoint",
            Self::Current => "current limit",
            Self::Ovp => "OVP",
            Self::Ocp => "OCP",
            Self::Opp => "OPP",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Voltage | Self::Ovp => "V",
            Self::Current | Self::Ocp => "A",
            Self::Opp => "W",
        }
    }

    /// The start of the notice after a write of the field.
    pub fn notice(self) -> &'static str {
        match self {
            Self::Voltage => "Voltage setpoint",
            Self::Current => "Current setpoint",
            Self::Ovp => "OVP",
            Self::Ocp => "OCP",
            Self::Opp => "OPP",
        }
    }
}

/// Everything the console can ask of a supply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SupplyAction {
    ScanPorts,
    Connect,
    Disconnect,
    Refresh,
    Output(bool),
    Set(SupplyField, f64),
    Recall(u8),
    Store(u8),
    Buzzer(bool),
}

/// One write a driver carries out. Slots count from 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Write {
    Output(bool),
    Set(SupplyField, f64),
    /// Stores the values into the preset `slot`.
    Store {
        slot: u8,
        voltage: f64,
        current: f64,
    },
    /// Sets voltage and current from the preset `slot`; never the output.
    Recall(u8),
    Buzzer(bool),
}

/// What a write did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Written {
    Done,
    /// The value the driver wrote: the one asked for, or the limit it clamped it to.
    Value(f64),
    /// The preset a recall set.
    Preset {
        voltage: f64,
        current: f64,
    },
}

/// How much a read gets: `Fast` what a poll needs, `Full` also what only a
/// write changes (presets, model, buzzer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Fast,
    Full,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Regulation {
    Cv,
    Cc,
    Unknown(String),
}

/// Upper limits of a supply's setpoints and of its OPP.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
}

/// The supply's energy and charge counters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Totals {
    pub energy_wh: f64,
    pub charge_ah: f64,
}

/// What a supply reported last.
#[derive(Debug, Clone, PartialEq)]
pub struct SupplyData {
    pub output_on: bool,
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
    /// Reported setpoints and protection values, by `SupplyField::index`.
    pub values: [f64; 5],
    /// Voltage and current of each preset, `SupplyInfo::slots` entries.
    pub presets: Vec<(f64, f64)>,
    /// Labels of the active protection trips; empty: OK.
    pub trips: Vec<String>,
    /// `None` for a supply that reports no regulation mode.
    pub regulation: Option<Regulation>,
    /// What the supply accepts now; with `SupplyInfo::limits_reported` at most what it reports.
    pub limits: Limits,
    pub totals: Option<Totals>,
    /// `None`: the supply does not expose its buzzer.
    pub buzzer: Option<bool>,
    /// The values of `SupplyInfo::protection_rows`, in their order.
    pub protection_values: Vec<String>,
    /// The values of `SupplyInfo::device_rows`, in their order.
    pub device_values: Vec<String>,
}

impl SupplyData {
    pub fn value(&self, field: SupplyField) -> f64 {
        self.values[field.index()]
    }
}

/// One entry of a supply's history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupplySample {
    pub t: f64,
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
}

/// How far back a supply's history reaches, in seconds.
pub const SUPPLY_HISTORY_SECS: f64 = 900.0;
/// The most entries a supply's history keeps: the data read back after each write comes between
/// the polls, and the cap bounds the memory whatever the rate.
pub const MAX_SUPPLY_HISTORY: usize = 3_600;

/// Appends `sample`, then drops from the front what is older than 900 s before it or beyond the cap.
pub fn push_sample(history: &mut VecDeque<SupplySample>, sample: SupplySample) {
    history.push_back(sample);
    let oldest = sample.t - SUPPLY_HISTORY_SECS;
    while history.len() > MAX_SUPPLY_HISTORY
        || history.front().is_some_and(|first| first.t < oldest)
    {
        history.pop_front();
    }
}

/// The order of a recall's two writes, so that the new voltage never comes out under the old,
/// higher current limit: the current first when the preset's is below the present current
/// setpoint, else the voltage first.
pub fn recall_order(preset_current: f64, present_current: f64) -> [SupplyField; 2] {
    if preset_current < present_current {
        [SupplyField::Current, SupplyField::Voltage]
    } else {
        [SupplyField::Voltage, SupplyField::Current]
    }
}

/// The error of a recall of preset `slot` (from 0) whose second write failed with `error` after
/// the first, of `written` at `value`, went out: the supply holds the one, not the other.
pub fn recall_cut_short(
    slot: u8,
    written: SupplyField,
    value: f64,
    error: &super::SupplyError,
) -> super::SupplyError {
    let number = u32::from(slot) + 1;
    let other = match written {
        SupplyField::Voltage => SupplyField::Current,
        _ => SupplyField::Voltage,
    };
    let value = match written {
        SupplyField::Voltage => format!("{value:.2} V"),
        _ => format!("{value:.3} A"),
    };
    let (written, other) = (written.label(), other.label());
    super::SupplyError(format!(
        "Preset M{number}: {written} {value} written, {other} not: {error}"
    ))
}

/// How a field of a supply is rounded, stepped and shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldFormat {
    pub resolution: f64,
    pub step: f64,
    pub decimals: usize,
}

/// How a field of a supply is stepped, limited and written: the page rounds and limits a value
/// with it before it sends it, so that what it shows as sent is what the driver writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldSpec {
    pub resolution: f64,
    pub step: f64,
    pub max: f64,
    pub decimals: usize,
    pub unit: &'static str,
}

/// A row of the Device section: its label, and whether its value is a text the supply reports,
/// which may be cut and shows in full on hover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoRow {
    pub label: &'static str,
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParamKind {
    /// The serial port: the list of the last scan and the typed path.
    Port,
    /// A whole number in `min..=max`.
    Number {
        default: u64,
        min: u64,
        max: u64,
        speed: f64,
        suffix: &'static str,
    },
}

/// A connection parameter; `key` names it in the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Param {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: ParamKind,
    /// In the row of the parameter before it.
    pub beside: bool,
}

/// The values of a supply's connection parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionValues {
    pub port: String,
    pub numbers: BTreeMap<&'static str, u64>,
}

impl ConnectionValues {
    pub fn number(&self, key: &str) -> Option<u64> {
        self.numbers.get(key).copied()
    }
}

/// The most presets a supply page shows: its memory strip is a grid of this many tiles.
pub const MAX_SLOTS: usize = 6;

/// What a supply is: its limits, fields, rows and connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupplyInfo {
    /// The most the driver writes.
    pub limits: Limits,
    /// The supply reports its own limits; before it did, the header shows the maker only.
    pub limits_reported: bool,
    /// By `SupplyField::index`.
    pub fields: [FieldFormat; 5],
    /// The protection fields the supply lacks, only OVP, OCP and OPP: voltage and current every
    /// supply has. The page keeps their rows and shows "not available"; nothing is sent for them.
    pub missing: &'static [SupplyField],
    /// Of the measured voltage, current and power.
    pub readout_decimals: [usize; 3],
    /// At most `MAX_SLOTS`; 0 for a supply without memory.
    pub slots: usize,
    pub has_regulation: bool,
    pub has_totals: bool,
    pub has_buzzer: bool,
    /// The supply reports protection trips; without, the page shows no protection chip.
    pub has_trips: bool,
    pub protection_rows: &'static [&'static str],
    pub device_rows: &'static [InfoRow],
    pub connection: &'static [Param],
    /// USB vendor and product id; a port with them counts as detected.
    pub usb_ids: Option<(u16, u16)>,
    /// A line below the connection buttons.
    pub connection_hint: Option<&'static str>,
    /// The tooltip of the header's protection chip and of the OPP label.
    pub note: Option<&'static str>,
}

impl SupplyInfo {
    /// The supply has `field`: it is not one of `missing`.
    pub fn has(&self, field: SupplyField) -> bool {
        !self.missing.contains(&field)
    }

    /// The field's format, with the limit of its quantity as `max`.
    pub fn field_spec(&self, field: SupplyField, limits: Limits) -> FieldSpec {
        let format = self.fields[field.index()];
        let max = match field {
            SupplyField::Voltage | SupplyField::Ovp => limits.voltage,
            SupplyField::Current | SupplyField::Ocp => limits.current,
            SupplyField::Opp => limits.power,
        };
        FieldSpec {
            resolution: format.resolution,
            step: format.step,
            max,
            decimals: format.decimals,
            unit: field.unit(),
        }
    }

    pub fn has_port(&self) -> bool {
        self.connection
            .iter()
            .any(|param| param.kind == ParamKind::Port)
    }

    /// No port, and the default of every number.
    pub fn defaults(&self) -> ConnectionValues {
        let numbers = self
            .connection
            .iter()
            .filter_map(|param| match param.kind {
                ParamKind::Number { default, .. } => Some((param.key, default)),
                ParamKind::Port => None,
            })
            .collect();
        ConnectionValues {
            port: String::new(),
            numbers,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};

    use super::*;

    /// A made-up supply: a format of its own per field, no OPP, two numbers, and limits other than
    /// the ones a test passes.
    const MADE_UP: SupplyInfo = SupplyInfo {
        limits: Limits {
            voltage: 60.0,
            current: 3.0,
            power: 120.0,
        },
        limits_reported: false,
        fields: [
            FieldFormat {
                resolution: 0.01,
                step: 0.1,
                decimals: 2,
            },
            FieldFormat {
                resolution: 0.001,
                step: 0.01,
                decimals: 3,
            },
            FieldFormat {
                resolution: 0.02,
                step: 0.2,
                decimals: 1,
            },
            FieldFormat {
                resolution: 0.005,
                step: 0.05,
                decimals: 4,
            },
            FieldFormat {
                resolution: 0.5,
                step: 5.0,
                decimals: 0,
            },
        ],
        missing: &[SupplyField::Opp],
        readout_decimals: [1, 2, 3],
        slots: 2,
        has_regulation: false,
        has_totals: false,
        has_buzzer: false,
        has_trips: false,
        protection_rows: &[],
        device_rows: &[],
        connection: &[
            Param {
                key: "port",
                label: "Port",
                kind: ParamKind::Port,
                beside: false,
            },
            Param {
                key: "rate",
                label: "Rate",
                kind: ParamKind::Number {
                    default: 19_200,
                    min: 300,
                    max: 57_600,
                    speed: 1.0,
                    suffix: "",
                },
                beside: false,
            },
            Param {
                key: "wait_ms",
                label: "Wait",
                kind: ParamKind::Number {
                    default: 250,
                    min: 10,
                    max: 900,
                    speed: 5.0,
                    suffix: " ms",
                },
                beside: true,
            },
        ],
        usb_ids: None,
        connection_hint: None,
        note: None,
    };

    #[test]
    fn field_specs_take_their_max_from_the_limits() {
        use SupplyField::*;
        let limits = Limits {
            voltage: 12.5,
            current: 1.5,
            power: 18.0,
        };
        for (field, max, unit) in [
            (Voltage, 12.5, "V"),
            (Current, 1.5, "A"),
            (Ovp, 12.5, "V"),
            (Ocp, 1.5, "A"),
            (Opp, 18.0, "W"),
        ] {
            let format = MADE_UP.fields[field.index()];
            let expected = FieldSpec {
                resolution: format.resolution,
                step: format.step,
                max,
                decimals: format.decimals,
                unit,
            };
            assert_eq!(MADE_UP.field_spec(field, limits), expected, "{field:?}");
            assert_eq!(field.unit(), unit, "{field:?}");
        }
    }

    #[test]
    fn a_supply_has_every_field_but_the_missing_ones() {
        use SupplyField::*;
        for (field, has) in [
            (Voltage, true),
            (Current, true),
            (Ovp, true),
            (Ocp, true),
            (Opp, false),
        ] {
            assert_eq!(MADE_UP.has(field), has, "{field:?}");
        }
        let lacks_nothing = SupplyInfo {
            missing: &[],
            ..MADE_UP
        };
        let has = |field| lacks_nothing.has(field);
        assert!(SupplyField::ALL.into_iter().all(has));
    }

    #[test]
    fn the_defaults_come_from_the_parameters() {
        let defaults = MADE_UP.defaults();
        assert_eq!(defaults.port, "");
        let numbers = BTreeMap::from([("rate", 19_200), ("wait_ms", 250)]);
        assert_eq!(defaults.numbers, numbers);
        assert_eq!(defaults.number("wait_ms"), Some(250));
        assert_eq!(defaults.number("port"), None);
        assert!(MADE_UP.has_port());

        let without_port = SupplyInfo {
            connection: &[],
            ..MADE_UP
        };
        assert!(!without_port.has_port());
        assert_eq!(without_port.defaults(), ConnectionValues::default());
    }

    #[test]
    fn the_history_keeps_15_minutes_and_at_most_3600_entries() {
        let sample = |t: f64| SupplySample {
            t,
            voltage: 12.0,
            current: 0.5,
            power: 6.0,
        };
        let mut history = VecDeque::new();
        for step in 0..=4000 {
            push_sample(&mut history, sample(f64::from(step) * 0.5)); // 0 to 2000 s
        }
        assert_eq!(history.len(), 1801);
        assert_eq!(
            (history.front().unwrap().t, history.back().unwrap().t),
            (1100.0, 2000.0)
        );

        let mut fast = VecDeque::new();
        for step in 0..5000 {
            push_sample(&mut fast, sample(f64::from(step) * 0.125)); // 625 s, eight a second
        }
        assert_eq!(fast.len(), MAX_SUPPLY_HISTORY);
        assert_eq!(
            (fast.front().unwrap().t, fast.back().unwrap().t),
            (175.0, 624.875)
        );
    }
}
