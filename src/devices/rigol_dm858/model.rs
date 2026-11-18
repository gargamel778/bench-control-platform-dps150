//! The multimeter's values: how to reach it, the functions it names by their tokens, the unit of
//! its numbers on each range, and a reading as it sent it. No I/O.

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

    /// The factor from the number the multimeter sends on `range` to the base unit: the number is
    /// in the unit its display uses on that range, as each range showed at the bench. Continuity
    /// sends ohm; none for frequency, whose number is in Hz or kHz as the display shows it and no
    /// reply says which, and none for a range not measured at the bench.
    pub fn scale(self, range: Option<f64>) -> Option<f64> {
        let table: &[(f64, f64)] = match self {
            Self::DcVoltage => &[(1e-1, 1e-3), (1.0, 1.0), (1e1, 1.0), (1e2, 1.0), (1e3, 1.0)],
            Self::AcVoltage => &[
                (1e-1, 1e-3),
                (1.0, 1.0),
                (1e1, 1.0),
                (1e2, 1.0),
                (750.0, 1.0),
            ],
            Self::DcCurrent | Self::AcCurrent => &[
                (1e-4, 1e-6),
                (1e-3, 1e-3),
                (1e-2, 1e-3),
                (1e-1, 1e-3),
                (1.0, 1.0),
                (1e1, 1.0),
            ],
            Self::Resistance => &[
                (1e2, 1.0),
                (1e3, 1e3),
                (1e4, 1e3),
                (1e5, 1e3),
                (1e6, 1e6),
                (1e7, 1e6),
                (1e8, 1e6),
            ],
            Self::Capacitance => &[
                (1e-9, 1e-9),
                (1e-8, 1e-9),
                (1e-7, 1e-9),
                (1e-6, 1e-6),
                (1e-5, 1e-6),
                (1e-4, 1e-6),
                (1e-3, 1e-3),
                (1e-2, 1e-3),
            ],
            Self::Continuity => return Some(1.0),
            Self::Frequency => return None,
        };
        let range = range?;
        // A range can come as 9.99999999E-07 for 1E-06.
        let row = table.iter().find(|(of, _)| (range - of).abs() <= of * 1e-6);
        row.map(|(_, factor)| *factor)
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
    /// The range it was taken on, in the function's base unit, as `CONFigure?` answered it before
    /// and after the reading; none for a function without one.
    pub range: Option<f64>,
}

impl Reading {
    /// The function of its token; `None` for a token not seen at the instrument.
    pub fn function(&self) -> Option<Function> {
        Function::from_token(&self.token)
    }

    /// `value` in the base unit of its function (V, A, Ohm, F); none where the unit of its number
    /// is not known (`Function::scale`), and for a token not seen at the instrument.
    pub fn base_value(&self) -> Option<f64> {
        let scale = self.function()?.scale(self.range)?;
        Some(self.value * scale)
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
            range: None,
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
            range: None,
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

    #[test]
    fn the_scale_is_known_only_for_the_ranges_of_the_bench() {
        use Function::*;
        // A range read a little off is still its range.
        assert_eq!(Capacitance.scale(Some(9.99999999E-07)), Some(1e-6));
        assert_eq!(Resistance.scale(Some(1.00000001E+08)), Some(1e6));
        // No rule for a range the bench did not show, nor without a range.
        for (function, range) in [
            (DcVoltage, Some(2.0)),
            (DcVoltage, Some(1e4)),
            (AcVoltage, Some(1e3)),
            (DcCurrent, Some(1e-5)),
            (Resistance, Some(1e9)),
            (Capacitance, Some(1e-1)),
            (DcVoltage, None),
        ] {
            assert_eq!(function.scale(range), None, "{function:?} {range:?}");
        }
        // Continuity sends ohm; frequency the unit of the display, which no reply says.
        assert_eq!(Continuity.scale(None), Some(1.0));
        assert_eq!(Frequency.scale(None), None);
        assert_eq!(Frequency.scale(Some(1.0)), None);

        let on = |number: &str, token: &str, range: Option<f64>| Reading {
            t: 0.0,
            value: number.parse().unwrap(),
            number: number.into(),
            token: token.into(),
            range,
        };
        assert_eq!(on("2.5E+00", "OHMS", Some(1e4)).base_value(), Some(2500.0));
        assert_eq!(on("2.5E+00", "OHMS", None).base_value(), None);
        assert_eq!(on("1.0E+00", "FRES", Some(1e4)).base_value(), None);
    }
}
