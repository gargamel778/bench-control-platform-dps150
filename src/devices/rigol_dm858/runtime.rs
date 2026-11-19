//! The multimeter's worker: the commands it takes, the events it sends, the handle that joins
//! them, and the thread that holds one connection from Connect to Disconnect, a new one after
//! Remote, and polls over it. It sends the multimeter only what the driver's methods send: on its
//! own the texts of `QUERIES`, and on a page's command a typed write, one of the lines of `line`,
//! or a line of the console followed by the proof that the replies are in step, each between two
//! polls.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use super::driver::{Configuration, Error, RigolDm858};
use super::model::{Config, Identity, Reading, Setup, Write};
use crate::core::types::{ConnectionState, Wake};
use crate::core::worker::{Shutdown, WorkerHandle};

/// How often the worker polls while connected, from the start of one poll to the start of the
/// next.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// When this many polls have passed since the setup was last read, the next poll reads it again,
/// so that a change of the range switch or the rate at the multimeter shows; a new function or
/// range shows at once by the `CONFigure?` reply.
pub const SETUP_EVERY: u32 = 10;

/// This many failed polls in a row end the connection.
pub const FAILED_POLLS: u32 = 3;

/// What the app asks of the multimeter's worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Opens a connection to the multimeter that `Config` names.
    Connect(Config),
    /// Closes the connection, which frees the multimeter's keys.
    Disconnect,
    /// Sends the line of a typed write between two polls and reads the setup back at once;
    /// nothing without a connection.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the page sends it once its chips are lists")
    )]
    Write(Write),
    /// Closes the connection and opens a new one to the same multimeter, which locks its keys
    /// again after Local; the readings' times go on from the first connection. Nothing without a
    /// connection.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the page sends it once it has Remote")
    )]
    Reconnect,
    /// Sends a line of the console as a command between two polls, then the proof that the
    /// replies are in step; answered with `Event::Console`, also without a connection.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the page sends it once its console has a field")
    )]
    Send(String),
    /// Sends a line of the console as a query between two polls and reads its reply, then the
    /// proof that the replies are in step; answered with `Event::Console`, also without a
    /// connection.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the page sends it once its console has a field")
    )]
    Query(String),
    /// Ends the worker; the handle sends it when it is dropped.
    Shutdown,
}

impl Shutdown for Command {
    const SHUTDOWN: Self = Self::Shutdown;
}

/// What the multimeter's worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    ConnectionStateChanged(ConnectionState),
    /// What the multimeter says of itself.
    Identity(Identity),
    /// Its function, range and rate as read; `None` while it is in a function whose setup the
    /// driver does not read.
    Setup(Option<Setup>),
    /// The reading of a poll, with the range it was taken on; a poll whose range or function
    /// moved between its queries sends none.
    Reading(Reading),
    /// A poll that failed, with what went wrong; a typed write or its read-back that failed
    /// counts as one.
    PollFailed(String),
    /// The setup read after a typed write does not show it; the `Setup` event before it has what
    /// the multimeter reports.
    NotTaken(Write),
    /// The connection was closed and the same multimeter answered on a new one; the polls go on
    /// and the session keeps its clock. No `ConnectionStateChanged` or `Identity` comes with it.
    Reconnected,
    /// The result of a line of the console: its reply, the late replies the proof read before the
    /// identity, and what went wrong: a refusal, no reply in time, an I/O error or no connection.
    /// A failed proof follows it with the error state.
    Console {
        line: String,
        reply: Option<String>,
        late: Vec<String>,
        error: Option<String>,
    },
}

/// The app's end of the multimeter's worker.
pub type MultimeterHandle = WorkerHandle<Command, Event>;

impl WorkerHandle<Command, Event> {
    /// Starts the multimeter's worker; it polls every `POLL_INTERVAL` while connected and calls
    /// `wake` after every event.
    pub fn spawn(wake: Wake) -> Self {
        Self::start(move |commands, events| worker_loop(commands, events, wake, POLL_INTERVAL))
    }
}

/// The connection to the multimeter, from Connect to Disconnect, and what its polls keep; Remote
/// gives it a new connection to the same multimeter. Dropping it closes the connection, which
/// frees the multimeter's keys.
struct Session {
    multimeter: RigolDm858,
    /// Where it was reached, for a reconnect.
    config: Config,
    /// What the multimeter said of itself at Connect; a reconnect has to reach the same one.
    identity: Identity,
    /// When the first connection of the session opened: the readings' times count from it, also
    /// after a reconnect.
    opened: Instant,
    /// When the next poll is due.
    next_poll: Instant,
    /// The `CONFigure?` reply of the last poll; none before the first.
    configuration: Option<Configuration>,
    /// The polls since the setup was last read, this one included while it runs.
    since_setup: u32,
    /// The failed polls in a row.
    failed: u32,
}

impl Session {
    /// Opens the connection and asks the multimeter what it is.
    fn open(config: &Config) -> Result<(Self, Identity), Error> {
        let mut multimeter = RigolDm858::connect(config)?;
        let opened = Instant::now();
        let identity = multimeter.identify()?;
        let session = Self {
            multimeter,
            config: config.clone(),
            identity: identity.clone(),
            opened,
            next_poll: opened,
            configuration: None,
            since_setup: 0,
            failed: 0,
        };
        Ok((session, identity))
    }

    /// Closes the connection first, then opens a new one with the same settings and asks the
    /// multimeter what it is: the session goes on if it is the same multimeter, with its clock
    /// and nothing else, and polls at once, as after Connect. Another instrument is
    /// `Error::NotTheSame`, and its connection closes.
    fn reopen(self) -> Result<Self, Error> {
        let Self {
            multimeter,
            config,
            identity,
            opened,
            ..
        } = self;
        drop(multimeter);
        let mut multimeter = RigolDm858::connect(&config)?;
        if multimeter.identify()? != identity {
            return Err(Error::NotTheSame);
        }
        Ok(Self {
            multimeter,
            config,
            identity,
            opened,
            next_poll: Instant::now(),
            configuration: None,
            since_setup: 0,
            failed: 0,
        })
    }

    /// One poll: the reading with its setup (`RigolDm858::read`), sent at once if the poll took
    /// one; then the range switch and the rate, when the `CONFigure?` reply is not the one of the
    /// poll before or `SETUP_EVERY` polls have passed since they were last read. The first poll
    /// has no reply before it.
    fn poll(
        &mut self,
        interval: Duration,
        sender: &Sender<Event>,
        wake: &Wake,
    ) -> Result<(), Error> {
        self.next_poll = Instant::now() + interval;
        self.since_setup += 1;
        let (configuration, reading) = self.multimeter.read(self.opened.elapsed().as_secs_f64())?;
        if let Some(reading) = reading {
            emit(sender, wake, Event::Reading(reading));
        }
        if self.configuration.as_ref() != Some(&configuration) || self.since_setup >= SETUP_EVERY {
            // The count starts anew with this read, also when it fails: a failed setup is read
            // again on the next other reply or after `SETUP_EVERY` polls, as any other.
            self.since_setup = 0;
            let setup = self.multimeter.setup(&configuration);
            self.configuration = Some(configuration);
            emit(sender, wake, Event::Setup(setup?));
        }
        Ok(())
    }

    /// Sends the line of `write`, then reads the setup back at once, sends it, and sends
    /// `NotTaken` if it does not show the write. The setup read keeps its `CONFigure?` reply as
    /// the last poll's and starts the count of polls since the setup anew; the next poll stays
    /// when it was due.
    fn write(&mut self, write: Write, sender: &Sender<Event>, wake: &Wake) -> Result<(), Error> {
        self.multimeter.write(write)?;
        let (configuration, setup) = self.multimeter.read_setup()?;
        self.since_setup = 0;
        self.configuration = Some(configuration);
        emit(sender, wake, Event::Setup(setup));
        if !write.shown_by(setup.as_ref()) {
            emit(sender, wake, Event::NotTaken(write));
        }
        Ok(())
    }
}

/// Takes the commands until `Shutdown` or until the app's end of the channel is gone. Without a
/// session it blocks on the next command; with one it waits for a command until the next poll is
/// due, every `interval` from the start of the poll before.
fn worker_loop(receiver: Receiver<Command>, sender: Sender<Event>, wake: Wake, interval: Duration) {
    let mut session: Option<Session> = None;
    loop {
        let command = match &session {
            Some(open) => {
                let wait = open.next_poll.saturating_duration_since(Instant::now());
                match receiver.recv_timeout(wait) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };
        match command {
            Some(Command::Shutdown) => break,
            Some(Command::Connect(config)) => {
                // The connection before closes before the next one opens.
                session = None;
                emit(
                    &sender,
                    &wake,
                    Event::ConnectionStateChanged(ConnectionState::Connecting),
                );
                match Session::open(&config) {
                    Ok((opened, identity)) => {
                        let connected = ConnectionState::Connected;
                        emit(&sender, &wake, Event::ConnectionStateChanged(connected));
                        emit(&sender, &wake, Event::Identity(identity));
                        session = Some(opened);
                        poll(&mut session, interval, &sender, &wake);
                    }
                    Err(error) => {
                        let failed = ConnectionState::Error(error.to_string());
                        emit(&sender, &wake, Event::ConnectionStateChanged(failed));
                    }
                }
            }
            Some(Command::Disconnect) => {
                session = None;
                emit(
                    &sender,
                    &wake,
                    Event::ConnectionStateChanged(ConnectionState::Disconnected),
                );
            }
            Some(Command::Write(write)) => {
                if let Some(open) = session.as_mut() {
                    let result = open.write(write, &sender, &wake);
                    settle(&mut session, result, &sender, &wake);
                }
            }
            Some(Command::Reconnect) => {
                if let Some(open) = session.take() {
                    match open.reopen() {
                        Ok(reopened) => {
                            emit(&sender, &wake, Event::Reconnected);
                            session = Some(reopened);
                            poll(&mut session, interval, &sender, &wake);
                        }
                        Err(error) => {
                            // No connection is left, and only the user's next Connect opens one.
                            let failed = ConnectionState::Error(error.to_string());
                            emit(&sender, &wake, Event::ConnectionStateChanged(failed));
                        }
                    }
                }
            }
            Some(Command::Send(line)) => console(&mut session, line, false, &sender, &wake),
            Some(Command::Query(line)) => console(&mut session, line, true, &sender, &wake),
            None => poll(&mut session, interval, &sender, &wake),
        }
    }
}

/// Sends a line of the console, as a query or as a command, on the session in `slot`, then the
/// proof that the replies are in step, and reports both in one `Event::Console`. A refused line
/// leaves nothing and needs no proof; a failed proof ends the session with its error. The next
/// poll stays when it was due.
fn console(
    slot: &mut Option<Session>,
    line: String,
    query: bool,
    sender: &Sender<Event>,
    wake: &Wake,
) {
    let result = |line, reply, late, error: Option<String>| Event::Console {
        line,
        reply,
        late,
        error,
    };
    let Some(session) = slot.as_mut() else {
        let error = Some("Not connected".to_string());
        emit(sender, wake, result(line, None, Vec::new(), error));
        return;
    };
    let outcome = if query {
        session.multimeter.ask(&line)
    } else {
        session.multimeter.send(&line).map(|()| None)
    };
    let (reply, error) = match outcome {
        Err(Error::Refused(text)) => {
            emit(
                sender,
                wake,
                result(line, None, Vec::new(), Some(text.into())),
            );
            return;
        }
        Ok(None) if query => {
            let timeout = session.config.timeout_ms;
            (None, Some(format!("no reply within {timeout} ms")))
        }
        Ok(reply) => (reply, None),
        Err(error) => (None, Some(error.to_string())),
    };
    match session.multimeter.prove_in_step(&session.identity) {
        Ok(late) => emit(sender, wake, result(line, reply, late, error)),
        Err(proof) => {
            emit(sender, wake, result(line, reply, Vec::new(), error));
            // A reply of the line may still come and be read as a poll's: the connection closes,
            // and only the user's next Connect opens one again.
            *slot = None;
            let failed = ConnectionState::Error(proof.to_string());
            emit(sender, wake, Event::ConnectionStateChanged(failed));
        }
    }
}

/// Polls the session in `slot`, if there is one, and settles its result.
fn poll(slot: &mut Option<Session>, interval: Duration, sender: &Sender<Event>, wake: &Wake) {
    let Some(session) = slot.as_mut() else {
        return;
    };
    let result = session.poll(interval, sender, wake);
    settle(slot, result, sender, wake);
}

/// Takes the result of a poll or a typed write on the session in `slot`. One without an error
/// sets the count of failed polls to zero; a failed one is reported, and the `FAILED_POLLS`-th in
/// a row, or a reply out of step, ends the session with its error instead.
fn settle(
    slot: &mut Option<Session>,
    result: Result<(), Error>,
    sender: &Sender<Event>,
    wake: &Wake,
) {
    let Some(session) = slot.as_mut() else {
        return;
    };
    match result {
        Ok(()) => session.failed = 0,
        Err(error) => {
            session.failed += 1;
            // A reply out of step leaves every later reply of this connection one behind, so the
            // session ends at once.
            let final_error = matches!(error, Error::OutOfStep { .. });
            let text = error.to_string();
            if session.failed < FAILED_POLLS && !final_error {
                emit(sender, wake, Event::PollFailed(text));
            } else {
                // The multimeter is most likely off or its cable out, or its replies are out of
                // step: the connection closes, and only the user's next Connect opens one again.
                *slot = None;
                let failed = ConnectionState::Error(text);
                emit(sender, wake, Event::ConnectionStateChanged(failed));
            }
        }
    }
}

/// Sends `event` to the app and wakes the UI to take it.
fn emit(sender: &Sender<Event>, wake: &Wake, event: Event) {
    let _ = sender.send(event);
    wake();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use crossbeam_channel::RecvTimeoutError;

    use super::{Command, Event, MultimeterHandle, worker_loop};
    use crate::core::types::{ConnectionState, Wake};
    use crate::devices::rigol_dm858::driver::QUERIES;
    use crate::devices::rigol_dm858::fake::{Answer, FakeMultimeter, IDENTITY, session, settable};
    use crate::devices::rigol_dm858::model::{
        Config, Function, Identity, REFUSED_QUERY_AS_SEND, REFUSED_REMOTE, Rate, Setup, Write,
    };

    /// How long a test waits for the next event of the worker; only a failed run waits that long.
    const EVENT_WAIT: Duration = Duration::from_secs(10);

    /// How long a test watches for an event that must not come.
    const QUIET: Duration = Duration::from_millis(300);

    /// The poll interval of the worker under test: short, so that a test runs many polls.
    const TEST_INTERVAL: Duration = Duration::from_millis(10);

    /// One reading of the bench, which a session repeats.
    const DC_VOLTAGE: &[&str] = &["7.50817322E+01 VDC"];

    /// The events of a connect to a session over `DC_VOLTAGE`, up to the setup of its first poll.
    const CONNECT: &[&str] = &[
        "Connecting",
        "Connected",
        "Identity DM858",
        "Reading 7.50817322E+01 VDC",
        "Setup Some(DcVoltage)",
    ];

    /// Readings of the bench, and one made-up token at the end.
    const SCRIPT: &[&str] = &[
        "9.90000000E+37 VDC",
        "9.90000000E+37 VDC",
        "2.16183146E+01 VDC",
        "8.96755442E+01 VDC",
        "7.13911980E+01 VDC",
        "1.21153642E+01 VDC",
        "-4.63133125E+01 VDC",
        "7.50817322E+01 VDC",
        "3.24718326E+01 VDC",
        "2.88032918E+01 VDC",
        "-7.59241072E+01 VDC",
        "9.90000000E+37 ADC",
        "9.90000000E+37 CONT",
        "5.00104997E+01 FREQ",
        "1.00000000E+00 XYZ",
    ];

    /// Every line of a session over `SCRIPT`, up to the setup after its last reading.
    const PINNED: &[&str] = &[
        "*IDN?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "VOLTage:DC:RANGe:AUTO?",
        "VOLTage:DC:NPLC?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        // The tenth poll after the setup was read.
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "VOLTage:DC:RANGe:AUTO?",
        "VOLTage:DC:NPLC?",
        // Another `CONFigure?` reply each.
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CURRent:DC:RANGe:AUTO?",
        "CURRent:DC:NPLC?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
    ];

    /// A worker that polls every `TEST_INTERVAL` and calls `wake` after each event.
    fn worker_waking(wake: Wake) -> MultimeterHandle {
        MultimeterHandle::start(move |commands, events| {
            worker_loop(commands, events, wake, TEST_INTERVAL);
        })
    }

    /// A worker that polls every `TEST_INTERVAL` and wakes nobody.
    fn worker() -> MultimeterHandle {
        worker_waking(Arc::new(|| {}))
    }

    /// The settings that reach `fake`, with a reply deadline of `timeout_ms`.
    fn config(fake: &FakeMultimeter, timeout_ms: u64) -> Config {
        Config {
            host: "127.0.0.1".to_string(),
            port: fake.port(),
            timeout_ms,
        }
    }

    /// What the fake multimeter says of itself, as the driver reads `IDENTITY`.
    fn identity() -> Identity {
        let fields: Vec<&str> = IDENTITY.split(',').collect();
        Identity {
            maker: fields[0].to_string(),
            model: fields[1].to_string(),
            serial: fields[2].to_string(),
            firmware: fields[3].to_string(),
        }
    }

    /// The next event of `worker`; fails after `EVENT_WAIT` without one.
    fn next(worker: &MultimeterHandle) -> Event {
        match worker.receiver().recv_timeout(EVENT_WAIT) {
            Ok(event) => event,
            Err(error) => panic!("no event within {EVENT_WAIT:?}: {error}"),
        }
    }

    /// The next `count` events of `worker`, each waited for as `next` does.
    fn take(worker: &MultimeterHandle, count: usize) -> Vec<Event> {
        (0..count).map(|_| next(worker)).collect()
    }

    /// The event as a line of text: its kind, then the reading as sent, the setup's function or
    /// the text of a failure.
    fn label(event: &Event) -> String {
        match event {
            Event::ConnectionStateChanged(ConnectionState::Error(text)) => format!("Error {text}"),
            Event::ConnectionStateChanged(state) => format!("{state:?}"),
            Event::Identity(identity) => format!("Identity {}", identity.model),
            Event::Setup(setup) => format!("Setup {:?}", setup.map(|setup| setup.function)),
            Event::Reading(reading) => format!("Reading {} {}", reading.number, reading.token),
            Event::PollFailed(text) => format!("PollFailed {text}"),
            Event::NotTaken(write) => format!("NotTaken {write:?}"),
            Event::Reconnected => "Reconnected".to_string(),
            Event::Console { line, .. } => format!("Console {line}"),
        }
    }

    /// The label of each event.
    fn labels(events: &[Event]) -> Vec<String> {
        events.iter().map(label).collect()
    }

    /// The kind of each event: the first word of its label.
    fn kinds(events: &[Event]) -> Vec<String> {
        let kind = |event| {
            label(event)
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_string()
        };
        events.iter().map(kind).collect()
    }

    /// The texts of the failed polls and of an error state among `events`, in their order.
    fn failures(events: &[Event]) -> Vec<&str> {
        let texts = events.iter().filter_map(|event| match event {
            Event::PollFailed(text) => Some(text.as_str()),
            Event::ConnectionStateChanged(ConnectionState::Error(text)) => Some(text.as_str()),
            _ => None,
        });
        texts.collect()
    }

    /// The events of `worker` up to and with the first for which `wanted` holds; fails after
    /// `EVENT_WAIT` in all, also while other events keep coming.
    fn until(worker: &MultimeterHandle, wanted: impl Fn(&Event) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + EVENT_WAIT;
        let mut events = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match worker.receiver().recv_timeout(left) {
                Ok(event) => {
                    let found = wanted(&event);
                    events.push(event);
                    if found {
                        return events;
                    }
                }
                Err(error) => {
                    let last = labels(&events[events.len().saturating_sub(5)..]);
                    panic!(
                        "not the wanted event within {EVENT_WAIT:?}: {error}; {} other events, \
                         the last {last:?}",
                        events.len()
                    );
                }
            }
        }
    }

    /// The first event of `worker` for which `wanted` holds; fails as `until` does.
    fn wait_for(worker: &MultimeterHandle, wanted: impl Fn(&Event) -> bool) -> Event {
        let mut events = until(worker, wanted);
        events.pop().expect("`until` ends with the wanted event")
    }

    /// The next event that is neither a reading nor a setup: those come from polls that ran
    /// before the worker took the last command.
    fn after_polls(worker: &MultimeterHandle) -> Event {
        wait_for(worker, |event| {
            !matches!(event, Event::Reading(_) | Event::Setup(_))
        })
    }

    /// Connects `worker` with `config` to a session over `DC_VOLTAGE` and takes the events of
    /// `CONNECT`.
    fn connect(worker: &MultimeterHandle, config: Config) -> Vec<Event> {
        worker.send(Command::Connect(config));
        let events = take(worker, CONNECT.len());
        assert_eq!(labels(&events), CONNECT);
        events
    }

    /// A fake that answers the `n`-th `DATA:LAST?`, counted from 1, with `answer(n)` where that
    /// gives one, and every other line as a session over `DC_VOLTAGE`.
    fn fake_with(
        mut answer: impl FnMut(usize) -> Option<Answer> + Send + 'static,
    ) -> FakeMultimeter {
        let mut bench = session(DC_VOLTAGE);
        let mut asked = 0;
        FakeMultimeter::start(move |line| {
            if line == "DATA:LAST?" {
                asked += 1;
                if let Some(answer) = answer(asked) {
                    return answer;
                }
            }
            bench(line)
        })
    }

    /// `lines`, each on the first connection, as `FakeMultimeter::lines` gives them.
    fn on_first(lines: &[&str]) -> Vec<(usize, String)> {
        lines.iter().map(|line| (0, line.to_string())).collect()
    }

    /// The lines of a connect to a session over `DC_VOLTAGE` and of its first poll.
    const FIRST_POLL: &[&str] = &[
        "*IDN?",
        "CONFigure?",
        "DATA:LAST?",
        "CONFigure?",
        "VOLTage:DC:RANGe:AUTO?",
        "VOLTage:DC:NPLC?",
    ];

    #[test]
    fn the_worker_sends_the_pinned_queries() {
        use Function::*;
        let fake = FakeMultimeter::start(session(SCRIPT));
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 2000)));

        // The setups follow the readings 1, 11, 12, 13, 14 and 15: the first poll, the tenth poll
        // after it and another `CONFigure?` reply each.
        let setups = [
            (1, Some(DcVoltage)),
            (11, Some(DcVoltage)),
            (12, Some(DcCurrent)),
            (13, Some(Continuity)),
            (14, Some(Frequency)),
            (15, None),
        ];
        let mut expected = vec![
            "Connecting".to_string(),
            "Connected".to_string(),
            "Identity DM858".to_string(),
        ];
        for (number, reading) in (1..).zip(SCRIPT) {
            expected.push(format!("Reading {reading}"));
            if let Some((_, function)) = setups.iter().find(|(after, _)| *after == number) {
                expected.push(format!("Setup {function:?}"));
            }
        }
        let events = take(&worker, expected.len());
        assert_eq!(events.iter().map(label).collect::<Vec<_>>(), expected);
        assert_eq!(events[2], Event::Identity(identity()));
        let first = Setup {
            function: DcVoltage,
            range: Some(0.1),
            auto_range: Some(true),
            nplc: Some(20.0),
        };
        assert_eq!(events[4], Event::Setup(Some(first)));
        // 75 mV on the 100 mV range, which the reading carries.
        let Event::Reading(reading) = &events[3] else {
            panic!("no first reading: {events:?}");
        };
        assert_eq!(reading.range, Some(0.1));
        let times: Vec<f64> = events
            .iter()
            .filter_map(|event| match event {
                Event::Reading(reading) => Some(reading.t),
                _ => None,
            })
            .collect();
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");

        worker.send(Command::Disconnect);
        // The polls that ran before the Disconnect was taken: the last reading again, and its
        // setup, which the driver does not read, every tenth poll.
        loop {
            match next(&worker) {
                Event::ConnectionStateChanged(ConnectionState::Disconnected) => break,
                Event::Reading(reading) if reading.token == "XYZ" => {}
                Event::Setup(None) => {}
                other => panic!("{other:?} before Disconnected"),
            }
        }

        assert_eq!(fake.connections(), 1);
        let lines = fake.lines();
        assert_eq!(lines.get(..PINNED.len()), Some(&on_first(PINNED)[..]));
        let polls = &lines[PINNED.len()..];
        for (number, line) in polls {
            assert_eq!(*number, 0);
            assert!(
                matches!(line.as_str(), "DATA:LAST?" | "CONFigure?"),
                "{line}"
            );
        }
        for (_, line) in &lines {
            assert!(QUERIES.contains(&line.as_str()), "{line} is not in QUERIES");
        }
    }

    #[test]
    fn a_failed_poll_is_reported_and_the_next_poll_recovers() {
        let fake = fake_with(|asked| matches!(asked, 2 | 3 | 5 | 6).then_some(Answer::Silent));
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 200)));
        let events = take(&worker, 11);
        assert_eq!(labels(&events[..CONNECT.len()]), CONNECT);
        assert_eq!(
            kinds(&events[CONNECT.len()..]),
            [
                "PollFailed",
                "PollFailed",
                "Reading",
                // The count started anew: two more failed polls are no error state, and no
                // setup is due, as the setup stayed.
                "PollFailed",
                "PollFailed",
                "Reading",
            ]
        );
        for text in failures(&events) {
            assert!(text.starts_with("timeout"), "{text}");
        }
    }

    #[test]
    fn three_failed_polls_in_a_row_end_the_connection_with_the_last_error() {
        let fake = fake_with(|asked| (asked > 1).then_some(Answer::Silent));
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 200)));
        let events = take(&worker, 8);
        assert_eq!(labels(&events[..CONNECT.len()]), CONNECT);
        let after = ["PollFailed", "PollFailed", "Error"];
        assert_eq!(kinds(&events[CONNECT.len()..]), after);
        for text in failures(&events) {
            assert!(text.starts_with("timeout"), "{text}");
        }
        let quiet = worker.receiver().recv_timeout(QUIET);
        assert_eq!(quiet, Err(RecvTimeoutError::Timeout));

        // Nothing after the third unanswered `DATA:LAST?`.
        let mut sent = FIRST_POLL.to_vec();
        for _ in 0..3 {
            sent.extend(["CONFigure?", "DATA:LAST?"]);
        }
        assert_eq!(fake.lines(), on_first(&sent));
    }

    #[test]
    fn a_closed_connection_ends_the_session_as_an_error() {
        let fake = fake_with(|asked| (asked == 2).then_some(Answer::Close));
        let worker = worker();
        connect(&worker, config(&fake, 200));
        let events = take(&worker, 3);
        assert_eq!(kinds(&events), ["PollFailed", "PollFailed", "Error"]);

        // The fake read the line it closed on, and nothing more; the worker opens no second
        // connection by itself.
        let mut sent = FIRST_POLL.to_vec();
        sent.extend(["CONFigure?", "DATA:LAST?"]);
        assert_eq!(fake.lines(), on_first(&sent));
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn a_malformed_reading_is_a_failed_poll_with_its_text() {
        let fake = fake_with(|asked| (asked == 2).then(|| Answer::Line("NAN VDC".to_string())));
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        assert_eq!(
            labels(&take(&worker, 2)),
            [
                "PollFailed unexpected reply to DATA:LAST?: 'NAN VDC'",
                "Reading 7.50817322E+01 VDC",
            ]
        );
    }

    /// Readings of DC voltage captured at the bench, each another value, so that a reading
    /// read a query late shows by its value.
    const LATE_SCRIPT: &[&str] = &[
        "7.50817322E+01 VDC",
        "-8.55339476E+01 VDC",
        "3.24718326E+01 VDC",
    ];

    /// The reply deadline of the late reply's test.
    const LATE_DEADLINE_MS: u64 = 1000;

    /// How late the late reply comes: after its deadline and the client's short wait of 100 ms
    /// that follows it, and well before the deadline of the next query, which reads it.
    const LATE: Duration = Duration::from_millis(1600);

    #[test]
    fn a_late_reply_ends_the_session_at_the_next_poll() {
        // The second reading comes so late that the next query reads it: the `CONFigure?` that
        // starts the next poll. A reading where the setup was asked proves the replies out of
        // step, and the session ends at once, with no further connection.
        let mut readings = session(LATE_SCRIPT);
        let mut asked = 0;
        let fake = FakeMultimeter::start(move |line| {
            let answer = readings(line);
            if line != "DATA:LAST?" {
                return answer;
            }
            asked += 1;
            match answer {
                Answer::Line(text) if asked == 2 => Answer::Late(LATE, text),
                answer => answer,
            }
        });
        let worker = worker();
        worker.send(Command::Connect(config(&fake, LATE_DEADLINE_MS)));
        let mut expected: Vec<String> = CONNECT[..3].iter().map(|line| line.to_string()).collect();
        expected.extend([
            format!("Reading {}", LATE_SCRIPT[0]),
            "Setup Some(DcVoltage)".to_string(),
            // The second poll times out; the third reads its reply.
            "PollFailed timeout".to_string(),
            format!(
                "Error the multimeter's replies are out of step: CONFigure? got '{}', the reply \
                 to another query; connect again",
                LATE_SCRIPT[1]
            ),
        ]);
        let mut labels = labels(&take(&worker, expected.len()));
        assert!(labels[5].starts_with("PollFailed timeout"), "{}", labels[5]);
        labels[5] = "PollFailed timeout".to_string();
        assert_eq!(labels, expected);

        // The worker opens no connection by itself, and nothing follows the error.
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        let mut pinned = FIRST_POLL.to_vec();
        pinned.extend(["CONFigure?", "DATA:LAST?", "CONFigure?"]);
        assert_eq!(fake.lines(), on_first(&pinned));
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn a_poll_whose_setup_moved_sends_no_reading_and_does_not_fail() {
        // The second and third polls get no reading, and so does the fifth. In the fourth, auto
        // range moves between the two `CONFigure?`: no reading, and no failed poll either, so
        // that the fifth is the first failed one again.
        let mut script = session(LATE_SCRIPT);
        let (mut configures, mut readings) = (0, 0);
        let fake = FakeMultimeter::start(move |line| {
            match line {
                "CONFigure?" => {
                    configures += 1;
                    if configures == 5 {
                        let one_volt = "VOLT 1.00000000E+00,1.00000000E-05";
                        return Answer::Line(one_volt.to_string());
                    }
                }
                "DATA:LAST?" => {
                    readings += 1;
                    if matches!(readings, 2 | 3 | 5) {
                        return Answer::Silent;
                    }
                }
                _ => {}
            }
            script(line)
        });
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 200)));
        let events = take(&worker, CONNECT.len() + 4);
        let first = format!("Reading {}", LATE_SCRIPT[0]);
        assert_eq!(
            labels(&events[3..5]),
            [first, "Setup Some(DcVoltage)".to_string()]
        );
        let after = labels(&events[5..]);
        assert_eq!(kinds(&events[5..8]), ["PollFailed"; 3], "{after:?}");
        // The fourth poll's reading is gone; the sixth's is the next of the script.
        assert_eq!(after[3], format!("Reading {}", LATE_SCRIPT[2]));
        drop(worker);

        let lines = fake.lines();
        let polls: Vec<&str> = lines[FIRST_POLL.len()..]
            .iter()
            .map(|(_, line)| line.as_str())
            .take(12)
            .collect();
        let mut expected = vec!["CONFigure?", "DATA:LAST?", "CONFigure?", "DATA:LAST?"];
        // The fourth poll asks for no setup: its second reply is the one of the first poll.
        expected.extend(["CONFigure?", "DATA:LAST?", "CONFigure?"]);
        expected.extend(["CONFigure?", "DATA:LAST?"]);
        expected.extend(["CONFigure?", "DATA:LAST?", "CONFigure?"]);
        assert_eq!(polls, expected);
    }

    #[test]
    fn a_reading_of_another_function_than_its_setup_is_not_taken() {
        // The multimeter is already in DC current when the second poll's reading still has the
        // token of DC voltage: the setup is read anew, the reading is not taken.
        let mut script = session(&["7.50817322E+01 VDC", "-5.77004475E-03 ADC"]);
        let mut readings = 0;
        let fake = FakeMultimeter::start(move |line| {
            if line == "DATA:LAST?" {
                readings += 1;
                if readings == 2 {
                    return Answer::Line("3.24718326E+01 VDC".to_string());
                }
            }
            script(line)
        });
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        assert_eq!(
            labels(&take(&worker, 2)),
            ["Setup Some(DcCurrent)", "Reading -5.77004475E-03 ADC"]
        );
    }

    #[test]
    fn a_reading_of_a_setup_the_driver_does_not_know_is_taken_without_a_range() {
        // 4-wire resistance could answer a word the driver does not know with a token it does:
        // the reading is taken without a range, so the page shows it as sent, and there is no
        // setup to read.
        let fake = FakeMultimeter::start(|line| {
            let text = match line {
                "*IDN?" => IDENTITY,
                "CONFigure?" => "FRES 1.00000000E+03,1.00000000E-02",
                "DATA:LAST?" => "1.00000000E+00 OHMS",
                _ => return Answer::Silent,
            };
            Answer::Line(text.to_string())
        });
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 2000)));
        let events = take(&worker, 5);
        assert_eq!(
            labels(&events[3..]),
            ["Reading 1.00000000E+00 OHMS", "Setup None"]
        );
        let Event::Reading(reading) = &events[3] else {
            panic!("no reading: {events:?}");
        };
        assert_eq!((reading.range, reading.base_value()), (None, None));
    }

    #[test]
    fn another_model_is_refused_at_connect() {
        let mut bench = session(DC_VOLTAGE);
        let scope = "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04";
        let fake = FakeMultimeter::start(move |line| match line {
            "*IDN?" => Answer::Line(scope.to_string()),
            _ => bench(line),
        });
        let worker = worker();
        worker.send(Command::Connect(config(&fake, 2000)));
        assert_eq!(
            labels(&take(&worker, 2)),
            [
                "Connecting",
                "Error the instrument names itself 'DHO924S', not a DM858",
            ]
        );
        assert_eq!(fake.lines(), on_first(&["*IDN?"]));
    }

    #[test]
    fn a_host_that_is_no_address_is_an_error_with_its_text() {
        let fake = FakeMultimeter::start(session(DC_VOLTAGE));
        let worker = worker();
        let wrong = Config {
            host: "127.0.0.1:1".to_string(),
            ..config(&fake, 2000)
        };
        worker.send(Command::Connect(wrong));
        let events = take(&worker, 2);
        assert_eq!(kinds(&events), ["Connecting", "Error"]);
        let address = format!("127.0.0.1:1:{}", fake.port());
        let text = failures(&events)[0];
        assert!(text.contains(&address), "{text}");

        // The worker takes a further Connect; the wrong host reached nothing.
        connect(&worker, config(&fake, 2000));
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn a_second_connect_closes_the_first_connection() {
        let fake = FakeMultimeter::start(session(DC_VOLTAGE));
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Connect(config(&fake, 2000)));
        assert_eq!(label(&after_polls(&worker)), "Connecting");
        assert_eq!(labels(&take(&worker, CONNECT.len() - 1)), CONNECT[1..]);
        // The drop ends the second connection, so that `lines` need not wait for it.
        drop(worker);

        let lines = fake.lines();
        assert_eq!(fake.connections(), 2);
        let second = lines.iter().position(|(number, _)| *number == 1);
        let second = second.expect("a line on the second connection");
        assert!(lines[..second].iter().all(|(number, _)| *number == 0));
        assert!(lines[second..].iter().all(|(number, _)| *number == 1));
        assert_eq!(lines[second].1, "*IDN?");
    }

    #[test]
    fn no_reading_follows_a_disconnect() {
        let fake = FakeMultimeter::start(session(DC_VOLTAGE));
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Disconnect);
        assert_eq!(label(&after_polls(&worker)), "Disconnected");
        let quiet = worker.receiver().recv_timeout(QUIET);
        assert_eq!(quiet, Err(RecvTimeoutError::Timeout));

        // Without a session, a Disconnect is answered all the same.
        worker.send(Command::Disconnect);
        assert_eq!(label(&next(&worker)), "Disconnected");
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn the_worker_polls_twice_a_second() {
        let fake = FakeMultimeter::start(session(DC_VOLTAGE));
        let worker = MultimeterHandle::spawn(Arc::new(|| {}));
        let events = connect(&worker, config(&fake, 2000));
        let Event::Reading(first) = &events[3] else {
            panic!("no first reading: {events:?}");
        };
        let Event::Reading(second) = next(&worker) else {
            panic!("the second poll gave no reading");
        };
        let gap = second.t - first.t;
        assert!((0.4..=2.0).contains(&gap), "the polls came {gap} s apart");
    }

    #[test]
    fn every_worker_event_wakes_the_ui() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake: Wake = {
            let wakes = Arc::clone(&wakes);
            Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            })
        };
        // Every kind of event: a Disconnect without a session, a connect, two failed polls and
        // the third that ends the connection, and a Disconnect again.
        let fake = fake_with(|asked| (asked > 1).then_some(Answer::Silent));
        let worker = worker_waking(wake);
        let events = worker.receiver().clone();
        worker.send(Command::Disconnect);
        worker.send(Command::Connect(config(&fake, 200)));
        let mut seen = Vec::new();
        while !matches!(
            seen.last(),
            Some(Event::ConnectionStateChanged(ConnectionState::Error(_)))
        ) {
            seen.push(next(&worker));
        }
        worker.send(Command::Disconnect);
        // The drop's Shutdown comes after the Disconnect; after the join every wake has happened.
        drop(worker);
        seen.extend(events.try_iter());
        assert_eq!(
            kinds(&seen),
            [
                "Disconnected",
                "Connecting",
                "Connected",
                "Identity",
                "Reading",
                "Setup",
                "PollFailed",
                "PollFailed",
                "Error",
                "Disconnected",
            ]
        );
        assert_eq!(wakes.load(Ordering::SeqCst), seen.len());
    }

    /// Whether `lines` are whole polls, one after the other: each `CONFigure?`, `DATA:LAST?` and
    /// `CONFigure?`, then none, one or two queries of the setup.
    fn whole_polls(lines: &[&str]) -> bool {
        let setup = |line: &&str| line.ends_with(":RANGe:AUTO?") || line.ends_with(":NPLC?");
        let mut rest = lines;
        while !rest.is_empty() {
            let Some(after) = rest.strip_prefix(&["CONFigure?", "DATA:LAST?", "CONFigure?"][..])
            else {
                return false;
            };
            let queries = after.iter().take(2).take_while(|line| setup(line)).count();
            rest = &after[queries..];
        }
        true
    }

    /// The lines `fake` read, each on the first connection, without its number.
    fn sent_lines(fake: &FakeMultimeter) -> Vec<String> {
        let lines = fake.lines();
        assert!(lines.iter().all(|(number, _)| *number == 0), "{lines:?}");
        lines.into_iter().map(|(_, line)| line).collect()
    }

    /// Where `line` is among `lines`; fails unless it is there exactly once.
    fn once(lines: &[&str], line: &str) -> usize {
        let at: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] == line).collect();
        let [at] = at[..] else {
            panic!("{line} is there {} times: {lines:?}", at.len());
        };
        at
    }

    /// The setup of DC voltage as `settable` starts: auto range on the 100 mV range, 20 power
    /// line cycles.
    fn dc_voltage() -> Setup {
        Setup {
            function: Function::DcVoltage,
            range: Some(0.1),
            auto_range: Some(true),
            nplc: Some(20.0),
        }
    }

    #[test]
    fn a_typed_write_goes_out_between_two_polls_and_the_setup_is_read_at_once() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Write(Write::Function(Function::DcCurrent)));
        wait_for(
            &worker,
            |event| matches!(event, Event::Setup(Some(setup)) if setup.function == Function::DcCurrent),
        );
        wait_for(
            &worker,
            |event| matches!(event, Event::Reading(reading) if reading.token == "ADC"),
        );
        drop(worker);

        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let at = once(&lines, "FUNCtion \"CURRent:DC\"");
        assert_eq!(
            lines.get(at + 1..at + 4),
            Some(&["CONFigure?", "CURRent:DC:RANGe:AUTO?", "CURRent:DC:NPLC?"][..])
        );
        assert_eq!(lines[0], "*IDN?");
        assert!(whole_polls(&lines[1..at]), "{lines:?}");
        assert!(whole_polls(&lines[at + 4..]), "{lines:?}");
    }

    #[test]
    fn a_write_the_multimeter_does_not_take_is_reported() {
        let mut multimeter = settable();
        let fake = FakeMultimeter::start(move |line| {
            if line == "FUNCtion \"CURRent:DC\"" {
                Answer::Silent
            } else {
                multimeter(line)
            }
        });
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        let write = Write::Function(Function::DcCurrent);
        worker.send(Command::Write(write));
        let events = until(&worker, |event| matches!(event, Event::NotTaken(_)));
        assert_eq!(
            events[events.len() - 2..],
            [Event::Setup(Some(dc_voltage())), Event::NotTaken(write)]
        );
    }

    #[test]
    fn a_write_for_another_function_than_the_multimeters_is_reported_as_not_taken() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        let write = Write::Range(Function::Resistance, 1e4);
        worker.send(Command::Write(write));
        let events = until(&worker, |event| matches!(event, Event::NotTaken(_)));
        assert_eq!(
            events[events.len() - 2..],
            [Event::Setup(Some(dc_voltage())), Event::NotTaken(write)]
        );
        drop(worker);
        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let at = once(&lines, "RESistance:RANGe 10000");
        assert_eq!(
            lines.get(at + 1..at + 4),
            Some(&["CONFigure?", "VOLTage:DC:RANGe:AUTO?", "VOLTage:DC:NPLC?"][..])
        );
    }

    #[test]
    fn two_writes_in_a_row_each_get_their_setup_read() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Write(Write::Function(Function::Resistance)));
        worker.send(Command::Write(Write::Rate(
            Function::Resistance,
            Rate::Fast,
        )));
        let events = until(
            &worker,
            |event| matches!(event, Event::Setup(Some(setup)) if setup.nplc == Some(0.4)),
        );
        let not_taken: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::NotTaken(_)))
            .collect();
        assert!(not_taken.is_empty(), "{not_taken:?}");
        drop(worker);

        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let function = once(&lines, "FUNCtion \"RESistance\"");
        let rate = once(&lines, "RESistance:NPLC 0.4");
        assert!(function < rate, "{lines:?}");
        for at in [function, rate] {
            assert_eq!(
                lines.get(at + 1..at + 4),
                Some(&["CONFigure?", "RESistance:RANGe:AUTO?", "RESistance:NPLC?"][..]),
                "{lines:?}"
            );
        }
    }

    #[test]
    fn a_write_into_a_closed_connection_counts_as_a_failed_poll() {
        let mut multimeter = settable();
        let mut written = false;
        let fake = FakeMultimeter::start(move |line| {
            if line == "FUNCtion \"CURRent:DC\"" {
                written = true;
            } else if line == "CONFigure?" && std::mem::take(&mut written) {
                return Answer::Close;
            }
            multimeter(line)
        });
        let worker = worker();
        connect(&worker, config(&fake, 200));
        worker.send(Command::Write(Write::Function(Function::DcCurrent)));
        let events = until(&worker, |event| {
            matches!(
                event,
                Event::ConnectionStateChanged(ConnectionState::Error(_))
            )
        });
        assert_eq!(
            kinds(&events[events.len() - 3..]),
            ["PollFailed", "PollFailed", "Error"]
        );
        // The worker opens no second connection by itself.
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        assert_eq!(fake.connections(), 1);
    }

    /// The lines of connection `number` among the lines `fake` read.
    fn lines_of(fake: &FakeMultimeter, number: usize) -> Vec<String> {
        let lines = fake.lines().into_iter();
        let of = lines.filter(|(on, _)| *on == number);
        of.map(|(_, line)| line).collect()
    }

    /// A fake over `settable` that answers the second `*IDN?`, the one after Remote, with
    /// `answer`.
    fn second_identity(answer: Answer) -> FakeMultimeter {
        let mut multimeter = settable();
        let mut asked = 0;
        let mut answer = Some(answer);
        FakeMultimeter::start(move |line| {
            if line == "*IDN?" {
                asked += 1;
                if asked == 2
                    && let Some(answer) = answer.take()
                {
                    return answer;
                }
            }
            multimeter(line)
        })
    }

    #[test]
    fn remote_closes_the_connection_and_opens_a_new_one() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        let events = connect(&worker, config(&fake, 2000));
        let Event::Reading(first) = &events[3] else {
            panic!("no first reading: {events:?}");
        };
        let before = first.t;
        worker.send(Command::Reconnect);
        let events = until(&worker, |event| *event == Event::Reconnected);
        // The page keeps its connection: no state and no identity between.
        let announced: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::ConnectionStateChanged(_) | Event::Identity(_)))
            .collect();
        assert!(announced.is_empty(), "{announced:?}");
        // The new connection keeps the session's clock, and its first poll reads the setup.
        let after = until(&worker, |event| matches!(event, Event::Setup(_)));
        let readings: Vec<f64> = after
            .iter()
            .filter_map(|event| match event {
                Event::Reading(reading) => Some(reading.t),
                _ => None,
            })
            .collect();
        assert!(!readings.is_empty(), "{after:?}");
        assert!(
            readings.iter().all(|&t| t > before),
            "{before} {readings:?}"
        );
        assert_eq!(
            after.last(),
            Some(&Event::Setup(Some(dc_voltage()))),
            "{after:?}"
        );
        drop(worker);

        assert_eq!(fake.connections(), 2);
        let lines = fake.lines();
        let second = lines.iter().position(|(number, _)| *number == 1);
        let second = second.expect("a line on the second connection");
        assert!(lines[..second].iter().all(|(number, _)| *number == 0));
        assert!(lines[second..].iter().all(|(number, _)| *number == 1));
        // As after Connect: the identity, then the first poll with its setup.
        let first_poll: Vec<String> = FIRST_POLL.iter().map(|line| line.to_string()).collect();
        let on_second = lines_of(&fake, 1);
        assert_eq!(on_second.get(..first_poll.len()), Some(&first_poll[..]));
    }

    #[test]
    fn remote_that_finds_another_multimeter_ends_the_connection() {
        let other = "Rigol Technologies,DM858,DM8A000000001,00.01.00.00.22";
        let fake = second_identity(Answer::Line(other.to_string()));
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Reconnect);
        let text = "the instrument that answered after Remote is not the multimeter that was \
                    connected";
        assert_eq!(super::Error::NotTheSame.to_string(), text);
        assert_eq!(label(&after_polls(&worker)), format!("Error {text}"));
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        drop(worker);
        assert_eq!(fake.connections(), 2);
        assert_eq!(lines_of(&fake, 1), ["*IDN?"]);
    }

    #[test]
    fn remote_whose_new_connection_fails_ends_the_connection() {
        let fake = second_identity(Answer::Close);
        let worker = worker();
        connect(&worker, config(&fake, 200));
        worker.send(Command::Reconnect);
        assert_eq!(kinds(&[after_polls(&worker)]), ["Error"]);
        // The worker opens no third connection by itself.
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        drop(worker);
        assert_eq!(fake.connections(), 2);
        assert_eq!(lines_of(&fake, 1), ["*IDN?"]);
    }

    #[test]
    fn remote_without_a_connection_does_nothing() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        worker.send(Command::Reconnect);
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        drop(worker);
        assert_eq!(fake.connections(), 0);
    }

    /// The console's result of `line`, as the worker reports it.
    fn console(line: &str, reply: Option<&str>, late: &[&str], error: Option<&str>) -> Event {
        Event::Console {
            line: line.to_string(),
            reply: reply.map(str::to_string),
            late: late.iter().map(|text| text.to_string()).collect(),
            error: error.map(str::to_string),
        }
    }

    /// The next console result of `worker`: the events before it are those of polls.
    fn console_result(worker: &MultimeterHandle) -> Event {
        let event = after_polls(worker);
        assert!(matches!(event, Event::Console { .. }), "{event:?}");
        event
    }

    /// Whether `event` is a reading.
    fn is_reading(event: &Event) -> bool {
        matches!(event, Event::Reading(_))
    }

    /// A fake over `settable` that answers `asked` with `answer` each time.
    fn answering(
        asked: &'static str,
        answer: impl Fn() -> Answer + Send + 'static,
    ) -> FakeMultimeter {
        let mut multimeter = settable();
        FakeMultimeter::start(move |line| {
            if line == asked {
                answer()
            } else {
                multimeter(line)
            }
        })
    }

    #[test]
    fn a_console_query_gets_its_reply_and_the_proof_follows() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Query("FUNCtion?".to_string()));
        assert_eq!(
            console_result(&worker),
            console("FUNCtion?", Some("\"VOLT\""), &[], None)
        );
        wait_for(&worker, is_reading);
        drop(worker);

        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let at = once(&lines, "FUNCtion?");
        assert_eq!(lines.get(at + 1), Some(&"*IDN?"), "{lines:?}");
        assert_eq!(lines[0], "*IDN?");
        assert!(whole_polls(&lines[1..at]), "{lines:?}");
        assert!(whole_polls(&lines[at + 2..]), "{lines:?}");
    }

    #[test]
    fn a_console_command_changes_the_multimeter_and_the_page_follows() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Send("VOLTage:DC:NPLC 0.4".to_string()));
        assert_eq!(
            console_result(&worker),
            console("VOLTage:DC:NPLC 0.4", None, &[], None)
        );
        // The next poll's `CONFigure?` reply is another one, so the poll reads the setup.
        let setup = wait_for(&worker, |event| matches!(event, Event::Setup(_)));
        let fast = Setup {
            nplc: Some(0.4),
            ..dc_voltage()
        };
        assert_eq!(setup, Event::Setup(Some(fast)));
        drop(worker);
        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let at = once(&lines, "VOLTage:DC:NPLC 0.4");
        assert_eq!(lines.get(at + 1), Some(&"*IDN?"), "{lines:?}");
        assert!(whole_polls(&lines[at + 2..]), "{lines:?}");
    }

    #[test]
    fn a_console_query_without_a_reply_is_reported_and_the_next_poll_is_in_step() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 200));
        worker.send(Command::Query("FETCh?".to_string()));
        assert_eq!(
            console_result(&worker),
            console("FETCh?", None, &[], Some("no reply within 200 ms"))
        );
        let events = until(&worker, is_reading);
        let failed = failures(&events);
        assert!(failed.is_empty(), "{failed:?}");
        drop(worker);
        let lines = sent_lines(&fake);
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let at = once(&lines, "FETCh?");
        assert_eq!(lines.get(at + 1), Some(&"*IDN?"), "{lines:?}");
    }

    #[test]
    fn a_late_console_reply_is_shown_as_late_and_dropped() {
        // The reply comes after its deadline and the client's short wait, and before the proof's
        // deadline: the proof reads it before the identity.
        let fake = answering("FUNCtion?", || Answer::Late(LATE, "\"VOLT\"".to_string()));
        let worker = worker();
        connect(&worker, config(&fake, LATE_DEADLINE_MS));
        worker.send(Command::Query("FUNCtion?".to_string()));
        assert_eq!(
            console_result(&worker),
            console(
                "FUNCtion?",
                None,
                &["\"VOLT\""],
                Some("no reply within 1000 ms")
            )
        );
        let events = until(&worker, is_reading);
        let failed = failures(&events);
        assert!(failed.is_empty(), "{failed:?}");
        drop(worker);
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn a_reply_too_long_for_a_line_is_an_error_and_the_polls_stay_in_step() {
        let fake = answering("HCOPy:SDUMp:DATA?", || Answer::Line("x".repeat(70_000)));
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        worker.send(Command::Query("HCOPy:SDUMp:DATA?".to_string()));
        let Event::Console { error, reply, .. } = console_result(&worker) else {
            unreachable!("`console_result` gives a console result");
        };
        assert!(error.is_some(), "{reply:?}");
        assert_eq!(reply, None);
        // Either the proof found the identity behind the rest of the line and the polls go on,
        // or the session ends with the proof's error; never a reading of another reply.
        let events = until(&worker, |event| {
            is_reading(event)
                || matches!(
                    event,
                    Event::ConnectionStateChanged(ConnectionState::Error(_))
                )
        });
        for event in &events {
            if let Event::Reading(reading) = event {
                let sent = (reading.number.as_str(), reading.token.as_str());
                assert_eq!(sent, ("7.50817322E+01", "VDC"));
            }
        }
    }

    #[test]
    fn a_console_line_whose_proof_fails_ends_the_session() {
        let fake = second_identity(Answer::Silent);
        let worker = worker();
        connect(&worker, config(&fake, 200));
        worker.send(Command::Query("FUNCtion?".to_string()));
        assert_eq!(
            console_result(&worker),
            console("FUNCtion?", Some("\"VOLT\""), &[], None)
        );
        let unproven = super::Error::Unproven.to_string();
        assert_eq!(label(&next(&worker)), format!("Error {unproven}"));
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        drop(worker);
        assert_eq!(fake.connections(), 1);
    }

    #[test]
    fn the_worker_never_sends_what_the_console_refuses() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        connect(&worker, config(&fake, 2000));
        let refused = [
            (Command::Send("SYSTem:REMote".to_string()), REFUSED_REMOTE),
            (Command::Send("syst:rem".to_string()), REFUSED_REMOTE),
            (Command::Query(":SYSTEM:REMOTE".to_string()), REFUSED_REMOTE),
            (Command::Send("*CLS;SYST:REM".to_string()), REFUSED_REMOTE),
            (Command::Send("*IDN?".to_string()), REFUSED_QUERY_AS_SEND),
        ];
        for (command, text) in refused {
            let (Command::Send(line) | Command::Query(line)) = command.clone() else {
                unreachable!("a console line");
            };
            worker.send(command);
            assert_eq!(
                console_result(&worker),
                console(&line, None, &[], Some(text))
            );
        }
        drop(worker);
        let lines = sent_lines(&fake);
        for line in [
            "SYSTem:REMote",
            "syst:rem",
            ":SYSTEM:REMOTE",
            "*CLS;SYST:REM",
        ] {
            assert!(!lines.iter().any(|sent| sent == line), "{line}");
        }
        // The one `*IDN?` of the connect: no proof follows a line that did not leave.
        let identities = lines.iter().filter(|sent| *sent == "*IDN?").count();
        assert_eq!(identities, 1, "{lines:?}");
    }

    #[test]
    fn a_console_line_without_a_connection_is_answered_as_not_connected() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        worker.send(Command::Query("FUNCtion?".to_string()));
        assert_eq!(
            next(&worker),
            console("FUNCtion?", None, &[], Some("Not connected"))
        );
        worker.send(Command::Send("VOLTage:DC:NPLC 0.4".to_string()));
        assert_eq!(
            next(&worker),
            console("VOLTage:DC:NPLC 0.4", None, &[], Some("Not connected"))
        );
        drop(worker);
        assert_eq!(fake.connections(), 0);
    }

    #[test]
    fn a_write_without_a_connection_sends_nothing() {
        let fake = FakeMultimeter::start(settable());
        let worker = worker();
        worker.send(Command::Write(Write::Function(Function::DcCurrent)));
        assert_eq!(
            worker.receiver().recv_timeout(QUIET),
            Err(RecvTimeoutError::Timeout)
        );
        drop(worker);
        assert_eq!(fake.connections(), 0);
    }
}
