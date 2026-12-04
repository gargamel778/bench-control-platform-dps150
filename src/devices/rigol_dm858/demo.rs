//! The multimeter in demo mode: five minutes of a DC voltage near 10 V with its identity and
//! setup, a reading and setup for each rarer view, the error of a failed connect and the entries
//! of the console. Each number
//! is written as the multimeter writes it on its range, in the unit of its display. Data only;
//! the app puts it on the page.

use super::model::{Function, Identity, NO_VALUE, REFUSED_REMOTE, Reading, Setup};

/// The address the demo shows as connected.
pub const HOST: &str = "192.168.1.60";
/// What a connect to `HOST` reports when nothing answers there.
pub const CONNECT_ERROR: &str =
    "connection failed: 192.168.1.60:5025: Connection refused (os error 61)";
/// The longest host name of the demo, for the view with the widest texts.
pub const WIDE_HOST: &str = "dm858-bench-left.measurement.example";

/// The console's entries of the demo, oldest first: time, line, reply and error. A query with its
/// reply, a command, and `SYSTem:REMote` refused.
pub const CONSOLE: [(&str, &str, Option<&str>, Option<&str>); 4] = [
    (
        "12:00:01",
        "*IDN?",
        Some("Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22"),
        None,
    ),
    ("12:00:09", "FUNCtion?", Some("\"VOLT\""), None),
    ("12:00:15", "CONFigure:VOLTage:DC 10", None, None),
    ("12:00:21", "SYSTem:REMote", None, Some(REFUSED_REMOTE)),
];

/// What the demo's multimeter says of itself, with a made-up serial number.
pub fn identity() -> Identity {
    Identity {
        maker: "Rigol Technologies".to_string(),
        model: "DM858".to_string(),
        serial: "DM8A000000000".to_string(),
        firmware: "00.01.00.00.22".to_string(),
    }
}

/// `identity` with the model `DM858E`, one character longer.
pub fn wide_identity() -> Identity {
    Identity {
        model: "DM858E".to_string(),
        ..identity()
    }
}

/// The setup of `readings`: DC voltage on the fixed 10 V range, rate slow.
pub fn setup() -> Setup {
    Setup {
        function: Function::DcVoltage,
        range: Some(10.0),
        auto_range: Some(false),
        nplc: Some(20.0),
    }
}

/// A DC voltage above the 10 V range: the multimeter answers `NO_VALUE`.
pub fn overload() -> (Reading, Option<Setup>) {
    (
        after_the_demo(NO_VALUE, "VDC", setup().range),
        Some(setup()),
    )
}

/// The mains, on the fixed 750 V range of AC voltage, which has no rate.
pub fn ac() -> (Reading, Option<Setup>) {
    let setup = Setup {
        function: Function::AcVoltage,
        range: Some(750.0),
        auto_range: Some(false),
        nplc: None,
    };
    (after_the_demo(230.41, "VAC", setup.range), Some(setup))
}

/// A resistance of 4.7023 kOhm on auto range, on the 10 kOhm range: in kOhm.
pub fn ohm() -> (Reading, Option<Setup>) {
    let setup = Setup {
        function: Function::Resistance,
        range: Some(1e4),
        auto_range: Some(true),
        nplc: Some(20.0),
    };
    (after_the_demo(4.7023, "OHMS", setup.range), Some(setup))
}

/// A frequency, whose value is shown as sent: 100 Hz from a signal generator, which the
/// multimeter sends in Hz, as its display shows it. Frequency has no range and no rate.
pub fn raw() -> (Reading, Option<Setup>) {
    let setup = Setup {
        function: Function::Frequency,
        range: None,
        auto_range: None,
        nplc: None,
    };
    (after_the_demo(99.9990526, "FREQ", None), Some(setup))
}

/// The frequency function before its first value, its setup not read yet.
pub fn waiting() -> (Reading, Option<Setup>) {
    (after_the_demo(NO_VALUE, "FREQ", None), None)
}

/// The widest texts the page can show, not a reading a bench gives: eight characters of digits
/// with a sign, a four-letter unit, the longest range text (100 kOhm) and the longest rate.
/// -120 kOhm on that range, which the multimeter sends in kOhm.
pub fn wide() -> (Reading, Option<Setup>) {
    let setup = Setup {
        function: Function::Resistance,
        range: Some(1e5),
        auto_range: Some(false),
        nplc: Some(5.0),
    };
    (after_the_demo(-120.0, "OHMS", setup.range), Some(setup))
}

/// A reading of `value` as sent, `token` and `range` one poll after the last of `readings`.
fn after_the_demo(value: f64, token: &str, range: Option<f64>) -> Reading {
    Reading {
        t: READINGS as f64 * 0.5,
        value,
        number: number(value),
        token: token.to_string(),
        range,
    }
}

/// Readings of the demo, one per poll of 500 ms.
const READINGS: usize = 600;
/// The seed and the first count of the walk of `readings`, chosen so that it reaches both ends of
/// its band and ends at 9.9996 V.
const SEED: u32 = 937;
const START: u32 = 6;
/// The counts of the last digit above 9.9991 V that the walk stays within.
const TOP: u32 = 12;

/// Five minutes of DC voltage on the 10 V range of `setup`, which the multimeter sends in V, one
/// reading every 0.5 s from `t` 0: 9.9991 V to 10.0003 V, each
/// reading one count of the last digit above, below or at the one before, as a 5.5 digit reading
/// drifts. A fixed walk, so that every demo run and every capture shows the same trend.
pub fn readings() -> Vec<Reading> {
    let mut state = SEED;
    let mut count = START;
    (0..READINGS)
        .map(|index| {
            if index > 0 {
                // xorshift32: a fixed sequence without a crate.
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                count = match state % 3 {
                    0 => count.saturating_sub(1),
                    1 => count,
                    _ => (count + 1).min(TOP),
                };
            }
            let value = f64::from(99_991 + count) / 10_000.0;
            Reading {
                t: index as f64 * 0.5,
                value,
                number: number(value),
                token: "VDC".to_string(),
                range: setup().range,
            }
        })
        .collect()
}

/// `value` as the multimeter writes it: eight decimals and a signed exponent of at least two
/// digits, e.g. `9.99960000E+00`.
pub fn number(value: f64) -> String {
    let text = format!("{value:.8E}");
    let Some((mantissa, exponent)) = text.split_once('E') else {
        // Not finite: no exponent to write.
        return text;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}E{sign}{:02}", exponent.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::{ac, number, ohm, overload, raw, readings, waiting, wide};

    #[test]
    fn each_rarer_view_has_a_reply_as_the_multimeter_writes_it() {
        let sent = [overload(), ac(), ohm(), raw(), waiting(), wide()].map(|(reading, setup)| {
            assert_eq!(reading.number.parse::<f64>(), Ok(reading.value));
            assert_eq!(reading.t, 300.0);
            // On the range of its setup, as the worker sends it.
            assert_eq!(reading.range, setup.and_then(|setup| setup.range));
            format!("{} {}", reading.number, reading.token)
        });
        assert_eq!(
            sent,
            [
                "9.90000000E+37 VDC",
                "2.30410000E+02 VAC",
                "4.70230000E+00 OHMS",
                "9.99990526E+01 FREQ",
                "9.90000000E+37 FREQ",
                "-1.20000000E+02 OHMS",
            ]
        );
        let base = [ac(), ohm(), raw(), wide()].map(|(reading, _)| reading.base_value());
        assert_eq!(base, [Some(230.41), Some(4702.3), None, Some(-1.2e5)]);
        assert_eq!(waiting().1, None);
    }

    #[test]
    fn a_number_is_written_as_the_multimeter_writes_it() {
        assert_eq!(number(9.9996), "9.99960000E+00");
        assert_eq!(number(-0.00577004475), "-5.77004475E-03");
        assert_eq!(number(9.9e37), "9.90000000E+37");
    }

    #[test]
    fn the_demo_is_five_minutes_of_a_drifting_dc_voltage() {
        let readings = readings();
        assert_eq!(readings.len(), 600);
        assert_eq!(readings[0].t, 0.0);
        assert_eq!(readings[599].t, 299.5);
        let values = readings.iter().map(|reading| reading.value);
        let smallest = values.clone().fold(f64::INFINITY, f64::min);
        let largest = values.fold(f64::NEG_INFINITY, f64::max);
        assert_eq!((smallest, largest), (9.9991, 10.0003));
        let last = &readings[599];
        assert_eq!(
            (last.number.as_str(), last.token.as_str()),
            ("9.99960000E+00", "VDC")
        );
        for pair in readings.windows(2) {
            assert_eq!(pair[1].t - pair[0].t, 0.5);
            let count = |reading: &super::Reading| (reading.value * 10_000.0).round();
            assert!((count(&pair[1]) - count(&pair[0])).abs() <= 1.0, "{pair:?}");
        }
        for reading in &readings {
            assert_eq!(reading.token, "VDC");
            assert_eq!(reading.base_value(), Some(reading.value));
            assert_eq!(reading.number.parse::<f64>(), Ok(reading.value));
        }
    }
}
