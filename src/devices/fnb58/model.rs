//! FNIRSI FNB58 types: its USB ID, the meters a scan found, readings, running totals and the
//! progress of a recording.

use std::path::PathBuf;

use crate::protocol::fnb58::{SAMPLE_INTERVAL_S, Sample};

pub const USB_VID: u16 = 0x2E3C;
pub const USB_PID: u16 = 0x5558;

/// One meter a scan found, as the USB HID enumeration reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundMeter {
    pub product: String,
    pub serial: String,
}

/// Progress of a running recording.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingStatus {
    pub path: PathBuf,
    pub rows: u64,
}

impl RecordingStatus {
    /// Sample time covered so far (seconds).
    pub fn elapsed_s(&self) -> f64 {
        self.rows as f64 * SAMPLE_INTERVAL_S
    }
}

/// Energy, charge and peaks integrated over every 10 ms sample since the
/// session started or was last reset.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    pub energy_wh: f64,
    pub capacity_ah: f64,
    pub elapsed_s: f64,
    pub peak_current: f64,
    pub peak_power: f64,
}

impl Totals {
    pub fn add(&mut self, sample: &Sample) {
        self.energy_wh += sample.power() * SAMPLE_INTERVAL_S / 3_600.0;
        self.capacity_ah += sample.current * SAMPLE_INTERVAL_S / 3_600.0;
        self.elapsed_s += SAMPLE_INTERVAL_S;
        self.peak_current = self.peak_current.max(sample.current);
        self.peak_power = self.peak_power.max(sample.power());
    }
}

/// Averages over one batch of samples, plus the running totals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fnb58Reading {
    /// Sample time since connect (seconds), at the end of the batch.
    pub t: f64,
    pub voltage: f64,
    pub current: f64,
    /// Mean of the per-sample V x I, not mean V x mean I.
    pub power: f64,
    pub dp: f64,
    pub dn: f64,
    pub temperature: f64,
    pub totals: Totals,
}

impl Fnb58Reading {
    /// Returns `None` for an empty batch.
    pub fn average(t: f64, samples: &[Sample], totals: Totals) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        let count = samples.len() as f64;
        let mean = |value: fn(&Sample) -> f64| samples.iter().map(value).sum::<f64>() / count;
        Some(Self {
            t,
            voltage: mean(|sample| sample.voltage),
            current: mean(|sample| sample.current),
            power: mean(Sample::power),
            dp: mean(|sample| sample.dp),
            dn: mean(|sample| sample.dn),
            temperature: mean(|sample| sample.temperature),
            totals,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Fnb58Reading, Totals};
    use crate::protocol::fnb58::Sample;

    fn sample(voltage: f64, current: f64) -> Sample {
        Sample {
            voltage,
            current,
            dp: 0.6,
            dn: 0.0,
            temperature: 25.0,
        }
    }

    #[test]
    fn totals_integrate_ten_millisecond_samples() {
        let mut totals = Totals::default();
        // One hour at 5 V / 2 A, as 360 000 samples.
        for _ in 0..360_000 {
            totals.add(&sample(5.0, 2.0));
        }
        totals.add(&sample(9.0, 3.0));
        assert!((totals.energy_wh - 10.0).abs() < 1e-3);
        assert!((totals.capacity_ah - 2.0).abs() < 1e-3);
        assert!((totals.elapsed_s - 3_600.01).abs() < 1e-3);
        assert_eq!(totals.peak_current, 3.0);
        assert_eq!(totals.peak_power, 27.0);
    }

    #[test]
    fn power_is_the_mean_of_sample_products() {
        // Mean V x mean I would be 5 W.
        let samples = [sample(4.0, 0.0), sample(6.0, 2.0)];
        let reading = Fnb58Reading::average(1.0, &samples, Totals::default()).unwrap();
        assert_eq!(reading.voltage, 5.0);
        assert_eq!(reading.current, 1.0);
        assert_eq!(reading.power, 6.0);
        assert!(Fnb58Reading::average(1.0, &[], Totals::default()).is_none());
    }
}
