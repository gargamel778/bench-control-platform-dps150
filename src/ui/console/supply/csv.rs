//! The CSV files of a supply page: Export CSV writes the readings of the trend, Record each
//! reading while it runs. A row is one reading: the local time (RFC 3339), the seconds since the
//! first row, voltage, current and power with the supply's readout decimals, the output, the
//! regulation mode and the protection state. The UI thread writes both, as the hard rules of
//! `AGENTS.md` allow: a few rows a second, each row flushed as it is written.

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use time::{Duration, OffsetDateTime, macros::format_description};

use crate::kinds::supply::{Regulation, SupplyInfo, SupplySample};

/// The first line of every file.
pub const HEADER: &str = "time,t_s,voltage_V,current_A,power_W,output,regulation,protection";

/// What a row writes for a regulation mode or a protection state the supply does not report or
/// the app does not know.
const UNKNOWN: &str = "unknown";

/// The local time now; UTC where the system gives no local offset.
pub(crate) fn now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// `time` in RFC 3339 with milliseconds and its offset: `2026-12-12T14:30:05.250+02:00`.
pub fn timestamp(time: OffsetDateTime) -> String {
    let format = format_description!(
        "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3][offset_hour sign:mandatory]:[offset_minute]"
    );
    time.format(&format)
        .unwrap_or_else(|_| time.unix_timestamp().to_string())
}

/// The name the save dialog suggests: the device's id, what the file holds and the local time,
/// `<id>-trend-20261212-143005.csv`.
pub(crate) fn file_name(id: &str, what: &str, time: OffsetDateTime) -> String {
    let stamp = time
        .format(&format_description!(
            "[year][month][day]-[hour][minute][second]"
        ))
        .unwrap_or_default();
    format!("{id}-{what}-{stamp}.csv")
}

/// `rows` rows as the log and the hover texts count them: `1 reading`, `0 readings`.
pub(crate) fn readings(rows: u64) -> String {
    if rows == 1 {
        "1 reading".to_string()
    } else {
        format!("{rows} readings")
    }
}

/// `field` as a CSV field: as it is, or in double quotes with each quote doubled where it holds a
/// comma, a quote or a line break.
pub fn escape(field: &str) -> Cow<'_, str> {
    if field.contains([',', '"', '\n', '\r']) {
        Cow::Owned(format!("\"{}\"", field.replace('"', "\"\"")))
    } else {
        Cow::Borrowed(field)
    }
}

/// `value` with `decimals` decimals, never `-0.000`; empty for a value that is not finite.
fn number(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let text = format!("{value:.decimals$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_string(),
        _ => text,
    }
}

/// `CV`, `CC`, or `unknown` for a mode the supply does not report or the app does not know.
fn regulation(regulation: Option<&Regulation>) -> &'static str {
    match regulation {
        Some(Regulation::Cv) => "CV",
        Some(Regulation::Cc) => "CC",
        Some(Regulation::Unknown(_)) | None => UNKNOWN,
    }
}

/// `OK`, the trips joined with ` | ` as the page shows them (`OVP | OCP`), or `unknown` for a
/// supply that reports no trips.
fn protection(trips: &[String], has_trips: bool) -> String {
    if !has_trips {
        UNKNOWN.to_string()
    } else if trips.is_empty() {
        "OK".to_string()
    } else {
        trips.join(" | ")
    }
}

/// The row of `sample` of a supply that is `info`, read at `time`, `t_s` seconds after the first
/// row; without its line break.
pub fn row(info: &SupplyInfo, sample: &SupplySample, time: OffsetDateTime, t_s: f64) -> String {
    let [volts, amps, watts] = info.readout_decimals;
    let output = if sample.output_on { "on" } else { "off" };
    let protection = protection(&sample.trips, info.has_trips);
    [
        timestamp(time),
        number(t_s, 3),
        number(sample.voltage, volts),
        number(sample.current, amps),
        number(sample.power, watts),
        output.to_string(),
        regulation(sample.regulation.as_ref()).to_string(),
        escape(&protection).into_owned(),
    ]
    .join(",")
}

/// Writes `HEADER` and a row per sample of `history` into `writer`. A sample's time is `now` less
/// the seconds from its `t` to `now_t`, the egui time at `now`: the history keeps egui times.
/// Returns the rows written.
pub fn write_history<'a, W: Write>(
    mut writer: W,
    info: &SupplyInfo,
    history: impl IntoIterator<Item = &'a SupplySample>,
    now: OffsetDateTime,
    now_t: f64,
) -> io::Result<u64> {
    writeln!(writer, "{HEADER}")?;
    let mut first = None;
    let mut rows = 0;
    for sample in history {
        let first = *first.get_or_insert(sample.t);
        // Saturating and checked: no time a history holds ends the export with a panic.
        let before = Duration::saturating_seconds_f64(now_t - sample.t);
        let time = now.checked_sub(before).unwrap_or(now);
        writeln!(writer, "{}", row(info, sample, time, sample.t - first))?;
        rows += 1;
    }
    writer.flush()?;
    Ok(rows)
}

/// Writes the trend's `history` into a new file at `path`, or the one it replaces there, as
/// `write_history` does; returns the rows written.
pub(crate) fn export<'a>(
    path: &Path,
    info: &SupplyInfo,
    history: impl IntoIterator<Item = &'a SupplySample>,
    now: OffsetDateTime,
    now_t: f64,
) -> io::Result<u64> {
    let file = File::create(path)?;
    write_history(BufWriter::new(file), info, history, now, now_t)
}

/// A recording that runs: its file, the rows written and the egui time of its first row. Each row
/// is flushed as it is written, so the file holds every reading up to the last.
pub(crate) struct Recording<W: Write = BufWriter<File>> {
    path: PathBuf,
    writer: W,
    rows: u64,
    first_t: Option<f64>,
}

impl Recording {
    /// Creates the file at `path`, or empties the one there, and writes `HEADER`.
    pub fn create(path: PathBuf) -> io::Result<Self> {
        let file = File::create(&path)?;
        Self::new(path, BufWriter::new(file))
    }
}

impl<W: Write> Recording<W> {
    /// Writes `HEADER` to `writer`; `path` is only reported back.
    pub fn new(path: PathBuf, mut writer: W) -> io::Result<Self> {
        writeln!(writer, "{HEADER}")?;
        writer.flush()?;
        Ok(Self {
            path,
            writer,
            rows: 0,
            first_t: None,
        })
    }

    /// Appends the row of `sample`, read at `time`, and flushes it; `t_s` counts from the first
    /// row's `t`.
    pub fn write(
        &mut self,
        info: &SupplyInfo,
        sample: &SupplySample,
        time: OffsetDateTime,
    ) -> io::Result<()> {
        let first = *self.first_t.get_or_insert(sample.t);
        writeln!(self.writer, "{}", row(info, sample, time, sample.t - first))?;
        self.writer.flush()?;
        self.rows += 1;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// Flushes what is still buffered and closes the file.
    pub fn finish(mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
impl Recording {
    /// A recording whose file takes no write: `path` opened for reading only, without the header.
    pub fn read_only(path: PathBuf) -> io::Result<Self> {
        let file = File::open(&path)?;
        Ok(Self {
            path,
            writer: BufWriter::new(file),
            rows: 0,
            first_t: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use time::macros::datetime;

    use super::*;
    use crate::kinds::supply::{FieldFormat, Limits};

    /// A supply with trips and the readout decimals 2, 3 and 1, the rest made up.
    const INFO: SupplyInfo = SupplyInfo {
        limits: Limits {
            voltage: 30.0,
            current: 5.0,
            power: 150.0,
            ovp: None,
        },
        limits_reported: false,
        fields: [FieldFormat {
            resolution: 0.01,
            step: 0.1,
            decimals: 2,
        }; 5],
        missing: &[],
        readout_decimals: [2, 3, 1],
        slots: 0,
        has_regulation: true,
        has_totals: false,
        has_buzzer: false,
        has_trips: true,
        protection_rows: &[],
        device_rows: &[],
        settings: &[],
        connection: &[],
        usb_ids: None,
        connection_hint: None,
        note: None,
    };

    /// The same supply without trips and without a regulation mode.
    const NO_TRIPS: SupplyInfo = SupplyInfo {
        has_trips: false,
        has_regulation: false,
        ..INFO
    };

    fn sample(t: f64) -> SupplySample {
        SupplySample {
            t,
            voltage: 12.004,
            current: 0.4815,
            power: 5.78,
            output_on: true,
            regulation: Some(Regulation::Cv),
            trips: Vec::new(),
        }
    }

    const TIME: OffsetDateTime = datetime!(2026-12-12 14:30:05.25 +02:00);

    #[test]
    fn timestamps_are_rfc_3339_with_milliseconds_and_the_offset() {
        assert_eq!(timestamp(TIME), "2026-12-12T14:30:05.250+02:00");
        let utc = datetime!(2026-01-02 03:04:05 UTC);
        assert_eq!(timestamp(utc), "2026-01-02T03:04:05.000+00:00");
        let west = datetime!(2026-07-01 23:59:59.9996 -05:30);
        assert_eq!(timestamp(west), "2026-07-01T23:59:59.999-05:30");
    }

    #[test]
    fn a_file_name_has_the_id_what_it_holds_and_the_local_time() {
        assert_eq!(
            file_name("sim-psu", "trend", TIME),
            "sim-psu-trend-20261212-143005.csv"
        );
    }

    #[test]
    fn a_row_has_every_column_with_the_readout_decimals() {
        assert_eq!(
            row(&INFO, &sample(3.5), TIME, 1.25),
            "2026-12-12T14:30:05.250+02:00,1.250,12.00,0.481,5.8,on,CV,OK"
        );
        let cc = SupplySample {
            output_on: false,
            regulation: Some(Regulation::Cc),
            trips: vec!["OVP".to_string(), "OCP".to_string()],
            ..sample(0.0)
        };
        assert_eq!(
            row(&INFO, &cc, TIME, 0.0),
            "2026-12-12T14:30:05.250+02:00,0.000,12.00,0.481,5.8,off,CC,OVP | OCP"
        );
        let columns = HEADER.split(',').count();
        assert_eq!(row(&INFO, &cc, TIME, 0.0).split(',').count(), columns);
    }

    #[test]
    fn what_a_supply_does_not_report_reads_unknown() {
        let mode = SupplySample {
            regulation: Some(Regulation::Unknown("mode 7".to_string())),
            ..sample(0.0)
        };
        assert!(row(&INFO, &mode, TIME, 0.0).ends_with(",on,unknown,OK"));
        let none = SupplySample {
            regulation: None,
            ..sample(0.0)
        };
        assert!(row(&NO_TRIPS, &none, TIME, 0.0).ends_with(",on,unknown,unknown"));
    }

    #[test]
    fn a_value_that_is_not_finite_is_empty_and_no_zero_is_negative() {
        let odd = SupplySample {
            voltage: f64::NAN,
            current: -0.0004,
            power: f64::INFINITY,
            ..sample(0.0)
        };
        assert_eq!(
            row(&INFO, &odd, TIME, 0.0),
            "2026-12-12T14:30:05.250+02:00,0.000,,0.000,,on,CV,OK"
        );
        assert_eq!(number(-0.001, 3), "-0.001");
        assert_eq!(number(-0.0, 0), "0");
    }

    #[test]
    fn a_field_with_a_comma_a_quote_or_a_line_break_is_quoted() {
        assert_eq!(escape("OVP | OCP"), "OVP | OCP");
        assert!(matches!(escape("OK"), Cow::Borrowed("OK")));
        assert_eq!(escape("OVP, OCP"), "\"OVP, OCP\"");
        assert_eq!(escape("the \"hot\" trip"), "\"the \"\"hot\"\" trip\"");
        assert_eq!(escape("two\nlines"), "\"two\nlines\"");
        assert_eq!(escape("cr\r"), "\"cr\r\"");
        let quoted = SupplySample {
            trips: vec!["OTP, 85 C".to_string(), "say \"hi\"".to_string()],
            ..sample(0.0)
        };
        assert_eq!(
            row(&INFO, &quoted, TIME, 0.0),
            "2026-12-12T14:30:05.250+02:00,0.000,12.00,0.481,5.8,on,CV,\
             \"OTP, 85 C | say \"\"hi\"\"\""
        );
    }

    #[test]
    fn the_history_gets_the_local_time_of_each_sample_and_counts_from_the_first() {
        let history = [sample(100.0), sample(100.5), sample(160.25)];
        let mut csv = Vec::new();
        // Now is the egui time 200: the first sample was read 100 s before now.
        let rows = write_history(&mut csv, &INFO, &history, TIME, 200.0).unwrap();
        assert_eq!(rows, 3);
        let csv = String::from_utf8(csv).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines,
            [
                HEADER,
                "2026-12-12T14:28:25.250+02:00,0.000,12.00,0.481,5.8,on,CV,OK",
                "2026-12-12T14:28:25.750+02:00,0.500,12.00,0.481,5.8,on,CV,OK",
                "2026-12-12T14:29:25.500+02:00,60.250,12.00,0.481,5.8,on,CV,OK",
            ]
        );
        assert!(csv.ends_with('\n'));

        let mut empty = Vec::new();
        assert_eq!(write_history(&mut empty, &INFO, [], TIME, 0.0).unwrap(), 0);
        assert_eq!(String::from_utf8(empty).unwrap(), format!("{HEADER}\n"));
    }

    /// A writer whose bytes the test reads while a `BufWriter` holds it.
    #[derive(Clone, Default)]
    struct Shared(Rc<RefCell<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Shared {
        fn lines(&self) -> Vec<String> {
            let text = String::from_utf8(self.0.borrow().clone()).unwrap();
            text.lines().map(str::to_string).collect()
        }
    }

    #[test]
    fn a_recording_flushes_each_row_and_counts_from_its_first() {
        let shared = Shared::default();
        let path = PathBuf::from("record.csv");
        let writer = BufWriter::new(shared.clone());
        let mut recording = Recording::new(path.clone(), writer).unwrap();
        assert_eq!(
            shared.lines(),
            [HEADER],
            "the header is in the file at once"
        );
        assert_eq!((recording.path(), recording.rows()), (path.as_path(), 0));

        recording.write(&INFO, &sample(40.0), TIME).unwrap();
        let later = TIME + Duration::milliseconds(500);
        recording.write(&INFO, &sample(40.5), later).unwrap();
        assert_eq!(recording.rows(), 2);
        assert_eq!(
            shared.lines(),
            [
                HEADER,
                "2026-12-12T14:30:05.250+02:00,0.000,12.00,0.481,5.8,on,CV,OK",
                "2026-12-12T14:30:05.750+02:00,0.500,12.00,0.481,5.8,on,CV,OK",
            ],
            "each row is in the file once it is written"
        );
        recording.finish().unwrap();
    }

    /// A writer that takes nothing.
    struct Broken;

    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("disk full"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("disk full"))
        }
    }

    #[test]
    fn a_write_that_fails_is_an_error() {
        let text = |error: io::Error| error.to_string();
        let failed = Recording::new(PathBuf::from("record.csv"), Broken);
        assert_eq!(failed.err().map(text).as_deref(), Some("disk full"));
        let history = [sample(0.0)];
        let failed = write_history(Broken, &INFO, &history, TIME, 0.0);
        assert_eq!(failed.err().map(text).as_deref(), Some("disk full"));
    }
}
