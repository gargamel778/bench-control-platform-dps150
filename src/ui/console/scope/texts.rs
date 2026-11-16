//! The scope's number texts: its measurement results and its times without trailing zeros.

use crate::devices::rigol::model::{MeasurementKind, format_time, is_invalid_measurement_value};
use crate::ui::console::format::si;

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn compact_time_drops_trailing_zeros() {
        assert_eq!(compact_time(500e-6), "500 us");
        assert_eq!(compact_time(1.25e-3), "1.25 ms");
        assert_eq!(compact_time(2.0), "2 s");
    }
}
