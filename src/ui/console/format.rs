//! Number formats of the new interface and the parser for typed values.

use crate::devices::rigol::model::{MeasurementKind, format_time, is_invalid_measurement_value};

/// SI prefixes from the largest to the smallest.
const PREFIXES: [(&str, f64); 8] = [
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("", 1.0),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
];

/// Four significant digits and an SI prefix: `1.000 kHz`, `500.0 us`. `--` if not finite.
pub fn si(value: f64, unit: &str) -> String {
    match scaled(value) {
        Some((mantissa, prefix)) => format!("{mantissa} {prefix}{unit}"),
        None => "--".to_string(),
    }
}

/// As `si` without trailing zeros: `1 kHz`, `500 us`, `0 s`. For settings and axis labels.
pub fn si_short(value: f64, unit: &str) -> String {
    match scaled(value) {
        Some((mantissa, prefix)) => {
            let mantissa = if mantissa.contains('.') {
                mantissa.trim_end_matches('0').trim_end_matches('.')
            } else {
                &mantissa
            };
            format!("{mantissa} {prefix}{unit}")
        }
        None => "--".to_string(),
    }
}

/// The mantissa with four significant digits and its prefix. `None` if not finite.
fn scaled(value: f64) -> Option<(String, &'static str)> {
    if !value.is_finite() {
        return None;
    }
    let magnitude = value.abs();
    let mut index = if magnitude == 0.0 {
        3 // no prefix
    } else {
        PREFIXES
            .iter()
            .position(|&(_, scale)| magnitude >= scale)
            .unwrap_or(PREFIXES.len() - 1)
    };
    loop {
        let mantissa = value / PREFIXES[index].1;
        // Rounding may carry the mantissa to the next digit count.
        let mut decimals = decimals_for(mantissa.abs());
        let rounded: f64 = format!("{mantissa:.decimals$}").parse().ok()?;
        if rounded.abs() >= 1000.0 && index > 0 {
            index -= 1;
            continue;
        }
        decimals = decimals.min(decimals_for(rounded.abs()));
        // No "-0.000" for a negative zero or a value that rounds to zero.
        let mantissa = if rounded == 0.0 { 0.0 } else { mantissa };
        return Some((format!("{mantissa:.decimals$}"), PREFIXES[index].0));
    }
}

/// Decimals that give four significant digits for a mantissa below 1000.
fn decimals_for(magnitude: f64) -> usize {
    match magnitude {
        m if m < 10.0 => 3,
        m if m < 100.0 => 2,
        m if m < 1000.0 => 1,
        _ => 0,
    }
}

/// A measurement result of the scope. `--` for the scope's "no value" marker.
pub fn measurement(kind: MeasurementKind, value: f64) -> String {
    use MeasurementKind as K;
    if is_invalid_measurement_value(value) {
        return "--".to_string();
    }
    match kind {
        K::Frequency => si(value, "Hz"),
        K::Period
        | K::RiseTime
        | K::FallTime
        | K::PositiveWidth
        | K::NegativeWidth
        | K::TvMax
        | K::TvMin => si(value, "s"),
        K::Vpp
        | K::Vrms
        | K::PeriodicVrms
        | K::Vmax
        | K::Vmin
        | K::Vtop
        | K::Vbase
        | K::Vamp
        | K::Vavg
        | K::Variance => si(value, "V"),
        K::PositiveSlewRate | K::NegativeSlewRate => si(value, "V/s"),
        K::Area | K::PeriodArea => si(value, "V*s"),
        K::DutyCycle | K::NegativeDuty | K::Overshoot | K::Preshoot => format!("{value:.2} %"),
        K::PositivePulses | K::NegativePulses | K::PositiveEdges | K::NegativeEdges => {
            format!("{}", value as u64)
        }
    }
}

/// Hours, minutes and whole seconds: `00:03:12`, `123:45:59`; the hours do not wrap. `--` if not
/// finite; below zero as zero.
pub fn hms(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "--".to_string();
    }
    let total = seconds.max(0.0) as u64;
    format!(
        "{:02}:{:02}:{:02}",
        total / 3600,
        total / 60 % 60,
        total % 60
    )
}

/// `format_time` without trailing zeros: "500.000 us" becomes "500 us".
pub(crate) fn compact_time(seconds: f64) -> String {
    let text = format_time(seconds);
    match text.split_once(' ') {
        Some((number, unit)) if number.contains('.') => {
            format!(
                "{} {unit}",
                number.trim_end_matches('0').trim_end_matches('.')
            )
        }
        _ => text,
    }
}

/// A reading with fixed decimals; "--" if not finite; never "-0.000" (M3-11).
pub fn reading(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    let text = format!("{value:.decimals$}");
    match text.strip_prefix('-') {
        Some(unsigned) if unsigned.chars().all(|c| c == '0' || c == '.') => unsigned.to_string(),
        _ => text,
    }
}

/// Font size of a reading of `chars` characters in a slot made for `slot_chars` at `base`:
/// `base` if it fits, else `floor(base * slot_chars / chars * 0.97)`.
pub fn digit_size(base: f32, slot_chars: usize, chars: usize) -> f32 {
    if chars <= slot_chars {
        base
    } else {
        (base * slot_chars as f32 / chars as f32 * 0.97).floor()
    }
}

/// A typed value in `unit`. `None` if the text is not a finite number in that unit.
pub fn parse_value(text: &str, unit: &str) -> Option<f64> {
    let text = text.trim();
    let text = if !text.contains('.') && text.matches(',').count() == 1 {
        text.replace(',', ".")
    } else {
        text.to_string()
    };
    let bytes = text.as_bytes();
    let digits_from = |start: usize| {
        start
            + bytes[start..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count()
    };

    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let integer_end = digits_from(end);
    let mut digit_count = integer_end - end;
    end = integer_end;
    if bytes.get(end) == Some(&b'.') {
        let fraction_end = digits_from(end + 1);
        digit_count += fraction_end - end - 1;
        end = fraction_end;
    }
    if digit_count == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent_end = digits_from(end + 1 + sign);
        if exponent_end > end + 1 + sign {
            end = exponent_end;
        }
    }
    let number: f64 = text[..end].parse().ok()?;

    let rest = text[end..].trim_start();
    let factor = std::iter::once((1.0, rest))
        .chain(prefix_of(rest))
        .find(|&(_, rest)| is_unit(rest, unit))?
        .0;
    let value = number * factor;
    value.is_finite().then_some(value)
}

/// The factor of a leading SI prefix and the text after it.
fn prefix_of(text: &str) -> Option<(f64, &str)> {
    let factor = match text.chars().next()? {
        'p' => 1e-12,
        'n' => 1e-9,
        'u' => 1e-6,
        'm' => 1e-3,
        'k' | 'K' => 1e3,
        'M' => 1e6,
        'G' => 1e9,
        _ => return None,
    };
    Some((factor, &text[1..]))
}

/// True if `text` is `unit` in any case or nothing, followed by an optional `/div`.
fn is_unit(text: &str, unit: &str) -> bool {
    let text = text.strip_suffix("/div").unwrap_or(text);
    text.is_empty() || text.eq_ignore_ascii_case(unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_has_four_significant_digits_and_a_prefix() {
        assert_eq!(si(1000.0, "Hz"), "1.000 kHz");
        assert_eq!(si(3.36, "V"), "3.360 V");
        assert_eq!(si(500e-6, "s"), "500.0 us");
        assert_eq!(si(-500e-6, "s"), "-500.0 us");
        assert_eq!(si(0.0024, "V"), "2.400 mV");
        assert_eq!(si(12.345, "V"), "12.35 V");
        assert_eq!(si(1.25e9, "Hz"), "1.250 GHz");
        assert_eq!(si(2.5e-9, "s"), "2.500 ns");
        assert_eq!(si(0.0, "V"), "0.000 V");
        // Rounding never yields five digits or the wrong prefix.
        assert_eq!(si(999.96, "V"), "1.000 kV");
        assert_eq!(si(0.99996, "V"), "1.000 V");
        assert_eq!(si(9.9996, "V"), "10.00 V");
        assert_eq!(si(99.996, "V"), "100.0 V");
        assert_eq!(si(f64::NAN, "V"), "--");
        assert_eq!(si(f64::INFINITY, "V"), "--");
    }

    #[test]
    fn si_short_drops_trailing_zeros() {
        assert_eq!(si_short(200e-6, "s"), "200 us");
        assert_eq!(si_short(1.65, "V"), "1.65 V");
        assert_eq!(si_short(-3.7, "V"), "-3.7 V");
        assert_eq!(si_short(0.5, "V"), "500 mV");
        assert_eq!(si_short(1.0, "V"), "1 V");
        assert_eq!(si_short(0.0, "s"), "0 s");
        assert_eq!(si_short(123.5e-6, "s"), "123.5 us");
        assert_eq!(si_short(-0.1503, "V"), "-150.3 mV");
        assert_eq!(si_short(-0.1234, "s"), "-123.4 ms");
        // Below the smallest prefix the text stays readable.
        assert_eq!(si_short(-1e-15, "V"), "-0.001 pV");
        assert_eq!(si_short(f64::NAN, "V"), "--");
    }

    #[test]
    fn hms_formats_hours_minutes_and_seconds() {
        assert_eq!(hms(0.0), "00:00:00");
        assert_eq!(hms(192.9), "00:03:12");
        assert_eq!(hms(3725.9), "01:02:05");
        assert_eq!(hms(445_559.0), "123:45:59");
        assert_eq!(hms(-1.0), "00:00:00");
        assert_eq!(hms(f64::NAN), "--");
        assert_eq!(hms(f64::INFINITY), "--");
    }

    #[test]
    fn measurements_use_the_format_of_their_kind() {
        use MeasurementKind as K;
        assert_eq!(measurement(K::Frequency, 1000.0), "1.000 kHz");
        assert_eq!(measurement(K::Vpp, 3.36), "3.360 V");
        assert_eq!(measurement(K::Period, 500e-6), "500.0 us");
        assert_eq!(measurement(K::DutyCycle, 50.0), "50.00 %");
        assert_eq!(measurement(K::PositiveEdges, 12.0), "12");
        assert_eq!(measurement(K::NegativeSlewRate, -123.4e6), "-123.4 MV/s");
        assert_eq!(measurement(K::PeriodArea, -1.234e-3), "-1.234 mV*s");
        assert_eq!(measurement(K::Frequency, 9.9e37), "--");
        assert_eq!(measurement(K::Vmax, f64::NAN), "--");
    }

    #[test]
    fn typed_values_accept_prefixes_units_and_a_decimal_comma() {
        let close = |text: &str, unit: &str, expected: f64| {
            let value = parse_value(text, unit).unwrap_or_else(|| panic!("{text:?} not parsed"));
            assert!(
                (value - expected).abs() <= expected.abs() * 1e-12,
                "{text:?}: {value}"
            );
        };
        close("200 us", "s", 200e-6);
        close("200u", "s", 200e-6);
        close("0.0002", "s", 2e-4);
        close("2e-4", "s", 2e-4);
        close("2E-4 s", "s", 2e-4);
        close("1.5 ms/div", "s", 1.5e-3);
        close("  5s ", "s", 5.0);
        close("5 m", "s", 5e-3);
        close("-3.7", "V", -3.7);
        close("+0.5 v", "V", 0.5);
        close("500mV", "V", 0.5);
        close("500 mV/div", "V", 0.5);
        close("0,5", "V", 0.5);
        close("2k", "Hz", 2000.0);
        close("1.25 GHz", "Hz", 1.25e9);
        close("500 ps", "s", 500e-12);
        close("500p", "s", 500e-12);
        close("20 ns", "s", 20e-9);
        close("2K", "Hz", 2000.0);
        close("1.5 MHz", "Hz", 1.5e6);
        assert_eq!(parse_value("0", "V"), Some(0.0));
        // What the page prints can be confirmed with Enter.
        close(&si_short(500e-12, "s"), "s", 500e-12);
    }

    #[test]
    fn typed_values_reject_what_is_not_a_finite_number_in_that_unit() {
        for text in [
            "", " ", "abc", "--", "nan", "inf", "-", ".", "1e999", "5 Hz", "5 mHz", "5 x", "1.2.3",
            "5 us us",
        ] {
            assert_eq!(parse_value(text, "V"), None, "{text:?}");
        }
    }

    #[test]
    fn compact_time_drops_trailing_zeros() {
        assert_eq!(compact_time(500e-6), "500 us");
        assert_eq!(compact_time(1.25e-3), "1.25 ms");
        assert_eq!(compact_time(2.0), "2 s");
    }
}
