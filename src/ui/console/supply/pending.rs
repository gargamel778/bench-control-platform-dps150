//! The confirm step of a supply field (plan, "The confirm step"): a value that
//! is stepped but not sent, or sent but not reported back yet. Pure; the time
//! is egui's clock (deviation 21).

use super::values::{FieldSpec, StepSize, same, stepped};

/// A value of a field that the supply has not confirmed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pending {
    /// Stepped, not sent.
    Edited(f64),
    /// Sent at `at` (egui time), not reported back yet.
    Sent { value: f64, at: f64 },
}

impl Pending {
    pub fn value(self) -> f64 {
        match self {
            Self::Edited(value) | Self::Sent { value, .. } => value,
        }
    }
}

/// Seconds a sent value waits for the supply to report it.
pub const CONFIRM_TIMEOUT: f64 = 3.0;

/// The value a field shows and whether it is amber.
pub fn shown(pending: Option<Pending>, reported: f64) -> (f64, bool) {
    match pending {
        Some(pending) => (pending.value(), true),
        None => (reported, false),
    }
}

/// The state after `steps` steps from the shown value (table "The confirm step", deviation 4):
/// from a `Sent` value always `Edited`; otherwise nothing if the result is what the supply
/// reports, else `Edited`. A shown value that is not finite (a pending one, or without one the
/// reported one) is not stepped: `pending` is returned unchanged.
pub fn step(
    pending: Option<Pending>,
    reported: f64,
    steps: i32,
    size: StepSize,
    spec: &FieldSpec,
) -> Option<Pending> {
    let (from, _) = shown(pending, reported);
    if !from.is_finite() {
        return pending;
    }
    let next = stepped(from, steps, size, spec);
    match pending {
        Some(Pending::Sent { .. }) => Some(Pending::Edited(next)),
        _ if same(next, reported, spec) => None,
        _ => Some(Pending::Edited(next)),
    }
}

/// What a frame does to a pending value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Keep,
    Confirmed,
    TimedOut,
}

/// What a frame at `now` does to a pending value. `Edited` is always kept; a sent value that the
/// supply reports is confirmed, also after the timeout.
pub fn check(pending: Pending, reported: f64, now: f64, spec: &FieldSpec) -> Outcome {
    match pending {
        Pending::Edited(_) => Outcome::Keep,
        Pending::Sent { value, .. } if same(value, reported, spec) => Outcome::Confirmed,
        Pending::Sent { at, .. } if now - at >= CONFIRM_TIMEOUT => Outcome::TimedOut,
        Pending::Sent { .. } => Outcome::Keep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::supplies::{SupplyField, supply_limits};
    use crate::ui::console::supply::values::field_spec;
    use crate::ui::console::testing::{HM, kind_of};

    #[test]
    fn a_step_is_pending_a_step_back_is_not_and_a_sent_value_waits_3_s() {
        use StepSize::Normal;
        let v = field_spec(
            kind_of(HM),
            SupplyField::Voltage,
            supply_limits(kind_of(HM), None),
        );
        assert_eq!(shown(None, 12.0), (12.0, false));

        let one = step(None, 12.0, 1, Normal, &v);
        assert!(matches!(one, Some(Pending::Edited(x)) if x as f32 == 12.1));
        assert!(shown(one, 12.0).1);
        let two = step(one, 12.0, 1, Normal, &v);
        assert_eq!(two.map(|p| p.value() as f32), Some(12.2));
        assert_eq!(
            step(step(two, 12.0, -1, Normal, &v), 12.0, -1, Normal, &v),
            None
        );
        // At a limit a step changes nothing, so nothing is pending.
        assert_eq!(step(None, 30.0, 1, Normal, &v), None);
        assert_eq!(step(None, 0.0, -1, Normal, &v), None);

        // A reported value that is not a number cannot be stepped.
        assert_eq!(step(None, f64::NAN, 1, Normal, &v), None);
        assert_eq!(step(None, f64::INFINITY, -1, Normal, &v), None);
        let edited = Some(Pending::Edited(f64::NAN));
        assert!(
            matches!(step(edited, 12.0, 1, Normal, &v), Some(Pending::Edited(x)) if x.is_nan())
        );

        let sent = Pending::Sent {
            value: 12.1,
            at: 10.0,
        };
        assert_eq!(check(sent, 12.0, 10.5, &v), Outcome::Keep);
        assert_eq!(check(sent, 12.0, 12.99, &v), Outcome::Keep);
        assert_eq!(
            check(sent, f64::from(12.1_f32), 10.5, &v),
            Outcome::Confirmed
        );
        assert_eq!(
            check(sent, f64::from(12.1_f32), 99.0, &v),
            Outcome::Confirmed
        );
        assert_eq!(check(sent, 12.0, 13.0, &v), Outcome::TimedOut);
        // The supply clamped it: not confirmed.
        assert_eq!(check(sent, 12.05, 13.0, &v), Outcome::TimedOut);
        assert_eq!(check(Pending::Edited(12.1), 12.0, 99.0, &v), Outcome::Keep);

        // A step on a sent value starts from it and always needs a new confirmation,
        // also back at the value the supply still reports.
        assert!(
            matches!(step(Some(sent), 12.0, -1, Normal, &v), Some(Pending::Edited(x)) if same(x, 12.0, &v))
        );
        assert_eq!(
            step(Some(sent), 12.0, 1, Normal, &v).map(|p| p.value() as f32),
            Some(12.2)
        );
    }
}
