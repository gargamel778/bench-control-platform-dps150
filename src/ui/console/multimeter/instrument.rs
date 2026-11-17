//! The multimeter as the shell holds it: the handle of its worker, what the worker reported, its
//! settings and the session state of its page. Only the instrument sends to its worker: the
//! handle is a private field, and the page calls the instrument. The log lines it writes carry
//! its device id as the source.

use eframe::egui::Context;

use super::{MultimeterUi, values};
use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::{Instrument, Shell};
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::{ConnectionState, Wake};
use crate::devices::DeviceEntry;
use crate::devices::rigol_dm858::demo;
use crate::devices::rigol_dm858::model::{
    Config, DEFAULT_PORT, DEFAULT_TIMEOUT_MS, Identity, Reading, Settling, Setup, TIMEOUT_MS_MAX,
    TIMEOUT_MS_MIN,
};
use crate::devices::rigol_dm858::runtime::{Command, Event, MultimeterHandle};
use crate::ui::console::tab_bar::{TabAction, TabSummary};

// The keys of the multimeter's settings in its table `[devices.<id>]`; it has no flat keys.
const HOST: &str = "host";
const PORT: &str = "port";
const TIMEOUT_MS: &str = "timeout_ms";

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
    pub(crate) settings: MultimeterSettings,
    pub(crate) ui: MultimeterUi,
    /// Which replies without a value count as waiting; new with each connection.
    settling: Settling,
}

impl MultimeterInstrument {
    /// The multimeter `entry` with an idle handle, whatever `_wake` is: its worker is not written
    /// yet, so a Connect reaches nothing. Its settings are the defaults until `load_settings`.
    pub(crate) fn new(entry: &'static DeviceEntry, _wake: Option<Wake>) -> Self {
        Self {
            entry,
            handle: MultimeterHandle::idle(),
            connection: ConnectionState::Disconnected,
            identity: None,
            reading: None,
            setup: None,
            stale: false,
            waiting: false,
            settings: MultimeterSettings::default(),
            ui: MultimeterUi::default(),
            settling: Settling::default(),
        }
    }

    /// Closes the connection, which frees the multimeter's keys.
    pub(crate) fn disconnect(&mut self) {
        self.handle.send(Command::Disconnect);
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

    /// A demo reading with its setup, shown as waiting or not.
    fn put_in(&mut self, (reading, setup): (Reading, Option<Setup>), waiting: bool) {
        self.reading = Some(reading);
        self.setup = setup;
        self.stale = false;
        self.waiting = waiting;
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
                    if state == ConnectionState::Connected {
                        // A new connection waits for the first value anew.
                        self.settling = Settling::default();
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
                    self.reading = Some(reading);
                }
                Event::PollFailed(error) => {
                    self.stale = true;
                    let message = format!("Reading failed: {error}");
                    shell.record(source, LogLevel::Error, message);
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
            TabAction::Scan => {}
        }
    }

    /// Each value from its table `[devices.<id>]`; one missing or of the wrong type there is its
    /// default, as is a port outside 1 to 65535. A reply deadline outside its range is brought to
    /// the nearer end.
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
    }

    /// Each value into its table `[devices.<id>]`, whose other keys stay.
    fn store_settings(&self, settings: &mut AppSettings) {
        let table = settings.devices.entry(self.entry.id.to_string());
        let table = table.or_default();
        for (key, value) in self.settings.values() {
            table.insert(key.to_string(), value);
        }
    }

    /// Connected with its identity, its setup and a reading; with `Mixed` the connect failed.
    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        self.settings.host = demo::HOST.to_string();
        match variant {
            DemoVariant::Connected => {
                self.connection = ConnectionState::Connected;
                self.identity = Some(demo::identity());
                self.setup = Some(demo::setup());
                self.reading = demo::readings().pop();
            }
            DemoVariant::Mixed => {
                let error = demo::CONNECT_ERROR.to_string();
                self.connection = ConnectionState::Error(error);
                shell.record(self.entry.id, LogLevel::Error, demo::CONNECT_ERROR);
            }
        }
    }

    /// Off as after Disconnect; a reading with its setup of a rarer view; the widest texts.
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
    use super::{MultimeterInstrument, MultimeterSettings};
    use crate::app::capture::DemoState;
    use crate::app::instrument::Instrument;
    use crate::core::logging::LogLevel;
    use crate::core::settings::AppSettings;
    use crate::core::types::ConnectionState;
    use crate::devices::rigol_dm858::model::Reading;
    use crate::devices::rigol_dm858::runtime::{Command, Event};
    use crate::devices::rigol_dm858::{self, demo};
    use crate::ui::console::multimeter::values::{self, Shown};
    use crate::ui::console::tab_bar::TabAction;
    use crate::ui::console::testing::{Bench, Driver};

    /// The source of the multimeter's log lines: its id.
    const SOURCE: &str = "rigol-dm858";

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
        // The tab's Connect does the same; its Scan nothing.
        bench.with_multimeter(|multimeter, shell| multimeter.tab_action(shell, TabAction::Scan));
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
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
