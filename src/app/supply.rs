//! A supply of the device list as the shell holds it: the handle of its worker, what the worker
//! reported, the 15 minutes of its trend, the session state of its page and its connection
//! settings. The log lines it writes carry its device id as the source.

use std::collections::VecDeque;
use std::time::Duration;

use eframe::egui::Context;

use super::capture::{DemoState, DemoVariant};
use super::instrument::{Instrument, Shell};
use super::output_is_live;
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::ConnectionState;
use crate::devices::{DeviceEntry, SupplyEntry};
use crate::kinds::supply::demo::{SupplyDemo, history};
use crate::kinds::supply::worker::{Connector, SupplyCommand, SupplyEvent, SupplyHandle, Wake};
use crate::kinds::supply::{
    ConnectionValues, FieldSpec, ParamKind, SupplyAction, SupplyData, SupplyField, SupplyInfo,
    SupplySample, Write, push_sample,
};
use crate::ui::console::supply::pending::{self, CONFIRM_TIMEOUT, Outcome, Pending};
use crate::ui::console::supply::trend::{TrendMode, TrendWindow};
use crate::ui::console::supply::values::{self, StepSize, stepped};
use crate::ui::console::supply::{self, SupplyUi};
use crate::ui::console::tab_bar::{TabAction, TabSummary, supply_summary};

pub(crate) struct SupplyInstrument {
    pub(crate) entry: &'static DeviceEntry,
    pub(crate) handle: SupplyHandle,
    pub(crate) connection: ConnectionState,
    /// The ports of the last scan.
    pub(crate) ports: Vec<String>,
    /// What the supply reported last, also in an earlier connection.
    pub(crate) data: Option<SupplyData>,
    /// Data arrived since the supply last connected (deviation 31).
    pub(crate) fresh: bool,
    /// The last 15 minutes of readings, oldest first, for the trend.
    pub(crate) history: VecDeque<SupplySample>,
    /// The session state of its page. Not saved.
    pub(crate) ui: SupplyUi,
    /// Its settings: the port and the numbers of `SupplyInfo::connection`.
    pub(crate) values: ConnectionValues,
}

impl SupplyInstrument {
    /// The supply `entry` with a worker that calls `wake` with every event; `None`: an idle
    /// handle, no worker (demo mode). Its values are the defaults until `load_settings`.
    pub(crate) fn new(entry: &'static DeviceEntry, wake: Option<Wake>) -> Self {
        let supply = supply_of(entry);
        let handle = match wake {
            Some(wake) => {
                let connect: Connector = Box::new(supply.connect);
                SupplyHandle::spawn(entry.name, supply.info, connect, wake)
            }
            None => SupplyHandle::idle(),
        };
        Self {
            entry,
            handle,
            connection: ConnectionState::Disconnected,
            ports: Vec::new(),
            data: None,
            fresh: false,
            history: VecDeque::new(),
            ui: SupplyUi::default(),
            values: supply.info.defaults(),
        }
    }

    /// What the supply is: limits, fields, rows and connection.
    pub(crate) fn info(&self) -> &'static SupplyInfo {
        supply_of(self.entry).info
    }

    /// Connected, and data arrived since the supply last connected (deviation 31).
    pub(crate) fn live(&self) -> bool {
        self.connection == ConnectionState::Connected && self.fresh
    }

    /// The spec of `field` with the limits the supply reports, or the driver's before it did.
    pub(crate) fn spec(&self, field: SupplyField) -> FieldSpec {
        let limits = self
            .data
            .as_ref()
            .map_or(self.info().limits, |data| data.limits);
        self.info().field_spec(field, limits)
    }

    /// Sends what `action` asks of the supply to its worker.
    pub(crate) fn act(&mut self, shell: &mut Shell<'_>, action: SupplyAction) {
        let command = match action {
            SupplyAction::ScanPorts => SupplyCommand::RefreshPorts,
            SupplyAction::Connect => {
                self.connect(shell);
                return;
            }
            SupplyAction::Disconnect => SupplyCommand::Disconnect,
            SupplyAction::Refresh => SupplyCommand::Refresh,
            SupplyAction::Output(on) => SupplyCommand::Write(Write::Output(on)),
            // Never a value the drivers would reject: not finite or sign-negative (`-0.0`
            // included) as the `f32` they write (deviation 20).
            SupplyAction::Set(field, value) => {
                let written = value as f32;
                if !written.is_finite() || written.is_sign_negative() {
                    return;
                }
                SupplyCommand::Write(Write::Set(field, value))
            }
            SupplyAction::Recall(slot) => SupplyCommand::Write(Write::Recall(slot)),
            // The set values of the data become the preset; nothing without data.
            SupplyAction::Store(slot) => {
                let Some(data) = &self.data else {
                    return;
                };
                SupplyCommand::Write(Write::Store {
                    slot,
                    voltage: data.value(SupplyField::Voltage),
                    current: data.value(SupplyField::Current),
                })
            }
            // A supply without a buzzer the driver can switch gets nothing.
            SupplyAction::Buzzer(on) if self.info().has_buzzer => {
                SupplyCommand::Write(Write::Buzzer(on))
            }
            SupplyAction::Buzzer(_) => return,
        };
        self.handle.send(command);
    }

    /// Its demo data, from its device folder.
    fn demo(&self) -> SupplyDemo {
        (supply_of(self.entry).demo)()
    }

    /// The readings of its data as one history entry at `now` (egui time).
    fn record_sample(&mut self, now: f64) {
        let Some(data) = &self.data else {
            return;
        };
        let sample = SupplySample {
            t: now,
            voltage: data.voltage,
            current: data.current,
            power: data.power,
        };
        push_sample(&mut self.history, sample);
    }

    /// Four values stepped one step below what it reports and not sent, the voltage the active
    /// field; the OCP sent and not confirmed yet. Nothing without data.
    fn apply_pending(&mut self) {
        let Some(data) = &self.data else {
            return;
        };
        let below = |field: SupplyField| {
            stepped(data.value(field), -1, StepSize::Normal, &self.spec(field))
        };
        let mut pending = [None; 5];
        for field in [
            SupplyField::Voltage,
            SupplyField::Current,
            SupplyField::Ovp,
            SupplyField::Opp,
        ] {
            pending[field.index()] = Some(Pending::Edited(below(field)));
        }
        pending[SupplyField::Ocp.index()] = Some(Pending::Sent {
            value: below(SupplyField::Ocp),
            at: 0.0,
        });
        self.ui.pending = pending;
        self.ui.active = Some(SupplyField::Voltage);
    }
}

/// What the list holds for the supply `entry`.
fn supply_of(entry: &'static DeviceEntry) -> &'static SupplyEntry {
    let supply = entry.kind.supply();
    supply.unwrap_or_else(|| panic!("{} is no supply", entry.id))
}

impl Instrument for SupplyInstrument {
    fn entry(&self) -> &'static DeviceEntry {
        self.entry
    }

    fn start(&mut self) {
        if self.info().has_port() {
            self.handle.send(SupplyCommand::RefreshPorts);
        }
    }

    /// Several reports of data in one frame give one history entry, the newest.
    fn drain(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        let source = self.entry.id;
        let mut sampled = false;
        while let Ok(event) = self.handle.receiver().try_recv() {
            match event {
                SupplyEvent::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            shell.record(source, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.fresh = false;
                            self.history.clear();
                            sampled = false;
                            shell.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            shell.record(source, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            shell.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    self.connection = state;
                }
                SupplyEvent::PortsUpdated { ports, detected } => {
                    self.ports = ports;
                    if let Some(port) = detected
                        && self.values.port.trim().is_empty()
                    {
                        let message = format!("Detected {} on {port}", self.entry.name);
                        shell.record(source, LogLevel::Info, message);
                        self.values.port = port;
                        shell.mark_settings_changed();
                    }
                }
                SupplyEvent::DataUpdated(data) => {
                    self.data = Some(*data);
                    self.fresh = true;
                    sampled = true;
                }
                SupplyEvent::Notice(message) => {
                    shell.record(source, LogLevel::Info, message);
                }
            }
        }
        if sampled {
            let now = ctx.input(|input| input.time);
            self.record_sample(now);
        }
    }

    /// Ends the pending values that are confirmed or timed out, and all of them while the supply
    /// is not live (deviation 5).
    fn tick(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        let data = match &self.data {
            Some(data) if self.live() => data.clone(),
            _ => {
                self.ui.reset();
                return;
            }
        };
        let now = ctx.input(|input| input.time);
        let mut repaint_in: Option<f64> = None;
        for field in SupplyField::ALL {
            let Some(value) = self.ui.pending[field.index()] else {
                continue;
            };
            let spec = self.info().field_spec(field, data.limits);
            match pending::check(value, data.value(field), now, &spec) {
                Outcome::Keep => {
                    if let Pending::Sent { at, .. } = value {
                        let left = (at + CONFIRM_TIMEOUT - now).max(0.0);
                        repaint_in = Some(repaint_in.map_or(left, |current| current.min(left)));
                    }
                    continue;
                }
                Outcome::Confirmed => {}
                Outcome::TimedOut => {
                    let message = format!(
                        "{} did not confirm the {} {} within 3 s",
                        self.entry.name,
                        field.label(),
                        values::text(value.value(), &spec)
                    );
                    shell.record(self.entry.id, LogLevel::Warn, message);
                }
            }
            self.ui.pending[field.index()] = None;
        }
        if let Some(seconds) = repaint_in {
            ctx.request_repaint_after(Duration::from_secs_f64(seconds));
        }
    }

    fn summary(&self) -> TabSummary {
        supply_summary(
            self.entry,
            self.info(),
            &self.connection,
            self.data.as_ref(),
        )
    }

    /// Connects with its values; a supply with a port warns instead while none is set.
    fn connect(&mut self, shell: &mut Shell<'_>) {
        let values = ConnectionValues {
            port: self.values.port.trim().to_string(),
            numbers: self.values.numbers.clone(),
        };
        if self.info().has_port() && values.port.is_empty() {
            let message = format!("Choose a serial port for the {} first.", self.entry.name);
            shell.record(self.entry.id, LogLevel::Warn, message);
            return;
        }
        self.handle.send(SupplyCommand::Connect(values));
    }

    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction) {
        match action {
            TabAction::Connect => self.connect(shell),
            TabAction::Scan => self.act(shell, SupplyAction::ScanPorts),
        }
    }

    /// Each parameter from the flat key its entry maps it to (`Legacy::keys`), else its default.
    fn load_settings(&mut self, settings: &AppSettings) {
        let info = self.info();
        let keys = self.entry.legacy.map_or(&[][..], |legacy| legacy.keys);
        let mut values = info.defaults();
        for param in info.connection {
            let flat = keys.iter().find(|(key, _)| *key == param.key);
            let Some(value) = flat.and_then(|(_, flat)| settings.flat_value(flat)) else {
                continue;
            };
            match param.kind {
                ParamKind::Port => {
                    if let Some(port) = value.as_str() {
                        values.port = port.to_string();
                    }
                }
                ParamKind::Number { .. } => {
                    let number = value.as_integer().and_then(|n| u64::try_from(n).ok());
                    if let Some(number) = number {
                        values.numbers.insert(param.key, number);
                    }
                }
            }
        }
        self.values = values;
    }

    /// Each parameter into the flat key its entry maps it to; a value the key cannot hold leaves
    /// the key as it is.
    fn store_settings(&self, settings: &mut AppSettings) {
        let keys = self.entry.legacy.map_or(&[][..], |legacy| legacy.keys);
        for param in self.info().connection {
            let Some((_, flat)) = keys.iter().find(|(key, _)| *key == param.key) else {
                continue;
            };
            let value = match param.kind {
                ParamKind::Port => toml::Value::String(self.values.port.clone()),
                ParamKind::Number { .. } => {
                    let number = self.values.number(param.key);
                    match number.and_then(|number| i64::try_from(number).ok()) {
                        Some(number) => toml::Value::Integer(number),
                        None => continue,
                    }
                }
            };
            settings.set_flat_value(flat, &value);
        }
    }

    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        let demo = self.demo();
        let source = self.entry.id;
        self.values.port = demo.port.to_string();
        self.ports = vec![demo.port.to_string()];
        match variant {
            DemoVariant::Connected => {
                self.data = Some(demo.data);
                self.connection = ConnectionState::Connected;
                self.fresh = true;
                self.history = history(demo.curve).into();
                shell.record(source, LogLevel::Info, "Connected");
            }
            DemoVariant::Mixed => match demo.mixed {
                None => shell.record(source, LogLevel::Info, "Disconnected"),
                Some(error) => {
                    shell.record(source, LogLevel::Error, error.as_str());
                    self.connection = ConnectionState::Error(error);
                }
            },
        }
    }

    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) -> bool {
        match state {
            // Everything at its limit; a trip stays.
            DemoState::SupplyWide => {
                let demo = self.demo();
                if let Some(data) = self.data.as_mut() {
                    let trips = std::mem::take(&mut data.trips);
                    *data = SupplyData { trips, ..demo.wide };
                }
                self.values.port = demo.wide_port.to_string();
                self.ports = vec![demo.wide_port.to_string()];
            }
            DemoState::SupplyOff => {
                self.connection = ConnectionState::Disconnected;
                shell.record(self.entry.id, LogLevel::Info, "Disconnected");
            }
            // The trips of its demo, the output off and nothing measured.
            DemoState::SupplyTrip => {
                let trips = self.demo().trip;
                if let Some(data) = self.data.as_mut() {
                    data.trips = trips;
                    data.output_on = false;
                    data.voltage = 0.0;
                    data.current = 0.0;
                    data.power = 0.0;
                }
            }
            DemoState::SupplyPending => self.apply_pending(),
            DemoState::SupplyArmed => self.ui.armed = Some((2, 0.0)),
            DemoState::SupplyPower => {
                self.ui.trend = TrendMode::Power;
                self.ui.window = TrendWindow::Min15;
            }
            _ => return false,
        }
        true
    }

    /// The supply page, drawn from this instrument and its contract.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        supply::show(self, shell, ctx);
    }

    fn output_live(&self) -> bool {
        let output = self.data.as_ref().map(|data| data.output_on);
        output_is_live(&self.connection, output)
    }

    fn switch_output_off(&mut self) {
        self.handle.send(SupplyCommand::Write(Write::Output(false)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::hanmatek::model::ProtectionStatus;
    use crate::devices::{find, fnirsi, hanmatek};
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{Bench, Driver, HM, IPS, REAL_SUPPLIES, others, supply_ids};

    /// Hands `action` to the supply `id` of `bench`, as the page does.
    fn act(bench: &mut Bench, id: &str, action: SupplyAction) {
        let done = bench
            .app
            .with_supply(id, |inst, shell| inst.act(shell, action));
        assert!(done.is_some(), "{id} is no active supply");
    }

    #[test]
    fn the_spec_takes_the_limits_of_the_data_else_those_of_the_info() {
        for id in supply_ids() {
            let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
            let info = inst.info();
            for field in SupplyField::ALL {
                assert_eq!(
                    inst.spec(field),
                    info.field_spec(field, info.limits),
                    "{id}"
                );
            }
            let mut data = Bench::supply(id, [1440.0, 900.0], &[])
                .inst(id)
                .data
                .clone()
                .unwrap();
            data.limits.voltage = 7.5;
            inst.data = Some(data);
            assert_eq!(inst.spec(SupplyField::Ovp).max, 7.5, "{id}");
        }
        // The IPS3608's demo reports 8 A: the limit of its current is that, not the driver's 8.2 A.
        let bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(IPS).spec(SupplyField::Current).max, 8.0);
    }

    #[test]
    fn both_supplies_read_as_one_shape() {
        let bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm = bench.inst(HM).data.clone().unwrap();
        assert!(hm.output_on && hm.trips.is_empty() && hm.regulation.is_none());
        assert_eq!(hm.values.map(|v| v as f32), [12.0, 2.0, 13.0, 2.5, 60.0]);
        assert_eq!(
            (hm.voltage as f32, hm.current as f32, hm.power as f32),
            (12.0, 0.482, 5.784)
        );
        assert_eq!(hm.presets[3], (12.0, 2.0));
        assert_eq!(hm.limits, hanmatek::INFO.limits);

        let ips = bench.inst(IPS).data.clone().unwrap();
        assert_eq!(ips.values.map(|v| v as f32), [5.0, 1.2, 6.0, 1.5, 50.0]);
        assert_eq!(ips.regulation, Some(Regulation::Cc));
        assert_eq!((ips.limits.voltage, ips.limits.current), (36.0, 8.0)); // the demo reports 8 A
        assert_eq!(ips.value(SupplyField::Ocp) as f32, 1.5);
    }

    #[test]
    fn trips_and_missing_data() {
        let mut hm = hanmatek::demo::snapshot();
        hm.protection_status = ProtectionStatus::new(0b101);
        assert_eq!(hanmatek::supply::supply_data(&hm).trips, ["OVP", "OPP"]);
        let mut ips = fnirsi::demo::snapshot();
        ips.protection = ProtectionState::new(2);
        assert_eq!(fnirsi::supply::supply_data(&ips).trips, ["OCP"]);

        let mixed = Bench::supply_mixed(HM, [1440.0, 900.0]);
        for id in supply_ids() {
            assert_eq!(mixed.inst(id).data, None, "{id}");
            assert!(!mixed.inst(id).live(), "{id}");
        }
        // Data alone is not live.
        let mut stale = Bench::supply(IPS, [1440.0, 900.0], &[]);
        stale.inst_mut(IPS).connection = ConnectionState::Disconnected;
        assert!(stale.inst(IPS).data.is_some());
        assert!(!stale.inst(IPS).live());
    }

    #[test]
    fn a_supply_is_live_only_with_data_of_this_connection() {
        // The worker reports "Connected" and then the first data; a frame can fall between them.
        for id in supply_ids() {
            let live = |bench: &Bench, id: &str| bench.inst(id).live();
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert!(live(&bench, id), "{id}");
            let still_live = |bench: &Bench| others(id).into_iter().all(|other| live(bench, other));
            assert!(still_live(&bench), "{id}");

            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!live(&bench, id), "{id}");
            // The old values are still there.
            assert!(bench.inst(id).data.is_some(), "{id}");
            assert!(still_live(&bench), "{id}");
            bench.deliver_same_data(id);
            bench.frame();
            assert!(live(&bench, id), "{id}");

            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!live(&bench, id), "{id}");
            // Both in one frame, as the worker sends them: live at once.
            bench.deliver_connection(id, ConnectionState::Connected);
            bench.deliver_same_data(id);
            bench.frame();
            assert!(live(&bench, id), "{id}");
        }
    }

    #[test]
    fn a_report_adds_one_entry_and_connecting_starts_the_history_again() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(HM).history.len(), 1800);
        let mut data = bench.inst(HM).data.clone().unwrap();
        // Two reports read in one frame (a readback right after a poll): one entry, the newest.
        data.voltage = 8.0;
        bench.deliver_data(HM, data.clone());
        data.voltage = 9.0;
        bench.deliver_data(HM, data);
        bench.frame();
        let now = bench.ctx().input(|input| input.time);
        let last = *bench.inst(HM).history.back().unwrap();
        assert_eq!((last.t, last.voltage), (now, 9.0));
        assert_eq!(bench.inst(HM).history.len(), 1801);
        // A frame without data adds nothing.
        bench.frame();
        assert_eq!(bench.inst(HM).history.len(), 1801);
        // The other supply's history is its own.
        assert_eq!(bench.inst(IPS).history.len(), 1800);

        bench.deliver_connection(HM, ConnectionState::Connected);
        bench.deliver_same_data(HM);
        bench.frame();
        assert_eq!(bench.inst(HM).history.len(), 1);

        // The same path for the IPS3608.
        bench.deliver_same_data(IPS);
        bench.frame();
        assert_eq!(bench.inst(IPS).history.len(), 1801);
    }

    #[test]
    fn every_action_sends_its_command_to_its_supply_only() {
        use SupplyAction::*;
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let (set_v, set_a) = match id {
                HM => ("12.0", "2.0"),
                IPS => ("5.0", "1.2"),
                _ => unreachable!("{id}"),
            };
            let store =
                format!("SavePreset(3, MemoryPreset {{ voltage: {set_v}, current: {set_a} }})");
            let cases: [(SupplyAction, &str); 11] = [
                (ScanPorts, "RefreshPorts"),
                (Disconnect, "Disconnect"),
                (Refresh, "RefreshNow"),
                (Output(false), "SetOutput(false)"),
                (Set(SupplyField::Voltage, 12.1), "SetVoltage(12.1)"),
                (Set(SupplyField::Current, 2.01), "SetCurrent(2.01)"),
                (Set(SupplyField::Ovp, 13.5), "SetOvp(13.5)"),
                (Set(SupplyField::Ocp, 2.51), "SetOcp(2.51)"),
                (Set(SupplyField::Opp, 61.0), "SetOpp(61.0)"),
                (Recall(2), "RecallPreset(2)"),
                (Store(3), store.as_str()),
            ];
            for (action, expected) in cases {
                act(&mut bench, id, action);
                assert_eq!(bench.sent_to(id), [expected], "{id} {action:?}");
            }
            act(&mut bench, id, Connect);
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{sent:?}"
            );
            act(&mut bench, id, Buzzer(false));
            let buzzer: &[&str] = match id {
                HM => &["SetBuzzer(false)"],
                IPS => &[],
                _ => unreachable!("{id}"),
            };
            assert_eq!(bench.sent_to(id), buzzer);
            // Never a value the drivers would reject, and never another supply.
            for bad in [f64::NAN, f64::INFINITY, -1.0, -0.0] {
                act(&mut bench, id, Set(SupplyField::Voltage, bad));
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            for other in others(id) {
                assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{id}: {other}");
            }
        }
    }

    #[test]
    fn an_empty_port_warns_and_sends_nothing() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyOff]);
        for (id, warning) in [
            (HM, "Choose a serial port for the HM310T first."),
            (IPS, "Choose a serial port for the IPS3608 first."),
        ] {
            // Blanks count as no port.
            bench.inst_mut(id).values.port = "  ".to_string();
            let logged = bench.app.logs.entries().len();
            act(&mut bench, id, SupplyAction::Connect);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let lines: Vec<_> = bench.app.logs.entries().iter().skip(logged).collect();
            assert_eq!(lines.len(), 1, "{id}");
            let line = (
                lines[0].source.as_str(),
                lines[0].level,
                lines[0].message.as_str(),
            );
            assert_eq!(line, (id, LogLevel::Warn, warning));
        }
    }

    #[test]
    fn connect_sends_the_settings_as_connection_values() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm = &mut bench.inst_mut(HM).values;
        hm.numbers.insert("baud", 19_200);
        hm.numbers.insert("slave", 7);
        hm.numbers.insert("timeout_ms", 650);
        let ips = &mut bench.inst_mut(IPS).values;
        ips.port = " /dev/cu.usbmodem99 ".to_string();
        ips.numbers.insert("timeout_ms", 1_500);
        act(&mut bench, HM, SupplyAction::Connect);
        act(&mut bench, IPS, SupplyAction::Connect);
        let numbers = r#"{"baud": 19200, "slave": 7, "timeout_ms": 650}"#;
        let port = r#""/dev/cu.usbserial-1420""#;
        let hm = format!("Connect(ConnectionValues {{ port: {port}, numbers: {numbers} }})");
        assert_eq!(bench.sent_to(HM), [hm]);
        let ips = r#"Connect(ConnectionValues { port: "/dev/cu.usbmodem99", numbers: {"timeout_ms": 1500} })"#;
        assert_eq!(bench.sent_to(IPS), [ips]);
        // Every number the drivers' `connect` reads.
        for id in REAL_SUPPLIES {
            let keys: Vec<_> = bench.inst(id).values.numbers.keys().copied().collect();
            let expected = match id {
                HM => vec!["baud", "slave", "timeout_ms"],
                IPS => vec!["timeout_ms"],
                _ => unreachable!("{id}"),
            };
            assert_eq!(keys, expected, "{id}");
        }
    }

    #[test]
    fn a_detected_port_fills_an_empty_one_and_marks_the_settings() {
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let ctx = bench.ctx().clone();
        let ports = vec!["/dev/cu.usbmodem7".to_string(), "/dev/cu.x".to_string()];
        let found = |detected: Option<&str>| SupplyEvent::PortsUpdated {
            ports: ports.clone(),
            detected: detected.map(str::to_string),
        };
        // Drains the worker of `id` the way a frame does, without the frame's save, which in
        // demo mode clears the changed settings at once.
        let drain = |bench: &mut Bench, id: &str| {
            bench.app.settings_dirty = false;
            bench
                .app
                .with_supply(id, |inst, shell| inst.drain(shell, &ctx));
        };

        // A set port stays.
        bench.deliver(IPS, found(Some("/dev/cu.x")));
        drain(&mut bench, IPS);
        assert_eq!(bench.inst(IPS).ports, ports);
        assert_eq!(bench.inst(IPS).values.port, "/dev/cu.usbmodem14201");
        assert!(!bench.app.settings_dirty);

        bench.inst_mut(IPS).values.port.clear();
        let logged = bench.app.logs.entries().len();
        bench.deliver(IPS, found(Some("/dev/cu.x")));
        drain(&mut bench, IPS);
        assert_eq!(bench.inst(IPS).values.port, "/dev/cu.x");
        assert!(bench.app.settings_dirty);
        let lines: Vec<_> = bench.app.logs.entries().iter().skip(logged).collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (lines[0].source.as_str(), lines[0].message.as_str()),
            (IPS, "Detected IPS3608 on /dev/cu.x")
        );

        // The same for the HM310T (its worker detects none: it has no USB ids).
        bench.inst_mut(HM).values.port.clear();
        bench.deliver(HM, found(None));
        drain(&mut bench, HM);
        assert!(!bench.app.settings_dirty);
        bench.deliver(HM, found(Some("/dev/cu.usbmodem7")));
        drain(&mut bench, HM);
        assert_eq!(bench.inst(HM).ports, ports);
        assert_eq!(bench.inst(HM).values.port, "/dev/cu.usbmodem7");
        assert!(bench.app.settings_dirty);
    }

    #[test]
    fn the_supplies_take_their_settings_from_the_flat_keys_of_today() {
        let settings = AppSettings {
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            ..AppSettings::default()
        };
        let mut stored = AppSettings::default();
        for (id, port, numbers) in [
            (
                HM,
                "/dev/cu.usbserial-77",
                vec![("baud", 19_200), ("slave", 7), ("timeout_ms", 650)],
            ),
            (IPS, "/dev/cu.usbmodem99", vec![("timeout_ms", 1_500)]),
        ] {
            let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
            let info = inst.info();
            assert_eq!(inst.values, info.defaults(), "{id}: before the settings");
            // The defaults of the parameters are those of today's settings.
            inst.load_settings(&AppSettings::default());
            assert_eq!(inst.values, info.defaults(), "{id}: the default settings");

            inst.load_settings(&settings);
            let expected = ConnectionValues {
                port: port.to_string(),
                numbers: numbers.into_iter().collect(),
            };
            assert_eq!(inst.values, expected, "{id}");
            inst.store_settings(&mut stored);
        }
        // Stored into defaults, both give back every key they took, and nothing else changed.
        assert_eq!(stored, settings);
    }
}
