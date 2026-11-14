//! Values of the supply page: the field table, rounding and stepping, typed
//! values and the texts of readings. Pure; no drawing, no app state.

use eframe::egui;

use crate::app::supplies::{Limits, SupplyField, SupplyKind};
use crate::ui::console::format::parse_value;

/// How a field of a supply is stepped, limited and written (spec 8.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldSpec {
    pub resolution: f64,
    pub step: f64,
    pub max: f64,
    pub decimals: usize,
    pub unit: &'static str,
}

pub fn field_spec(kind: SupplyKind, field: SupplyField, limits: Limits) -> FieldSpec {
    let spec = |resolution, step, max, decimals, unit| FieldSpec {
        resolution,
        step,
        max,
        decimals,
        unit,
    };
    match (kind, field) {
        (_, SupplyField::Voltage) => spec(0.01, 0.1, limits.voltage, 2, "V"),
        (_, SupplyField::Current) => spec(0.001, 0.01, limits.current, 3, "A"),
        (_, SupplyField::Ovp) => spec(0.01, 0.1, limits.voltage, 2, "V"),
        (SupplyKind::Hanmatek, SupplyField::Ocp) => spec(0.01, 0.01, limits.current, 2, "A"),
        (SupplyKind::Fnirsi, SupplyField::Ocp) => spec(0.001, 0.01, limits.current, 3, "A"),
        (SupplyKind::Hanmatek, SupplyField::Opp) => spec(0.01, 1.0, limits.power, 2, "W"),
        (SupplyKind::Fnirsi, SupplyField::Opp) => spec(0.1, 1.0, limits.power, 1, "W"),
    }
}

/// One resolution step, one step, ten steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepSize {
    Fine,
    Normal,
    Coarse,
}

/// Alt: `Fine`; else Shift: `Coarse`; else `Normal` (deviation 22).
pub fn step_size(modifiers: egui::Modifiers) -> StepSize {
    if modifiers.alt {
        StepSize::Fine
    } else if modifiers.shift {
        StepSize::Coarse
    } else {
        StepSize::Normal
    }
}

/// Rounded to the resolution, then kept in 0..=max. A zero is `+0.0`. A value that is not finite
/// (NaN, +inf, -inf) settles at `0.0`, never at the field's limit.
pub fn settle(value: f64, spec: &FieldSpec) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let rounded = (value / spec.resolution).round() * spec.resolution;
    let kept = rounded.min(spec.max).max(0.0);
    // Both drivers reject -0.0, and `max(0.0)` may keep it.
    if kept == 0.0 { 0.0 } else { kept }
}

pub fn stepped(value: f64, steps: i32, size: StepSize, spec: &FieldSpec) -> f64 {
    let amount = match size {
        StepSize::Fine => spec.resolution,
        StepSize::Normal => spec.step,
        StepSize::Coarse => 10.0 * spec.step,
    };
    settle(value + f64::from(steps) * amount, spec)
}

/// Equal at the field's resolution: they differ by less than half a resolution step.
pub fn same(a: f64, b: f64, spec: &FieldSpec) -> bool {
    ((a - b) / spec.resolution).abs() < 0.5
}

/// "12.00 V"; "--" if not finite.
pub fn text(value: f64, spec: &FieldSpec) -> String {
    if value.is_finite() {
        format!("{} {}", reading(value, spec.decimals), spec.unit)
    } else {
        "--".to_string()
    }
}

/// `value` with `decimals` decimals, without trailing zeros: `plain(30.0, 2)` is "30",
/// `plain(0.001, 6)` is "0.001".
pub fn plain(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "12.00": what a text field starts with.
pub fn number(value: f64, spec: &FieldSpec) -> String {
    reading(value, spec.decimals)
}

/// A typed value: `parse_value(text, spec.unit)`, rounded to the resolution. `None` if it is not a
/// number in that unit, negative after rounding, or more than half a resolution step above `max`
/// (deviation 2: rejected, not clamped).
pub fn typed(text: &str, spec: &FieldSpec) -> Option<f64> {
    let value = parse_value(text, spec.unit)?;
    let rounded = (value / spec.resolution).round() * spec.resolution;
    if rounded < 0.0 || (rounded - spec.max) / spec.resolution > 0.5 {
        return None;
    }
    // Within the half step above `max` it is `max`, the value the driver writes.
    let kept = rounded.min(spec.max);
    Some(if kept == 0.0 { 0.0 } else { kept })
}

/// Fill of a headroom bar, 0 to 1; 0 if either number is not finite or the limit is not positive.
pub fn headroom(measured: f64, limit: f64) -> f32 {
    if !measured.is_finite() || !limit.is_finite() || limit <= 0.0 {
        return 0.0;
    }
    (measured / limit).clamp(0.0, 1.0) as f32
}

/// A reading with fixed decimals; "--" if not finite; never "-0.000" (deviation 11).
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

/// Energy or charge: four decimals below 100, three below 1000, two below 10000, one below 100000,
/// else none, judged by the value rounded to those decimals, so at most six significant digits
/// (deviation 12): 99.99996 is "100.000".
pub fn metered(value: f64, unit: &str) -> String {
    if !value.is_finite() {
        return "--".to_string();
    }
    let rounded_below = |decimals: usize, below: f64| {
        format!("{:.decimals$}", value.abs())
            .parse::<f64>()
            .is_ok_and(|rounded| rounded < below)
    };
    let decimals = [(4, 100.0), (3, 1000.0), (2, 10000.0), (1, 100000.0)]
        .into_iter()
        .find(|&(decimals, below)| rounded_below(decimals, below))
        .map_or(0, |(decimals, _)| decimals);
    format!("{} {unit}", reading(value, decimals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::supplies::{SupplyField, SupplyKind, supply_limits};

    fn spec(kind: SupplyKind, field: SupplyField) -> FieldSpec {
        field_spec(kind, field, supply_limits(kind, None))
    }

    #[test]
    fn field_specs_follow_the_table() {
        use SupplyField::*;
        use SupplyKind::*;
        let ips_a = f64::from(8.2_f32);
        let ips_w = f64::from(36.0_f32 * 8.2_f32);
        let rows = [
            (Hanmatek, Voltage, 0.01, 0.1, 30.0, 2, "V"),
            (Hanmatek, Current, 0.001, 0.01, 10.0, 3, "A"),
            (Hanmatek, Ovp, 0.01, 0.1, 30.0, 2, "V"),
            (Hanmatek, Ocp, 0.01, 0.01, 10.0, 2, "A"),
            (Hanmatek, Opp, 0.01, 1.0, 300.0, 2, "W"),
            (Fnirsi, Voltage, 0.01, 0.1, 36.0, 2, "V"),
            (Fnirsi, Current, 0.001, 0.01, ips_a, 3, "A"),
            (Fnirsi, Ovp, 0.01, 0.1, 36.0, 2, "V"),
            (Fnirsi, Ocp, 0.001, 0.01, ips_a, 3, "A"),
            (Fnirsi, Opp, 0.1, 1.0, ips_w, 1, "W"),
        ];
        for (kind, field, resolution, step, max, decimals, unit) in rows {
            let expected = FieldSpec {
                resolution,
                step,
                max,
                decimals,
                unit,
            };
            assert_eq!(spec(kind, field), expected, "{kind:?} {field:?}");
        }
    }

    #[test]
    fn steps_round_to_the_resolution_and_stop_at_the_limits() {
        use StepSize::*;
        let v = spec(SupplyKind::Hanmatek, SupplyField::Voltage);
        // What is sent is the f32 the driver encodes.
        assert_eq!(stepped(12.0, 1, Normal, &v) as f32, 12.1_f32);
        assert_eq!(stepped(12.0, -1, Normal, &v) as f32, 11.9_f32);
        assert_eq!(stepped(12.0, 1, Coarse, &v) as f32, 13.0_f32);
        assert_eq!(stepped(12.0, 1, Fine, &v) as f32, 12.01_f32);
        assert_eq!(stepped(12.0, 3, Normal, &v) as f32, 12.3_f32);
        // From what an f32 snapshot gives: 12.1f32 as f64 is 12.100000381...
        assert_eq!(stepped(f64::from(12.1_f32), 1, Normal, &v) as f32, 12.2_f32);
        assert_eq!(stepped(29.95, 1, Normal, &v), 30.0);
        assert_eq!(stepped(30.0, 1, Coarse, &v), 30.0);
        assert_eq!(stepped(0.05, -1, Normal, &v), 0.0);
        // Both drivers reject -0.0.
        assert!(stepped(0.004, -1, Fine, &v).is_sign_positive());
        assert!(settle(-0.0, &v).is_sign_positive());
        assert!(settle(-0.004, &v).is_sign_positive());
        // A value that is not a number never settles at the limit.
        for garbage in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(settle(garbage, &v), 0.0, "{garbage}");
            assert!(settle(garbage, &v).is_sign_positive());
            assert_eq!(stepped(garbage, 1, Normal, &v), 0.0, "{garbage}");
            assert_eq!(stepped(garbage, -1, Coarse, &v), 0.0, "{garbage}");
        }

        let a = spec(SupplyKind::Hanmatek, SupplyField::Current);
        assert_eq!(stepped(2.0, 1, Normal, &a) as f32, 2.01_f32);
        assert_eq!(stepped(2.0, 1, Coarse, &a) as f32, 2.1_f32);
        assert_eq!(stepped(2.0, 1, Fine, &a) as f32, 2.001_f32);
        assert_eq!(stepped(9.995, 1, Normal, &a), 10.0);

        let opp = spec(SupplyKind::Fnirsi, SupplyField::Opp);
        assert_eq!(stepped(50.0, 1, Normal, &opp) as f32, 51.0_f32);
        assert_eq!(stepped(50.0, 1, Fine, &opp) as f32, 50.1_f32);
        // The limit is the driver's f32 product, and that is what goes out.
        assert_eq!(stepped(295.0, 1, Normal, &opp) as f32, 36.0_f32 * 8.2_f32);
        assert_eq!(text(stepped(295.0, 1, Normal, &opp), &opp), "295.2 W");

        // The HM310T's OCP has a step of one resolution step: Alt changes nothing there.
        let ocp = spec(SupplyKind::Hanmatek, SupplyField::Ocp);
        assert_eq!(stepped(2.5, 1, Normal, &ocp) as f32, 2.51_f32);
        assert_eq!(stepped(2.5, 1, Fine, &ocp) as f32, 2.51_f32);

        use eframe::egui::Modifiers;
        assert_eq!(step_size(Modifiers::NONE), Normal);
        assert_eq!(step_size(Modifiers::SHIFT), Coarse);
        assert_eq!(step_size(Modifiers::ALT), Fine);
        assert_eq!(step_size(Modifiers::ALT | Modifiers::SHIFT), Fine);
    }

    #[test]
    fn values_are_compared_at_the_resolution() {
        let v = spec(SupplyKind::Fnirsi, SupplyField::Voltage);
        assert!(same(5.1, f64::from(5.1_f32), &v));
        assert!(same(5.1, 5.104, &v));
        assert!(!same(5.1, 5.106, &v));
        assert!(!same(5.1, 5.11, &v));
        let a = spec(SupplyKind::Fnirsi, SupplyField::Current);
        assert!(same(1.2, f64::from(1.2_f32), &a));
        assert!(!same(1.2, 1.201, &a));
        let opp = spec(SupplyKind::Fnirsi, SupplyField::Opp);
        assert!(same(opp.max, 295.2, &opp));
    }

    #[test]
    fn texts_have_the_decimals_of_the_field() {
        use SupplyField::*;
        use SupplyKind::*;
        let v = spec(Hanmatek, Voltage);
        assert_eq!(
            (text(12.0, &v), number(12.0, &v)),
            ("12.00 V".to_string(), "12.00".to_string())
        );
        assert_eq!(text(f64::NAN, &v), "--");
        assert_eq!(text(2.0, &spec(Hanmatek, Current)), "2.000 A");
        assert_eq!(text(2.5, &spec(Hanmatek, Ocp)), "2.50 A");
        assert_eq!(text(1.5, &spec(Fnirsi, Ocp)), "1.500 A");
        assert_eq!(text(60.0, &spec(Hanmatek, Opp)), "60.00 W");
        assert_eq!(text(50.0, &spec(Fnirsi, Opp)), "50.0 W");
    }

    #[test]
    fn typed_values_reject_what_is_not_a_value_in_range() {
        let v = spec(SupplyKind::Hanmatek, SupplyField::Voltage);
        for (input, expected) in [
            ("12", 12.0_f32),
            ("12.5", 12.5),
            ("12,5", 12.5),
            ("12.50 V", 12.5),
            ("12.346", 12.35),
            ("3.346", 3.35),
            ("500m", 0.5),
            ("500 mV", 0.5),
            ("0", 0.0),
            ("30", 30.0),
            ("30.004", 30.0),
        ] {
            assert_eq!(
                typed(input, &v).map(|x| x as f32),
                Some(expected),
                "{input}"
            );
        }
        for input in [
            "", "abc", "nan", "inf", "1e999", "-1", "-0.01", "30.01", "50", "5 A", "5 Hz", "12 13",
        ] {
            assert_eq!(typed(input, &v), None, "{input}");
        }
        assert!(typed("-0", &v).unwrap().is_sign_positive());
        assert!(typed("-0.004", &v).unwrap().is_sign_positive());

        let opp = spec(SupplyKind::Fnirsi, SupplyField::Opp);
        assert_eq!(
            typed("295.2", &opp).map(|x| x as f32),
            Some(36.0_f32 * 8.2_f32)
        );
        assert_eq!(typed("295.3", &opp), None);
        let a = spec(SupplyKind::Fnirsi, SupplyField::Current);
        assert_eq!(typed("8.2", &a).map(|x| x as f32), Some(8.2_f32));
        assert_eq!(typed("8.201", &a), None);
        assert_eq!(typed("1200m", &a).map(|x| x as f32), Some(1.2_f32));
    }

    #[test]
    fn headroom_readings_and_digit_sizes() {
        assert_eq!(headroom(12.0, 13.0), (12.0_f64 / 13.0) as f32);
        assert_eq!(headroom(14.0, 13.0), 1.0);
        for (measured, limit) in [
            (0.0, 13.0),
            (-0.002, 1.5),
            (1.0, 0.0),
            (1.0, -5.0),
            (f64::NAN, 13.0),
            (1.0, f64::INFINITY),
        ] {
            assert_eq!(headroom(measured, limit), 0.0, "{measured} of {limit}");
        }
        assert_eq!(reading(12.0, 2), "12.00");
        assert_eq!(reading(0.482, 3), "0.482");
        assert_eq!(reading(-0.002, 3), "-0.002");
        assert_eq!(reading(-0.0001, 3), "0.000");
        assert_eq!(reading(-0.0, 3), "0.000");
        assert_eq!(reading(655.35, 2), "655.35");
        assert_eq!(reading(f64::NAN, 3), "--");
        assert_eq!(reading(f64::INFINITY, 3), "--");
        for (base, slot, chars, size) in [
            (76.0, 6, 6, 76.0),
            (76.0, 6, 5, 76.0),
            (76.0, 6, 7, 63.0),
            (56.0, 7, 9, 42.0),
            (56.0, 7, 11, 34.0),
            (44.0, 7, 8, 37.0),
        ] {
            assert_eq!(digit_size(base, slot, chars), size, "{base} {slot} {chars}");
        }
        for (value, expected) in [
            (2.1045, "2.1045 Wh"),
            (12.34567, "12.3457 Wh"),
            (123.45678, "123.457 Wh"),
            (1234.5678, "1234.57 Wh"),
            (12345.678, "12345.7 Wh"),
            (123456.78, "123457 Wh"),
            // The decimals come from the rounded value: six significant digits, not seven.
            // (99.99995 as an f64 lies just below the half and gives "99.9999 Wh".)
            (99.99996, "100.000 Wh"),
            (f64::from(99.99996_f32), "100.000 Wh"),
            (99.99994, "99.9999 Wh"),
            (999.9996, "1000.00 Wh"),
        ] {
            assert_eq!(metered(value, "Wh"), expected);
        }
        assert_eq!(metered(0.4213, "Ah"), "0.4213 Ah");
        assert_eq!(metered(-99.99996, "Wh"), "-100.000 Wh");
        assert_eq!(metered(f64::NAN, "Wh"), "--");
    }
}
