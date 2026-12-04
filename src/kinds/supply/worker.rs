//! The one worker of every supply: a thread that owns the supply's driver,
//! carries out the app's commands, polls while connected and reports back.
//! Every event wakes the UI through the `Wake` callback.

use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serialport::{SerialPortInfo, SerialPortType};

use super::{
    ConnectionValues, Depth, SupplyData, SupplyDriver, SupplyError, SupplyInfo, Write, Written,
};
use crate::core::types::{ConnectionState, Wake};
use crate::core::worker::{Shutdown, WorkerHandle};
use crate::transport::serial::SerialTransport;

/// Opens the supply with the values of its connection parameters.
pub type Connector =
    Box<dyn Fn(&ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> + Send>;

/// While connected, the worker reads the supply at least this often.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// This many failed polls in a row end the connection.
pub const FAILED_POLLS: u32 = 3;

/// What the app asks of a supply's worker.
#[derive(Debug, Clone, PartialEq)]
pub enum SupplyCommand {
    RefreshPorts,
    Connect(ConnectionValues),
    Disconnect,
    /// A full read.
    Refresh,
    Write(Write),
    Shutdown,
}

/// What a supply's worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum SupplyEvent {
    ConnectionStateChanged(ConnectionState),
    PortsUpdated {
        ports: Vec<String>,
        /// The first port with the supply's USB ids.
        detected: Option<String>,
    },
    DataUpdated(Box<SupplyData>),
    /// A poll failed and the connection stays: the error's text. The `FAILED_POLLS`-th failed
    /// poll in a row ends the connection with `ConnectionStateChanged(Error)` instead.
    PollFailed(String),
    Notice(String),
}

impl Shutdown for SupplyCommand {
    const SHUTDOWN: Self = Self::Shutdown;
}

/// The app's end of a supply's worker: commands go out, events come back.
pub type SupplyHandle = WorkerHandle<SupplyCommand, SupplyEvent>;

impl WorkerHandle<SupplyCommand, SupplyEvent> {
    /// Starts the worker of the supply `name`; it opens the supply with `connect`.
    pub fn spawn(
        name: &'static str,
        info: &'static SupplyInfo,
        connect: Connector,
        wake: Wake,
    ) -> Self {
        Self::start(move |command_rx, event_tx| {
            let worker = Worker {
                name,
                info,
                connect,
                out: Out {
                    events: event_tx,
                    wake,
                },
                driver: None,
                failed_polls: 0,
            };
            worker.run(&command_rx);
        })
    }
}

/// The next event of `handle`'s worker; panics after 5 s without one.
#[cfg(test)]
pub(crate) fn next_event(handle: &SupplyHandle) -> SupplyEvent {
    match handle.receiver().recv_timeout(Duration::from_secs(5)) {
        Ok(event) => event,
        Err(error) => panic!("no event from the worker within 5 s: {error}"),
    }
}

/// The events of `handle`'s worker up to its next data report, that one included.
#[cfg(test)]
pub(crate) fn until_data(handle: &SupplyHandle) -> Vec<SupplyEvent> {
    let mut events = Vec::new();
    loop {
        let event = next_event(handle);
        let done = matches!(event, SupplyEvent::DataUpdated(_));
        events.push(event);
        if done {
            return events;
        }
    }
}

/// The notice of `handle`'s next write and the data read back after it; a poll's data that came
/// before the notice is skipped.
#[cfg(test)]
pub(crate) fn written(handle: &SupplyHandle) -> (String, SupplyData) {
    let notice = loop {
        match next_event(handle) {
            SupplyEvent::Notice(text) => break text,
            SupplyEvent::DataUpdated(_) => {}
            event => panic!("{event:?} before the notice"),
        }
    };
    match next_event(handle) {
        SupplyEvent::DataUpdated(data) => (notice, *data),
        event => panic!("{event:?} after the notice {notice:?}"),
    }
}

/// The port names, sorted, and the first port with `usb_ids` (vendor, product), if any; of two
/// such ports the callout device `/dev/cu.*`, which macOS lists next to its `/dev/tty.*` twin.
pub(crate) fn scan(
    ports: &[SerialPortInfo],
    usb_ids: Option<(u16, u16)>,
) -> (Vec<String>, Option<String>) {
    let mut names: Vec<String> = ports.iter().map(|port| port.port_name.clone()).collect();
    names.sort();
    let detected = usb_ids.and_then(|(vid, pid)| {
        ports
            .iter()
            .filter(|port| {
                matches!(&port.port_type, SerialPortType::UsbPort(usb)
                    if usb.vid == vid && usb.pid == pid)
            })
            .map(|port| port.port_name.clone())
            .min_by_key(|name| !name.starts_with("/dev/cu."))
    });
    (names, detected)
}

/// Where the worker's events go.
struct Out {
    events: Sender<SupplyEvent>,
    wake: Wake,
}

impl Out {
    fn send(&self, event: SupplyEvent) {
        let _ = self.events.send(event);
        (self.wake)();
    }

    fn state(&self, state: ConnectionState) {
        self.send(SupplyEvent::ConnectionStateChanged(state));
    }

    fn notice(&self, text: String) {
        self.send(SupplyEvent::Notice(text));
    }

    fn data(&self, data: SupplyData) {
        self.send(SupplyEvent::DataUpdated(Box::new(data)));
    }
}

struct Worker {
    name: &'static str,
    info: &'static SupplyInfo,
    connect: Connector,
    out: Out,
    /// While connected. Dropping it ends the connection.
    driver: Option<Box<dyn SupplyDriver>>,
    /// The failed polls in a row of this connection.
    failed_polls: u32,
}

impl Worker {
    fn run(mut self, commands: &Receiver<SupplyCommand>) {
        loop {
            // While connected, a command or `POLL_INTERVAL` without one ends the wait.
            let command = if self.driver.is_some() {
                match commands.recv_timeout(POLL_INTERVAL) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => break,
                }
            };
            match command {
                Some(SupplyCommand::Shutdown) => break,
                Some(command) => self.handle(command),
                None => self.poll(),
            }
        }
        // Returning drops the driver, which ends the connection.
    }

    /// A poll that succeeds sets the count of failed polls to zero; a failed one is reported and
    /// the connection stays, so that a single late or garbled reply does not take the supply out
    /// of reach. The `FAILED_POLLS`-th in a row ends the connection with its error instead. The
    /// driver drops what is left of a failed exchange before its next request.
    fn poll(&mut self) {
        let Some(driver) = self.driver.as_mut() else {
            return;
        };
        match driver.read(Depth::Fast) {
            Ok(data) => {
                self.failed_polls = 0;
                self.out.data(data);
            }
            Err(error) => {
                self.failed_polls += 1;
                if self.failed_polls < FAILED_POLLS {
                    self.out.send(SupplyEvent::PollFailed(error.to_string()));
                } else {
                    self.driver = None;
                    self.out.state(ConnectionState::Error(error.to_string()));
                }
            }
        }
    }

    fn handle(&mut self, command: SupplyCommand) {
        match command {
            SupplyCommand::RefreshPorts => {
                let ports = SerialTransport::list_ports().unwrap_or_default();
                let (ports, detected) = scan(&ports, self.info.usb_ids);
                self.out.send(SupplyEvent::PortsUpdated { ports, detected });
            }
            SupplyCommand::Connect(values) => self.connect(&values),
            SupplyCommand::Disconnect => {
                self.driver = None;
                self.out.state(ConnectionState::Disconnected);
            }
            SupplyCommand::Refresh => match self.driver.as_mut() {
                Some(driver) => match driver.read(Depth::Full) {
                    Ok(data) => self.out.data(data),
                    Err(error) => self.out.notice(format!("Refresh failed: {error}")),
                },
                None => self.not_connected(),
            },
            SupplyCommand::Write(write) => self.write(write),
            SupplyCommand::Shutdown => {}
        }
    }

    /// The previous driver goes first, so that its port is closed before it opens again.
    fn connect(&mut self, values: &ConnectionValues) {
        self.driver = None;
        self.failed_polls = 0;
        self.out.state(ConnectionState::Connecting);
        let connected = (self.connect)(values).and_then(|mut driver| {
            let data = driver.read(Depth::Full)?;
            Ok((driver, data))
        });
        match connected {
            Ok((driver, data)) => {
                self.driver = Some(driver);
                self.out.state(ConnectionState::Connected);
                self.out.data(data);
            }
            Err(error) => self.out.state(ConnectionState::Error(error.to_string())),
        }
    }

    /// The write, its notice, and the read-back: full after what only a full read shows
    /// (presets, buzzer), fast after an output or a value.
    fn write(&mut self, write: Write) {
        let Some(driver) = self.driver.as_mut() else {
            self.not_connected();
            return;
        };
        let written = match driver.write(write) {
            Ok(written) => written,
            Err(error) => {
                self.out.notice(error.to_string());
                return;
            }
        };
        self.out.notice(notice(self.info, write, written));
        let depth = match write {
            Write::Store { .. } | Write::Recall(_) | Write::Buzzer(_) => Depth::Full,
            Write::Output(_) | Write::Set(..) => Depth::Fast,
        };
        match driver.read(depth) {
            Ok(data) => self.out.data(data),
            Err(error) => self.out.notice(format!("Readback failed: {error}")),
        }
    }

    fn not_connected(&self) {
        self.out.notice(format!("{} is not connected", self.name));
    }
}

/// The notice of a write that `written` reports: a value with the decimals of its field.
fn notice(info: &SupplyInfo, write: Write, written: Written) -> String {
    let on_off = |on: bool| if on { "ON" } else { "OFF" };
    match write {
        Write::Output(on) => format!("Output set {}", on_off(on)),
        Write::Set(field, asked) => {
            let value = match written {
                Written::Value(value) => value,
                Written::Done | Written::Preset { .. } => asked,
            };
            let decimals = info.fields[field.index()].decimals;
            let (name, unit) = (field.notice(), field.unit());
            format!("{name} applied: {value:.decimals$} {unit}")
        }
        Write::Store {
            slot,
            voltage,
            current,
        } => {
            let number = u32::from(slot) + 1;
            format!("Preset M{number} saved: {voltage:.2} V / {current:.3} A")
        }
        Write::Recall(slot) => {
            let number = u32::from(slot) + 1;
            match written {
                Written::Preset { voltage, current } => {
                    format!("Preset M{number} recalled: {voltage:.2} V / {current:.3} A")
                }
                Written::Done | Written::Value(_) => format!("Preset M{number} recalled"),
            }
        }
        Write::Buzzer(on) => {
            let state = if on { "enabled" } else { "disabled" };
            format!("Buzzer {state}")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use crossbeam_channel::TryRecvError;
    use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

    use super::{
        Connector, POLL_INTERVAL, SupplyCommand, SupplyEvent, SupplyHandle, next_event, scan,
    };
    use crate::core::types::{ConnectionState, Wake};
    use crate::kinds::supply::{
        ConnectionValues, Depth, FieldFormat, Limits, SupplyData, SupplyDriver, SupplyError,
        SupplyField, SupplyInfo, Write, Written,
    };

    /// The name the worker puts into "<name> is not connected".
    const NAME: &str = "Bench PSU";
    const PORT: &str = "/dev/cu.psu";

    const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
        FieldFormat {
            resolution,
            step,
            decimals,
        }
    }

    /// A made-up supply whose OCP has 2 decimals.
    static OCP_2: SupplyInfo = SupplyInfo {
        limits: Limits {
            voltage: 30.0,
            current: 10.0,
            power: 300.0,
        },
        limits_reported: false,
        fields: [
            format(0.01, 0.1, 2),
            format(0.001, 0.01, 3),
            format(0.01, 0.1, 2),
            format(0.01, 0.01, 2),
            format(0.01, 1.0, 2),
        ],
        missing: &[],
        readout_decimals: [2, 3, 3],
        slots: 6,
        has_regulation: false,
        has_totals: false,
        has_buzzer: true,
        has_trips: true,
        protection_rows: &[],
        device_rows: &[],
        connection: &[],
        usb_ids: None,
        connection_hint: None,
        note: None,
    };

    /// The same with an OCP of 3 decimals and an OPP of 1.
    static OCP_3: SupplyInfo = SupplyInfo {
        fields: [
            format(0.01, 0.1, 2),
            format(0.001, 0.01, 3),
            format(0.01, 0.1, 2),
            format(0.001, 0.01, 3),
            format(0.1, 1.0, 1),
        ],
        ..OCP_2
    };

    /// What the fake saw, in order: the connector's calls, every read and write, and its drop.
    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Connect(String),
        Read(Depth),
        Write(Write),
        Dropped(String),
    }

    /// Errors given once: the next connect or write fails with the text, and the next
    /// `read_times` reads.
    #[derive(Default)]
    struct Faults {
        connect: Option<String>,
        read: Option<String>,
        read_times: usize,
        write: Option<String>,
    }

    /// The log and the faults, shared by the test, the connector and every fake it hands out.
    #[derive(Clone, Default)]
    struct Shared {
        calls: Arc<Mutex<Vec<Call>>>,
        faults: Arc<Mutex<Faults>>,
    }

    impl Shared {
        fn push(&self, call: Call) {
            self.calls.lock().unwrap().push(call);
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }

        fn fail_connect(&self, text: &str) {
            self.faults.lock().unwrap().connect = Some(text.to_string());
        }

        fn fail_read(&self, text: &str) {
            self.fail_reads(text, 1);
        }

        /// The next `times` reads fail with `text`.
        fn fail_reads(&self, text: &str, times: usize) {
            let mut faults = self.faults.lock().unwrap();
            faults.read = Some(text.to_string());
            faults.read_times = times;
        }

        fn take_read_fault(&self) -> Option<String> {
            let mut faults = self.faults.lock().unwrap();
            if faults.read_times == 0 {
                return None;
            }
            faults.read_times -= 1;
            faults.read.clone()
        }

        fn fail_write(&self, text: &str) {
            self.faults.lock().unwrap().write = Some(text.to_string());
        }

        fn take_fault(&self, pick: fn(&mut Faults) -> &mut Option<String>) -> Option<String> {
            pick(&mut self.faults.lock().unwrap()).take()
        }
    }

    /// A supply that records what the worker asks of it.
    struct FakeSupply {
        port: String,
        shared: Shared,
    }

    impl SupplyDriver for FakeSupply {
        fn read(&mut self, depth: Depth) -> Result<SupplyData, SupplyError> {
            self.shared.push(Call::Read(depth));
            match self.shared.take_read_fault() {
                Some(text) => Err(SupplyError(text)),
                None => Ok(data()),
            }
        }

        fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
            self.shared.push(Call::Write(write));
            if let Some(text) = self.shared.take_fault(|faults| &mut faults.write) {
                return Err(SupplyError(text));
            }
            Ok(match write {
                // Above 30 the fake writes 30, as a driver clamps to its limit.
                Write::Set(_, value) => Written::Value(value.min(30.0)),
                Write::Recall(_) => Written::Preset {
                    voltage: 9.0,
                    current: 1.0,
                },
                Write::Output(_) | Write::Store { .. } | Write::Buzzer(_) => Written::Done,
            })
        }
    }

    impl Drop for FakeSupply {
        fn drop(&mut self) {
            self.shared.push(Call::Dropped(self.port.clone()));
        }
    }

    /// What every read of the fake reports.
    fn data() -> SupplyData {
        SupplyData {
            output_on: true,
            voltage: 12.0,
            current: 0.5,
            power: 6.0,
            values: [12.0, 2.0, 13.0, 2.5, 60.0],
            presets: vec![(0.0, 0.0); 6],
            trips: Vec::new(),
            regulation: None,
            limits: OCP_2.limits,
            totals: None,
            buzzer: Some(true),
            protection_values: Vec::new(),
            device_values: Vec::new(),
        }
    }

    /// A worker over the fake, the shared log and a count of its wakes.
    struct Rig {
        handle: SupplyHandle,
        shared: Shared,
        wakes: Arc<AtomicUsize>,
    }

    fn rig(info: &'static SupplyInfo) -> Rig {
        let shared = Shared::default();
        let connector: Connector = {
            let shared = shared.clone();
            Box::new(move |values: &ConnectionValues| {
                shared.push(Call::Connect(values.port.clone()));
                if let Some(text) = shared.take_fault(|faults| &mut faults.connect) {
                    return Err(SupplyError(text));
                }
                let supply = FakeSupply {
                    port: values.port.clone(),
                    shared: shared.clone(),
                };
                Ok(Box::new(supply) as Box<dyn SupplyDriver>)
            })
        };
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake: Wake = {
            let wakes = Arc::clone(&wakes);
            Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            })
        };
        Rig {
            handle: SupplyHandle::spawn(NAME, info, connector, wake),
            shared,
            wakes,
        }
    }

    fn values(port: &str) -> ConnectionValues {
        ConnectionValues {
            port: port.to_string(),
            numbers: BTreeMap::new(),
        }
    }

    fn state(state: ConnectionState) -> SupplyEvent {
        SupplyEvent::ConnectionStateChanged(state)
    }

    fn notice(text: &str) -> SupplyEvent {
        SupplyEvent::Notice(text.to_string())
    }

    fn updated() -> SupplyEvent {
        SupplyEvent::DataUpdated(Box::new(data()))
    }

    impl Rig {
        fn send(&self, command: SupplyCommand) {
            self.handle.send(command);
        }

        fn write(&self, write: Write) {
            self.send(SupplyCommand::Write(write));
        }

        fn next(&self) -> SupplyEvent {
            next_event(&self.handle)
        }

        /// Connects to `port` and takes the three events of a connect.
        fn connect(&self, port: &str) {
            self.send(SupplyCommand::Connect(values(port)));
            assert_eq!(self.next(), state(ConnectionState::Connecting));
            assert_eq!(self.next(), state(ConnectionState::Connected));
            assert_eq!(self.next(), updated());
        }
    }

    #[test]
    fn connect_reads_fully_then_reports_connected_and_the_data() {
        let rig = rig(&OCP_2);
        rig.send(SupplyCommand::Connect(values(PORT)));
        assert_eq!(rig.next(), state(ConnectionState::Connecting));
        assert_eq!(rig.next(), state(ConnectionState::Connected));
        assert_eq!(rig.next(), updated());
        let calls = [Call::Connect(PORT.into()), Call::Read(Depth::Full)];
        assert_eq!(rig.shared.calls(), calls);
    }

    #[test]
    fn a_connected_worker_polls_fast_every_500_ms() {
        let rig = rig(&OCP_2);
        rig.connect(PORT);
        let connected = Instant::now();
        assert_eq!(rig.next(), updated());
        let waited = connected.elapsed();
        // About 500 ms: the clock started when the test got the data, not when the worker sent it.
        let early = POLL_INTERVAL - Duration::from_millis(100);
        assert!(waited >= early && waited < 3 * POLL_INTERVAL, "{waited:?}");
        let calls = [
            Call::Connect(PORT.into()),
            Call::Read(Depth::Full),
            Call::Read(Depth::Fast),
        ];
        assert_eq!(rig.shared.calls(), calls);
    }

    #[test]
    fn a_write_sends_its_notice_and_reads_back_fast() {
        for (info, ocp) in [
            (&OCP_2, "OCP applied: 2.51 A"),
            (&OCP_3, "OCP applied: 2.510 A"),
        ] {
            let rig = rig(info);
            rig.connect(PORT);
            for (write, text) in [
                (Write::Output(true), "Output set ON"),
                (Write::Set(SupplyField::Ocp, 2.51), ocp),
                // The value the driver reports as written: the fake writes 30 V.
                (
                    Write::Set(SupplyField::Voltage, 40.0),
                    "Voltage setpoint applied: 30.00 V",
                ),
                (Write::Output(false), "Output set OFF"),
            ] {
                rig.write(write);
                assert_eq!(rig.next(), notice(text));
                assert_eq!(rig.next(), updated(), "{text}");
            }
            let calls = rig.shared.calls();
            assert_eq!(
                calls[2..],
                [
                    Call::Write(Write::Output(true)),
                    Call::Read(Depth::Fast),
                    Call::Write(Write::Set(SupplyField::Ocp, 2.51)),
                    Call::Read(Depth::Fast),
                    Call::Write(Write::Set(SupplyField::Voltage, 40.0)),
                    Call::Read(Depth::Fast),
                    Call::Write(Write::Output(false)),
                    Call::Read(Depth::Fast),
                ]
            );
        }
    }

    #[test]
    fn store_recall_buzzer_and_refresh_read_back_fully() {
        let rig = rig(&OCP_2);
        rig.connect(PORT);
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        for (write, text) in [
            (store, "Preset M4 saved: 12.00 V / 2.000 A"),
            // The fake's preset: 9.0 V / 1.0 A.
            (Write::Recall(2), "Preset M3 recalled: 9.00 V / 1.000 A"),
            (Write::Buzzer(false), "Buzzer disabled"),
            (Write::Buzzer(true), "Buzzer enabled"),
        ] {
            rig.write(write);
            assert_eq!(rig.next(), notice(text));
            assert_eq!(rig.next(), updated(), "{text}");
        }
        rig.send(SupplyCommand::Refresh);
        assert_eq!(rig.next(), updated());
        let full = Call::Read(Depth::Full);
        assert_eq!(
            rig.shared.calls(),
            [
                Call::Connect(PORT.into()),
                full.clone(),
                Call::Write(store),
                full.clone(),
                Call::Write(Write::Recall(2)),
                full.clone(),
                Call::Write(Write::Buzzer(false)),
                full.clone(),
                Call::Write(Write::Buzzer(true)),
                full.clone(),
                full,
            ]
        );
    }

    #[test]
    fn a_failed_poll_is_reported_and_the_third_in_a_row_ends_the_connection() {
        let rig = rig(&OCP_2);
        rig.connect(PORT);
        let text = "no answer from the supply";
        let failed = SupplyEvent::PollFailed(text.to_string());
        // Two failed polls keep the connection; the poll that succeeds after them sets the count
        // to zero.
        rig.shared.fail_reads(text, 2);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), updated());
        rig.shared.fail_reads(text, 3);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), state(ConnectionState::Error(text.into())));
        let mut calls = vec![Call::Connect(PORT.into()), Call::Read(Depth::Full)];
        calls.extend(std::iter::repeat_n(Call::Read(Depth::Fast), 6));
        calls.push(Call::Dropped(PORT.into()));
        assert_eq!(rig.shared.calls(), calls);

        // Without a driver: every write and Refresh are refused; Disconnect is reported.
        rig.write(Write::Output(true));
        assert_eq!(rig.next(), notice("Bench PSU is not connected"));
        rig.send(SupplyCommand::Refresh);
        assert_eq!(rig.next(), notice("Bench PSU is not connected"));
        rig.send(SupplyCommand::Disconnect);
        assert_eq!(rig.next(), state(ConnectionState::Disconnected));
        assert_eq!(rig.shared.calls(), calls);
    }

    #[test]
    fn a_connect_sets_the_count_of_failed_polls_to_zero() {
        let rig = rig(&OCP_2);
        rig.connect(PORT);
        let text = "no answer";
        let failed = SupplyEvent::PollFailed(text.to_string());
        rig.shared.fail_reads(text, 2);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), failed);
        // A new connection starts with none failed: two more failed polls keep it.
        rig.connect(PORT);
        rig.shared.fail_reads(text, 2);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.next(), updated());
    }

    #[test]
    fn connect_drops_the_previous_driver_first() {
        let rig = rig(&OCP_2);
        rig.connect("/dev/cu.first");
        rig.connect("/dev/cu.second");
        let mut calls = vec![
            Call::Connect("/dev/cu.first".into()),
            Call::Read(Depth::Full),
            Call::Dropped("/dev/cu.first".into()),
            Call::Connect("/dev/cu.second".into()),
            Call::Read(Depth::Full),
        ];
        assert_eq!(rig.shared.calls(), calls);

        rig.send(SupplyCommand::Disconnect);
        assert_eq!(rig.next(), state(ConnectionState::Disconnected));
        calls.push(Call::Dropped("/dev/cu.second".into()));
        assert_eq!(rig.shared.calls(), calls);
    }

    #[test]
    fn a_failed_connect_or_first_read_is_an_error() {
        let rig = rig(&OCP_2);
        let failed = "Failed to open /dev/cu.gone: No such file or directory";
        rig.shared.fail_connect(failed);
        rig.send(SupplyCommand::Connect(values("/dev/cu.gone")));
        assert_eq!(rig.next(), state(ConnectionState::Connecting));
        assert_eq!(rig.next(), state(ConnectionState::Error(failed.into())));
        rig.write(Write::Output(true));
        assert_eq!(rig.next(), notice("Bench PSU is not connected"));

        // The port opened, but the first read failed: the driver goes.
        rig.shared.fail_read("no answer");
        rig.send(SupplyCommand::Connect(values("/dev/cu.mute")));
        assert_eq!(rig.next(), state(ConnectionState::Connecting));
        assert_eq!(
            rig.next(),
            state(ConnectionState::Error("no answer".into()))
        );
        assert_eq!(
            rig.shared.calls(),
            [
                Call::Connect("/dev/cu.gone".into()),
                Call::Connect("/dev/cu.mute".into()),
                Call::Read(Depth::Full),
                Call::Dropped("/dev/cu.mute".into()),
            ]
        );
    }

    #[test]
    fn a_failed_write_or_readback_is_a_notice() {
        let rig = rig(&OCP_2);
        rig.connect(PORT);
        rig.shared.fail_write("invalid voltage value");
        rig.write(Write::Set(SupplyField::Voltage, 5.0));
        assert_eq!(rig.next(), notice("invalid voltage value"));

        rig.shared.fail_read("no answer");
        rig.write(Write::Output(false));
        assert_eq!(rig.next(), notice("Output set OFF"));
        assert_eq!(rig.next(), notice("Readback failed: no answer"));

        rig.shared.fail_read("lost");
        rig.send(SupplyCommand::Refresh);
        assert_eq!(rig.next(), notice("Refresh failed: lost"));
        // The driver stays.
        rig.send(SupplyCommand::Refresh);
        assert_eq!(rig.next(), updated());
        assert_eq!(
            rig.shared.calls(),
            [
                Call::Connect(PORT.into()),
                Call::Read(Depth::Full),
                Call::Write(Write::Set(SupplyField::Voltage, 5.0)),
                Call::Write(Write::Output(false)),
                Call::Read(Depth::Fast),
                Call::Read(Depth::Full),
                Call::Read(Depth::Full),
            ]
        );
    }

    #[test]
    fn dropping_the_handle_drops_the_driver() {
        let Rig { handle, shared, .. } = rig(&OCP_2);
        handle.send(SupplyCommand::Connect(values(PORT)));
        for _ in 0..3 {
            next_event(&handle);
        }
        // Shutdown, then the join: the driver is gone when the drop returns.
        drop(handle);
        let calls = [
            Call::Connect(PORT.into()),
            Call::Read(Depth::Full),
            Call::Dropped(PORT.into()),
        ];
        assert_eq!(shared.calls(), calls);
    }

    #[test]
    fn every_event_wakes_the_ui() {
        let Rig { handle, wakes, .. } = rig(&OCP_2);
        handle.send(SupplyCommand::Connect(values(PORT)));
        handle.send(SupplyCommand::Write(Write::Output(true)));
        handle.send(SupplyCommand::Disconnect);
        handle.send(SupplyCommand::Refresh);
        // Connecting, Connected, data; notice, data; Disconnected; not connected.
        let events: Vec<SupplyEvent> = (0..7).map(|_| next_event(&handle)).collect();
        assert_eq!(events[6], notice("Bench PSU is not connected"));
        // After the join every wake has happened.
        drop(handle);
        assert_eq!(wakes.load(Ordering::SeqCst), 7);
    }

    fn port(name: &str, port_type: SerialPortType) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.to_string(),
            port_type,
        }
    }

    fn usb(vid: u16, pid: u16) -> SerialPortType {
        SerialPortType::UsbPort(UsbPortInfo {
            vid,
            pid,
            serial_number: None,
            manufacturer: None,
            product: None,
        })
    }

    #[test]
    fn the_scan_sorts_the_ports_and_detects_by_usb_ids() {
        let ports = [
            // macOS lists a USB device twice; the callout device /dev/cu. is the one to open.
            port("/dev/tty.usbmodem14201", usb(0x2E3C, 0x5740)),
            port("/dev/cu.usbserial-1420", usb(0x1A86, 0x7523)),
            port("/dev/cu.usbmodem14201", usb(0x2E3C, 0x5740)),
            port(
                "/dev/cu.Bluetooth-Incoming-Port",
                SerialPortType::BluetoothPort,
            ),
        ];
        let sorted = [
            "/dev/cu.Bluetooth-Incoming-Port",
            "/dev/cu.usbmodem14201",
            "/dev/cu.usbserial-1420",
            "/dev/tty.usbmodem14201",
        ];
        let (names, detected) = scan(&ports, Some((0x2E3C, 0x5740)));
        assert_eq!(names, sorted);
        assert_eq!(detected.as_deref(), Some("/dev/cu.usbmodem14201"));

        let (names, detected) = scan(&ports, None);
        assert_eq!((names, detected), (sorted.map(String::from).to_vec(), None));
        // Without the callout twin, the other one.
        let (_, detected) = scan(&ports[..2], Some((0x2E3C, 0x5740)));
        assert_eq!(detected.as_deref(), Some("/dev/tty.usbmodem14201"));
        assert_eq!(scan(&ports, Some((0x2E3C, 0x0001))).1, None);
        assert_eq!(scan(&[], Some((0x2E3C, 0x5740))), (Vec::new(), None));
    }

    #[test]
    fn the_idle_handle_and_the_probe_reach_no_worker() {
        let idle = SupplyHandle::idle();
        idle.send(SupplyCommand::Connect(values(PORT)));
        assert_eq!(idle.receiver().try_recv(), Err(TryRecvError::Disconnected));

        let (probe, commands, events) = SupplyHandle::probe();
        probe.send(SupplyCommand::Write(Write::Output(true)));
        let sent = SupplyCommand::Write(Write::Output(true));
        assert_eq!(commands.try_recv(), Ok(sent));
        assert_eq!(probe.receiver().try_recv(), Err(TryRecvError::Empty));
        events.send(notice("from the test")).unwrap();
        assert_eq!(probe.receiver().try_recv(), Ok(notice("from the test")));
        // No thread to join: the drops return at once.
        drop(probe);
        drop(idle);
    }
}
