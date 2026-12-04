//! The multimeter's values: how to reach it, the functions it names by their tokens, the unit of
//! its numbers on each range, a reading as it sent it, the settings a page can write, and what the
//! console refuses to send. No I/O.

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
    /// Every function, in the order of the enum.
    pub const ALL: [Function; 8] = [
        Self::DcVoltage,
        Self::AcVoltage,
        Self::DcCurrent,
        Self::AcCurrent,
        Self::Resistance,
        Self::Continuity,
        Self::Capacitance,
        Self::Frequency,
    ];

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
        match self {
            Self::Continuity => return Some(1.0),
            Self::Frequency => return None,
            _ => {}
        }
        let range = range?;
        // A range can come as 9.99999999E-07 for 1E-06.
        let row = self.rows().iter().find(|(of, _)| near(range, *of));
        row.map(|(_, factor)| *factor)
    }

    /// Its ranges in its base unit, from the smallest: the ranges measured at the bench; none for
    /// continuity and frequency, which have no range the driver reads.
    pub fn ranges(self) -> Vec<f64> {
        self.rows().iter().map(|(range, _)| *range).collect()
    }

    /// Each range measured at the bench with the factor from the number the multimeter sends on
    /// it to the base unit; none for continuity and frequency.
    fn rows(self) -> &'static [(f64, f64)] {
        match self {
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
            Self::Continuity | Self::Frequency => &[],
        }
    }

    /// Its name in the programming guide, as `FUNCtion "<name>"` takes it.
    pub fn scpi_name(self) -> &'static str {
        match self {
            Self::DcVoltage => "VOLTage:DC",
            Self::AcVoltage => "VOLTage:AC",
            Self::DcCurrent => "CURRent:DC",
            Self::AcCurrent => "CURRent:AC",
            Self::Resistance => "RESistance",
            Self::Continuity => "CONTinuity",
            Self::Capacitance => "CAPacitance",
            Self::Frequency => "FREQuency",
        }
    }

    /// The node of its range and its rate, its name in the programming guide; none for
    /// continuity and frequency, whose range the driver does not read.
    pub fn node(self) -> Option<&'static str> {
        match self {
            Self::Continuity | Self::Frequency => None,
            _ => Some(self.scpi_name()),
        }
    }

    /// Whether it has a rate, `<node>:NPLC` in the programming guide.
    pub fn has_rate(self) -> bool {
        matches!(self, Self::DcVoltage | Self::DcCurrent | Self::Resistance)
    }
}

/// Whether `value` is `of`, within 1E-6 of it relative.
fn near(value: f64, of: f64) -> bool {
    (value - of).abs() <= of.abs() * 1e-6
}

/// An integration time the panel names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rate {
    Slow,
    Medium,
    Fast,
}

impl Rate {
    /// Every rate, from the slowest.
    pub const ALL: [Rate; 3] = [Self::Slow, Self::Medium, Self::Fast];

    /// The rate whose integration time is `nplc` power line cycles, within 1E-6; none for any
    /// other.
    pub fn of(nplc: f64) -> Option<Rate> {
        Self::ALL
            .into_iter()
            .find(|rate| (nplc - rate.nplc()).abs() <= 1e-6)
    }

    /// Its integration time in power line cycles.
    pub fn nplc(self) -> f64 {
        match self {
            Self::Slow => 20.0,
            Self::Medium => 5.0,
            Self::Fast => 0.4,
        }
    }

    /// Its name on the panel and on the page.
    pub fn label(self) -> &'static str {
        match self {
            Self::Slow => "SLOW",
            Self::Medium => "MEDIUM",
            Self::Fast => "FAST",
        }
    }
}

/// The revision of the lines the driver's `line` gives for the typed writes, the mark an unlock
/// of control is kept for. Raised by hand whenever a line of `line` changes, so that a stored
/// unlock no longer holds.
pub const WRITES_REVISION: u32 = 1;

/// A setting a page writes to the multimeter: the driver's `line` gives its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Write {
    /// The function, with the range and the rate the multimeter keeps for it.
    Function(Function),
    /// Auto range on, for the function.
    AutoRange(Function),
    /// A fixed range of the function, in its base unit.
    Range(Function, f64),
    /// The rate of the function.
    Rate(Function, Rate),
}

impl Write {
    /// Whether `setup`, read after the write, shows it: the setup is of the write's function
    /// and has auto range on, the range with auto range off, or the rate it sets.
    pub fn shown_by(self, setup: Option<&Setup>) -> bool {
        let Some(setup) = setup else {
            return false;
        };
        let near = |value: Option<f64>, of: f64| value.is_some_and(|value| near(value, of));
        match self {
            Self::Function(function) => setup.function == function,
            Self::AutoRange(function) => {
                setup.function == function && setup.auto_range == Some(true)
            }
            Self::Range(function, range) => {
                setup.function == function
                    && setup.auto_range == Some(false)
                    && near(setup.range, range)
            }
            Self::Rate(function, rate) => {
                setup.function == function && near(setup.nplc, rate.nplc())
            }
        }
    }

    /// Every write a page can offer: the eight functions; then for each function with a node,
    /// auto range and each of its ranges; then for each function with a rate the three rates.
    #[cfg(test)]
    pub(crate) fn all() -> Vec<Write> {
        use Function::*;
        let functions = [
            DcVoltage,
            AcVoltage,
            DcCurrent,
            AcCurrent,
            Resistance,
            Continuity,
            Capacitance,
            Frequency,
        ];
        let mut all: Vec<Write> = functions.map(Self::Function).to_vec();
        for function in functions.into_iter().filter(|f| f.node().is_some()) {
            all.push(Self::AutoRange(function));
            let ranges = function.ranges().into_iter();
            all.extend(ranges.map(|range| Self::Range(function, range)));
        }
        for function in functions.into_iter().filter(|f| f.has_rate()) {
            let rates = [Rate::Slow, Rate::Medium, Rate::Fast];
            all.extend(rates.map(|rate| Self::Rate(function, rate)));
        }
        all
    }
}

/// The console's refusal of a line with a line break: a line is one command.
pub const REFUSED_LINE_BREAK: &str =
    "Not sent: the console sends one command at a time; remove the line breaks";

/// The console's refusal of a line with a question mark sent as a command: its reply would be
/// read as the reply of the next query.
pub const REFUSED_QUERY_AS_SEND: &str =
    "Not sent: a line with a question mark is a query; use Query, so that its reply is read";

/// The console's refusal of `SYSTem:REMote`, which the firmware does not know: at the bench on
/// 2026-11-19 it reported an internal fault and gave no control back.
pub const REFUSED_REMOTE: &str = "Not sent: the multimeter's firmware does not know SYSTem:REMote \
                                  and reported an internal fault when it got it; Remote \
                                  reconnects instead";

/// Why the console does not send `line`, as a command (`send`) or as a query: a line break, a
/// question mark in a command, or a part between `;` whose header is `SYSTem:REMote` in any
/// spelling. `None` for every other line.
pub fn console_refusal(line: &str, send: bool) -> Option<&'static str> {
    if line.contains(['\r', '\n']) {
        Some(REFUSED_LINE_BREAK)
    } else if line.split(';').any(is_remote) {
        Some(REFUSED_REMOTE)
    } else if send && line.contains('?') {
        Some(REFUSED_QUERY_AS_SEND)
    } else {
        None
    }
}

/// Whether `part`, one command of a line, has the header `SYSTem:REMote`: trimmed, without a
/// leading `:`, in any case, up to the first blank or `?`, each word in its short or long form.
fn is_remote(part: &str) -> bool {
    let part = part.trim();
    let part = part.strip_prefix(':').unwrap_or(part);
    let header = part.split([' ', '\t', '?']).next().unwrap_or_default();
    let header = header.to_ascii_uppercase();
    let words: Vec<&str> = header.split(':').collect();
    matches!(words.as_slice(), ["SYST" | "SYSTEM", "REM" | "REMOTE"])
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
    use super::{
        Function, REFUSED_LINE_BREAK, REFUSED_QUERY_AS_SEND, REFUSED_REMOTE, Rate, Reading,
        Settling, Setup, Write, console_refusal,
    };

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

    #[test]
    fn every_function_has_its_name_and_its_node_as_the_programming_guide_documents() {
        use Function::*;
        for (function, name, has_node, has_rate) in [
            (DcVoltage, "VOLTage:DC", true, true),
            (AcVoltage, "VOLTage:AC", true, false),
            (DcCurrent, "CURRent:DC", true, true),
            (AcCurrent, "CURRent:AC", true, false),
            (Resistance, "RESistance", true, true),
            (Continuity, "CONTinuity", false, false),
            (Capacitance, "CAPacitance", true, false),
            (Frequency, "FREQuency", false, false),
        ] {
            assert_eq!(function.scpi_name(), name);
            assert_eq!(function.node(), has_node.then_some(name), "{function:?}");
            assert_eq!(function.has_rate(), has_rate, "{function:?}");
        }
    }

    #[test]
    fn the_ranges_are_the_ranges_measured_at_the_bench() {
        use Function::*;
        let current = vec![1e-4, 1e-3, 1e-2, 1e-1, 1.0, 10.0];
        for (function, ranges) in [
            (DcVoltage, vec![0.1, 1.0, 10.0, 100.0, 1000.0]),
            (AcVoltage, vec![0.1, 1.0, 10.0, 100.0, 750.0]),
            (DcCurrent, current.clone()),
            (AcCurrent, current),
            (Resistance, vec![1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8]),
            (
                Capacitance,
                vec![1e-9, 1e-8, 1e-7, 1e-6, 1e-5, 1e-4, 1e-3, 1e-2],
            ),
            (Continuity, vec![]),
            (Frequency, vec![]),
        ] {
            assert_eq!(function.ranges(), ranges, "{function:?}");
            for range in ranges {
                assert!(
                    function.scale(Some(range)).is_some(),
                    "{function:?} {range}"
                );
            }
        }
    }

    #[test]
    fn a_write_is_shown_by_the_setup_that_has_it() {
        use Function::*;
        let setup = Setup {
            function: DcVoltage,
            range: Some(10.0),
            auto_range: Some(false),
            nplc: Some(20.0),
        };
        for write in [
            Write::Function(DcVoltage),
            Write::Range(DcVoltage, 10.0),
            Write::Range(DcVoltage, 10.000001),
            Write::Rate(DcVoltage, Rate::Slow),
        ] {
            assert!(write.shown_by(Some(&setup)), "{write:?}");
            assert!(!write.shown_by(None), "{write:?}");
        }
        for write in [
            Write::AutoRange(DcVoltage),
            Write::Range(DcVoltage, 1.0),
            Write::Rate(DcVoltage, Rate::Fast),
            Write::Function(DcCurrent),
            Write::Range(DcCurrent, 10.0),
        ] {
            assert!(!write.shown_by(Some(&setup)), "{write:?}");
            assert!(!write.shown_by(None), "{write:?}");
        }
    }

    #[test]
    fn the_list_has_the_sixty_writes_a_page_can_offer() {
        let all = Write::all();
        assert_eq!(all.len(), 60);
        for (index, write) in all.iter().enumerate() {
            assert!(!all[..index].contains(write), "{write:?} is there twice");
        }
    }

    #[test]
    fn the_console_refuses_what_must_not_leave() {
        let both = |line: &str| (console_refusal(line, true), console_refusal(line, false));
        // A line break first, also in a line with a question mark.
        let line_break = Some(REFUSED_LINE_BREAK);
        assert_eq!(both("*IDN?\nCONF?"), (line_break, line_break));
        assert_eq!(both("CONF\r"), (line_break, line_break));
        // A query sent with Send.
        for line in ["*IDN?", "VOLT:DC:RANG? MAX"] {
            assert_eq!(both(line), (Some(REFUSED_QUERY_AS_SEND), None), "{line}");
        }
        // The header the firmware does not know, in each of its spellings and in a compound line.
        for line in [
            "SYSTem:REMote",
            "syst:rem",
            ":SYSTEM:REMOTE",
            "  SYST:REMote  ",
            "SYSTem:REMote?",
            "*CLS;SYST:REM",
            "SYST:REM;*IDN?",
        ] {
            let remote = Some(REFUSED_REMOTE);
            assert_eq!(both(line), (remote, remote), "{line}");
        }
        for line in [
            "SYSTem:BEEPer",
            "SYSTem:REMoteX",
            "CONFigure:VOLTage:DC 10",
            "FUNCtion \"RESistance\"",
        ] {
            assert_eq!(both(line), (None, None), "{line}");
        }
        for line in ["FETCh?", "CONFigure:RESistance"] {
            assert_eq!(console_refusal(line, false), None, "{line}");
        }
        assert_eq!(
            REFUSED_LINE_BREAK,
            "Not sent: the console sends one command at a time; remove the line breaks"
        );
        assert_eq!(
            REFUSED_QUERY_AS_SEND,
            "Not sent: a line with a question mark is a query; use Query, so that its reply is read"
        );
        assert_eq!(
            REFUSED_REMOTE,
            "Not sent: the multimeter's firmware does not know SYSTem:REMote and reported an \
             internal fault when it got it; Remote reconnects instead"
        );
    }
}
