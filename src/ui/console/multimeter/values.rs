//! How the multimeter page writes a value: six significant digits in the unit of its magnitude;
//! a range and a rate as the chips say them; and what the band shows of the last reading.

use super::instrument::MultimeterInstrument;
use crate::devices::rigol_dm858::model::Function;

/// What the statistics and the trend say in place of their empty text while the reading is shown
/// as sent (`Shown::Raw`), which enters neither.
pub const NOT_COUNTED: &str = "A reading shown as sent is not counted";

/// The integration times in power line cycles that have a name on the multimeter's panel.
const RATES: [(f64, &str); 3] = [(20.0, "SLOW"), (5.0, "MEDIUM"), (0.4, "FAST")];

/// What the band shows of the last reading.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// No reading, or none yet after a connect or a change of function.
    Dashes,
    /// Six significant digits and their unit.
    Value { digits: String, unit: &'static str },
    /// The word of the display for a reading out of range.
    Word(&'static str),
    /// The reply as sent, where the unit of its number is not known: frequency, a range not
    /// measured at the bench, a token not seen at the instrument.
    Raw { number: String, token: String },
}

/// What the band shows of the last reading of `inst`: dashes without one and while it waits for
/// the first value of its function; for a known function the word out of range, or the value in
/// its base unit (`Reading::base_value`) where that is known; else the reply as sent, also a reply
/// without a value of a token the model does not know.
pub fn shown(inst: &MultimeterInstrument) -> Shown {
    let Some(reading) = inst.reading.as_ref().filter(|_| !inst.waiting) else {
        return Shown::Dashes;
    };
    match (reading.function(), reading.base_value()) {
        (Some(function), _) if reading.is_no_value() => Shown::Word(function.out_of_range_word()),
        (Some(function), Some(value)) => {
            let (digits, unit) = digits(value, function);
            Shown::Value { digits, unit }
        }
        _ => Shown::Raw {
            number: reading.number.clone(),
            token: reading.token.clone(),
        },
    }
}

/// Whether the band shows the last reading of `inst` as sent: it enters neither the statistics
/// nor the trend.
pub fn shown_as_sent(inst: &MultimeterInstrument) -> bool {
    matches!(shown(inst), Shown::Raw { .. })
}

/// `range` of `function` as its chip says it: in the largest of `function.units()` whose factor is
/// at most the range (the smallest if none is), the number without trailing zeros: `100 mV`,
/// `1 nF`. The largest resistance range, which `CONFigure?` answers as 1E+08, is `50 MOhm`, as
/// the panel and Rigol's documents call it.
pub fn range_text(range: f64, function: Function) -> String {
    // A range read as 9.99999999E-07 is still the 1 uF range.
    if function == Function::Resistance && (range - 1e8).abs() <= 1e8 * 1e-6 {
        return "50 MOhm".to_string();
    }
    let units = function.units();
    let fits = |factor: f64| factor <= range.abs() * (1.0 + 1e-9);
    let unit = units.iter().rev().find(|(factor, _)| fits(*factor));
    let (factor, unit) = unit.or(units.first()).copied().unwrap_or((1.0, ""));
    format!("{} {unit}", plain(range / factor))
}

/// The integration time `nplc` as its chip says it: `SLOW`, `MEDIUM` and `FAST` for the three
/// the panel names, any other as its number and `PLC`.
pub fn rate_text(nplc: f64) -> String {
    let named = RATES.iter().find(|(rate, _)| (nplc - rate).abs() <= 1e-6);
    match named {
        Some((_, name)) => name.to_string(),
        None => format!("{} PLC", plain(nplc)),
    }
}

/// `value` with at most six decimals and none of them trailing zeros: `100`, `0.4`.
fn plain(value: f64) -> String {
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// `value` of `function` in six significant digits, as the multimeter's display reads it, and its
/// unit: the largest of `function.units()` whose factor is at most the rounded magnitude, the
/// smallest if none is. A text of only zeros has no minus sign. `value` is in the base unit
/// (`Reading::base_value`); whether a reading has one is the caller's question.
pub fn digits(value: f64, function: Function) -> (String, &'static str) {
    // The exponent form rounds to six significant digits exactly, also at a carry such as
    // 0.9999996 to 1.00000, and says the power of ten of the rounded value.
    let exact = format!("{value:.5e}");
    let (rounded, power) = match exact.split_once('e') {
        Some((_, power)) => (exact.parse().unwrap_or(value), power.parse().unwrap_or(0)),
        None => (value, 0),
    };
    let magnitude = f64::abs(rounded);
    let units = function.units();
    let unit = units.iter().rev().find(|(factor, _)| *factor <= magnitude);
    let (factor, unit) = unit.or(units.first()).copied().unwrap_or((1.0, ""));
    // The digits before the point, at least the one of a mantissa below 1 (and of zero, whose
    // power says nothing); the rest of the six are decimals.
    let before = if rounded == 0.0 {
        1
    } else {
        (power - factor.log10().round() as i32 + 1).max(1)
    };
    let decimals = usize::try_from(6 - before).unwrap_or(0);
    let text = format!("{:.*}", decimals, rounded / factor);
    let zero = text.bytes().all(|byte| matches!(byte, b'-' | b'0' | b'.'));
    let text = if zero {
        text.trim_start_matches('-').to_string()
    } else {
        text
    };
    (text, unit)
}

#[cfg(test)]
mod tests {
    use super::{Shown, digits, range_text, rate_text, shown};
    use crate::app::capture::DemoState;
    use crate::devices::rigol_dm858::model::{Function, Reading};
    use crate::devices::rigol_dm858::runtime::Event;
    use crate::ui::console::testing::{Bench, Driver};

    #[test]
    fn ranges_and_rates_as_the_chips_say_them() {
        use Function::*;
        for (range, function, text) in [
            (1.0E-01, DcVoltage, "100 mV"),
            (10.0, DcVoltage, "10 V"),
            (750.0, AcVoltage, "750 V"),
            (1.0E-04, DcCurrent, "100 uA"),
            (1.0E+07, Resistance, "10 MOhm"),
            (1.0E+08, Resistance, "50 MOhm"),
            (9.99999999E+07, Resistance, "50 MOhm"),
            (1.0E-06, Capacitance, "1 uF"),
            (1.0E-09, Capacitance, "1 nF"),
        ] {
            assert_eq!(range_text(range, function), text);
        }
        assert_eq!(rate_text(20.0), "SLOW");
        assert_eq!(rate_text(5.0), "MEDIUM");
        assert_eq!(rate_text(0.4), "FAST");
        assert_eq!(rate_text(10.0), "10 PLC");
    }

    #[test]
    fn the_band_shows_dashes_a_value_a_word_or_the_reply_as_sent() {
        let shown_in = |states: &[DemoState]| {
            let bench = Bench::multimeter([1440.0, 900.0], states);
            shown(bench.multimeter_inst())
        };
        let value = |digits: &str, unit| Shown::Value {
            digits: digits.to_string(),
            unit,
        };
        let raw = |number: &str, token: &str| Shown::Raw {
            number: number.to_string(),
            token: token.to_string(),
        };
        use DemoState::*;
        assert_eq!(shown_in(&[]), value("9.99960", "V"));
        assert_eq!(shown_in(&[MultimeterOff]), Shown::Dashes);
        assert_eq!(shown_in(&[MultimeterOverload]), Shown::Word("OVERLOAD"));
        assert_eq!(shown_in(&[MultimeterOhm]), value("4.70230", "kOhm"));
        assert_eq!(shown_in(&[MultimeterRaw]), raw("9.99990526E+01", "FREQ"));
        assert_eq!(shown_in(&[MultimeterWaiting]), Shown::Dashes);
        assert_eq!(shown_in(&[MultimeterWide]), value("-120.000", "kOhm"));

        let on = |number: &str, token: &str, range: Option<f64>| {
            Event::Reading(Reading {
                t: 0.0,
                value: number.parse().unwrap(),
                number: number.to_string(),
                token: token.to_string(),
                range,
            })
        };
        let sent = |number: &str, token: &str| on(number, token, None);
        // Continuity with open leads: waiting for ten replies, then the display's word.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        for _ in 0..10 {
            let event = sent("9.90000000E+37", "CONT");
            bench.multimeter_events.send(event).unwrap();
        }
        bench.frame();
        assert_eq!(shown(bench.multimeter_inst()), Shown::Dashes);
        let event = sent("9.90000000E+37", "CONT");
        bench.multimeter_events.send(event).unwrap();
        bench.frame();
        assert_eq!(shown(bench.multimeter_inst()), Shown::Word("OPEN"));

        // A token not seen at the instrument.
        bench.multimeter_events.send(sent("1.0", "FRES")).unwrap();
        bench.frame();
        assert_eq!(shown(bench.multimeter_inst()), raw("1.0", "FRES"));

        // A capacitance in its unit: 141 nF on the 1 uF range, which the multimeter sends in uF.
        let capacitance = on("1.41080058E-01", "CAP", Some(1e-6));
        bench.multimeter_events.send(capacitance).unwrap();
        bench.frame();
        assert_eq!(shown(bench.multimeter_inst()), value("141.080", "nF"));
        // A range the bench did not measure: as sent.
        let unknown = on("1.41080058E-01", "CAP", Some(1e-1));
        bench.multimeter_events.send(unknown).unwrap();
        bench.frame();
        assert_eq!(shown(bench.multimeter_inst()), raw("1.41080058E-01", "CAP"));
        // A frequency, always as sent: Hz or kHz, as the display shows it.
        bench
            .multimeter_events
            .send(sent("4.99996500E-01", "FREQ"))
            .unwrap();
        bench.frame();
        assert_eq!(
            shown(bench.multimeter_inst()),
            raw("4.99996500E-01", "FREQ")
        );
    }

    #[test]
    fn six_significant_digits_in_the_unit_of_the_magnitude() {
        use Function::*;
        for (value, function, digits_text, unit) in [
            (7.50817322E+01, DcVoltage, "75.0817", "V"),
            (2.46687231E+00, DcVoltage, "2.46687", "V"),
            (-8.55339476E+01, DcVoltage, "-85.5339", "V"),
            (1.88689304E-01, AcVoltage, "188.689", "mV"),
            (0.0, AcVoltage, "0.00000", "mV"),
            (-5.77004475E-03, DcCurrent, "-5.77004", "mA"),
            (1.11788700E-06, AcCurrent, "1.11789", "uA"),
            (4.99820993E+01, Frequency, "49.9821", "Hz"),
            (4.7023E+03, Resistance, "4.70230", "kOhm"),
            (1.0E+08, Resistance, "100.000", "MOhm"),
            (1.2E+03, Continuity, "1200.00", "Ohm"),
            (9.999996E-01, DcVoltage, "1.00000", "V"),
            (-1.0E-09, DcVoltage, "0.00000", "mV"),
            (1.0E+03, DcVoltage, "1000.00", "V"),
        ] {
            assert_eq!(
                digits(value, function),
                (digits_text.to_string(), unit),
                "{value} {function:?}"
            );
        }
    }

    #[test]
    fn digits_take_any_finite_value() {
        for value in [1e-15, -1e-15, 1e15, -1e15, f64::MIN_POSITIVE, f64::MAX] {
            let (text, _) = digits(value, Function::Resistance);
            assert!(text.parse::<f64>().is_ok(), "{value}: {text}");
        }
    }
}
