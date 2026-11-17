//! The multimeter in demo mode: five minutes of a DC voltage near 10 V and the error of a failed
//! connect. Data only; the app puts it on the page.

use super::model::Reading;

/// The address the demo shows as connected.
pub const HOST: &str = "192.168.1.60";
/// What a connect to `HOST` reports when nothing answers there.
pub const CONNECT_ERROR: &str =
    "connection failed: 192.168.1.60:5025: Connection refused (os error 61)";

/// Readings of the demo, one per poll of 500 ms.
const READINGS: usize = 600;
/// The seed and the first count of the walk of `readings`, chosen so that it reaches both ends of
/// its band and ends at 9.9996 V.
const SEED: u32 = 937;
const START: u32 = 6;
/// The counts of the last digit above 9.9991 V that the walk stays within.
const TOP: u32 = 12;

/// Five minutes of DC voltage, one reading every 0.5 s from `t` 0: 9.9991 V to 10.0003 V, each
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
    use super::{number, readings};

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
            assert_eq!(reading.number.parse::<f64>(), Ok(reading.value));
        }
    }
}
