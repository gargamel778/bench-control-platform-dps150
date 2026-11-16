//! The FNB58 in demo mode: the values of the UI mockups
//! (`docs/research/ui-redesign-mockups.html`). Data only; the app puts it on the page.

use std::path::PathBuf;

use super::model::{Fnb58Reading, FoundMeter, RecordingStatus, Totals};

/// The file of the recording that runs in the demo.
pub const RECORDING_FILE: &str = "fnb58-20261111-193855.csv";
/// A file name of 46 characters in a deep folder.
const RECORDING_PATH_WIDE: &str =
    "/Users/bench/measurements/fnb58-long-bench-run-with-a-long-name-0001.csv";

/// Readings of the last minute, 10 per second.
const METER_READINGS: usize = 600;
const METER_VOLTAGE: f64 = 5.0812;
const METER_CURRENT: f64 = 0.4213;

/// One minute of readings: a steady load with short bursts and one pause.
pub fn readings() -> Vec<Fnb58Reading> {
    let totals = Totals {
        energy_wh: 0.128412,
        capacity_ah: 0.025301,
        elapsed_s: 216.0,
        peak_current: 0.5127,
        peak_power: 2.604,
    };
    (0..METER_READINGS)
        .map(|index| {
            let s = index as f64 * 0.1;
            let current = meter_current(s);
            let voltage = METER_VOLTAGE - (current - METER_CURRENT) * 0.16;
            Fnb58Reading {
                t: 156.1 + s,
                voltage,
                current,
                power: voltage * current,
                dp: 0.602,
                dn: 0.598,
                temperature: 27.4,
                totals,
            }
        })
        .collect()
}

/// Load current at `s` seconds into the demo minute.
fn meter_current(s: f64) -> f64 {
    const PAUSED: f64 = 0.10;
    if (27.0..27.5).contains(&s) {
        METER_CURRENT - (s - 27.0) / 0.5 * (METER_CURRENT - PAUSED)
    } else if (27.5..33.0).contains(&s) {
        PAUSED
    } else if (33.0..34.0).contains(&s) {
        PAUSED + (s - 33.0) * (METER_CURRENT - PAUSED)
    } else if (9.5..11.0).contains(&s.rem_euclid(13.0)) {
        0.508
    } else {
        METER_CURRENT
    }
}

/// The recording that runs in the demo.
pub fn recording() -> RecordingStatus {
    RecordingStatus {
        path: PathBuf::from(RECORDING_FILE),
        rows: 19_200,
    }
}

/// The FNB58 `serial`, as a scan finds it.
fn found_meter(serial: &str) -> FoundMeter {
    FoundMeter {
        product: "FNB58".to_string(),
        serial: serial.to_string(),
    }
}

/// The one meter the demo's scan found.
pub fn found() -> Vec<FoundMeter> {
    vec![found_meter("FN58A2301147")]
}

/// The demo's wide state: what the page shows instead of the demo data.
pub struct Wide {
    pub history: Vec<Fnb58Reading>,
    pub reading: Fnb58Reading,
    pub recording: RecordingStatus,
    pub found: Vec<FoundMeter>,
}

/// The meter at values as long as they get: 48 V and 10 A, totals of more than five days, a
/// recording of 123:45:59 with a long file name, two meters found.
pub fn wide() -> Wide {
    let history: Vec<Fnb58Reading> = readings()
        .into_iter()
        .map(|reading| {
            let voltage = reading.voltage + 42.9188;
            let current = reading.current * 10.0 / 0.4213;
            Fnb58Reading {
                voltage,
                current,
                power: voltage * current,
                ..reading
            }
        })
        .collect();
    let t = history.last().map_or(0.0, |reading| reading.t);
    let reading = Fnb58Reading {
        t,
        voltage: 48.0,
        current: 10.0,
        power: 480.0,
        dp: 3.3,
        dn: 3.3,
        temperature: 100.0,
        totals: Totals {
            energy_wh: 1234.56789,
            capacity_ah: 123.45678,
            elapsed_s: 445_559.0,
            peak_current: 10.0,
            peak_power: 480.0,
        },
    };
    Wide {
        history,
        reading,
        recording: RecordingStatus {
            path: PathBuf::from(RECORDING_PATH_WIDE),
            rows: 44_555_900,
        },
        found: ["FN58A2301147", "FN58A2301148"]
            .into_iter()
            .map(found_meter)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The totals of every demo reading.
    const TOTALS: Totals = Totals {
        energy_wh: 0.128412,
        capacity_ah: 0.025301,
        elapsed_s: 216.0,
        peak_current: 0.5127,
        peak_power: 2.604,
    };

    /// A demo reading at `t` with these values, as the demo data of `src/app/demo.rs` had them
    /// before they moved into the device folder.
    fn reading(t: f64, voltage: f64, current: f64, power: f64) -> Fnb58Reading {
        Fnb58Reading {
            t,
            voltage,
            current,
            power,
            dp: 0.602,
            dn: 0.598,
            temperature: 27.4,
            totals: TOTALS,
        }
    }

    fn meter(serial: &str) -> FoundMeter {
        FoundMeter {
            product: "FNB58".to_string(),
            serial: serial.to_string(),
        }
    }

    #[test]
    fn the_demo_is_todays() {
        // The last minute, 10 readings a second: a steady load, a burst, a pause.
        let readings = readings();
        assert_eq!(readings.len(), 600);
        assert_eq!(readings[0], reading(156.1, 5.0812, 0.4213, 2.14070956));
        assert_eq!(readings[599], reading(216.0, 5.0812, 0.4213, 2.14070956));
        let burst = readings[100];
        assert_eq!(
            (burst.t, burst.voltage, burst.current),
            (166.1, 5.067328, 0.508)
        );
        let pause = readings[300];
        assert_eq!(
            (pause.t, pause.voltage, pause.current),
            (186.1, 5.132608, 0.1)
        );
        for reading in [burst, pause] {
            assert_eq!(reading.power, reading.voltage * reading.current);
        }
        assert_eq!(RECORDING_FILE, "fnb58-20261111-193855.csv");
        let file = PathBuf::from("fnb58-20261111-193855.csv");
        assert_eq!((recording().path, recording().rows), (file, 19_200));
        assert_eq!(found(), [meter("FN58A2301147")]);

        // 48 V and 10 A, totals of more than five days, a recording of 123:45:59 with a long
        // file name, two meters found.
        let wide = wide();
        let totals = Totals {
            energy_wh: 1234.56789,
            capacity_ah: 123.45678,
            elapsed_s: 445_559.0,
            peak_current: 10.0,
            peak_power: 480.0,
        };
        let reading_wide = Fnb58Reading {
            t: 216.0,
            voltage: 48.0,
            current: 10.0,
            power: 480.0,
            dp: 3.3,
            dn: 3.3,
            temperature: 100.0,
            totals,
        };
        assert_eq!(wide.reading, reading_wide);
        assert_eq!(wide.history.len(), 600);
        assert_eq!(wide.history[0], reading(156.1, 48.0, 10.0, 480.0));
        assert_eq!(wide.history[599], reading(216.0, 48.0, 10.0, 480.0));
        // The history is the demo's, raised to 48 V and 10 A.
        for (raised, demo) in wide.history.iter().zip(&readings) {
            let voltage = demo.voltage + 42.9188;
            let current = demo.current * 10.0 / 0.4213;
            let power = voltage * current;
            assert_eq!(
                *raised,
                Fnb58Reading {
                    voltage,
                    current,
                    power,
                    ..*demo
                }
            );
        }
        let path = "/Users/bench/measurements/fnb58-long-bench-run-with-a-long-name-0001.csv";
        let recording = (wide.recording.path, wide.recording.rows);
        assert_eq!(recording, (PathBuf::from(path), 44_555_900));
        assert_eq!(wide.found, [meter("FN58A2301147"), meter("FN58A2301148")]);
    }

    #[test]
    fn the_demo_history_has_the_expected_shape() {
        let readings = readings();
        assert_eq!(readings.len(), 600);
        let last = readings.last().unwrap();
        assert!((last.voltage - 5.0812).abs() < 1e-9);
        assert!((last.current - 0.4213).abs() < 1e-9);
        assert!((last.totals.energy_wh - 0.128412).abs() < 1e-9);
        assert_eq!(recording().rows, 19_200);
    }
}
