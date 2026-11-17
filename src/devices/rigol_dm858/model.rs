//! The multimeter's values: how to reach it, the functions it names by their tokens, and a reading
//! as it sent it. No I/O.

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

/// Where and how long to reach the multimeter: the values of its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub host: String,
    pub port: u16,
    /// The reply deadline of each query (ms).
    pub timeout_ms: u64,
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

#[cfg(test)]
mod tests {
    use super::{Function, Reading};

    #[test]
    fn every_token_seen_at_the_instrument_names_its_function() {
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
