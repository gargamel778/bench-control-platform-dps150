//! The click rules of the new interface (pure): the hold after a click on a button that changes
//! its meaning, and the two-click arming of a control whose action cannot be undone.

/// A click on a button that changes its meaning less than this after the previous click on it does nothing.
pub const CLICK_HOLD: f64 = 0.5;
/// How long a first click arms.
pub const ARM_SECS: f64 = 3.0;
/// A click on an armed control less than this after the previous click on it does not act and arms it anew.
pub const ARM_MIN_GAP: f64 = 0.5;

/// Whether a click at `now` comes less than `CLICK_HOLD` after `last`, the previous click (acted or not).
pub fn too_soon(last: Option<f64>, now: f64) -> bool {
    last.is_some_and(|last| now - last < CLICK_HOLD)
}

/// `armed` unless its `ARM_SECS` are over (`now - at <= ARM_SECS` keeps it).
pub fn still_armed(armed: Option<f64>, now: f64) -> Option<f64> {
    armed.filter(|&at| now - at <= ARM_SECS)
}

/// A click at `now` on a control armed at `armed`: the new arming and whether to act. An arming
/// older than `ARM_SECS` counts as none (`still_armed(armed, now)` first). Not armed: arm at `now`.
/// Armed at least `ARM_MIN_GAP` ago: act, disarm. Armed less: arm at `now`.
pub fn arm_click(armed: Option<f64>, now: f64) -> (Option<f64>, bool) {
    match still_armed(armed, now) {
        Some(at) if now - at >= ARM_MIN_GAP => (None, true),
        _ => (Some(now), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acted(times: &[f64]) -> Vec<f64> {
        let mut armed = None;
        let mut acts = Vec::new();
        for &now in times {
            let (next, act) = arm_click(armed, now);
            armed = next;
            if act {
                acts.push(now);
            }
        }
        acts
    }

    #[test]
    fn two_clicks_arm_and_act_and_a_burst_never_acts() {
        assert_eq!(acted(&[0.0, 1.0]), [1.0]);
        assert_eq!(acted(&[0.0, 0.2]), Vec::<f64>::new());
        assert_eq!(acted(&[0.0, 0.25, 0.5]), Vec::<f64>::new());
        assert_eq!(acted(&[0.0, 0.25, 0.8]), [0.8]);
        assert_eq!(acted(&[0.0, 3.0]), [3.0]);
        assert_eq!(acted(&[0.0, 3.1]), Vec::<f64>::new());
        assert_eq!(acted(&[0.0, 3.1, 3.7]), [3.7]);
        assert_eq!(still_armed(Some(1.0), 4.0), Some(1.0));
        assert_eq!(still_armed(Some(1.0), 4.01), None);
    }

    #[test]
    fn a_click_right_after_a_click_is_too_soon() {
        let acted = |times: &[f64]| {
            let mut last = None;
            let mut acts = Vec::new();
            for &now in times {
                if !too_soon(last, now) {
                    acts.push(now);
                }
                last = Some(now);
            }
            acts
        };
        assert_eq!(acted(&[0.0, 0.2]), [0.0]);
        assert_eq!(acted(&[0.0, 0.3, 0.6]), [0.0]);
        assert_eq!(acted(&[0.0, 0.5]), [0.0, 0.5]);
        assert_eq!(acted(&[0.0, 0.6, 0.9, 1.5]), [0.0, 0.6, 1.5]);
    }
}
