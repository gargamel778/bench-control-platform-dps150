//! CSV recording of the raw FNB58 sample stream.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use crate::protocol::fnb58::{SAMPLE_INTERVAL_S, Sample};

pub const CSV_HEADER: &str = "t_s,voltage_V,current_A,power_W,dp_V,dn_V,temp_C";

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

/// Writes one CSV row per 10 ms sample. `t_s` counts samples since the
/// recording started, as the reading time base counts them since connect.
pub struct Recorder<W: Write = BufWriter<File>> {
    path: PathBuf,
    writer: W,
    rows: u64,
}

impl Recorder {
    /// Creates (or truncates) the file and writes the header.
    pub fn create(path: PathBuf) -> io::Result<Self> {
        let file = File::create(&path)?;
        Self::new(path, BufWriter::new(file))
    }
}

impl<W: Write> Recorder<W> {
    /// Writes the header to `writer`; `path` is only reported back.
    pub fn new(path: PathBuf, mut writer: W) -> io::Result<Self> {
        writeln!(writer, "{CSV_HEADER}")?;
        Ok(Self {
            path,
            writer,
            rows: 0,
        })
    }

    pub fn write(&mut self, samples: &[Sample]) -> io::Result<()> {
        for sample in samples {
            let t = self.rows as f64 * SAMPLE_INTERVAL_S;
            writeln!(
                self.writer,
                "{t:.2},{:.5},{:.5},{:.6},{:.3},{:.3},{:.1}",
                sample.voltage,
                sample.current,
                sample.power(),
                sample.dp,
                sample.dn,
                sample.temperature,
            )?;
            self.rows += 1;
        }
        Ok(())
    }

    pub fn status(&self) -> RecordingStatus {
        RecordingStatus {
            path: self.path.clone(),
            rows: self.rows,
        }
    }

    /// Flushes what is still buffered.
    pub fn finish(mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{CSV_HEADER, Recorder};
    use crate::protocol::fnb58::Sample;

    fn sample(voltage: f64, current: f64) -> Sample {
        Sample {
            voltage,
            current,
            dp: 0.6,
            dn: 0.0,
            temperature: 25.4,
        }
    }

    #[test]
    fn writes_one_row_per_sample_with_sample_time() {
        let mut csv = Vec::new();
        let mut recorder = Recorder::new(PathBuf::from("log.csv"), &mut csv).unwrap();
        recorder
            .write(&[sample(5.12345, 1.23456), sample(20.0, 3.0)])
            .unwrap();
        recorder.write(&[sample(0.0, 0.0)]).unwrap();
        let status = recorder.status();
        assert_eq!(status.rows, 3);
        assert!((status.elapsed_s() - 0.03).abs() < 1e-9);
        recorder.finish().unwrap();

        let csv = String::from_utf8(csv).unwrap();
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(
            lines,
            [
                CSV_HEADER,
                "0.00,5.12345,1.23456,6.325206,0.600,0.000,25.4",
                "0.01,20.00000,3.00000,60.000000,0.600,0.000,25.4",
                "0.02,0.00000,0.00000,0.000000,0.600,0.000,25.4",
            ]
        );
        assert!(csv.ends_with('\n'));
    }

    #[test]
    fn sample_time_stays_on_the_ten_millisecond_grid() {
        let mut csv = Vec::new();
        let mut recorder = Recorder::new(PathBuf::from("log.csv"), &mut csv).unwrap();
        recorder.write(&[sample(5.0, 1.0); 12_346]).unwrap();
        recorder.finish().unwrap();
        let csv = String::from_utf8(csv).unwrap();
        assert_eq!(
            csv.lines().last(),
            Some("123.45,5.00000,1.00000,5.000000,0.600,0.000,25.4")
        );
    }
}
