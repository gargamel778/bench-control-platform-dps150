//! The multimeter as the shell holds it: the handle of its worker, what the worker reported, the
//! statistics and the trend of its readings, its settings and the session state of its page. Only
//! the instrument sends to its worker: the handle is a private field, and the page calls the
//! instrument. The log lines it writes carry its device id as the source.

use std::collections::VecDeque;

use eframe::egui::Context;

use super::MultimeterUi;
use super::console::{self, Console, Entry};
use super::stats::Stats;
use super::trend::Sample;
use super::values::{self, Shown};
use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::{Instrument, Shell};
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::{ConnectionState, Wake};
use crate::devices::rigol_dm858::demo;
use crate::devices::rigol_dm858::model::{
    Config, DEFAULT_PORT, DEFAULT_TIMEOUT_MS, Identity, Reading, Settling, Setup, TIMEOUT_MS_MAX,
    TIMEOUT_MS_MIN, WRITES_REVISION, Write, console_refusal,
};
use crate::devices::rigol_dm858::runtime::{Command, Event, MultimeterHandle};
use crate::devices::{DeviceEntry, Status};
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// The samples the trend keeps: 1000 s of the two polls a second, more than its longest window.
pub const MAX_HISTORY: usize = 2_000;

// The keys of the multimeter's settings in its table `[devices.<id>]`; it has no flat keys.
const HOST: &str = "host";
const PORT: &str = "port";
const TIMEOUT_MS: &str = "timeout_ms";

/// Whether the app writes to the multimeter. A multimeter whose device nobody confirmed on the
/// instrument starts locked: no write and no line of the console leaves the app for it until the
/// user unlocks control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    /// Verified: the app writes to it.
    Free,
    /// Experimental: the page only reads.
    Locked,
    /// Experimental, and the user unlocked control for the revision of the writes this build
    /// sends (`WRITES_REVISION`).
    Unlocked,
}

/// The key of the multimeter's settings table that keeps the user's unlock: the mark of the
/// revision of the writes it vouched for, `revision <n>`.
pub(crate) const UNLOCK_KEY: &str = "unlocked";

/// The mark an unlock is kept for: the revision of the writes of this build.
fn unlock_mark() -> String {
    format!("revision {WRITES_REVISION}")
}

/// The multimeter's settings, saved with the settings file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MultimeterSettings {
    pub(crate) host: String,
    pub(crate) port: u16,
    /// The reply deadline of each query (ms).
    pub(crate) timeout_ms: u64,
}

impl Default for MultimeterSettings {
    /// No host, the multimeter's port and reply deadline.
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_PORT,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }
}

impl MultimeterSettings {
    /// Each value under its key for the settings file; none for a number TOML cannot hold.
    fn values(&self) -> Vec<(&'static str, toml::Value)> {
        let values = [
            (HOST, toml::Value::try_from(&self.host)),
            (PORT, toml::Value::try_from(self.port)),
            (TIMEOUT_MS, toml::Value::try_from(self.timeout_ms)),
        ];
        let values = values.into_iter();
        let values = values.filter_map(|(key, value)| Some((key, value.ok()?)));
        values.collect()
    }
}

pub(crate) struct MultimeterInstrument {
    entry: &'static DeviceEntry,
    handle: MultimeterHandle,
    pub(crate) connection: ConnectionState,
    /// What the multimeter said of itself on this connection.
    pub(crate) identity: Option<Identity>,
    /// The last reading of the current connection; none before the first and after a change of
    /// the connection.
    pub(crate) reading: Option<Reading>,
    /// The last setup the worker read on this connection; none while the multimeter is in a
    /// function whose setup the driver does not read.
    pub(crate) setup: Option<Setup>,
    /// The last poll failed: the reading is the one before.
    pub(crate) stale: bool,
    /// The reading is shown as waiting for the first value of its function (`Settling`).
    pub(crate) waiting: bool,
    /// The statistics of the values since the last restart: a connect, a change of function or
    /// Reset. A disconnect keeps them.
    pub(crate) stats: Stats,
    /// The samples since the statistics restarted, oldest first, for the trend; at most
    /// `MAX_HISTORY`.
    pub(crate) history: VecDeque<Sample>,
    /// The window of the trend in seconds, one of `trend::WINDOWS`.
    pub(crate) trend_window_s: f64,
    pub(crate) settings: MultimeterSettings,
    pub(crate) ui: MultimeterUi,
    /// Which replies without a value count as waiting; new with each connection.
    settling: Settling,
    /// Whether the app writes to it; nothing that writes or sends a line of the console leaves
    /// while it is locked.
    pub(crate) control: Control,
    /// What the band says of the last write the multimeter did not take, until the next pick or
    /// a change of the connection.
    pub(crate) notice: Option<String>,
    /// The console's entries, also while the drawer is closed.
    pub(crate) console: Console,
}

impl MultimeterInstrument {
    /// The multimeter `entry`. With a `wake` it starts its worker, which calls `wake` after every
    /// event; without one, as in demo mode, it holds an idle handle and a Connect reaches
    /// nothing. Its settings are the defaults until `load_settings`.
    pub(crate) fn new(entry: &'static DeviceEntry, wake: Option<Wake>) -> Self {
        let handle = match wake {
            Some(wake) => MultimeterHandle::spawn(wake),
            None => MultimeterHandle::idle(),
        };
        let control = if entry.status == Status::Experimental {
            Control::Locked
        } else {
            Control::Free
        };
        Self {
            entry,
            handle,
            connection: ConnectionState::Disconnected,
            identity: None,
            reading: None,
            setup: None,
            stale: false,
            waiting: false,
            stats: Stats::default(),
            history: VecDeque::new(),
            trend_window_s: 300.0,
            settings: MultimeterSettings::default(),
            ui: MultimeterUi::default(),
            settling: Settling::default(),
            control,
            notice: None,
            console: Console::default(),
        }
    }

    /// Connected and control not locked: a write would reach the multimeter. The page's controls
    /// that write have their lists only while it holds.
    pub(crate) fn writable(&self) -> bool {
        self.connection == ConnectionState::Connected && self.control != Control::Locked
    }

    /// Sends `write` to the worker, which writes it between two polls and reads the setup back;
    /// clears the notice. Nothing unless `writable`. Keeps nothing of the write: the band goes on
    /// showing what the multimeter reports.
    pub(crate) fn set(&mut self, write: Write) {
        if !self.writable() {
            return;
        }
        self.notice = None;
        self.handle.send(Command::Write(write));
    }

    /// The user unlocks locked control: the app may write to the multimeter from now on, and the
    /// next save keeps the unlock with the revision of the writes. Nothing unless locked.
    pub(crate) fn unlock(&mut self, shell: &mut Shell<'_>) {
        if self.control != Control::Locked {
            return;
        }
        self.control = Control::Unlocked;
        shell.record(self.entry.id, LogLevel::Info, "Control unlocked");
        shell.mark_settings_changed();
    }

    /// Remote: the worker closes the connection and opens it again, which locks the multimeter's
    /// keys after Local; also while control is locked, since it sends nothing Connect does not.
    /// Drops the notice. Nothing without a connection.
    pub(crate) fn remote(&mut self) {
        if self.connection != ConnectionState::Connected {
            return;
        }
        self.notice = None;
        self.handle.send(Command::Reconnect);
    }

    /// Sends the console's field as a command: `console_line(true)`.
    pub(crate) fn console_send(&mut self) {
        self.console_line(true);
    }

    /// Sends the console's field as a query: `console_line(false)`.
    pub(crate) fn console_query(&mut self) {
        self.console_line(false);
    }

    /// The console's field as a command (`send`) or a query. Nothing unless `writable`, nothing for
    /// a field of blanks. A line `console_refusal` refuses is an entry with the refusal as its
    /// error, and the field keeps its text; else the trimmed line is remembered for the arrow
    /// keys, the field emptied and the line sent. Its entry comes with its `Event::Console`.
    fn console_line(&mut self, send: bool) {
        if !self.writable() {
            return;
        }
        let line = self.console.input.trim().to_string();
        if line.is_empty() {
            return;
        }
        if let Some(refusal) = console_refusal(&self.console.input, send) {
            self.console.push(Entry {
                time: console::clock(),
                line,
                reply: None,
                late: Vec::new(),
                error: Some(refusal.to_string()),
            });
            return;
        }
        self.console.remember(&line);
        self.console.input.clear();
        let command = if send {
            Command::Send(line)
        } else {
            Command::Query(line)
        };
        self.handle.send(command);
    }

    /// Closes the connection, which frees the multimeter's keys.
    pub(crate) fn disconnect(&mut self) {
        self.handle.send(Command::Disconnect);
    }

    /// Restarts the statistics and the trend; sends nothing: the multimeter's own statistics are
    /// not these.
    pub(crate) fn reset(&mut self) {
        self.stats = Stats::default();
        self.history.clear();
    }

    /// Takes `reading` as the last one, `waiting` already set for it, from the worker or the
    /// demo. A token other than the last reading's restarts the statistics and the trend. Then
    /// what the band shows of it decides: a value enters the statistics and the trend in its base
    /// unit, a reply out of range is counted apart and leaves a gap in the trend, a reading shown
    /// as waiting or as sent adds nothing.
    fn take_reading(&mut self, reading: Reading) {
        let last = self.reading.as_ref().map(|last| last.token.as_str());
        if last != Some(reading.token.as_str()) {
            self.reset();
        }
        let (t, value, function) = (reading.t, reading.base_value(), reading.function());
        self.reading = Some(reading);
        let sample = match (values::shown(self), function, value) {
            (Shown::Value { .. }, Some(function), Some(value)) => {
                self.stats.add(function, value);
                Some(value)
            }
            (Shown::Word(_), _, _) => {
                self.stats.add_out_of_range();
                None
            }
            _ => return,
        };
        if self.history.len() == MAX_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(Sample { t, value: sample });
    }

    /// Forgets what the connection before reported: a reading, a setup or an identity of it is
    /// never shown as current.
    fn forget_the_connection(&mut self) {
        self.identity = None;
        self.reading = None;
        self.setup = None;
        self.stale = false;
        self.waiting = false;
    }

    /// A demo reading with its setup, shown as waiting or not; it enters the statistics and the
    /// trend as one from the worker does.
    fn put_in(&mut self, (reading, setup): (Reading, Option<Setup>), waiting: bool) {
        self.waiting = waiting;
        self.take_reading(reading);
        self.setup = setup;
        self.stale = false;
    }

    /// Replaces its handle: a test gives it a probe.
    #[cfg(test)]
    pub(crate) fn set_handle(&mut self, handle: MultimeterHandle) {
        self.handle = handle;
    }

    /// Whether its handle reaches a worker or a probe: it is not idle.
    #[cfg(test)]
    pub(crate) fn has_worker(&self) -> bool {
        !self.handle.is_idle()
    }
}

/// The notice of a typed write that the setup read after it does not show.
fn not_taken(write: Write) -> String {
    let what = match write {
        Write::Function(function) => function.label().to_string(),
        Write::AutoRange(_) => "auto range".to_string(),
        Write::Range(function, range) => {
            format!("the range {}", values::range_text(range, function))
        }
        Write::Rate(_, rate) => format!("the rate {}", rate.label()),
    };
    format!("The multimeter did not take {what}")
}

impl Instrument for MultimeterInstrument {
    fn entry(&self) -> &'static DeviceEntry {
        self.entry
    }

    /// Sends nothing: the multimeter is asked nothing before Connect.
    fn start(&mut self) {}

    fn drain(&mut self, shell: &mut Shell<'_>, _ctx: &Context) {
        let source = self.entry.id;
        while let Ok(event) = self.handle.receiver().try_recv() {
            match event {
                Event::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            shell.record(source, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            shell.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            shell.record(source, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            shell.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    self.forget_the_connection();
                    // An arming of Reset and a notice are for the connection they came in.
                    self.ui.reset_armed = None;
                    self.notice = None;
                    if state == ConnectionState::Connected {
                        // A new connection waits for the first value anew, and its readings'
                        // times start at zero: the statistics and the trend restart. A
                        // disconnect keeps them, as the last session's.
                        self.settling = Settling::default();
                        self.reset();
                    }
                    self.connection = state;
                }
                Event::Identity(identity) => {
                    let message = format!(
                        "{}, serial {}, firmware {}",
                        identity.model, identity.serial, identity.firmware
                    );
                    shell.record(source, LogLevel::Info, message);
                    self.identity = Some(identity);
                }
                Event::Setup(setup) => self.setup = setup,
                Event::Reading(reading) => {
                    self.waiting = self.settling.take(&reading);
                    self.stale = false;
                    self.take_reading(reading);
                }
                Event::PollFailed(error) => {
                    self.stale = true;
                    let message = format!("Reading failed: {error}");
                    shell.record(source, LogLevel::Error, message);
                }
                Event::NotTaken(write) => {
                    let notice = not_taken(write);
                    shell.record(source, LogLevel::Warn, notice.clone());
                    self.notice = Some(notice);
                }
                // The same multimeter on a new connection: the statistics, the trend, the
                // reading, the setup and the identity stay.
                Event::Reconnected => shell.record(
                    source,
                    LogLevel::Info,
                    "Remote: the connection was closed and opened again",
                ),
                Event::Console {
                    line,
                    reply,
                    late,
                    error,
                } => {
                    if let Some(reply) = &reply {
                        shell.record(source, LogLevel::Info, format!("{line} -> {reply}"));
                    }
                    if let Some(error) = &error {
                        shell.record(source, LogLevel::Error, format!("{line}: {error}"));
                    }
                    for text in &late {
                        let message = format!("{line}: late reply dropped: {text}");
                        shell.record(source, LogLevel::Warn, message);
                    }
                    self.console.push(Entry {
                        time: console::clock(),
                        line,
                        reply,
                        late,
                        error,
                    });
                }
            }
        }
    }

    /// Nothing waits for a frame.
    fn tick(&mut self, _shell: &mut Shell<'_>, _ctx: &Context) {}

    fn summary(&self) -> TabSummary {
        let shown = values::shown(self);
        super::summary(self.entry, &self.connection, self.reading.as_ref(), &shown)
    }

    /// Connects to the host, port and reply deadline of its settings; without a host it says so
    /// and sends nothing.
    fn connect(&mut self, shell: &mut Shell<'_>) {
        let host = self.settings.host.trim();
        if host.is_empty() {
            shell.record(
                self.entry.id,
                LogLevel::Warn,
                "Enter the multimeter's host name or IP address first.",
            );
            return;
        }
        self.handle.send(Command::Connect(Config {
            host: host.to_string(),
            port: self.settings.port,
            timeout_ms: self.settings.timeout_ms,
        }));
    }

    /// Connect; the multimeter's tab has no Scan.
    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction) {
        match action {
            TabAction::Connect => self.connect(shell),
        }
    }

    /// Each value from its table `[devices.<id>]`; one missing or of the wrong type there is its
    /// default, as is a port outside 1 to 65535. A reply deadline outside its range is brought to
    /// the nearer end. Control that is not free is unlocked if the table's `unlocked` is the mark
    /// of this build's writes, else locked.
    fn load_settings(&mut self, settings: &AppSettings) {
        let table = settings.devices.get(self.entry.id);
        let value = |key: &str| table.and_then(|table| table.get(key));
        let defaults = MultimeterSettings::default();
        let host = value(HOST).and_then(toml::Value::as_str);
        let port = value(PORT).and_then(toml::Value::as_integer);
        let port = port.and_then(|port| u16::try_from(port).ok());
        let timeout_ms = value(TIMEOUT_MS).and_then(toml::Value::as_integer);
        // A negative deadline is below the range too.
        let timeout_ms = timeout_ms.map(|ms| u64::try_from(ms).unwrap_or(0));
        self.settings = MultimeterSettings {
            host: host.map_or(defaults.host, str::to_string),
            port: port.filter(|port| *port != 0).unwrap_or(defaults.port),
            timeout_ms: timeout_ms.map_or(defaults.timeout_ms, |ms| {
                ms.clamp(TIMEOUT_MS_MIN, TIMEOUT_MS_MAX)
            }),
        };
        if self.control != Control::Free {
            let stored = value(UNLOCK_KEY).and_then(toml::Value::as_str);
            self.control = if stored == Some(unlock_mark().as_str()) {
                Control::Unlocked
            } else {
                Control::Locked
            };
        }
    }

    /// Each value into its table `[devices.<id>]`, whose other keys stay. Unlocked control also
    /// writes its mark as `unlocked`; locked or free control leaves what is there.
    fn store_settings(&self, settings: &mut AppSettings) {
        let table = settings.devices.entry(self.entry.id.to_string());
        let table = table.or_default();
        for (key, value) in self.settings.values() {
            table.insert(key.to_string(), value);
        }
        if self.control == Control::Unlocked {
            table.insert(UNLOCK_KEY.to_string(), toml::Value::String(unlock_mark()));
        }
    }

    /// Connected with its identity, its setup and five minutes of readings in the statistics and
    /// the trend; with `Mixed` the connect failed.
    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        self.settings.host = demo::HOST.to_string();
        match variant {
            DemoVariant::Connected => {
                self.connection = ConnectionState::Connected;
                self.identity = Some(demo::identity());
                self.setup = Some(demo::setup());
                self.waiting = false;
                for reading in demo::readings() {
                    self.take_reading(reading);
                }
            }
            DemoVariant::Mixed => {
                let error = demo::CONNECT_ERROR.to_string();
                self.connection = ConnectionState::Error(error);
                shell.record(self.entry.id, LogLevel::Error, demo::CONNECT_ERROR);
            }
        }
    }

    /// Off as after Disconnect, which keeps the statistics and the trend; a reading with its
    /// setup of a rarer view, which restarts them with a new function; the widest texts; Reset
    /// armed at time 0; control locked, as an experimental multimeter starts; the list of the
    /// function chip open; the console's drawer open with the demo's entries.
    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) {
        match state {
            DemoState::MultimeterOff => {
                // What the worker reports after Disconnect.
                self.connection = ConnectionState::Disconnected;
                self.forget_the_connection();
                shell.record(self.entry.id, LogLevel::Info, "Disconnected");
            }
            DemoState::MultimeterOverload => self.put_in(demo::overload(), false),
            DemoState::MultimeterAc => self.put_in(demo::ac(), false),
            DemoState::MultimeterOhm => self.put_in(demo::ohm(), false),
            DemoState::MultimeterRaw => self.put_in(demo::raw(), false),
            DemoState::MultimeterWaiting => self.put_in(demo::waiting(), true),
            DemoState::MultimeterWide => {
                self.put_in(demo::wide(), false);
                self.identity = Some(demo::wide_identity());
                self.settings.host = demo::WIDE_HOST.to_string();
            }
            DemoState::MultimeterArmed => self.ui.reset_armed = Some(0.0),
            // Locked, whatever its status.
            DemoState::MultimeterLocked => self.control = Control::Locked,
            DemoState::MultimeterList => self.ui.open_list = Some(super::band::FUNCTION),
            DemoState::MultimeterConsole => {
                self.ui.console_open = true;
                for (time, line, reply, error) in demo::CONSOLE {
                    self.console.push(Entry {
                        time: time.to_string(),
                        line: line.to_string(),
                        reply: reply.map(str::to_string),
                        late: Vec::new(),
                        error: error.map(str::to_string),
                    });
                }
            }
            _ => {}
        }
    }

    /// The multimeter page, drawn from this instrument.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        super::show(self, shell, ctx);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Control, MAX_HISTORY, MultimeterInstrument, MultimeterSettings, UNLOCK_KEY};
    use crate::app::capture::DemoState;
    use crate::app::instrument::Instrument;
    use crate::core::logging::LogLevel;
    use crate::core::settings::AppSettings;
    use crate::core::types::ConnectionState;
    use crate::devices::rigol_dm858::model::{Function, Rate, Reading, Write};
    use crate::devices::rigol_dm858::runtime::{Command, Event};
    use crate::devices::rigol_dm858::{self, demo};
    use crate::devices::{DeviceEntry, Status};
    use crate::ui::console::multimeter::band;
    use crate::ui::console::multimeter::stats::Stats;
    use crate::ui::console::multimeter::trend::Sample;
    use crate::ui::console::multimeter::values::{self, Shown};
    use crate::ui::console::tab_bar::TabAction;
    use crate::ui::console::testing::{Bench, Driver};

    /// The source of the multimeter's log lines: its id.
    const SOURCE: &str = "rigol-dm858";
    /// The DM858 as an experimental multimeter, which starts locked; the DM858 is verified.
    static EXPERIMENTAL: DeviceEntry = DeviceEntry {
        status: Status::Experimental,
        ..rigol_dm858::ENTRY
    };
    /// The notice of a write the multimeter did not take, in the band.
    const NOTICE: &str = "multimeter.band.notice";

    /// A reading at `t` as the multimeter sent `number` and `token` on the range the fake
    /// answers for it: 100 mV in DC voltage, 100 uA in DC current, none in the other functions.
    fn sent(t: f64, number: &str, token: &str) -> Reading {
        let range = match token {
            "VDC" => Some(0.1),
            "ADC" => Some(1e-4),
            _ => None,
        };
        Reading {
            t,
            value: number.parse().unwrap(),
            number: number.to_string(),
            token: token.to_string(),
            range,
        }
    }

    /// Delivers `events` as the worker sends them, then runs a frame.
    fn deliver(bench: &mut Bench, events: impl IntoIterator<Item = Event>) {
        for event in events {
            bench.multimeter_events.send(event).unwrap();
        }
        bench.frame();
    }

    /// The statistics and the history of the multimeter of `bench`.
    fn taken(bench: &Bench) -> (Stats, Vec<Sample>) {
        let inst = bench.multimeter_inst();
        (inst.stats, inst.history.iter().copied().collect())
    }

    #[test]
    fn a_wake_starts_the_worker_and_none_leaves_the_handle_idle() {
        // The worker waits for a Connect and sends nothing; dropping the instrument ends it.
        let started = MultimeterInstrument::new(&rigol_dm858::ENTRY, Some(Arc::new(|| {})));
        assert!(started.has_worker());
        assert!(!MultimeterInstrument::new(&rigol_dm858::ENTRY, None).has_worker());
    }

    #[test]
    fn readings_feed_the_statistics_and_the_trend() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let connected = Event::ConnectionStateChanged(ConnectionState::Connected);
        deliver(&mut bench, [connected.clone()]);
        assert_eq!(taken(&bench), (Stats::default(), Vec::new()));
        let reading = |t: f64, number: &str, token: &str| Event::Reading(sent(t, number, token));

        // Waiting for the first value: nothing.
        let no_value = "9.90000000E+37";
        deliver(
            &mut bench,
            [reading(0.0, no_value, "VDC"), reading(0.5, no_value, "VDC")],
        );
        assert_eq!(taken(&bench), (Stats::default(), Vec::new()));

        // Two values.
        deliver(
            &mut bench,
            [
                reading(1.0, "2.16183146E+01", "VDC"),
                reading(1.5, "8.96755442E+01", "VDC"),
            ],
        );
        // In V: the numbers are mV on the 100 mV range.
        let (stats, history) = taken(&bench);
        assert_eq!(stats.samples, 2);
        let (low, high) = (21.6183146 * 1e-3, 89.6755442 * 1e-3);
        assert_eq!((stats.min(), stats.max()), (Some(low), Some(high)));
        let with_value = |t: f64, value: f64| Sample {
            t,
            value: Some(value),
        };
        let two = vec![with_value(1.0, low), with_value(1.5, high)];
        assert_eq!(history, two);

        // Out of range: counted apart, a sample without a value.
        deliver(&mut bench, [reading(2.0, no_value, "VDC")]);
        let (stats, history) = taken(&bench);
        assert_eq!((stats.samples, stats.out_of_range), (2, 1));
        assert_eq!(history.len(), 3);
        assert_eq!(
            history[2],
            Sample {
                t: 2.0,
                value: None
            }
        );

        // A new function, waiting: both empty.
        deliver(&mut bench, [reading(2.5, no_value, "ADC")]);
        assert_eq!(taken(&bench), (Stats::default(), Vec::new()));
        deliver(&mut bench, [reading(3.0, "-7.85717391E-04", "ADC")]);
        let (stats, history) = taken(&bench);
        assert_eq!(stats.samples, 1);
        assert_eq!(stats.function(), Some(Function::DcCurrent));
        assert_eq!(history, [with_value(3.0, -7.85717391E-04 * 1e-6)]);

        // Shown as sent: both empty, also after a second one; a frequency always.
        for t in [3.5, 4.0] {
            deliver(&mut bench, [reading(t, "9.99990526E+01", "FREQ")]);
            assert_eq!(taken(&bench), (Stats::default(), Vec::new()), "{t}");
        }
        // A capacitance has its unit: in F.
        let capacitance = Reading {
            range: Some(1e-6),
            ..sent(4.25, "1.41080058E-01", "CAP")
        };
        deliver(&mut bench, [Event::Reading(capacitance)]);
        let (stats, history) = taken(&bench);
        assert_eq!(stats.function(), Some(Function::Capacitance));
        assert_eq!(history, [with_value(4.25, 1.41080058E-01 * 1e-6)]);

        // A disconnect keeps both; a new connection empties them.
        deliver(
            &mut bench,
            [
                reading(4.5, "2.16183146E+01", "VDC"),
                reading(5.0, "2.16183147E+01", "VDC"),
            ],
        );
        let before = taken(&bench);
        assert_eq!((before.0.samples, before.1.len()), (2, 2));
        let disconnected = Event::ConnectionStateChanged(ConnectionState::Disconnected);
        deliver(&mut bench, [disconnected]);
        assert_eq!(taken(&bench), before);
        deliver(&mut bench, [connected]);
        assert_eq!(taken(&bench), (Stats::default(), Vec::new()));
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    #[test]
    fn the_history_keeps_its_newest_samples() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let connected = Event::ConnectionStateChanged(ConnectionState::Connected);
        let values = (0..MAX_HISTORY + 5).map(|index| {
            let t = index as f64 * 0.5;
            Event::Reading(sent(t, &demo::number(10.0 + t / 1e4), "VDC"))
        });
        deliver(&mut bench, std::iter::once(connected).chain(values));
        let inst = bench.multimeter_inst();
        assert_eq!(inst.history.len(), MAX_HISTORY);
        let newest = (MAX_HISTORY + 4) as f64 * 0.5;
        assert_eq!(inst.history.back().map(|sample| sample.t), Some(newest));
        assert_eq!(inst.history.front().map(|sample| sample.t), Some(2.5));
        // The statistics count every value.
        assert_eq!(inst.stats.samples, (MAX_HISTORY + 5) as u64);
    }

    #[test]
    fn the_demo_states_feed_the_statistics() {
        use DemoState::*;
        let of = |states: &[DemoState]| {
            let bench = Bench::multimeter([1440.0, 900.0], states);
            let inst = bench.multimeter_inst();
            let last = inst.history.back().copied();
            (
                inst.stats.samples,
                inst.stats.out_of_range,
                inst.history.len(),
                last,
            )
        };
        let demo = demo::readings();
        let newest = demo.last().map(|reading| Sample {
            t: reading.t,
            value: Some(reading.value),
        });
        assert_eq!(of(&[]), (600, 0, 600, newest));
        // Out of range in the demo's function: its statistics stay, one sample apart.
        let gap = Some(Sample {
            t: 300.0,
            value: None,
        });
        assert_eq!(of(&[MultimeterOverload]), (600, 1, 601, gap));
        // A new function restarts them.
        let one = |value: f64| {
            Some(Sample {
                t: 300.0,
                value: Some(value),
            })
        };
        assert_eq!(of(&[MultimeterAc]), (1, 0, 1, one(230.41)));
        assert_eq!(of(&[MultimeterOhm]), (1, 0, 1, one(4702.3)));
        assert_eq!(of(&[MultimeterWide]), (1, 0, 1, one(-1.2e5)));
        // A frequency, shown as sent, adds nothing.
        assert_eq!(of(&[MultimeterRaw]), (0, 0, 0, None));
        assert_eq!(of(&[MultimeterWaiting]), (0, 0, 0, None));
        // A disconnect keeps them.
        assert_eq!(of(&[MultimeterOff]), (600, 0, 600, newest));
        // The mixed demo never connected.
        let mixed = Bench::multimeter_mixed([1440.0, 900.0]);
        let inst = mixed.multimeter_inst();
        assert_eq!((inst.stats, inst.history.len()), (Stats::default(), 0));

        let armed = Bench::multimeter([1440.0, 900.0], &[MultimeterArmed]);
        assert_eq!(armed.multimeter_inst().ui.reset_armed, Some(0.0));
    }

    #[test]
    fn a_change_of_the_connection_disarms_reset() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterArmed]);
        let lost = Event::ConnectionStateChanged(ConnectionState::Error("x".into()));
        deliver(&mut bench, [lost]);
        assert_eq!(bench.multimeter_inst().ui.reset_armed, None);
        assert_eq!(bench.multimeter_inst().stats.samples, 600, "kept");
    }

    /// The log lines of `bench` from the `logged`-th on: source, level and message.
    fn lines_since(bench: &Bench, logged: usize) -> Vec<(&str, LogLevel, &str)> {
        let entries = bench.app.logs.entries().iter().skip(logged);
        entries
            .map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()))
            .collect()
    }

    #[test]
    fn connect_sends_the_settings() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.multimeter_inst_mut().settings = MultimeterSettings {
            host: " 192.168.1.60 ".to_string(),
            port: 5025,
            timeout_ms: 1000,
        };
        bench.with_multimeter(|multimeter, shell| multimeter.connect(shell));
        let sent = bench.multimeter_sent();
        let [Command::Connect(config)] = &sent[..] else {
            panic!("sent {sent:?}");
        };
        let sent = (config.host.as_str(), config.port, config.timeout_ms);
        assert_eq!(sent, ("192.168.1.60", 5025, 1000));
        // The tab's Connect does the same.
        bench.with_multimeter(|multimeter, shell| multimeter.tab_action(shell, TabAction::Connect));
        assert!(matches!(
            &bench.multimeter_sent()[..],
            [Command::Connect(_)]
        ));
        // Start sends nothing: the multimeter is asked nothing before Connect.
        bench.multimeter_inst_mut().start();
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    #[test]
    fn connect_without_a_host_warns_and_sends_nothing() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.multimeter_inst_mut().settings.host = "  ".to_string();
        let logged = bench.app.logs.entries().len();
        bench.with_multimeter(|multimeter, shell| multimeter.connect(shell));
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
        let warning = "Enter the multimeter's host name or IP address first.";
        assert_eq!(
            lines_since(&bench, logged),
            [(SOURCE, LogLevel::Warn, warning)]
        );
    }

    #[test]
    fn settings_out_of_range_load_as_defaults_or_bounds() {
        let mut multimeter = MultimeterInstrument::new(&rigol_dm858::ENTRY, None);
        let mut load = |table: &str| {
            let mut settings = AppSettings::default();
            let table: toml::Table = table.parse().unwrap();
            settings.devices.insert(SOURCE.to_string(), table);
            multimeter.load_settings(&settings);
            let loaded = &multimeter.settings;
            (loaded.host.clone(), loaded.port, loaded.timeout_ms)
        };
        let host = |host: &str| host.to_string();
        let wrong = "host = 5\nport = 70000\ntimeout_ms = 5";
        assert_eq!(load(wrong), (host(""), 5025, 200));
        assert_eq!(load("timeout_ms = 60000").2, 5000);
        assert_eq!(load("timeout_ms = -1").2, 200);
        assert_eq!(load("timeout_ms = 1000.5").2, 1000);
        assert_eq!(load("port = \"x\"").1, 5025);
        assert_eq!(load("port = 0").1, 5025);
        assert_eq!(load("port = -1").1, 5025);
        let right = "host = \"192.168.1.60\"\nport = 5555\ntimeout_ms = 300";
        assert_eq!(load(right), (host("192.168.1.60"), 5555, 300));
        assert_eq!(load(""), (host(""), 5025, 1000));

        // No table: the defaults.
        multimeter.load_settings(&AppSettings::default());
        assert_eq!(multimeter.settings, MultimeterSettings::default());

        // Stored into its table, whose other keys stay.
        let mut settings = AppSettings::default();
        let table: toml::Table = "note = \"x\"\nport = 1".parse().unwrap();
        settings.devices.insert(SOURCE.to_string(), table);
        multimeter.settings = MultimeterSettings {
            host: demo::HOST.to_string(),
            port: 5025,
            timeout_ms: 1000,
        };
        multimeter.store_settings(&mut settings);
        let expected: toml::Table =
            "note = \"x\"\nhost = \"192.168.1.60\"\nport = 5025\ntimeout_ms = 1000"
                .parse()
                .unwrap();
        assert_eq!(settings.devices[SOURCE], expected);
        assert_eq!(settings.devices.len(), 1, "no other table");
    }

    #[test]
    fn an_experimental_multimeter_starts_locked() {
        let made = MultimeterInstrument::new(&EXPERIMENTAL, None);
        assert_eq!(made.control, Control::Locked);
        // The DM858 is verified: free.
        assert_eq!(rigol_dm858::ENTRY.status, Status::Verified);
        let verified = MultimeterInstrument::new(&rigol_dm858::ENTRY, None);
        assert_eq!(verified.control, Control::Free);

        // In the app: the experimental one locked, the DM858 free, and locked by the demo state.
        let bench = Bench::with_extra(&EXPERIMENTAL, [1440.0, 900.0], &[]);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        let bench = Bench::multimeter([1440.0, 900.0], &[]);
        assert_eq!(bench.multimeter_inst().control, Control::Free);
        let bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterLocked]);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
    }

    #[test]
    fn the_unlock_is_kept_with_its_revision() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterLocked]);
        let logged = bench.app.logs.entries().len();
        bench.with_multimeter(|multimeter, shell| multimeter.unlock(shell));
        assert_eq!(bench.multimeter_inst().control, Control::Unlocked);
        let unlocked = [(SOURCE, LogLevel::Info, "Control unlocked")];
        assert_eq!(lines_since(&bench, logged), unlocked);
        // A second unlock logs nothing.
        bench.with_multimeter(|multimeter, shell| multimeter.unlock(shell));
        assert_eq!(lines_since(&bench, logged), unlocked);

        // Stored beside the connection's settings.
        let mut settings = AppSettings::default();
        bench.multimeter_inst().store_settings(&mut settings);
        let table = &settings.devices[SOURCE];
        assert_eq!(table[UNLOCK_KEY].as_str(), Some("revision 1"));
        for key in ["host", "port", "timeout_ms"] {
            assert!(table.contains_key(key), "{key}");
        }
        // Loaded from them: unlocked.
        let mut loaded = MultimeterInstrument::new(&EXPERIMENTAL, None);
        loaded.load_settings(&settings);
        assert_eq!(loaded.control, Control::Unlocked);

        // Another revision, a number, a flag or no key: locked, and the key stays as it was.
        let with = |value: &str| {
            let mut settings = AppSettings::default();
            let table: toml::Table = format!("host = \"x\"\n{value}").parse().unwrap();
            settings.devices.insert(SOURCE.to_string(), table);
            settings
        };
        for value in [
            "unlocked = \"revision 0\"",
            "unlocked = \"revision 2\"",
            "unlocked = 1",
            "unlocked = true",
            "",
        ] {
            let mut settings = with(value);
            let before = settings.devices[SOURCE].get(UNLOCK_KEY).cloned();
            let mut inst = MultimeterInstrument::new(&EXPERIMENTAL, None);
            inst.load_settings(&settings);
            assert_eq!(inst.control, Control::Locked, "{value}");
            inst.store_settings(&mut settings);
            let after = settings.devices[SOURCE].get(UNLOCK_KEY).cloned();
            assert_eq!(after, before, "{value}");
        }
        // A locked one loaded after an unlocked one is locked again.
        let mut inst = MultimeterInstrument::new(&EXPERIMENTAL, None);
        inst.load_settings(&settings);
        inst.load_settings(&with("unlocked = \"revision 0\""));
        assert_eq!(inst.control, Control::Locked);

        // A free multimeter, the DM858, stays free with any value there and writes no key.
        for value in ["unlocked = \"revision 1\"", "unlocked = 1", ""] {
            let mut free = MultimeterInstrument::new(&rigol_dm858::ENTRY, None);
            free.load_settings(&with(value));
            assert_eq!(free.control, Control::Free, "{value}");
            let mut settings = AppSettings::default();
            free.store_settings(&mut settings);
            assert!(
                !settings.devices[SOURCE].contains_key(UNLOCK_KEY),
                "{value}"
            );
        }
    }

    #[test]
    fn a_write_not_taken_is_a_notice_and_a_warning() {
        use Function::*;
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let chips = |bench: &Bench| -> Vec<String> {
            let chips = band::chips(bench.multimeter_inst()).into_iter();
            chips.map(|chip| chip.text).collect()
        };
        let reported = chips(&bench);
        assert_eq!(reported, ["DC VOLTAGE", "RANGE 10 V", "RATE SLOW"]);
        for (write, text) in [
            (
                Write::Function(DcCurrent),
                "The multimeter did not take DC CURRENT",
            ),
            (
                Write::AutoRange(DcVoltage),
                "The multimeter did not take auto range",
            ),
            (
                Write::Range(DcVoltage, 10.0),
                "The multimeter did not take the range 10 V",
            ),
            (
                Write::Rate(DcVoltage, Rate::Fast),
                "The multimeter did not take the rate FAST",
            ),
        ] {
            deliver(&mut bench, [Event::NotTaken(write)]);
            let last = bench.app.logs.entries().len() - 1;
            assert_eq!(
                lines_since(&bench, last),
                [(SOURCE, LogLevel::Warn, text)],
                "{write:?}"
            );
            assert_eq!(bench.multimeter_inst().notice.as_deref(), Some(text));
            // The band draws it after the chips.
            assert_eq!(bench.texts_in(bench.rect(NOTICE)), [text], "{write:?}");
            let notice = bench.rect(NOTICE);
            for chip in band::chips(bench.multimeter_inst()) {
                let chip = bench.rect(chip.name);
                assert!(notice.left() > chip.right(), "{notice:?} {chip:?}");
            }
            assert_eq!(chips(&bench), reported, "{write:?}");
        }
        // The next pick clears it and sends its write.
        bench.with_multimeter(|multimeter, _| multimeter.set(Write::Function(DcCurrent)));
        bench.frame();
        assert_eq!(bench.multimeter_inst().notice, None);
        assert!(!bench.shown(NOTICE));
        let sent = vec![Command::Write(Write::Function(DcCurrent))];
        assert_eq!(bench.multimeter_sent(), sent);
        assert_eq!(chips(&bench), reported);
    }

    #[test]
    fn a_change_of_the_connection_drops_the_notice() {
        use ConnectionState::*;
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        for state in [Disconnected, Connecting, Connected, Error("x".into())] {
            let not_taken = Event::NotTaken(Write::Function(Function::DcCurrent));
            deliver(&mut bench, [not_taken]);
            assert!(bench.multimeter_inst().notice.is_some());
            deliver(&mut bench, [Event::ConnectionStateChanged(state.clone())]);
            assert_eq!(bench.multimeter_inst().notice, None, "{state:?}");
            assert!(!bench.shown(NOTICE), "{state:?}");
        }
    }

    #[test]
    fn a_reconnect_keeps_the_statistics_and_the_trend() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterLocked]);
        let before = bench.multimeter_inst();
        let (reading, setup, identity) = (
            before.reading.clone(),
            before.setup,
            before.identity.clone(),
        );
        let logged = bench.app.logs.entries().len();
        deliver(&mut bench, [Event::Reconnected]);
        let inst = bench.multimeter_inst();
        assert_eq!((inst.stats.samples, inst.history.len()), (600, 600));
        assert_eq!(inst.connection, ConnectionState::Connected);
        assert_eq!(
            (&inst.reading, &inst.setup, &inst.identity),
            (&reading, &setup, &identity)
        );
        assert_eq!(
            lines_since(&bench, logged),
            [(
                SOURCE,
                LogLevel::Info,
                "Remote: the connection was closed and opened again"
            )]
        );

        // Remote sends the reconnect, also while locked, and drops the notice.
        let not_taken = Event::NotTaken(Write::Function(Function::DcCurrent));
        deliver(&mut bench, [not_taken]);
        assert!(bench.multimeter_inst().notice.is_some());
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        bench.with_multimeter(|multimeter, _| multimeter.remote());
        assert_eq!(bench.multimeter_inst().notice, None);
        assert_eq!(bench.multimeter_sent(), [Command::Reconnect]);
        // Without a connection nothing.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOff]);
        bench.with_multimeter(|multimeter, _| multimeter.remote());
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    #[test]
    fn a_console_result_is_an_entry_and_a_log_line() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let result =
            |line: &str, reply: Option<&str>, late: &[&str], error: Option<&str>| Event::Console {
                line: line.to_string(),
                reply: reply.map(str::to_string),
                late: late.iter().map(|text| text.to_string()).collect(),
                error: error.map(str::to_string),
            };
        for (event, logged) in [
            (
                result("FUNCtion?", Some("\"VOLT\""), &[], None),
                vec![(LogLevel::Info, "FUNCtion? -> \"VOLT\"")],
            ),
            (result("VOLTage:DC:NPLC 0.4", None, &[], None), Vec::new()),
            (
                result(
                    "FUNCtion?",
                    None,
                    &["\"VOLT\"", "1"],
                    Some("no reply within 1000 ms"),
                ),
                vec![
                    (LogLevel::Error, "FUNCtion?: no reply within 1000 ms"),
                    (LogLevel::Warn, "FUNCtion?: late reply dropped: \"VOLT\""),
                    (LogLevel::Warn, "FUNCtion?: late reply dropped: 1"),
                ],
            ),
        ] {
            let before = bench.app.logs.entries().len();
            deliver(&mut bench, [event.clone()]);
            let expected: Vec<(&str, LogLevel, &str)> = logged
                .into_iter()
                .map(|(level, text)| (SOURCE, level, text))
                .collect();
            assert_eq!(lines_since(&bench, before), expected, "{event:?}");
            // The newest entry of the console is the event's, with the time it came.
            let Event::Console {
                line,
                reply,
                late,
                error,
            } = event
            else {
                unreachable!()
            };
            let newest = bench.multimeter_inst().console.entries.back().cloned();
            let newest = newest.expect("an entry");
            assert_eq!(
                (newest.line, newest.reply, newest.late, newest.error),
                (line, reply, late, error)
            );
            assert_eq!(newest.time.len(), 8, "{}", newest.time);
        }
        assert_eq!(bench.multimeter_inst().console.entries.len(), 3);
    }

    #[test]
    fn the_instrument_logs_its_connection_and_drops_the_reading() {
        use ConnectionState::*;
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        assert!(bench.multimeter_inst().reading.is_some(), "the demo's");
        let logged = bench.app.logs.entries().len();
        for state in [Connecting, Connected, Error("x".into()), Disconnected] {
            let event = Event::ConnectionStateChanged(state.clone());
            bench.multimeter_events.send(event).unwrap();
            bench.frame();
            assert_eq!(bench.multimeter_inst().connection, state);
            assert_eq!(bench.multimeter_inst().reading, None, "{state:?}");
            if state == Connected {
                // A reading of the connection is kept until the connection changes.
                let reading = demo::readings().remove(0);
                let event = Event::Reading(reading.clone());
                bench.multimeter_events.send(event).unwrap();
                bench.frame();
                assert_eq!(bench.multimeter_inst().reading, Some(reading));
            }
        }
        let expected = [
            (SOURCE, LogLevel::Info, "Connecting"),
            (SOURCE, LogLevel::Info, "Connected"),
            (SOURCE, LogLevel::Error, "x"),
            (SOURCE, LogLevel::Info, "Disconnected"),
        ];
        assert_eq!(lines_since(&bench, logged), expected);
    }

    #[test]
    fn a_lost_connection_empties_the_band() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let logged = bench.app.logs.entries().len();
        let lost = ConnectionState::Error("x".into());
        bench
            .multimeter_events
            .send(Event::ConnectionStateChanged(lost))
            .unwrap();
        bench.frame();
        let multimeter = bench.multimeter_inst();
        assert_eq!(multimeter.reading, None);
        assert_eq!(multimeter.setup, None);
        assert_eq!(multimeter.identity, None);
        assert_eq!(values::shown(multimeter), Shown::Dashes);
        let line = (SOURCE, LogLevel::Error, "x");
        assert_eq!(lines_since(&bench, logged), [line]);
    }

    #[test]
    fn a_new_connection_waits_for_the_first_value_anew() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let none = Reading {
            number: "9.90000000E+37".to_string(),
            value: 9.9e37,
            ..demo::readings().remove(0)
        };
        let send = |bench: &mut Bench, event: Event| {
            bench.multimeter_events.send(event).unwrap();
            bench.frame();
        };
        // Past the wait: out of range.
        for _ in 0..11 {
            send(&mut bench, Event::Reading(none.clone()));
        }
        assert!(!bench.multimeter_inst().waiting);
        for state in [ConnectionState::Disconnected, ConnectionState::Connected] {
            send(&mut bench, Event::ConnectionStateChanged(state));
        }
        send(&mut bench, Event::Reading(none));
        assert!(bench.multimeter_inst().waiting);
        assert_eq!(values::shown(bench.multimeter_inst()), Shown::Dashes);
    }

    #[test]
    fn the_demo_states_put_the_multimeter_in_rarer_views() {
        use DemoState::*;
        let inst = |states: &[DemoState]| {
            let bench = Bench::multimeter([1440.0, 900.0], states);
            let multimeter = bench.multimeter_inst();
            let reading = multimeter.reading.clone();
            (reading, multimeter.setup, multimeter.waiting)
        };
        for (state, (reading, setup), waiting) in [
            (MultimeterOverload, demo::overload(), false),
            (MultimeterAc, demo::ac(), false),
            (MultimeterOhm, demo::ohm(), false),
            (MultimeterRaw, demo::raw(), false),
            (MultimeterWaiting, demo::waiting(), true),
            (MultimeterWide, demo::wide(), false),
        ] {
            assert_eq!(inst(&[state]), (Some(reading), setup, waiting), "{state:?}");
        }
        let bench = Bench::multimeter([1440.0, 900.0], &[MultimeterWide]);
        let wide = bench.multimeter_inst();
        assert_eq!(wide.identity, Some(demo::wide_identity()));
        assert_eq!(wide.settings.host, demo::WIDE_HOST);

        let bench = Bench::multimeter([1440.0, 900.0], &[MultimeterOff]);
        let off = bench.multimeter_inst();
        assert_eq!(off.connection, ConnectionState::Disconnected);
        assert_eq!(
            (&off.reading, &off.setup, &off.identity),
            (&None, &None, &None)
        );
        let last = bench.app.logs.entries().back().unwrap();
        assert_eq!(
            (last.source.as_str(), last.level, last.message.as_str()),
            (SOURCE, LogLevel::Info, "Disconnected")
        );
    }

    #[test]
    fn the_demo_is_connected_with_its_last_reading_or_a_failed_connect() {
        let bench = Bench::multimeter([1440.0, 900.0], &[]);
        let multimeter = bench.multimeter_inst();
        assert_eq!(multimeter.connection, ConnectionState::Connected);
        assert_eq!(multimeter.reading, demo::readings().pop());
        assert_eq!(multimeter.identity, Some(demo::identity()));
        assert_eq!(multimeter.setup, Some(demo::setup()));
        assert_eq!(multimeter.settings.host, demo::HOST);

        let bench = Bench::multimeter_mixed([1440.0, 900.0]);
        let multimeter = bench.multimeter_inst();
        let error = ConnectionState::Error(demo::CONNECT_ERROR.to_string());
        assert_eq!(multimeter.connection, error);
        assert_eq!(multimeter.reading, None);
        let line = (SOURCE, LogLevel::Error, demo::CONNECT_ERROR);
        assert!(lines_since(&bench, 0).contains(&line));
    }
}
