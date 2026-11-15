//! Value axes of trend plots (pure): a low end, a round step and a row count.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub low: f64,
    pub step: f64,
    /// Rows of the value grid.
    pub rows: usize,
}

impl Axis {
    pub fn high(&self) -> f64 {
        self.low + self.step * self.rows as f64
    }

    /// `value` as a y between `bottom` (the low end) and `bottom - height` (the high end).
    pub fn y(&self, value: f64, bottom: f32, height: f32) -> f32 {
        let share = (value - self.low) / (self.high() - self.low);
        bottom - (share * f64::from(height)) as f32
    }

    /// The rows + 1 labels from the bottom up: "5.00 V"; no "-0.0".
    pub fn labels(&self, unit: &str) -> Vec<String> {
        let decimals = label_decimals(self.step);
        (0..=self.rows)
            .map(|row| {
                let value = self.low + self.step * row as f64;
                // No "-0.0" where a row lies at zero up to rounding.
                let value = if value.abs() < self.step * 1e-6 {
                    0.0
                } else {
                    value
                };
                format!("{value:.decimals$} {unit}")
            })
            .collect()
    }
}

/// `mantissa` times ten to the `exponent`, as close as an `f64` gets (0.002, not 0.0020000000000000005).
fn scaled(mantissa: f64, exponent: i32) -> f64 {
    if exponent < 0 {
        mantissa / 10f64.powi(-exponent)
    } else {
        mantissa * 10f64.powi(exponent)
    }
}

/// The smallest of 1, 2, 2.5 and 5 times a power of ten with `step * rows >= span`. A span that
/// is not a positive finite number gives 1.
pub fn nice_step(span: f64, rows: usize) -> f64 {
    debug_assert!(rows > 0, "an axis needs at least one row");
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let rows = rows as f64;
    let exponent = (span / rows).log10().floor() as i32;
    for power in exponent - 1..=exponent + 1 {
        for mantissa in [1.0, 2.0, 2.5, 5.0] {
            let step = scaled(mantissa, power);
            if step * rows >= span * (1.0 - 1e-9) {
                return step;
            }
        }
    }
    scaled(1.0, exponent + 2)
}

/// From 0 to above `max`: step `nice_step(max * 1.1, rows)`, for a `max` of at least 0.01.
pub fn axis_from_zero(max: f64, rows: usize) -> Axis {
    debug_assert!(rows > 0, "an axis needs at least one row");
    let max = if max.is_finite() { max.max(0.01) } else { 0.01 };
    Axis {
        low: 0.0,
        step: nice_step(max * 1.1, rows),
        rows,
    }
}

/// Around `min..=max` with at least `min_span`: the low end is the middle minus
/// `rows as f64 / 2.0` steps (1.5 for three rows; not the integer `rows / 2`), rounded to a
/// multiple of the step, never below zero for data that is not; the step grows until the rows
/// hold the data. Bounds that are not finite or not ordered count as 0, 0.
pub fn axis_around(min: f64, max: f64, min_span: f64, rows: usize) -> Axis {
    debug_assert!(rows > 0, "an axis needs at least one row");
    let (min, max) = if min.is_finite() && max.is_finite() && min <= max {
        (min, max)
    } else {
        (0.0, 0.0)
    };
    let mut step = nice_step((max - min).max(min_span), rows);
    // The step grows by at least 2x per round; 64 rounds end any finite span.
    for _ in 0..64 {
        let middle = (min + max) / 2.0;
        let mut low = ((middle - rows as f64 / 2.0 * step) / step).round() * step;
        if (low < 0.0 && min >= 0.0) || low == 0.0 {
            low = 0.0;
        }
        let axis = Axis { low, step, rows };
        if low <= min + 1e-9 && axis.high() >= max - 1e-9 {
            return axis;
        }
        step = nice_step(step * rows as f64 * 1.01, rows);
    }
    Axis {
        low: min,
        step,
        rows,
    }
}

/// Decimals of an axis label: the fewest of 0 to 3 that print the step exactly (2.5: 1; 0.25: 2).
pub fn label_decimals(step: f64) -> usize {
    (0..3)
        .find(|&decimals| {
            let shifted = step * 10f64.powi(decimals as i32);
            (shifted - shifted.round()).abs() < 1e-6
        })
        .unwrap_or(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn six_rows_give_what_the_supply_trend_had() {
        let volts = axis_around(11.98, 12.02, 0.6, 6);
        assert!(near(volts.low, 11.7) && near(volts.step, 0.1));
        assert_eq!(
            volts.labels("V"),
            [
                "11.7 V", "11.8 V", "11.9 V", "12.0 V", "12.1 V", "12.2 V", "12.3 V"
            ]
        );
        let amps = axis_from_zero(2.0, 6);
        assert_eq!((amps.low, amps.step, amps.rows), (0.0, 0.5, 6));
    }

    #[test]
    fn three_rows_for_the_meter_strips() {
        let volts = axis_around(5.06733, 5.13261, 0.1, 3);
        assert!(near(volts.low, 5.0) && near(volts.step, 0.05));
        assert_eq!(volts.labels("V"), ["5.00 V", "5.05 V", "5.10 V", "5.15 V"]);
        assert_eq!(
            axis_from_zero(0.508, 3).labels("A"),
            ["0.0 A", "0.2 A", "0.4 A", "0.6 A"]
        );
        assert_eq!(
            axis_from_zero(2.5742, 3).labels("W"),
            ["0 W", "1 W", "2 W", "3 W"]
        );
        for (min, max, low, step) in [
            (5.0, 5.0, 4.9, 0.05),
            (47.9, 48.1, 47.9, 0.1),
            (4.2, 5.3, 4.0, 0.5),
            (0.0, 28.0, 0.0, 10.0),
        ] {
            let axis = axis_around(min, max, 0.1, 3);
            assert!(
                near(axis.low, low) && near(axis.step, step),
                "{min}..{max}: {axis:?}"
            );
        }
        for (max, step) in [
            (0.0, 0.005),
            (0.0123, 0.005),
            (3.0, 2.0),
            (196.0, 100.0),
            (900.0, 500.0),
        ] {
            assert!(near(axis_from_zero(max, 3).step, step), "{max}");
        }
        assert_eq!(
            axis_from_zero(0.0, 3).labels("A"),
            ["0.000 A", "0.005 A", "0.010 A", "0.015 A"]
        );
        let plot_bottom = 100.0;
        assert!((volts.y(5.0812, plot_bottom, 100.0) - 45.8667).abs() < 0.01);
    }

    /// The text of a panic's payload.
    fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
        payload
            .downcast_ref::<&str>()
            .map(|text| text.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default()
    }

    #[cfg(debug_assertions)]
    #[test]
    fn an_axis_without_rows_stops_a_debug_build() {
        let attempts: [(&str, fn()); 3] = [
            ("nice_step", || {
                nice_step(1.0, 0);
            }),
            ("axis_from_zero", || {
                axis_from_zero(1.0, 0);
            }),
            ("axis_around", || {
                axis_around(1.0, 2.0, 0.1, 0);
            }),
        ];
        for (what, attempt) in attempts {
            let payload = std::panic::catch_unwind(attempt).expect_err(what);
            assert_eq!(
                panic_text(payload),
                "an axis needs at least one row",
                "{what}"
            );
        }
    }
}
