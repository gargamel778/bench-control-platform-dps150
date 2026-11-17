//! How the multimeter page writes a value: six significant digits in the unit of its magnitude.

use crate::devices::rigol_dm858::model::Function;

/// `value` of `function` in six significant digits, as the multimeter's display reads it, and its
/// unit: the largest of `function.units()` whose factor is at most the rounded magnitude, the
/// smallest if none is. A text of only zeros has no minus sign. Whether a value is shown as sent
/// (`Function::as_sent`) is the caller's question.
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
    use super::digits;
    use crate::devices::rigol_dm858::model::Function;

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
