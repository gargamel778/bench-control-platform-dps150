//! What a supply shows in demo mode (`BCP_DEMO`): its data, its states and its 15-minute
//! history. A driver's device folder gives its own, a profile's comes from the profile
//! (`SupplyEntry::demo`).

use super::{SupplyData, SupplySample};

/// The history of the demo: the last 15 minutes, two entries per second, ending now.
const SAMPLES: usize = 1800;
const FIRST_T: f64 = -899.5;
const STEP_S: f64 = 0.5;

/// A supply's demo data.
#[derive(Debug, Clone)]
pub struct SupplyDemo {
    /// The port of the demo.
    pub port: &'static str,
    /// The port of the wide state: as long as a port name gets.
    pub wide_port: &'static str,
    /// What the supply reports in the demo.
    pub data: SupplyData,
    /// What it reports in the wide state: everything at its limit.
    pub wide: SupplyData,
    /// The labels of the trip state.
    pub trip: Vec<String>,
    /// The supply in the mixed demo: `None` disconnected, `Some(text)` failed to connect with
    /// the error `text`.
    pub mixed: Option<String>,
    /// The 15 minutes of the trend, oldest first (`history`).
    pub history: Vec<SupplySample>,
}

/// 15 minutes of readings along `curve` that end at time 0: 1800 entries, two per second, the
/// output on, no regulation mode and no trip. The curve gives voltage and current at a share of
/// the 15 minutes (0 to 1) and at the sample number.
pub fn history(curve: impl Fn(f64, f64) -> (f64, f64)) -> Vec<SupplySample> {
    (0..SAMPLES)
        .map(|index| {
            let n = index as f64;
            let share = n / (SAMPLES - 1) as f64;
            let (voltage, current) = curve(share, n);
            SupplySample {
                t: FIRST_T + STEP_S * n,
                voltage,
                current,
                power: voltage * current,
                output_on: true,
                regulation: None,
                trips: Vec::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_has_1800_samples_ending_at_zero() {
        // A curve that hands back what it is given: the share as volts, the sample number as amps.
        let samples = history(|share, n| (share, n));
        assert_eq!(samples.len(), 1800);
        assert_eq!((samples[0].t, samples[1].t), (-899.5, -899.0));
        assert_eq!(samples[1799].t, 0.0);
        assert_eq!((samples[0].voltage, samples[0].current), (0.0, 0.0));
        assert_eq!(
            (samples[1799].voltage, samples[1799].current),
            (1.0, 1799.0)
        );
        assert_eq!(samples[900].current, 900.0);
        assert!(
            samples
                .iter()
                .all(|sample| sample.power == sample.voltage * sample.current)
        );
        assert!(samples.iter().all(|sample| sample.output_on
            && sample.regulation.is_none()
            && sample.trips.is_empty()));
    }
}
