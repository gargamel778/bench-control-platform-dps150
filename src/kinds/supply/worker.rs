//! The one worker of every supply: a thread that owns the supply's driver,
//! carries out the app's commands, polls while connected, runs a sequence
//! (`sequence.rs`) and reports back. Every event wakes the UI through the
//! `Wake` callback.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serialport::{SerialPortInfo, SerialPortType};

use super::sequence::{Advance, Program, Progress, Run, RunCommand, RunEnd, Step, Swept};
use super::{
    ConnectionValues, Depth, Limits, SettingKind, SupplyData, SupplyDriver, SupplyError,
    SupplyField, SupplyInfo, Write, Written, recall_order,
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
    /// Starts, pauses, resumes, stops or steps a sequence.
    Run(RunCommand),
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
    /// Where the sequence stands: at its start, after each step, at Pause and Resume and at its
    /// end.
    Run(Progress),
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
        Self::spawn_polling(name, info, connect, wake, POLL_INTERVAL)
    }

    /// As `spawn`, polling every `poll_interval`: the tests poll faster, or hardly at all.
    pub(crate) fn spawn_polling(
        name: &'static str,
        info: &'static SupplyInfo,
        connect: Connector,
        wake: Wake,
        poll_interval: Duration,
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
                poll_interval,
                last: None,
                sequence: None,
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

/// A sequence on its way and what the worker saw of the output during it.
struct Sequence {
    run: Run,
    /// A read reported the output on since the sequence started.
    output_seen_on: bool,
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
    /// `POLL_INTERVAL`, but in tests.
    poll_interval: Duration,
    /// What the supply reported last in this connection: the limits, the current setpoint, the
    /// output and the trips a sequence goes by.
    last: Option<SupplyData>,
    /// While a sequence runs, pauses or waits for Next; only while connected.
    sequence: Option<Sequence>,
}

impl Worker {
    fn run(mut self, commands: &Receiver<SupplyCommand>) {
        let mut poll_due = Instant::now() + self.poll_interval;
        loop {
            // While connected, a command, the poll due `poll_interval` after the last command or
            // poll, or the next step of a sequence ends the wait, whichever comes first.
            let command = if self.driver.is_some() {
                let step_due = self
                    .sequence
                    .as_ref()
                    .and_then(|sequence| sequence.run.due());
                let deadline = step_due.map_or(poll_due, |due| due.min(poll_due));
                match commands.recv_deadline(deadline) {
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
                Some(command) => {
                    self.handle(command);
                    poll_due = Instant::now() + self.poll_interval;
                }
                None => {
                    // A step goes first, as it is due to the moment; the poll keeps its own time,
                    // so polls go on while a sequence runs.
                    self.step_if_due(Instant::now());
                    if self.driver.is_some() && Instant::now() >= poll_due {
                        self.poll();
                        poll_due = Instant::now() + self.poll_interval;
                    }
                }
            }
        }
        // Returning drops the driver, which ends the connection.
    }

    /// A poll that succeeds sets the count of failed polls to zero; a failed one is reported and
    /// the connection stays, so that a single late or garbled reply does not take the supply out
    /// of reach. The `FAILED_POLLS`-th in a row ends the connection with its error instead. The
    /// driver drops what is left of a failed exchange before its next request. A poll whose read
    /// repeats the one before (`SupplyDriver::repeats`) reports nothing: it has nothing new.
    fn poll(&mut self) {
        let Some(driver) = self.driver.as_mut() else {
            return;
        };
        match driver.read(Depth::Fast) {
            Ok(data) => {
                let repeated = driver.repeats();
                self.failed_polls = 0;
                if !repeated {
                    self.take(data);
                }
            }
            Err(error) => {
                self.failed_polls += 1;
                if self.failed_polls < FAILED_POLLS {
                    self.out.send(SupplyEvent::PollFailed(error.to_string()));
                } else {
                    self.end_sequence(RunEnd::ConnectionLost);
                    self.drop_driver();
                    self.out.state(ConnectionState::Error(error.to_string()));
                }
            }
        }
    }

    /// Ends the connection: the driver goes, and what it reported with it.
    fn drop_driver(&mut self) {
        self.driver = None;
        self.last = None;
    }

    /// Reports `data`, keeps it for a sequence and ends the sequence on what it shows: a trip, or
    /// the output off after a read during the sequence reported it on.
    fn take(&mut self, data: SupplyData) {
        self.out.data(data.clone());
        let end = match self.sequence.as_mut() {
            None => None,
            Some(_) if !data.trips.is_empty() => Some(RunEnd::Tripped(data.trips.join(" | "))),
            Some(sequence) if data.output_on => {
                sequence.output_seen_on = true;
                None
            }
            Some(sequence) => sequence.output_seen_on.then_some(RunEnd::OutputWentOff),
        };
        self.last = Some(data);
        if let Some(end) = end {
            self.end_sequence(end);
        }
    }

    fn handle(&mut self, command: SupplyCommand) {
        match command {
            SupplyCommand::RefreshPorts => {
                let ports = SerialTransport::list_ports().unwrap_or_default();
                let (ports, detected) = scan(&ports, self.info.usb_ids);
                self.out.send(SupplyEvent::PortsUpdated { ports, detected });
            }
            SupplyCommand::Connect(values) => {
                self.end_sequence(RunEnd::Disconnected);
                self.connect(&values);
            }
            SupplyCommand::Disconnect => {
                self.end_sequence(RunEnd::Disconnected);
                self.drop_driver();
                self.out.state(ConnectionState::Disconnected);
            }
            SupplyCommand::Refresh => match self.driver.as_mut() {
                Some(driver) => match driver.read(Depth::Full) {
                    Ok(data) => self.take(data),
                    Err(error) => self.out.notice(format!("Refresh failed: {error}")),
                },
                None => self.not_connected(),
            },
            SupplyCommand::Write(write) => self.write(write),
            SupplyCommand::Run(command) => self.sequence_command(command),
            SupplyCommand::Shutdown => {}
        }
    }

    /// The previous driver goes first, so that its port is closed before it opens again.
    fn connect(&mut self, values: &ConnectionValues) {
        self.drop_driver();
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
                self.take(data);
            }
            Err(error) => self.out.state(ConnectionState::Error(error.to_string())),
        }
    }

    /// The write, its notice, and the read-back: full after what only a full read shows
    /// (presets, buzzer), fast after an output, a value or a setting. While a sequence holds the
    /// setpoints, a write of the voltage or the current and a recall are refused with a notice;
    /// switching the output off ends the sequence first.
    fn write(&mut self, write: Write) {
        if self.driver.is_none() {
            self.not_connected();
            return;
        }
        if self.sequence.is_some() {
            match write {
                Write::Set(SupplyField::Voltage | SupplyField::Current, _) | Write::Recall(_) => {
                    self.out.notice(SEQUENCE_HOLDS.to_string());
                    return;
                }
                Write::Output(false) => self.end_sequence(RunEnd::OutputSwitchedOff),
                Write::Output(true)
                | Write::Set(..)
                | Write::Store { .. }
                | Write::Buzzer(_)
                | Write::Setting { .. } => {}
            }
        }
        let Some(driver) = self.driver.as_mut() else {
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
            Write::Output(_) | Write::Set(..) | Write::Setting { .. } => Depth::Fast,
        };
        match driver.read(depth) {
            Ok(data) => self.take(data),
            Err(error) => self.out.notice(format!("Readback failed: {error}")),
        }
    }

    fn not_connected(&self) {
        self.out.notice(format!("{} is not connected", self.name));
    }

    fn sequence_command(&mut self, command: RunCommand) {
        let now = Instant::now();
        match command {
            RunCommand::Start(program) => self.start_sequence(program, now),
            RunCommand::Pause => {
                if let Some(sequence) = self.sequence.as_mut()
                    && sequence.run.pause(now)
                {
                    self.out.notice("Sequence paused".to_string());
                    self.report(now);
                }
            }
            RunCommand::Resume => {
                if let Some(sequence) = self.sequence.as_mut()
                    && sequence.run.resume(now)
                {
                    self.out.notice("Sequence resumed".to_string());
                    self.report(now);
                }
            }
            RunCommand::Stop => self.end_sequence(RunEnd::Stopped),
            RunCommand::Next => {
                let next = self.sequence.as_mut();
                if let Some(advance) = next.and_then(|sequence| sequence.run.next(now)) {
                    self.advance(advance, now);
                }
            }
        }
    }

    /// Starts `program`, kept to the limits the supply reported last, with its first step at
    /// once. Refused with a notice while not connected, while a sequence is on its way, while the
    /// supply reports a trip and for a program that cannot run.
    fn start_sequence(&mut self, program: Program, now: Instant) {
        let tripped = self.last.as_ref().filter(|data| !data.trips.is_empty());
        let refused = if self.driver.is_none() {
            Some(format!("{} is not connected", self.name))
        } else if self.sequence.is_some() {
            Some("a sequence is on its way: stop it first".to_string())
        } else if let Some(data) = tripped {
            let trips = data.trips.join(" | ");
            Some(format!("clear the protection trip {trips} first"))
        } else {
            program.problem()
        };
        if let Some(why) = refused {
            self.out.notice(format!("Sequence not started: {why}"));
            return;
        }
        let program = program.clamped(self.limits());
        self.out.notice(started(&program));
        let (run, first) = Run::start(program, now);
        let output_seen_on = self.last.as_ref().is_some_and(|data| data.output_on);
        self.sequence = Some(Sequence {
            run,
            output_seen_on,
        });
        self.write_step(first, now);
    }

    /// The next step, if it is due at `now`.
    fn step_if_due(&mut self, now: Instant) {
        let sequence = self.sequence.as_mut();
        if let Some(advance) = sequence.and_then(|sequence| sequence.run.tick(now)) {
            self.advance(advance, now);
        }
    }

    fn advance(&mut self, advance: Advance, now: Instant) {
        match advance {
            Advance::Step(step) => self.write_step(step, now),
            Advance::Done => self.end_sequence(RunEnd::Finished),
        }
    }

    /// Writes the current and the voltage of `step`, kept to the limits the supply reported last,
    /// in the order of a recall (`recall_order`), so that the new voltage never comes out under
    /// the old, higher current limit; then reports the progress and reads back. A failed write
    /// ends the sequence and says what the supply holds. Never the output.
    fn write_step(&mut self, step: Step, now: Instant) {
        let limits = self.limits();
        let present = self
            .last
            .as_ref()
            .map(|data| data.value(SupplyField::Current));
        let Some(driver) = self.driver.as_mut().filter(|_| self.sequence.is_some()) else {
            return;
        };
        let (voltage, current) = step.setpoints(limits);
        let mut written = (voltage, current);
        let order = recall_order(current, present.unwrap_or(current));
        let mut failed = None;
        for (index, field) in order.into_iter().enumerate() {
            let value = match field {
                SupplyField::Voltage => voltage,
                _ => current,
            };
            match driver.write(Write::Set(field, value)) {
                Ok(Written::Value(value)) if field == SupplyField::Voltage => written.0 = value,
                Ok(Written::Value(value)) => written.1 = value,
                Ok(Written::Done | Written::Preset { .. }) => {}
                Err(error) => {
                    failed = Some(step_failed(field, value, index == 1, &error));
                    break;
                }
            }
        }
        if let Some(text) = failed {
            self.end_sequence(RunEnd::Failed(text));
            return;
        }
        if let Some(sequence) = self.sequence.as_mut() {
            sequence.run.wrote(written.0, written.1);
        }
        self.report(now);
        let Some(driver) = self.driver.as_mut() else {
            return;
        };
        match driver.read(Depth::Fast) {
            Ok(data) => self.take(data),
            Err(error) => self.out.notice(format!("Readback failed: {error}")),
        }
    }

    /// Reports where the sequence stands at `now`.
    fn report(&self, now: Instant) {
        if let Some(sequence) = &self.sequence {
            let progress = sequence.run.progress(now, None);
            self.out.send(SupplyEvent::Run(progress));
        }
    }

    /// Ends the sequence, if one is on its way, and reports why; the setpoints stay as its last
    /// step wrote them.
    fn end_sequence(&mut self, end: RunEnd) {
        if let Some(sequence) = self.sequence.take() {
            let progress = sequence.run.progress(Instant::now(), Some(end));
            self.out.send(SupplyEvent::Run(progress));
        }
    }

    /// What the supply accepts now: what it reported last, else the driver's limits.
    fn limits(&self) -> Limits {
        self.last
            .as_ref()
            .map_or(self.info.limits, |data| data.limits)
    }
}

/// The notice of a write of the voltage or the current, or of a recall, while a sequence holds
/// the setpoints.
pub const SEQUENCE_HOLDS: &str = "A sequence holds the voltage and current: stop it first";

/// The notice of a sequence that starts: what it runs.
fn started(program: &Program) -> String {
    match program {
        Program::List(list) => {
            let (first, last, cycles) = (list.first, list.last, list.cycles);
            let cycles = if cycles == 1 {
                "1 cycle".to_string()
            } else {
                format!("{cycles} cycles")
            };
            let manual = if list.manual {
                ", one step per Next"
            } else {
                ""
            };
            format!("Sequence started: steps {first} to {last}, {cycles}{manual}")
        }
        Program::Sweep(sweep) => {
            let steps = sweep.steps();
            let (start, stop, by, fixed) = (sweep.start, sweep.stop, sweep.step, sweep.fixed);
            match sweep.swept {
                Swept::Voltage => format!(
                    "Voltage sweep started: {start:.2} V to {stop:.2} V by {by:.2} V at \
                     {fixed:.3} A, {steps} steps"
                ),
                Swept::Current => format!(
                    "Current sweep started: {start:.3} A to {stop:.3} A by {by:.3} A at \
                     {fixed:.2} V, {steps} steps"
                ),
            }
        }
    }
}

/// The error of a step's write of `field` at `value` that failed with `error`; `second`: the
/// other setpoint went out before it, so the supply holds that one and not this.
fn step_failed(field: SupplyField, value: f64, second: bool, error: &SupplyError) -> String {
    let other = match field {
        SupplyField::Voltage => SupplyField::Current,
        _ => SupplyField::Voltage,
    };
    let value = match field {
        SupplyField::Voltage => format!("{value:.2} V"),
        _ => format!("{value:.3} A"),
    };
    let held = if second {
        format!(" after the {} went out", other.label())
    } else {
        String::new()
    };
    format!(
        "the {} {value} was not written{held}: {error}",
        field.label()
    )
}

/// The notice of a write that `written` reports: a value with the decimals of its field or its
/// setting.
fn notice(info: &SupplyInfo, write: Write, written: Written) -> String {
    let on_off = |on: bool| if on { "ON" } else { "OFF" };
    let value = |asked: f64| match written {
        Written::Value(value) => value,
        Written::Done | Written::Preset { .. } => asked,
    };
    match write {
        Write::Output(on) => format!("Output set {}", on_off(on)),
        Write::Set(field, asked) => {
            let value = value(asked);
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
        Write::Setting {
            index,
            value: asked,
        } => {
            let value = value(asked);
            let Some(setting) = info.settings.get(index) else {
                return format!("Setting {index} applied: {value}");
            };
            let label = setting.label;
            match setting.kind {
                SettingKind::Number {
                    unit: "", decimals, ..
                } => {
                    format!("{label} applied: {value:.decimals$}")
                }
                SettingKind::Number { unit, decimals, .. } => {
                    format!("{label} applied: {value:.decimals$} {unit}")
                }
                SettingKind::Level { .. } => format!("{label} applied: {value:.0}"),
                SettingKind::Toggle => {
                    let state = if value != 0.0 { "enabled" } else { "disabled" };
                    format!("{label} {state}")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use crossbeam_channel::TryRecvError;
    use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

    use super::{
        Connector, POLL_INTERVAL, SEQUENCE_HOLDS, SupplyCommand, SupplyEvent, SupplyHandle,
        next_event, scan,
    };
    use crate::core::types::{ConnectionState, Wake};
    use crate::kinds::supply::sequence::{
        List, Program, Progress, RunCommand, RunEnd, RunState, Step, Sweep, Swept,
    };
    use crate::kinds::supply::{
        ConnectionValues, Depth, FieldFormat, Limits, SettingKind, SettingSpec, SupplyData,
        SupplyDriver, SupplyError, SupplyField, SupplyInfo, Write, Written,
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
            ovp: None,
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
        settings: &[],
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

    /// The same with a setting of each kind: a number in degree C, one without a unit, a level and
    /// a toggle.
    static SETTINGS: SupplyInfo = SupplyInfo {
        settings: &[
            SettingSpec {
                key: "limit",
                label: "Limit",
                kind: SettingKind::Number {
                    unit: "\u{00B0}C",
                    decimals: 0,
                    step: 1.0,
                    min: 40.0,
                    max: 110.0,
                },
            },
            SettingSpec {
                key: "ratio",
                label: "Ratio",
                kind: SettingKind::Number {
                    unit: "",
                    decimals: 2,
                    step: 0.1,
                    min: 0.0,
                    max: 2.0,
                },
            },
            SettingSpec {
                key: "level",
                label: "Level",
                kind: SettingKind::Level { max: 10 },
            },
            SettingSpec {
                key: "switch",
                label: "Switch",
                kind: SettingKind::Toggle,
            },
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

    /// The log and the faults, shared by the test, the connector and every fake it hands out;
    /// what the fake reports in place of `data()`, once a test changed it.
    #[derive(Clone, Default)]
    struct Shared {
        calls: Arc<Mutex<Vec<Call>>>,
        faults: Arc<Mutex<Faults>>,
        reported: Arc<Mutex<Option<SupplyData>>>,
        /// What `SupplyDriver::repeats` of every fake says.
        repeats: Arc<AtomicBool>,
    }

    impl Shared {
        fn push(&self, call: Call) {
            self.calls.lock().unwrap().push(call);
        }

        /// What the next read reports: `data()` with what the test changed.
        fn reported(&self) -> SupplyData {
            self.reported.lock().unwrap().clone().unwrap_or_else(data)
        }

        /// Changes what every read from now on reports.
        fn report(&self, change: impl FnOnce(&mut SupplyData)) {
            let mut reported = self.reported();
            change(&mut reported);
            *self.reported.lock().unwrap() = Some(reported);
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }

        /// The fast reads so far: the polls, a write's read-back and a step's.
        fn fast_reads(&self) -> usize {
            let calls = self.calls.lock().unwrap();
            calls
                .iter()
                .filter(|call| **call == Call::Read(Depth::Fast))
                .count()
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
                None => Ok(self.shared.reported()),
            }
        }

        fn repeats(&self) -> bool {
            self.shared.repeats.load(Ordering::SeqCst)
        }

        fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
            self.shared.push(Call::Write(write));
            if let Some(text) = self.shared.take_fault(|faults| &mut faults.write) {
                return Err(SupplyError(text));
            }
            Ok(match write {
                // Above 30 the fake writes 30, as a driver clamps to its limit; a setting above
                // 100 it writes as 100.
                Write::Set(_, value) => Written::Value(value.min(30.0)),
                Write::Setting { value, .. } => Written::Value(value.min(100.0)),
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
            settings: Vec::new(),
        }
    }

    /// A worker over the fake, the shared log and a count of its wakes.
    struct Rig {
        handle: SupplyHandle,
        shared: Shared,
        wakes: Arc<AtomicUsize>,
    }

    fn rig(info: &'static SupplyInfo) -> Rig {
        rig_polling(info, POLL_INTERVAL)
    }

    /// A rig whose worker polls every `poll_interval`: fast polls stand for the clock a test
    /// waits on, an hour keeps polls out of a test.
    fn rig_polling(info: &'static SupplyInfo, poll_interval: Duration) -> Rig {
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
            handle: SupplyHandle::spawn_polling(NAME, info, connector, wake, poll_interval),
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
    fn a_setting_sends_its_notice_and_reads_back_fast() {
        let rig = rig(&SETTINGS);
        rig.connect(PORT);
        let setting = |index, value| Write::Setting { index, value };
        for (write, text) in [
            (setting(0, 85.0), "Limit applied: 85 \u{00B0}C"),
            // The value the driver reports as written: the fake writes 100.
            (setting(0, 110.0), "Limit applied: 100 \u{00B0}C"),
            (setting(1, 0.5), "Ratio applied: 0.50"),
            (setting(2, 7.0), "Level applied: 7"),
            (setting(3, 1.0), "Switch enabled"),
            (setting(3, 0.0), "Switch disabled"),
            // An index the info lacks still gets a notice from what the driver wrote.
            (setting(9, 3.0), "Setting 9 applied: 3"),
        ] {
            rig.write(write);
            assert_eq!(rig.next(), notice(text));
            assert_eq!(rig.next(), updated(), "{text}");
        }
        let calls = rig.shared.calls();
        let writes = calls[2..].chunks(2);
        assert_eq!(writes.len(), 7);
        for pair in writes {
            assert!(
                matches!(pair[0], Call::Write(Write::Setting { .. })),
                "{pair:?}"
            );
            assert_eq!(pair[1], Call::Read(Depth::Fast), "{pair:?}");
        }

        // A setting the driver refuses: its error is the notice, and nothing is read back.
        rig.shared.fail_write("Bench PSU has no settings");
        rig.write(setting(0, 50.0));
        assert_eq!(rig.next(), notice("Bench PSU has no settings"));
        rig.send(SupplyCommand::Refresh);
        assert_eq!(rig.next(), updated());
        let last = rig.shared.calls().split_off(16);
        assert_eq!(
            last,
            [Call::Write(setting(0, 50.0)), Call::Read(Depth::Full)]
        );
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

    /// A poll whose read repeats the one before (`SupplyDriver::repeats`) reports nothing; the
    /// read-back of a write is no poll and reports what it read. A poll with news reports again.
    #[test]
    fn a_poll_that_repeats_the_read_before_reports_nothing() {
        let rig = rig_polling(&OCP_2, FAST_POLLS);
        rig.shared.repeats.store(true, Ordering::SeqCst);
        rig.connect(PORT);
        let polled = rig.shared.fast_reads();
        let deadline = Instant::now() + Duration::from_secs(5);
        while rig.shared.fast_reads() < polled + 3 {
            assert!(Instant::now() < deadline, "the worker stopped polling");
            std::thread::sleep(FAST_POLLS);
        }
        let receiver = rig.handle.receiver();
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
        rig.write(Write::Output(false));
        assert_eq!(rig.next(), notice("Output set OFF"));
        assert_eq!(rig.next(), updated());
        rig.shared.repeats.store(false, Ordering::SeqCst);
        assert_eq!(rig.next(), updated());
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

    // Sequences. The fake reports a current setpoint of 2 A (`data()`): a step below it writes
    // the current first, one above it the voltage first (`recall_order`).

    /// A poll interval that keeps polls out of a test.
    const NO_POLLS: Duration = Duration::from_secs(3600);
    /// Polls that stand for the clock a test waits on.
    const FAST_POLLS: Duration = Duration::from_millis(20);

    fn step(voltage: f64, current: f64, dwell_s: f64) -> Step {
        Step {
            voltage,
            current,
            dwell_s,
        }
    }

    /// Every step of `steps`, `cycles` times.
    fn list(steps: &[Step], cycles: u32, manual: bool) -> Program {
        Program::List(List {
            steps: steps.to_vec(),
            cycles,
            first: 1,
            last: steps.len(),
            manual,
        })
    }

    fn start(program: Program) -> SupplyCommand {
        SupplyCommand::Run(RunCommand::Start(program))
    }

    fn run(command: RunCommand) -> SupplyCommand {
        SupplyCommand::Run(command)
    }

    /// The writes of `calls`, in order.
    fn writes(calls: &[Call]) -> Vec<Write> {
        let writes = calls.iter().filter_map(|call| match call {
            Call::Write(write) => Some(*write),
            _ => None,
        });
        writes.collect()
    }

    /// The writes of one step: the current first below 2 A, else the voltage first.
    fn step_writes(voltage: f64, current: f64) -> [Write; 2] {
        let (set_voltage, set_current) = (
            Write::Set(SupplyField::Voltage, voltage),
            Write::Set(SupplyField::Current, current),
        );
        if current < 2.0 {
            [set_current, set_voltage]
        } else {
            [set_voltage, set_current]
        }
    }

    impl Rig {
        /// The next event that is not a poll's data.
        fn next_but_polls(&self) -> SupplyEvent {
            loop {
                match self.next() {
                    SupplyEvent::DataUpdated(_) => {}
                    event => return event,
                }
            }
        }

        /// The next report of the sequence; a poll's data before it is skipped.
        fn progress(&self) -> Progress {
            match self.next_but_polls() {
                SupplyEvent::Run(progress) => progress,
                event => panic!("{event:?} where a report of the sequence was due"),
            }
        }

        /// The end of the sequence, after a poll's data at most.
        fn ended(&self) -> RunEnd {
            match self.progress().state {
                RunState::Ended(end) => end,
                state => panic!("{state:?} where the sequence was to end"),
            }
        }

        /// Starts a list of two steps of 10 s, and takes its notice, its first report and the
        /// data read back.
        fn running(&self) {
            let steps = [step(5.0, 1.0, 10.0), step(6.0, 1.0, 10.0)];
            self.send(start(list(&steps, 1, false)));
            let started = "Sequence started: steps 1 to 2, 1 cycle";
            assert_eq!(self.next_but_polls(), notice(started));
            assert_eq!(self.progress().state, RunState::Running);
            assert!(matches!(self.next(), SupplyEvent::DataUpdated(_)));
        }
    }

    #[test]
    fn a_list_writes_current_and_voltage_in_the_safe_order_each_cycle_and_never_the_output() {
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        let steps = [step(5.0, 1.0, 0.1), step(9.0, 3.0, 0.1)];
        let started = Instant::now();
        rig.send(start(list(&steps, 2, false)));
        let text = "Sequence started: steps 1 to 2, 2 cycles";
        assert_eq!(rig.next(), notice(text));
        for (number, cycle) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
            let progress = rig.progress();
            let what = format!("step {number} of cycle {cycle}");
            assert_eq!(progress.state, RunState::Running, "{what}");
            let at = (progress.step, progress.first, progress.last);
            assert_eq!(at, (number, 1, 2), "{what}");
            assert_eq!((progress.cycle, progress.cycles), (cycle, 2), "{what}");
            let step = steps[number - 1];
            let setpoints = (progress.voltage, progress.current);
            assert_eq!(setpoints, (step.voltage, step.current), "{what}");
            let left = progress.left.unwrap();
            assert!(left <= Duration::from_millis(100), "{what}: {left:?}");
            assert_eq!(rig.next(), updated(), "{what}");
        }
        assert_eq!(rig.ended(), RunEnd::Finished);
        // Three dwells of 0.1 s came between the first step and the last; the bound has room.
        let took = started.elapsed();
        assert!(
            took >= Duration::from_millis(300) && took < Duration::from_secs(4),
            "{took:?}"
        );
        let mut expected = vec![Call::Connect(PORT.into()), Call::Read(Depth::Full)];
        for _ in 0..2 {
            for step in steps {
                let pair = step_writes(step.voltage, step.current);
                expected.extend(pair.map(Call::Write));
                expected.push(Call::Read(Depth::Fast));
            }
        }
        assert_eq!(rig.shared.calls(), expected);
    }

    #[test]
    fn a_sweep_steps_to_its_stop_kept_to_the_limits() {
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        // The limit is 30 V: the sweep stops there, a last step closer than 5 V.
        let sweep = Sweep {
            swept: Swept::Voltage,
            fixed: 1.0,
            start: 18.0,
            stop: 45.0,
            step: 5.0,
            dwell_s: 0.1,
        };
        rig.send(start(Program::Sweep(sweep)));
        let text = "Voltage sweep started: 18.00 V to 30.00 V by 5.00 V at 1.000 A, 4 steps";
        assert_eq!(rig.next(), notice(text));
        for (number, voltage) in [(1, 18.0), (2, 23.0), (3, 28.0), (4, 30.0)] {
            let progress = rig.progress();
            assert_eq!(progress.swept, Some(Swept::Voltage));
            assert_eq!((progress.step, progress.last), (number, 4));
            assert_eq!((progress.voltage, progress.current), (voltage, 1.0));
            assert_eq!(rig.next(), updated());
        }
        assert_eq!(rig.ended(), RunEnd::Finished);
        let expected: Vec<Write> = [18.0, 23.0, 28.0, 30.0]
            .into_iter()
            .flat_map(|voltage| step_writes(voltage, 1.0))
            .collect();
        assert_eq!(writes(&rig.shared.calls()), expected);

        // A current sweep down, at a fixed voltage.
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        let sweep = Sweep {
            swept: Swept::Current,
            fixed: 12.0,
            start: 3.0,
            stop: 1.0,
            step: 1.0,
            dwell_s: 0.1,
        };
        rig.send(start(Program::Sweep(sweep)));
        let text = "Current sweep started: 3.000 A to 1.000 A by 1.000 A at 12.00 V, 3 steps";
        assert_eq!(rig.next(), notice(text));
        for current in [3.0, 2.0, 1.0] {
            assert_eq!(rig.progress().current, current);
            assert_eq!(rig.next(), updated());
        }
        assert_eq!(rig.ended(), RunEnd::Finished);
        let expected: Vec<Write> = [3.0, 2.0, 1.0]
            .into_iter()
            .flat_map(|current| step_writes(12.0, current))
            .collect();
        assert_eq!(writes(&rig.shared.calls()), expected);
    }

    #[test]
    fn a_step_is_kept_to_the_limits_the_supply_reports_at_its_time() {
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        let steps = [step(10.0, 3.0, 1.0), step(24.0, 3.0, 1.0)];
        rig.send(start(list(&steps, 1, true)));
        let text = "Sequence started: steps 1 to 2, 1 cycle, one step per Next";
        assert_eq!(rig.next(), notice(text));
        let first = rig.progress();
        assert_eq!(
            (first.state, first.step, first.left),
            (RunState::Waiting, 1, None)
        );
        assert_eq!(rig.next(), updated());
        // The supply takes less from now on, as one whose limit follows its input voltage.
        rig.shared.report(|data| data.limits.voltage = 19.96);
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.send(run(RunCommand::Next));
        let second = rig.progress();
        assert_eq!((second.step, second.voltage), (2, 19.96));
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.send(run(RunCommand::Next));
        assert_eq!(rig.ended(), RunEnd::Finished);
        let expected = [step_writes(10.0, 3.0), step_writes(19.96, 3.0)].concat();
        assert_eq!(writes(&rig.shared.calls()), expected);
    }

    #[test]
    fn pause_holds_the_step_while_polls_go_on_and_resume_continues_it() {
        let rig = rig_polling(&OCP_2, FAST_POLLS);
        rig.connect(PORT);
        let steps = [step(5.0, 1.0, 1.0), step(6.0, 1.0, 0.1)];
        let started = Instant::now();
        rig.send(start(list(&steps, 1, false)));
        let text = "Sequence started: steps 1 to 2, 1 cycle";
        assert_eq!(rig.next_but_polls(), notice(text));
        assert_eq!(rig.progress().step, 1);
        rig.send(run(RunCommand::Pause));
        assert_eq!(rig.next_but_polls(), notice("Sequence paused"));
        let paused = rig.progress();
        let left = paused.left.unwrap();
        assert_eq!((paused.state, paused.step), (RunState::Paused, 1));
        assert!(left <= Duration::from_secs(1), "{left:?}");
        // Longer than what was left of the dwell: the polls go on, no step comes.
        let pause = Instant::now();
        let mut polls = 0;
        while pause.elapsed() < Duration::from_millis(1200) {
            match rig.next() {
                SupplyEvent::DataUpdated(_) => polls += 1,
                event => panic!("{event:?} while paused"),
            }
        }
        assert!(polls >= 3, "{polls} polls in 1.2 s");
        assert_eq!(writes(&rig.shared.calls()), step_writes(5.0, 1.0));
        rig.send(run(RunCommand::Resume));
        assert_eq!(rig.next_but_polls(), notice("Sequence resumed"));
        let resumed = rig.progress();
        assert_eq!((resumed.state, resumed.step), (RunState::Running, 1));
        assert_eq!(rig.progress().step, 2);
        // The first step held its dwell of 1 s and the pause besides.
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(2200), "{took:?}");
        assert_eq!(rig.ended(), RunEnd::Finished);
        let expected = [step_writes(5.0, 1.0), step_writes(6.0, 1.0)].concat();
        assert_eq!(writes(&rig.shared.calls()), expected);
    }

    #[test]
    fn a_manual_list_steps_on_next_only() {
        let rig = rig_polling(&OCP_2, FAST_POLLS);
        rig.connect(PORT);
        let steps = [step(5.0, 1.0, 0.1), step(6.0, 1.0, 0.1)];
        rig.send(start(list(&steps, 2, true)));
        let text = "Sequence started: steps 1 to 2, 2 cycles, one step per Next";
        assert_eq!(rig.next_but_polls(), notice(text));
        assert_eq!(rig.progress().state, RunState::Waiting);
        // Pause does nothing to it, and its dwell passes many times over without a step.
        rig.send(run(RunCommand::Pause));
        let waiting = Instant::now();
        while waiting.elapsed() < Duration::from_millis(500) {
            match rig.next() {
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{event:?} while waiting for Next"),
            }
        }
        for (number, cycle) in [(2, 1), (1, 2), (2, 2)] {
            rig.send(run(RunCommand::Next));
            let progress = rig.progress();
            let at = (progress.state, progress.step, progress.cycle);
            assert_eq!(at, (RunState::Waiting, number, cycle));
        }
        rig.send(run(RunCommand::Next));
        assert_eq!(rig.ended(), RunEnd::Finished);
        let pairs = [(5.0, 1.0), (6.0, 1.0), (5.0, 1.0), (6.0, 1.0)];
        let expected: Vec<Write> = pairs
            .into_iter()
            .flat_map(|(voltage, current)| step_writes(voltage, current))
            .collect();
        assert_eq!(writes(&rig.shared.calls()), expected);
    }

    #[test]
    fn a_sequence_ends_on_stop_disconnect_connect_a_trip_and_the_output_switched_off() {
        // Stop.
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        rig.running();
        rig.send(run(RunCommand::Stop));
        assert_eq!(rig.ended(), RunEnd::Stopped);
        // The setpoints stay as the step wrote them, and nothing more goes out.
        assert_eq!(writes(&rig.shared.calls()), step_writes(5.0, 1.0));

        // Disconnect, and a new Connect.
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        rig.running();
        rig.send(SupplyCommand::Disconnect);
        assert_eq!(rig.ended(), RunEnd::Disconnected);
        assert_eq!(rig.next(), state(ConnectionState::Disconnected));
        rig.connect(PORT);
        rig.running();
        rig.send(SupplyCommand::Connect(values(PORT)));
        assert_eq!(rig.ended(), RunEnd::Disconnected);
        assert_eq!(rig.next(), state(ConnectionState::Connecting));
        assert_eq!(rig.next(), state(ConnectionState::Connected));
        assert_eq!(rig.next(), updated());
        let calls = rig.shared.calls();
        let reconnected = [
            Call::Dropped(PORT.into()),
            Call::Connect(PORT.into()),
            Call::Read(Depth::Full),
        ];
        assert!(calls.ends_with(&reconnected), "{calls:?}");

        // A trip the supply reports.
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        rig.running();
        rig.shared
            .report(|data| data.trips = vec!["OVP".to_string()]);
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        assert_eq!(rig.ended(), RunEnd::Tripped("OVP".to_string()));

        // The output switched off through the worker: the switch or "All outputs off".
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        rig.running();
        rig.write(Write::Output(false));
        assert_eq!(rig.ended(), RunEnd::OutputSwitchedOff);
        assert_eq!(rig.next(), notice("Output set OFF"));
        assert_eq!(rig.next(), updated());
        let mut expected = step_writes(5.0, 1.0).to_vec();
        expected.push(Write::Output(false));
        assert_eq!(writes(&rig.shared.calls()), expected);
    }

    #[test]
    fn a_sequence_ends_when_the_supply_reports_its_output_off_after_it_was_on() {
        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.shared.report(|data| data.output_on = false);
        rig.send(SupplyCommand::Connect(values(PORT)));
        for _ in 0..3 {
            rig.next();
        }
        // Started with the output off: it sets the values, and an output still off ends nothing.
        rig.running();
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.shared.report(|data| data.output_on = true);
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.shared.report(|data| data.output_on = false);
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        assert_eq!(rig.ended(), RunEnd::OutputWentOff);
        assert_eq!(writes(&rig.shared.calls()), step_writes(5.0, 1.0));
    }

    #[test]
    fn a_sequence_ends_when_the_connection_ends_or_a_step_is_not_written() {
        let rig = rig_polling(&OCP_2, FAST_POLLS);
        rig.connect(PORT);
        rig.running();
        let text = "no answer from the supply";
        rig.shared.fail_reads(text, 3);
        let failed = SupplyEvent::PollFailed(text.to_string());
        assert_eq!(rig.next_but_polls(), failed);
        assert_eq!(rig.next(), failed);
        assert_eq!(rig.ended(), RunEnd::ConnectionLost);
        assert_eq!(rig.next(), state(ConnectionState::Error(text.into())));

        let rig = rig_polling(&OCP_2, NO_POLLS);
        rig.connect(PORT);
        rig.shared.fail_write("no answer");
        let steps = [step(5.0, 1.0, 10.0)];
        rig.send(start(list(&steps, 1, false)));
        let text = "Sequence started: steps 1 to 1, 1 cycle";
        assert_eq!(rig.next(), notice(text));
        let failed = "the current limit 1.000 A was not written: no answer";
        assert_eq!(rig.ended(), RunEnd::Failed(failed.to_string()));
        // The first write failed: the second did not go out, and nothing was read back.
        let calls = rig.shared.calls();
        let set_current = Write::Set(SupplyField::Current, 1.0);
        assert_eq!(writes(&calls), [set_current]);
        assert_eq!(calls.last(), Some(&Call::Write(set_current)));
    }

    #[test]
    fn while_a_sequence_holds_the_setpoints_their_writes_and_a_recall_are_refused() {
        let rig = rig_polling(&SETTINGS, NO_POLLS);
        rig.connect(PORT);
        rig.running();
        for write in [
            Write::Set(SupplyField::Voltage, 3.0),
            Write::Set(SupplyField::Current, 0.2),
            Write::Recall(1),
        ] {
            rig.write(write);
            assert_eq!(rig.next(), notice(SEQUENCE_HOLDS), "{write:?}");
        }
        // A protection value, a setting, a store and the output switched on go out.
        let store = Write::Store {
            slot: 0,
            voltage: 5.0,
            current: 1.0,
        };
        let setting = Write::Setting {
            index: 2,
            value: 7.0,
        };
        for (write, text) in [
            (Write::Set(SupplyField::Ovp, 20.0), "OVP applied: 20.00 V"),
            (setting, "Level applied: 7"),
            (store, "Preset M1 saved: 5.00 V / 1.000 A"),
            (Write::Output(true), "Output set ON"),
        ] {
            rig.write(write);
            assert_eq!(rig.next(), notice(text));
            assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        }
        // It still runs.
        rig.send(run(RunCommand::Stop));
        assert_eq!(rig.ended(), RunEnd::Stopped);
        let mut expected = step_writes(5.0, 1.0).to_vec();
        expected.extend([
            Write::Set(SupplyField::Ovp, 20.0),
            setting,
            store,
            Write::Output(true),
        ]);
        assert_eq!(writes(&rig.shared.calls()), expected);
        // After it, a voltage goes out again.
        rig.write(Write::Set(SupplyField::Voltage, 3.0));
        assert_eq!(rig.next(), notice("Voltage setpoint applied: 3.00 V"));
    }

    #[test]
    fn a_sequence_does_not_start_without_a_connection_with_a_trip_twice_or_without_steps() {
        let rig = rig_polling(&OCP_2, NO_POLLS);
        let steps = [step(5.0, 1.0, 10.0)];
        rig.send(start(list(&steps, 1, false)));
        let refused = "Sequence not started: Bench PSU is not connected";
        assert_eq!(rig.next(), notice(refused));

        rig.connect(PORT);
        rig.shared
            .report(|data| data.trips = vec!["OVP".to_string(), "OCP".to_string()]);
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.send(start(list(&steps, 1, false)));
        let refused = "Sequence not started: clear the protection trip OVP | OCP first";
        assert_eq!(rig.next(), notice(refused));

        rig.shared.report(|data| data.trips.clear());
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        rig.send(start(list(&[], 1, false)));
        let refused = "Sequence not started: the list has no step";
        assert_eq!(rig.next(), notice(refused));
        rig.running();
        rig.send(start(list(&steps, 1, false)));
        let refused = "Sequence not started: a sequence is on its way: stop it first";
        assert_eq!(rig.next(), notice(refused));
        // Pause, Resume, Next and Stop without a sequence do nothing.
        rig.send(run(RunCommand::Stop));
        assert_eq!(rig.ended(), RunEnd::Stopped);
        for command in [
            RunCommand::Pause,
            RunCommand::Resume,
            RunCommand::Next,
            RunCommand::Stop,
        ] {
            rig.send(run(command));
        }
        rig.send(SupplyCommand::Refresh);
        assert!(matches!(rig.next(), SupplyEvent::DataUpdated(_)));
        assert_eq!(writes(&rig.shared.calls()), step_writes(5.0, 1.0));
    }
}
