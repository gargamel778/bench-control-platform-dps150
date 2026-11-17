//! The multimeter's values: how to reach it, the functions it names by their tokens, and a reading
//! as it sent it. No I/O.

use std::time::Duration;

/// The port of its SCPI socket; 5555, the scope's, is closed on the multimeter.
pub const DEFAULT_PORT: u16 = 5025;
/// How long a query waits for its reply unless the settings say otherwise (ms).
pub const DEFAULT_TIMEOUT_MS: u64 = 1000;
/// The shortest reply deadline the settings take (ms).
pub const TIMEOUT_MS_MIN: u64 = 200;
/// The longest reply deadline the settings take (ms).
pub const TIMEOUT_MS_MAX: u64 = 5000;
/// The value the multimeter sends when it has none: an overload, an open input, or no reading
/// yet after a change of function.
pub const NO_VALUE: f64 = 9.9e37;
/// How many replies without a value after a connect or a change of function are shown as
/// waiting for the first value; later ones are out of range.
pub const WAIT_POLLS: u32 = 10;

/// What the multimeter says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub firmware: String,
}

/// How the multimeter measures, as read from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    pub function: Function,
    /// The range in the function's base unit (V, A, Ohm, F); none for a function without one,
    /// as continuity and frequency.
    pub range: Option<f64>,
    /// Whether the multimeter picks the range itself; none where it was not read.
    pub auto_range: Option<bool>,
    /// The integration time in power line cycles; none for a function without one.
    pub nplc: Option<f64>,
}

/// Where and how long to reach the multimeter: the values of its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// The reply deadline of each query (ms).
    pub timeout_ms: u64,
}

impl Config {
    /// The reply deadline of each query, which also bounds the connect and each send.
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

/// A measuring function, by the token the multimeter puts after a reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    DcVoltage,
    AcVoltage,
    DcCurrent,
    AcCurrent,
    /// 2-wire resistance.
    Resistance,
    Continuity,
    Capacitance,
    Frequency,
}

impl Function {
    /// The function of `token`, exactly as the multimeter sends it; `None` for a token not seen
    /// at the instrument.
    pub fn from_token(token: &str) -> Option<Function> {
        Some(match token {
            "VDC" => Self::DcVoltage,
            "VAC" => Self::AcVoltage,
            "ADC" => Self::DcCurrent,
            "AAC" => Self::AcCurrent,
            "OHMS" => Self::Resistance,
            "CONT" => Self::Continuity,
            "CAP" => Self::Capacitance,
            "FREQ" => Self::Frequency,
            _ => return None,
        })
    }

    /// Its short text, in the tab's chip.
    pub fn short(self) -> &'static str {
        match self {
            Self::DcVoltage => "DCV",
            Self::AcVoltage => "ACV",
            Self::DcCurrent => "DCI",
            Self::AcCurrent => "ACI",
            Self::Resistance => "R 2W",
            Self::Continuity => "CONT",
            Self::Capacitance => "CAP",
            Self::Frequency => "FREQ",
        }
    }

    /// Its name on the page, in the band's chip.
    pub fn label(self) -> &'static str {
        match self {
            Self::DcVoltage => "DC VOLTAGE",
            Self::AcVoltage => "AC VOLTAGE",
            Self::DcCurrent => "DC CURRENT",
            Self::AcCurrent => "AC CURRENT",
            Self::Resistance => "RESISTANCE 2-WIRE",
            Self::Continuity => "CONTINUITY",
            Self::Capacitance => "CAPACITANCE",
            Self::Frequency => "FREQUENCY",
        }
    }

    /// The word the multimeter's display shows for a reading out of range: `OPEN` in
    /// continuity, `OVERLOAD` in every other function.
    pub fn out_of_range_word(self) -> &'static str {
        match self {
            Self::Continuity => "OPEN",
            _ => "OVERLOAD",
        }
    }

    /// Its units with their factors, from the smallest.
    pub fn units(self) -> &'static [(f64, &'static str)] {
        match self {
            Self::DcVoltage | Self::AcVoltage => &[(1e-3, "mV"), (1.0, "V")],
            Self::DcCurrent | Self::AcCurrent => &[(1e-6, "uA"), (1e-3, "mA"), (1.0, "A")],
            Self::Resistance => &[(1.0, "Ohm"), (1e3, "kOhm"), (1e6, "MOhm")],
            Self::Continuity => &[(1.0, "Ohm")],
            Self::Capacitance => &[(1e-9, "nF"), (1e-6, "uF"), (1e-3, "mF")],
            Self::Frequency => &[(1.0, "Hz"), (1e3, "kHz"), (1e6, "MHz")],
        }
    }

    /// Whether its value is shown as the multimeter sent it, number and token: the capacitance,
    /// whose scale is not confirmed.
    pub fn as_sent(self) -> bool {
        matches!(self, Self::Capacitance)
    }
}

/// One reading, as the multimeter sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Seconds since the connection opened.
    pub t: f64,
    /// `number` as a value.
    pub value: f64,
    /// The number as the multimeter sent it, e.g. `7.50817322E+01`.
    pub number: String,
    /// The token of its function as the multimeter sent it, e.g. `VDC`.
    pub token: String,
}

impl Reading {
    /// The function of its token; `None` for a token not seen at the instrument.
    pub fn function(&self) -> Option<Function> {
        Function::from_token(&self.token)
    }

    /// Whether the multimeter sent `NO_VALUE`, in either spelling (`9.9E37`, `9.90000000E+37`).
    pub fn is_no_value(&self) -> bool {
        self.value == NO_VALUE
    }
}

/// Whether a reading is shown as waiting for the first value of its function. The multimeter
/// sends `NO_VALUE` before its first reading after a change of function, while its range moves
/// and out of range, and the reply does not say which: so after a connect (a new `Settling`) and
/// after a change of the token, up to `WAIT_POLLS` replies without a value count as waiting, and
/// every later one as out of range.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settling {
    /// The token of the last reading; none before the first.
    token: Option<String>,
    /// The replies without a value since the token changed; none once a reply of that token had
    /// a value or the wait ran out.
    without_value: Option<u32>,
}

impl Settling {
    /// Takes the next reading: whether it is shown as waiting.
    pub fn take(&mut self, reading: &Reading) -> bool {
        if self.token.as_deref() != Some(reading.token.as_str()) {
            self.token = Some(reading.token.clone());
            self.without_value = Some(0);
        }
        let Some(count) = self.without_value else {
            return false;
        };
        if !reading.is_no_value() || count >= WAIT_POLLS {
            self.without_value = None;
            return false;
        }
        self.without_value = Some(count + 1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Function, Reading, Settling};

    fn reading(number: &str, token: &str) -> Reading {
        Reading {
            t: 0.0,
            value: number.parse().unwrap(),
            number: number.into(),
            token: token.into(),
        }
    }

    #[test]
    fn waits_for_the_first_value_after_a_change_of_function_captured_from_dm858() {
        let mut settling = Settling::default();
        let shown: Vec<bool> = [
            ("9.90000000E+37", "VAC"),
            ("9.90000000E+37", "VAC"),
            ("5.75942643E-02", "VAC"),
            ("9.90000000E+37", "VAC"),
            ("9.90000000E+37", "VAC"),
            ("9.90000000E+37", "VAC"),
            ("1.88689304E-01", "VAC"),
            ("9.90000000E+37", "AAC"),
            ("9.90000000E+37", "AAC"),
            ("0.00000000E+00", "AAC"),
        ]
        .iter()
        .map(|(number, token)| settling.take(&reading(number, token)))
        .collect();
        // Waiting only before the first value of a function; later the same reply is out of range.
        assert_eq!(
            shown,
            [
                true, true, false, false, false, false, false, true, true, false
            ]
        );
    }

    #[test]
    fn stops_waiting_after_ten_polls_without_a_value() {
        let mut settling = Settling::default();
        let none = reading("9.90000000E+37", "OHMS");
        let shown: Vec<bool> = (0..12).map(|_| settling.take(&none)).collect();
        assert_eq!(shown[..10], [true; 10]);
        assert_eq!(shown[10..], [false, false]);
        // A new connection starts the wait again.
        assert!(Settling::default().take(&none));
    }

    #[test]
    fn every_function_has_its_label_and_its_word_out_of_range() {
        use Function::*;
        for (function, label, word) in [
            (DcVoltage, "DC VOLTAGE", "OVERLOAD"),
            (AcVoltage, "AC VOLTAGE", "OVERLOAD"),
            (DcCurrent, "DC CURRENT", "OVERLOAD"),
            (AcCurrent, "AC CURRENT", "OVERLOAD"),
            (Resistance, "RESISTANCE 2-WIRE", "OVERLOAD"),
            (Continuity, "CONTINUITY", "OPEN"),
            (Capacitance, "CAPACITANCE", "OVERLOAD"),
            (Frequency, "FREQUENCY", "OVERLOAD"),
        ] {
            assert_eq!(
                (function.label(), function.out_of_range_word()),
                (label, word)
            );
        }
    }

    #[test]
    fn every_token_names_its_function_captured_from_dm858() {
        use Function::*;
        for (token, function, short) in [
            ("VDC", DcVoltage, "DCV"),
            ("VAC", AcVoltage, "ACV"),
            ("ADC", DcCurrent, "DCI"),
            ("AAC", AcCurrent, "ACI"),
            ("OHMS", Resistance, "R 2W"),
            ("CONT", Continuity, "CONT"),
            ("CAP", Capacitance, "CAP"),
            ("FREQ", Frequency, "FREQ"),
        ] {
            assert_eq!(Function::from_token(token), Some(function), "{token}");
            assert_eq!(function.short(), short);
            assert_eq!(function.as_sent(), function == Capacitance);
            assert!(
                function
                    .units()
                    .windows(2)
                    .all(|pair| pair[0].0 < pair[1].0)
            );
        }
        for token in ["FRES", "DIOD", "PER", "TEMP", "vdc", ""] {
            assert_eq!(Function::from_token(token), None, "{token}");
        }
    }

    #[test]
    fn a_reading_knows_its_function_and_whether_it_has_a_value() {
        let reading = |number: &str, token: &str| Reading {
            t: 0.0,
            value: number.parse().unwrap(),
            number: number.into(),
            token: token.into(),
        };
        assert_eq!(
            reading("7.50817322E+01", "VDC").function(),
            Some(Function::DcVoltage)
        );
        assert!(!reading("7.50817322E+01", "VDC").is_no_value());
        assert!(reading("9.90000000E+37", "OHMS").is_no_value());
        assert!(reading("9.9E37", "CONT").is_no_value());
        assert_eq!(reading("1.0", "FRES").function(), None);
    }
}
