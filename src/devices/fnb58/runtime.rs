//! FNIRSI FNB58 worker runtime.
//!
//! One worker thread owns the HID session. While connected it reads the
//! 100 samples/s stream continuously, integrates every sample into the
//! running totals, and emits one averaged reading per batch. A recording
//! writes every raw sample to CSV here as well, so the UI thread does no
//! file I/O; it ends with the session. The time of the last write to the
//! meter outlives the sessions, so that a new start keeps the write gap to
//! the last write of the session before.

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};

use crate::core::types::{ConnectionState, Wake};
use crate::core::worker::{Shutdown, WorkerHandle};
use crate::devices::fnb58::driver::{DeviceError, Fnb58};
use crate::devices::fnb58::model::{
    Fnb58Reading, FoundMeter, RecordingStatus, Totals, USB_PID, USB_VID,
};
use crate::devices::fnb58::recorder::Recorder;
use crate::protocol::fnb58::{SAMPLE_INTERVAL_S, Sample};
use crate::transport::hid::{HidDeviceSummary, HidPort, ReportPort, find_devices};

/// One reading per batch, i.e. 10 readings/s for the UI.
const BATCH_WINDOW: Duration = Duration::from_millis(100);
const STALL_TIMEOUT: Duration = Duration::from_secs(2);

/// Commands sent from the UI thread to the FNB58 worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Fnb58Command {
    RefreshDevices,
    Connect,
    Disconnect,
    ResetTotals,
    StartRecording { path: PathBuf },
    StopRecording,
    Shutdown,
}

/// Events emitted by the FNB58 worker back to the UI.
#[derive(Debug, Clone)]
pub enum Fnb58Event {
    ConnectionStateChanged(ConnectionState),
    DevicesUpdated(Vec<FoundMeter>),
    Reading(Fnb58Reading),
    /// After every recorded batch, and `None` once the recording ended.
    Recording(Option<RecordingStatus>),
    Notice(String),
}

impl Shutdown for Fnb58Command {
    const SHUTDOWN: Self = Self::Shutdown;
}

/// The app's end of the meter's worker.
pub type Fnb58RuntimeHandle = WorkerHandle<Fnb58Command, Fnb58Event>;

impl WorkerHandle<Fnb58Command, Fnb58Event> {
    /// Starts the meter's worker; it calls `wake` after every event.
    pub fn spawn(wake: Wake) -> Self {
        let open = || HidPort::open(USB_VID, USB_PID);
        Self::start(move |command_rx, event_tx| worker_loop(command_rx, event_tx, wake, open))
    }
}

struct Session<P: ReportPort> {
    device: Fnb58<P>,
    totals: Totals,
    /// Samples since connect; the reading time base.
    samples: u64,
}

impl<P: ReportPort> Session<P> {
    fn reading(&mut self, samples: &[Sample]) -> Option<Fnb58Reading> {
        for sample in samples {
            self.totals.add(sample);
        }
        self.samples += samples.len() as u64;
        Fnb58Reading::average(
            self.samples as f64 * SAMPLE_INTERVAL_S,
            samples,
            self.totals,
        )
    }
}

/// `open` opens the meter for every Connect.
fn worker_loop<P: ReportPort>(
    receiver: Receiver<Fnb58Command>,
    sender: Sender<Fnb58Event>,
    wake: Wake,
    mut open: impl FnMut() -> io::Result<P>,
) {
    let mut session: Option<Session<P>> = None;
    let mut recorder: Option<Recorder> = None;
    // Lent to every driver call that may write, in every session.
    let mut last_write: Option<Instant> = None;
    loop {
        // While connected, reading the stream paces the loop.
        let command = if session.is_some() {
            match receiver.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        } else {
            match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };

        match command {
            Some(Fnb58Command::Shutdown) => break,
            Some(command) => handle_command(
                command,
                &mut session,
                &mut recorder,
                &mut last_write,
                &mut open,
                &sender,
                &wake,
            ),
            None => {
                let Some(active) = session.as_mut() else {
                    continue;
                };
                match active.device.read_samples(BATCH_WINDOW, &mut last_write) {
                    Ok(samples) => {
                        record(&mut recorder, &samples, &sender, &wake);
                        if let Some(reading) = active.reading(&samples) {
                            emit(&sender, &wake, Fnb58Event::Reading(reading));
                        }
                    }
                    Err(error) => {
                        session = None;
                        emit(
                            &sender,
                            &wake,
                            Fnb58Event::ConnectionStateChanged(ConnectionState::Error(
                                error.to_string(),
                            )),
                        );
                        stop_recording(&mut recorder, &sender, &wake);
                    }
                }
            }
        }
    }
    // Flushes a recording still running at shutdown.
    stop_recording(&mut recorder, &sender, &wake);
}

fn emit(sender: &Sender<Fnb58Event>, wake: &Wake, event: Fnb58Event) {
    let _ = sender.send(event);
    wake();
}

fn handle_command<P: ReportPort>(
    command: Fnb58Command,
    session: &mut Option<Session<P>>,
    recorder: &mut Option<Recorder>,
    last_write: &mut Option<Instant>,
    open: &mut impl FnMut() -> io::Result<P>,
    sender: &Sender<Fnb58Event>,
    wake: &Wake,
) {
    match command {
        Fnb58Command::RefreshDevices => match find_devices(USB_VID, USB_PID) {
            Ok(devices) => emit(
                sender,
                wake,
                Fnb58Event::DevicesUpdated(found_meters(devices)),
            ),
            Err(error) => emit(
                sender,
                wake,
                Fnb58Event::Notice(format!("USB HID scan failed: {error}")),
            ),
        },
        Fnb58Command::Connect => {
            // Release the previous session before opening the device again.
            *session = None;
            stop_recording(recorder, sender, wake);
            emit(
                sender,
                wake,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Connecting),
            );
            match connect(open, last_write) {
                Ok((mut connected, samples)) => {
                    let reading = connected.reading(&samples);
                    *session = Some(connected);
                    emit(
                        sender,
                        wake,
                        Fnb58Event::ConnectionStateChanged(ConnectionState::Connected),
                    );
                    if let Some(reading) = reading {
                        emit(sender, wake, Fnb58Event::Reading(reading));
                    }
                }
                Err(error) => emit(
                    sender,
                    wake,
                    Fnb58Event::ConnectionStateChanged(ConnectionState::Error(error.to_string())),
                ),
            }
        }
        Fnb58Command::Disconnect => {
            *session = None;
            emit(
                sender,
                wake,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Disconnected),
            );
            stop_recording(recorder, sender, wake);
        }
        Fnb58Command::ResetTotals => match session.as_mut() {
            Some(active) => {
                active.totals = Totals::default();
                emit(
                    sender,
                    wake,
                    Fnb58Event::Notice("Energy and capacity totals reset".to_string()),
                );
            }
            None => emit(
                sender,
                wake,
                Fnb58Event::Notice("FNB58 is not connected".to_string()),
            ),
        },
        Fnb58Command::StartRecording { path } => {
            if session.is_none() {
                emit(
                    sender,
                    wake,
                    Fnb58Event::Notice("FNB58 is not connected".to_string()),
                );
                return;
            }
            start_recording(recorder, path, Recorder::create, sender, wake);
        }
        Fnb58Command::StopRecording => stop_recording(recorder, sender, wake),
        Fnb58Command::Shutdown => {}
    }
}

/// The meters of a scan as the model names them, in the order of the scan.
fn found_meters(summaries: Vec<HidDeviceSummary>) -> Vec<FoundMeter> {
    summaries
        .into_iter()
        .map(|HidDeviceSummary { product, serial }| FoundMeter { product, serial })
        .collect()
}

/// Replaces the running recording, if any, with the one `open` creates.
fn start_recording<W: Write>(
    recorder: &mut Option<Recorder<W>>,
    path: PathBuf,
    open: impl FnOnce(PathBuf) -> io::Result<Recorder<W>>,
    sender: &Sender<Fnb58Event>,
    wake: &Wake,
) {
    // Finish the old file before `open` could truncate it.
    stop_recording(recorder, sender, wake);
    match open(path.clone()) {
        Ok(started) => {
            let status = started.status();
            *recorder = Some(started);
            emit(
                sender,
                wake,
                Fnb58Event::Notice(format!("Recording to {}", path.display())),
            );
            emit(sender, wake, Fnb58Event::Recording(Some(status)));
        }
        Err(error) => emit(
            sender,
            wake,
            Fnb58Event::Notice(format!("Recording to {} failed: {error}", path.display())),
        ),
    }
}

/// Appends a batch to the running recording; a failed write ends it.
fn record<W: Write>(
    recorder: &mut Option<Recorder<W>>,
    samples: &[Sample],
    sender: &Sender<Fnb58Event>,
    wake: &Wake,
) {
    let Some(active) = recorder.as_mut() else {
        return;
    };
    match active.write(samples) {
        Ok(()) => emit(sender, wake, Fnb58Event::Recording(Some(active.status()))),
        Err(error) => end_recording(recorder, Err(error), sender, wake),
    }
}

fn stop_recording<W: Write>(
    recorder: &mut Option<Recorder<W>>,
    sender: &Sender<Fnb58Event>,
    wake: &Wake,
) {
    end_recording(recorder, Ok(()), sender, wake);
}

/// Ends the running recording, if any, and reports its rows and path.
/// `written` is the outcome of the last write.
fn end_recording<W: Write>(
    recorder: &mut Option<Recorder<W>>,
    written: io::Result<()>,
    sender: &Sender<Fnb58Event>,
    wake: &Wake,
) {
    let Some(active) = recorder.take() else {
        return;
    };
    let RecordingStatus { path, rows } = active.status();
    let message = match written.and_then(|()| active.finish()) {
        Ok(()) => format!("Recorded {rows} samples to {}", path.display()),
        Err(error) => format!(
            "Recording to {} failed after {rows} samples: {error}",
            path.display()
        ),
    };
    emit(sender, wake, Fnb58Event::Recording(None));
    emit(sender, wake, Fnb58Event::Notice(message));
}

/// Opens the meter and waits for its stream. `last_write` is the worker's
/// time of the last write to a meter; a failed connect updates it too.
fn connect<P: ReportPort>(
    open: impl FnOnce() -> io::Result<P>,
    last_write: &mut Option<Instant>,
) -> Result<(Session<P>, Vec<Sample>), DeviceError> {
    let mut device = Fnb58::new(open()?, STALL_TIMEOUT);
    device.start(last_write)?;
    let samples = device.wait_for_stream(BATCH_WINDOW, last_write)?;
    let session = Session {
        device,
        totals: Totals::default(),
        samples: 0,
    };
    Ok((session, samples))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{self, BufWriter, Write};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};

    use super::{
        Fnb58Command, Fnb58Event, Fnb58RuntimeHandle, found_meters, record, start_recording,
        stop_recording, worker_loop,
    };
    use crate::core::types::{ConnectionState, Wake};
    use crate::devices::fnb58::driver::WRITE_GAP;
    use crate::devices::fnb58::model::{Fnb58Reading, FoundMeter, Totals};
    use crate::devices::fnb58::recorder::{CSV_HEADER, Recorder};
    use crate::protocol::fnb58::{CMD_KEEPALIVE, CMD_START, Sample, data_report};
    use crate::transport::hid::{HidDeviceSummary, ReportPort};

    /// Appends to a buffer the test keeps; fails once `room` bytes are used.
    struct FakeWriter {
        written: Rc<RefCell<Vec<u8>>>,
        room: usize,
    }

    impl Write for FakeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let mut written = self.written.borrow_mut();
            if written.len() + buf.len() > self.room {
                return Err(io::Error::other("disk full"));
            }
            written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn fake_writer(room: usize) -> (FakeWriter, Rc<RefCell<Vec<u8>>>) {
        let written = Rc::new(RefCell::new(Vec::new()));
        let writer = FakeWriter {
            written: Rc::clone(&written),
            room,
        };
        (writer, written)
    }

    fn batch() -> [Sample; 4] {
        [Sample {
            voltage: 5.0,
            current: 0.5,
            dp: 0.6,
            dn: 0.0,
            temperature: 25.0,
        }; 4]
    }

    /// Pending recording events as text: notices, `<path> <rows>`, `ended`.
    fn recording_events(receiver: &Receiver<Fnb58Event>) -> Vec<String> {
        receiver
            .try_iter()
            .map(|event| match event {
                Fnb58Event::Recording(Some(status)) => {
                    format!("{} {}", status.path.display(), status.rows)
                }
                Fnb58Event::Recording(None) => "ended".to_string(),
                Fnb58Event::Notice(message) => message,
                other => panic!("unexpected event: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn recording_buffers_every_sample_and_reports_rows_on_stop() {
        let (sender, receiver) = unbounded();
        let wake: Wake = Arc::new(|| {});
        let (writer, written) = fake_writer(usize::MAX);
        let mut recorder = None;
        let open = |path| Recorder::new(path, BufWriter::new(writer));
        start_recording(&mut recorder, PathBuf::from("a.csv"), open, &sender, &wake);
        assert_eq!(
            recording_events(&receiver),
            ["Recording to a.csv", "a.csv 0"]
        );

        record(&mut recorder, &batch(), &sender, &wake);
        record(&mut recorder, &batch(), &sender, &wake);
        assert_eq!(recording_events(&receiver), ["a.csv 4", "a.csv 8"]);
        assert!(
            written.borrow().is_empty(),
            "rows reach the writer in blocks"
        );

        stop_recording(&mut recorder, &sender, &wake);
        assert_eq!(
            recording_events(&receiver),
            ["ended", "Recorded 8 samples to a.csv"]
        );
        let csv = String::from_utf8(written.borrow().clone()).unwrap();
        let lines: Vec<_> = csv.lines().collect();
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[0], CSV_HEADER);
        assert_eq!(lines[1], "0.00,5.00000,0.50000,2.500000,0.600,0.000,25.0");
        assert!(lines[8].starts_with("0.07,"), "{}", lines[8]);

        // Nothing is recorded or reported once stopped.
        record(&mut recorder, &batch(), &sender, &wake);
        stop_recording(&mut recorder, &sender, &wake);
        assert!(recording_events(&receiver).is_empty());
    }

    #[test]
    fn failed_write_ends_the_recording() {
        let (sender, receiver) = unbounded();
        let wake: Wake = Arc::new(|| {});
        // Room for the header only.
        let (writer, _) = fake_writer(CSV_HEADER.len() + 1);
        let mut recorder = None;
        let open = |path| Recorder::new(path, writer);
        start_recording(&mut recorder, PathBuf::from("a.csv"), open, &sender, &wake);
        receiver.try_iter().for_each(drop);

        record(&mut recorder, &batch(), &sender, &wake);
        assert!(recorder.is_none());
        assert_eq!(
            recording_events(&receiver),
            [
                "ended",
                "Recording to a.csv failed after 0 samples: disk full"
            ]
        );
    }

    #[test]
    fn starting_again_finishes_the_running_recording() {
        let (sender, receiver) = unbounded();
        let wake: Wake = Arc::new(|| {});
        let (first, _) = fake_writer(usize::MAX);
        let (second, _) = fake_writer(usize::MAX);
        let mut recorder = None;
        let open = |path| Recorder::new(path, first);
        start_recording(&mut recorder, PathBuf::from("a.csv"), open, &sender, &wake);
        record(&mut recorder, &batch(), &sender, &wake);
        receiver.try_iter().for_each(drop);

        let open = |path| Recorder::new(path, second);
        start_recording(&mut recorder, PathBuf::from("b.csv"), open, &sender, &wake);
        assert_eq!(
            recording_events(&receiver),
            [
                "ended",
                "Recorded 4 samples to a.csv",
                "Recording to b.csv",
                "b.csv 0"
            ]
        );

        // A file that cannot be created still ends the previous recording.
        let open = |_| Err::<Recorder<FakeWriter>, _>(io::Error::other("read-only"));
        start_recording(&mut recorder, PathBuf::from("c.csv"), open, &sender, &wake);
        assert!(recorder.is_none());
        assert_eq!(
            recording_events(&receiver),
            [
                "ended",
                "Recorded 0 samples to b.csv",
                "Recording to c.csv failed: read-only"
            ]
        );
    }

    #[test]
    fn a_scan_gives_the_meters_as_the_model_names_them() {
        let summary = |product: &str, serial: &str| HidDeviceSummary {
            product: product.to_string(),
            serial: serial.to_string(),
        };
        let meter = |product: &str, serial: &str| FoundMeter {
            product: product.to_string(),
            serial: serial.to_string(),
        };
        let scanned = vec![
            summary("FNB58", "FN58A2301148"),
            summary("", ""),
            summary("FNB58", "FN58A2301147"),
        ];
        assert_eq!(
            found_meters(scanned),
            [
                meter("FNB58", "FN58A2301148"),
                meter("", ""),
                meter("FNB58", "FN58A2301147"),
            ]
        );
        assert_eq!(found_meters(Vec::new()), []);
    }

    #[test]
    fn record_without_connection_reports_it() {
        let path = std::env::temp_dir().join("fnb58-not-connected.csv");
        let runtime = Fnb58RuntimeHandle::spawn(Arc::new(|| {}));
        runtime.send(Fnb58Command::StartRecording { path: path.clone() });
        match runtime.receiver().recv().unwrap() {
            Fnb58Event::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
        assert!(!path.exists());
    }

    #[test]
    fn reset_without_connection_reports_it() {
        let runtime = Fnb58RuntimeHandle::spawn(Arc::new(|| {}));
        runtime.send(Fnb58Command::ResetTotals);
        match runtime.receiver().recv().unwrap() {
            Fnb58Event::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    /// Every write attempt to any meter, with the time it was made.
    type WriteLog = Arc<Mutex<Vec<(Instant, u8)>>>;

    /// Every report written to a meter, in full.
    type ReportLog = Arc<Mutex<Vec<Vec<u8>>>>;

    /// Commands a port queues for the worker once, when something happens.
    type Hook = Option<(Sender<Fnb58Command>, Vec<Fnb58Command>)>;

    fn fire(hook: &mut Hook) {
        if let Some((commands, queued)) = hook.take() {
            for command in queued {
                commands.send(command).unwrap();
            }
        }
    }

    /// One meter as the worker sees it. Nothing is queued before the first
    /// write; after it, `data` data reports, then silence for the read's
    /// timeout, or an error once `fail_reads_after` writes have been seen.
    /// Silence makes the keepalive go out at the end of a read window, so
    /// the worker turns at once to the commands `on_keepalive` queues then.
    /// With `paced`, a data report comes at the end of the read's timeout,
    /// which ends the read window: each batch of the worker gets one report.
    /// `on_last_data` fires when the last data report goes out.
    struct ScriptedPort {
        data: usize,
        fail_reads_after: usize,
        refuse_writes: bool,
        on_keepalive: Hook,
        on_read_error: Hook,
        on_last_data: Hook,
        writes: usize,
        log: WriteLog,
        reports: ReportLog,
        paced: bool,
    }

    impl ReportPort for ScriptedPort {
        fn write_report(&mut self, report: &[u8]) -> io::Result<()> {
            self.log.lock().unwrap().push((Instant::now(), report[1]));
            self.reports.lock().unwrap().push(report.to_vec());
            self.writes += 1;
            if report[1] == CMD_KEEPALIVE {
                fire(&mut self.on_keepalive);
            }
            if self.refuse_writes {
                return Err(io::Error::other("write refused"));
            }
            Ok(())
        }

        fn read_report(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
            if self.writes > 0 && self.data > 0 {
                if self.paced {
                    thread::sleep(timeout);
                }
                self.data -= 1;
                if self.data == 0 {
                    fire(&mut self.on_last_data);
                }
                let report = data_report(&[(500_000, 10_000, 600, 0, 250); 4]);
                buf[..report.len()].copy_from_slice(&report);
                return Ok(report.len());
            }
            if self.writes >= self.fail_reads_after {
                fire(&mut self.on_read_error);
                return Err(io::Error::other("meter gone"));
            }
            thread::sleep(timeout);
            Ok(0)
        }
    }

    /// A meter that streams one report after the start, then stays silent.
    fn meter(log: &WriteLog) -> ScriptedPort {
        ScriptedPort {
            data: 1,
            fail_reads_after: usize::MAX,
            refuse_writes: false,
            on_keepalive: None,
            on_read_error: None,
            on_last_data: None,
            writes: 0,
            log: Arc::clone(log),
            reports: ReportLog::default(),
            paced: false,
        }
    }

    /// Runs the worker on its own thread, opening `ports` one per Connect.
    /// Commands queued before the call wait for it, so no read slips in
    /// between them.
    fn spawn_worker(
        ports: Vec<ScriptedPort>,
        commands: Receiver<Fnb58Command>,
    ) -> (Receiver<Fnb58Event>, JoinHandle<()>) {
        let (event_tx, event_rx) = unbounded();
        let mut ports = ports.into_iter();
        let open = move || Ok(ports.next().expect("one port per Connect"));
        let join = thread::spawn(move || {
            worker_loop(commands, event_tx, Arc::new(|| {}), open);
        });
        (event_rx, join)
    }

    /// Events up to the worker's end; fails after 5 s without an event.
    fn events_to_end(events: &Receiver<Fnb58Event>) -> Vec<Fnb58Event> {
        let mut seen = Vec::new();
        loop {
            match events.recv_timeout(Duration::from_secs(5)) {
                Ok(event) => seen.push(event),
                Err(RecvTimeoutError::Disconnected) => return seen,
                Err(RecvTimeoutError::Timeout) => panic!("no event for 5 s after {seen:?}"),
            }
        }
    }

    fn states(events: &[Fnb58Event]) -> Vec<ConnectionState> {
        events
            .iter()
            .filter_map(|event| match event {
                Fnb58Event::ConnectionStateChanged(state) => Some(state.clone()),
                _ => None,
            })
            .collect()
    }

    /// The commands written, after checking that each came at least
    /// `WRITE_GAP` after the one before, whichever meter it went to.
    fn spaced_writes(log: &WriteLog) -> Vec<u8> {
        let log = log.lock().unwrap();
        for pair in log.windows(2) {
            let gap = pair[1].0.duration_since(pair[0].0);
            assert!(
                gap >= WRITE_GAP,
                "{:#04x} only {gap:?} after {:#04x}: {log:?}",
                pair[1].1,
                pair[0].1
            );
        }
        log.iter().map(|(_, kind)| *kind).collect()
    }

    #[test]
    fn a_connect_after_a_disconnect_keeps_the_write_gap_to_the_last_keepalive() {
        use ConnectionState::{Connected, Connecting, Disconnected};
        use Fnb58Command::{Connect, Disconnect, Shutdown};

        let log = WriteLog::default();
        let (commands, queue) = unbounded();
        let ports = vec![
            ScriptedPort {
                on_keepalive: Some((commands.clone(), vec![Disconnect, Connect, Shutdown])),
                ..meter(&log)
            },
            meter(&log),
        ];
        commands.send(Connect).unwrap();
        let (events, join) = spawn_worker(ports, queue);
        let events = events_to_end(&events);
        join.join().unwrap();

        assert_eq!(
            states(&events),
            [Connecting, Connected, Disconnected, Connecting, Connected]
        );
        assert_eq!(spaced_writes(&log), [CMD_START, CMD_KEEPALIVE, CMD_START]);
    }

    #[test]
    fn a_connect_that_replaces_a_session_keeps_the_write_gap_to_its_last_keepalive() {
        use ConnectionState::{Connected, Connecting};
        use Fnb58Command::{Connect, Shutdown};

        let log = WriteLog::default();
        let (commands, queue) = unbounded();
        let ports = vec![
            ScriptedPort {
                on_keepalive: Some((commands.clone(), vec![Connect, Shutdown])),
                ..meter(&log)
            },
            meter(&log),
        ];
        commands.send(Connect).unwrap();
        let (events, join) = spawn_worker(ports, queue);
        let events = events_to_end(&events);
        join.join().unwrap();

        assert_eq!(
            states(&events),
            [Connecting, Connected, Connecting, Connected]
        );
        assert_eq!(spaced_writes(&log), [CMD_START, CMD_KEEPALIVE, CMD_START]);
    }

    #[test]
    fn a_failed_connect_counts_for_the_write_gap() {
        use ConnectionState::{Connected, Connecting, Error};
        use Fnb58Command::{Connect, Shutdown};

        let log = WriteLog::default();
        let ports = vec![
            ScriptedPort {
                refuse_writes: true,
                ..meter(&log)
            },
            // The start goes out, then the meter is gone.
            ScriptedPort {
                data: 0,
                fail_reads_after: 1,
                ..meter(&log)
            },
            meter(&log),
        ];
        let (commands, queue) = unbounded();
        for command in [Connect, Connect, Connect, Shutdown] {
            commands.send(command).unwrap();
        }
        let (events, join) = spawn_worker(ports, queue);
        let events = events_to_end(&events);
        join.join().unwrap();

        assert_eq!(
            states(&events),
            [
                Connecting,
                Error("USB HID I/O failed: write refused".to_string()),
                Connecting,
                Error("USB HID I/O failed: meter gone".to_string()),
                Connecting,
                Connected
            ]
        );
        assert_eq!(spaced_writes(&log), [CMD_START, CMD_START, CMD_START]);
    }

    #[test]
    fn a_connect_after_a_stream_error_keeps_the_write_gap_to_the_last_keepalive() {
        use ConnectionState::{Connected, Connecting, Error};
        use Fnb58Command::{Connect, Shutdown};

        let log = WriteLog::default();
        let (commands, queue) = unbounded();
        // Streams one report, stays silent until the keepalive (1 s after
        // the start), then is gone.
        let ports = vec![
            ScriptedPort {
                fail_reads_after: 2,
                on_read_error: Some((commands.clone(), vec![Connect, Shutdown])),
                ..meter(&log)
            },
            meter(&log),
        ];
        commands.send(Connect).unwrap();
        let (events, join) = spawn_worker(ports, queue);
        let events = events_to_end(&events);
        join.join().unwrap();

        assert_eq!(
            states(&events),
            [
                Connecting,
                Connected,
                Error("USB HID I/O failed: meter gone".to_string()),
                Connecting,
                Connected
            ]
        );
        assert_eq!(spaced_writes(&log), [CMD_START, CMD_KEEPALIVE, CMD_START]);
    }

    /// Every report the worker writes in `the_meter_worker_writes_the_pinned_reports`, in
    /// full and in order: the start request at the Connect, the keepalive a second later.
    const METER_REPORTS: &[&[u8]] = &[
        &[
            0xAA, 0x82, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x96,
        ],
        &[
            0xAA, 0x83, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x9E,
        ],
    ];

    /// The events of the same test, each as `line` writes it; `<folder>` is its test folder.
    const METER_EVENTS: &[&str] = &[
        "Connecting",
        "Connected",
        "Reading t=0.04 V=5.00000 A=0.10000 W=0.500000 dp=0.600 dn=0.000 temp=25.0 Wh=5.555556e-6 Ah=1.111111e-6 elapsed=0.04 peakA=0.10000 peakW=0.500000",
        "Energy and capacity totals reset",
        "Recording to <folder>/meter.csv",
        "Recording <folder>/meter.csv 0",
        "Recording <folder>/meter.csv 4",
        "Reading t=0.08 V=5.00000 A=0.10000 W=0.500000 dp=0.600 dn=0.000 temp=25.0 Wh=5.555556e-6 Ah=1.111111e-6 elapsed=0.04 peakA=0.10000 peakW=0.500000",
        "Recording <folder>/meter.csv 8",
        "Reading t=0.12 V=5.00000 A=0.10000 W=0.500000 dp=0.600 dn=0.000 temp=25.0 Wh=1.111111e-5 Ah=2.222222e-6 elapsed=0.08 peakA=0.10000 peakW=0.500000",
        "Recording ended",
        "Recorded 8 samples to <folder>/meter.csv",
        "Disconnected",
    ];

    /// The lines of the file the same test records to: the header and the samples of the two
    /// batches after the start, the time counted from the start of the recording.
    const METER_CSV: &[&str] = &[
        "t_s,voltage_V,current_A,power_W,dp_V,dn_V,temp_C",
        "0.00,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.01,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.02,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.03,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.04,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.05,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.06,5.00000,0.10000,0.500000,0.600,0.000,25.0",
        "0.07,5.00000,0.10000,0.500000,0.600,0.000,25.0",
    ];

    /// A folder `<system temp>/bcp-test-<process id>-<name>`, created empty, removed with its
    /// content on drop, also when the test fails.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("bcp-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The event as one line of text, `folder` written as `<folder>`. A reading names every
    /// field of `Fnb58Reading` and its `Totals`.
    fn line(event: &Fnb58Event, folder: &Path) -> String {
        let text = match event {
            Fnb58Event::ConnectionStateChanged(state) => format!("{state:?}"),
            Fnb58Event::DevicesUpdated(devices) => format!("Devices {}", devices.len()),
            Fnb58Event::Reading(Fnb58Reading {
                t,
                voltage,
                current,
                power,
                dp,
                dn,
                temperature,
                totals:
                    Totals {
                        energy_wh,
                        capacity_ah,
                        elapsed_s,
                        peak_current,
                        peak_power,
                    },
            }) => format!(
                "Reading t={t:.2} V={voltage:.5} A={current:.5} W={power:.6} dp={dp:.3} \
                 dn={dn:.3} temp={temperature:.1} Wh={energy_wh:.6e} Ah={capacity_ah:.6e} \
                 elapsed={elapsed_s:.2} peakA={peak_current:.5} peakW={peak_power:.6}"
            ),
            Fnb58Event::Recording(Some(status)) => {
                format!("Recording {} {}", status.path.display(), status.rows)
            }
            Fnb58Event::Recording(None) => "Recording ended".to_string(),
            Fnb58Event::Notice(message) => message.clone(),
        };
        text.replace(&folder.display().to_string(), "<folder>")
    }

    #[test]
    fn the_meter_worker_writes_the_pinned_reports() {
        use Fnb58Command::{
            Connect, Disconnect, ResetTotals, Shutdown, StartRecording, StopRecording,
        };

        let folder = TestDir::new("meter-worker");
        let path = folder.0.join("meter.csv");
        let log = WriteLog::default();
        let reports = ReportLog::default();
        let (commands, queue) = unbounded();
        // Three batches of one data report each: the Connect's, then two that are recorded;
        // the last report queues the stop, so the worker handles it right after its batch.
        // Then silence until the keepalive, a second after the start, which ends the session.
        let port = ScriptedPort {
            data: 3,
            paced: true,
            on_last_data: Some((commands.clone(), vec![StopRecording])),
            on_keepalive: Some((commands.clone(), vec![Disconnect, Shutdown])),
            reports: Arc::clone(&reports),
            ..meter(&log)
        };
        // The reset and the start are handled after the Connect, before the next read.
        for command in [Connect, ResetTotals, StartRecording { path: path.clone() }] {
            commands.send(command).unwrap();
        }
        let (events, join) = spawn_worker(vec![port], queue);
        let events = events_to_end(&events);
        join.join().unwrap();
        let csv = std::fs::read_to_string(&path).unwrap();

        assert_eq!(*reports.lock().unwrap(), METER_REPORTS);
        assert_eq!(
            spaced_writes(&log),
            METER_REPORTS
                .iter()
                .map(|report| report[1])
                .collect::<Vec<_>>()
        );
        assert_eq!(
            events
                .iter()
                .map(|event| line(event, &folder.0))
                .collect::<Vec<_>>(),
            METER_EVENTS
        );
        assert_eq!(csv.lines().collect::<Vec<_>>(), METER_CSV);
    }

    #[test]
    fn every_meter_worker_event_wakes_the_ui() {
        use Fnb58Command::{Connect, Disconnect, ResetTotals, Shutdown};

        let log = WriteLog::default();
        let (commands, queue) = unbounded();
        // Two batches of one data report each, then silence until the keepalive, a second after
        // the start, which queues the rest.
        let port = ScriptedPort {
            data: 2,
            paced: true,
            on_keepalive: Some((
                commands.clone(),
                vec![ResetTotals, Disconnect, ResetTotals, Shutdown],
            )),
            ..meter(&log)
        };
        for command in [ResetTotals, Connect] {
            commands.send(command).unwrap();
        }
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake: Wake = {
            let wakes = Arc::clone(&wakes);
            Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            })
        };
        let (event_tx, events) = unbounded();
        let mut ports = vec![port].into_iter();
        let open = move || Ok(ports.next().expect("one port per Connect"));
        let join = thread::spawn(move || worker_loop(queue, event_tx, wake, open));
        let events = events_to_end(&events);
        join.join().unwrap();

        let kinds: Vec<String> = events
            .iter()
            .map(|event| match event {
                Fnb58Event::ConnectionStateChanged(state) => format!("{state:?}"),
                Fnb58Event::Reading(_) => "Reading".to_string(),
                Fnb58Event::Notice(text) => text.clone(),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "FNB58 is not connected",
                "Connecting",
                "Connected",
                "Reading",
                "Reading",
                "Energy and capacity totals reset",
                "Disconnected",
                "FNB58 is not connected",
            ]
        );
        // After the join every wake has happened.
        assert_eq!(wakes.load(Ordering::SeqCst), events.len());
    }

    /// Readings and connection states over `duration`.
    fn collect(runtime: &Fnb58RuntimeHandle, duration: Duration) -> Vec<Fnb58Event> {
        let deadline = Instant::now() + duration;
        let mut events = Vec::new();
        while let Ok(event) = runtime
            .receiver()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            events.push(event);
        }
        events
    }

    /// Scans, streams for 2 s, resets the totals, records for 1 s,
    /// disconnects and connects again on a real FNB58:
    /// `cargo test fnb58_runtime_session -- --ignored`.
    #[test]
    #[ignore = "needs an FNB58 on USB"]
    fn fnb58_runtime_session() {
        // A new worker does not know the last write of a test run just
        // before (the README runs them back to back), so keep the gap to it.
        thread::sleep(2 * WRITE_GAP);
        let runtime = Fnb58RuntimeHandle::spawn(Arc::new(|| {}));
        runtime.send(Fnb58Command::RefreshDevices);
        match runtime.receiver().recv().unwrap() {
            Fnb58Event::DevicesUpdated(devices) => assert_eq!(devices.len(), 1, "{devices:?}"),
            other => panic!("unexpected event: {other:?}"),
        }

        for round in 0..2 {
            runtime.send(Fnb58Command::Connect);
            let events = collect(&runtime, Duration::from_secs(2));
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    Fnb58Event::ConnectionStateChanged(ConnectionState::Connected)
                )),
                "round {round}: {events:?}"
            );
            let readings: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Fnb58Event::Reading(reading) => Some(*reading),
                    _ => None,
                })
                .collect();
            // 10 readings/s; the first one waits for the stream.
            assert!(
                readings.len() >= 15,
                "round {round}: {} readings",
                readings.len()
            );
            assert!(readings.windows(2).all(|pair| pair[1].t > pair[0].t));
            let last = readings.last().unwrap();
            assert!((last.totals.elapsed_s - last.t).abs() < 1e-6);

            runtime.send(Fnb58Command::ResetTotals);
            let after_reset = collect(&runtime, Duration::from_millis(500));
            // Readings queued before the reset was handled precede its notice.
            let reading = after_reset
                .iter()
                .skip_while(|event| !matches!(event, Fnb58Event::Notice(_)))
                .find_map(|event| match event {
                    Fnb58Event::Reading(reading) => Some(*reading),
                    _ => None,
                })
                .unwrap();
            assert!(reading.totals.elapsed_s < 0.5, "{reading:?}");

            let path = std::env::temp_dir().join(format!("fnb58-recording-{round}.csv"));
            runtime.send(Fnb58Command::StartRecording { path: path.clone() });
            let events = collect(&runtime, Duration::from_secs(1));
            let rows = events.iter().rev().find_map(|event| match event {
                Fnb58Event::Recording(Some(status)) => Some(status.rows),
                _ => None,
            });
            // 100 samples/s.
            assert!(rows >= Some(80), "round {round}: {rows:?} rows");

            // Round 0 stops the recording; in round 1 the disconnect does.
            if round == 0 {
                runtime.send(Fnb58Command::StopRecording);
            }
            runtime.send(Fnb58Command::Disconnect);
            let events = collect(&runtime, Duration::from_millis(300));
            assert!(events.iter().any(|event| matches!(
                event,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Disconnected)
            )));
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Fnb58Event::Recording(None)))
            );
            let recorded = events
                .iter()
                .find_map(|event| match event {
                    Fnb58Event::Notice(message) => message
                        .strip_prefix("Recorded ")?
                        .split_once(' ')?
                        .0
                        .parse::<usize>()
                        .ok(),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("round {round}: {events:?}"));
            let csv = std::fs::read_to_string(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            let lines: Vec<_> = csv.lines().collect();
            assert_eq!(lines.len(), recorded + 1, "round {round}");
            let last_t: f64 = lines[recorded].split(',').next().unwrap().parse().unwrap();
            assert!((last_t - (recorded - 1) as f64 * 0.01).abs() < 1e-6);
        }
    }
}
