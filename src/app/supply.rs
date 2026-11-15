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
    ConnectionValues, FieldSpec, Param, ParamKind, SupplyAction, SupplyData, SupplyField,
    SupplyInfo, SupplySample, Write, push_sample,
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

    /// Sends what `action` asks of the supply to its worker; nothing for a field or a slot the
    /// supply lacks.
    pub(crate) fn act(&mut self, shell: &mut Shell<'_>, action: SupplyAction) {
        let info = self.info();
        let lacks_slot = |slot: u8| usize::from(slot) >= info.slots;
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
                if !info.has(field) || !written.is_finite() || written.is_sign_negative() {
                    return;
                }
                SupplyCommand::Write(Write::Set(field, value))
            }
            SupplyAction::Recall(slot) | SupplyAction::Store(slot) if lacks_slot(slot) => return,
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
            SupplyAction::Buzzer(on) if info.has_buzzer => SupplyCommand::Write(Write::Buzzer(on)),
            SupplyAction::Buzzer(_) => return,
        };
        self.handle.send(command);
    }

    /// Its demo data, from its device folder.
    fn demo(&self) -> SupplyDemo {
        (supply_of(self.entry).demo)()
    }

    /// The flat settings key its entry maps the parameter `key` to (`Legacy::keys`).
    fn flat_key(&self, key: &str) -> Option<&'static str> {
        let keys = self.entry.legacy.map_or(&[][..], |legacy| legacy.keys);
        let mapped = keys.iter().find(|(param, _)| *param == key);
        mapped.map(|(_, flat)| *flat)
    }

    /// The value of `param` for the settings; `None` for a number TOML cannot hold.
    fn stored_value(&self, param: &Param) -> Option<toml::Value> {
        match param.kind {
            ParamKind::Port => Some(toml::Value::String(self.values.port.clone())),
            ParamKind::Number { .. } => {
                let number = self.values.number(param.key)?;
                i64::try_from(number).ok().map(toml::Value::Integer)
            }
        }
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
    /// field; the OCP sent and not confirmed yet. Nothing for a field the supply lacks, nothing
    /// without data.
    fn apply_pending(&mut self) {
        let Some(data) = &self.data else {
            return;
        };
        let below = |field: SupplyField| {
            stepped(data.value(field), -1, StepSize::Normal, &self.spec(field))
        };
        let mut pending = [None; 5];
        for field in SupplyField::ALL {
            pending[field.index()] = match field {
                _ if !self.info().has(field) => None,
                SupplyField::Ocp => Some(Pending::Sent {
                    value: below(field),
                    at: 0.0,
                }),
                _ => Some(Pending::Edited(below(field))),
            };
        }
        self.ui.pending = pending;
        self.ui.active = Some(SupplyField::Voltage);
    }
}

/// What the list holds for the supply `entry`.
fn supply_of(entry: &'static DeviceEntry) -> &'static SupplyEntry {
    let supply = entry.kind.supply();
    supply.unwrap_or_else(|| panic!("{} is no supply", entry.id))
}

/// Puts `value` into `values` as the value of `param` if it has the param's type: a text for the
/// port, a whole number from 0 for a number. Returns whether it did.
fn take(values: &mut ConnectionValues, param: &Param, value: &toml::Value) -> bool {
    match param.kind {
        ParamKind::Port => {
            let Some(port) = value.as_str() else {
                return false;
            };
            values.port = port.to_string();
        }
        ParamKind::Number { .. } => {
            let number = value.as_integer().and_then(|n| u64::try_from(n).ok());
            let Some(number) = number else {
                return false;
            };
            values.numbers.insert(param.key, number);
        }
    }
    true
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

    /// Each parameter from its table `[devices.<id>]`; one missing or mistyped there from the
    /// flat key its entry maps it to (`Legacy::keys`), else its default.
    fn load_settings(&mut self, settings: &AppSettings) {
        let info = self.info();
        let table = settings.devices.get(self.entry.id);
        let mut values = info.defaults();
        for param in info.connection {
            let in_table = table.and_then(|table| table.get(param.key)).cloned();
            let flat = self.flat_key(param.key);
            let in_flat = flat.and_then(|flat| settings.flat_value(flat));
            for value in [in_table, in_flat].into_iter().flatten() {
                if take(&mut values, param, &value) {
                    break;
                }
            }
        }
        self.values = values;
    }

    /// Each parameter into its table `[devices.<id>]`, whose other keys stay, and into the flat
    /// key its entry maps it to; a value the flat key cannot hold leaves that key as it is.
    fn store_settings(&self, settings: &mut AppSettings) {
        for param in self.info().connection {
            let Some(value) = self.stored_value(param) else {
                continue;
            };
            if let Some(flat) = self.flat_key(param.key) {
                settings.set_flat_value(flat, &value);
            }
            let table = settings.devices.entry(self.entry.id.to_string());
            table.or_default().insert(param.key.to_string(), value);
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
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::settings::frozen::{SettingsAt20a0397, TabAt20a0397};
    use crate::core::settings::{deserialize_settings, serialize_settings};
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::hanmatek::model::ProtectionStatus;
    use crate::devices::rigol::model::{MeasurementKind, MeasurementSlotConfig};
    use crate::devices::{find, fnirsi, hanmatek};
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_BARE, TEST_PSU, others, supply_ids,
    };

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

        for id in supply_ids() {
            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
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
    fn nothing_is_sent_for_a_field_or_slot_the_supply_lacks() {
        use SupplyAction::*;
        let id = TEST_BARE.id;
        let mut bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[]);
        assert!(bench.inst(id).live());
        for action in [
            Set(SupplyField::Opp, 10.0),
            Set(SupplyField::Ovp, 5.0),
            Store(0),
            Recall(0),
        ] {
            act(&mut bench, id, action);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{action:?}");
        }
        // The OCP it has goes out.
        act(&mut bench, id, Set(SupplyField::Ocp, 1.0));
        assert_eq!(bench.sent_to(id), ["SetOcp(1.0)"]);
    }

    #[test]
    fn the_pending_state_leaves_missing_fields_alone() {
        let id = TEST_BARE.id;
        let bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[DemoState::SupplyPending]);
        let ui = &bench.inst(id).ui;
        for field in [SupplyField::Ovp, SupplyField::Opp] {
            assert_eq!(ui.pending[field.index()], None, "{field:?}");
        }
        // The fields it has are pending as on every other supply.
        for field in [SupplyField::Voltage, SupplyField::Current] {
            let edited = matches!(ui.pending[field.index()], Some(Pending::Edited(_)));
            assert!(edited, "{field:?}");
        }
        let ocp = ui.pending[SupplyField::Ocp.index()];
        assert!(matches!(ocp, Some(Pending::Sent { .. })), "{ocp:?}");
        assert_eq!(ui.active, Some(SupplyField::Voltage));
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
        // Stored into defaults, both give back every flat key they took, and nothing else
        // changed but their tables.
        assert_eq!(stored.devices.keys().collect::<Vec<_>>(), [IPS, HM]);
        stored.devices.clear();
        assert_eq!(stored, settings);
    }

    /// What a build of `20a0397` writes (its `serialize_settings`, `toml::to_string_pretty`) for
    /// `settings_of_today()`: every key with a value other than its default.
    const FILE_OF_TODAY: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5025
rigol_timeout_ms = 2800
rigol_waveform_rate_hz = 8
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
fnirsi_port = "/dev/cu.usbmodem99"
fnirsi_timeout_ms = 1500
selected_tab = "Fnirsi"
export_dir = "/tmp/bench-exports"

[[rigol_measurement_slots]]
channel = 2
kind = "Frequency"

[[rigol_measurement_slots]]
channel = 3
kind = "Vpp"

[[rigol_measurement_slots]]
channel = 4
kind = "DutyCycle"

[[rigol_measurement_slots]]
channel = 1
kind = "RiseTime"
"#;

    fn slots_of_today() -> Vec<MeasurementSlotConfig> {
        let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
        vec![
            slot(2, MeasurementKind::Frequency),
            slot(3, MeasurementKind::Vpp),
            slot(4, MeasurementKind::DutyCycle),
            slot(1, MeasurementKind::RiseTime),
        ]
    }

    /// The values of `FILE_OF_TODAY` in the type of `20a0397`.
    fn settings_of_today() -> SettingsAt20a0397 {
        SettingsAt20a0397 {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: slots_of_today(),
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            selected_tab: TabAt20a0397::Fnirsi,
            export_dir: Some("/tmp/bench-exports".into()),
        }
    }

    /// The instrument of the supply `id` with its values loaded from `settings`.
    fn loaded(id: &str, settings: &AppSettings) -> SupplyInstrument {
        let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
        inst.load_settings(settings);
        inst
    }

    /// The values of the supply `id` loaded from the settings file `text`.
    fn values_from(id: &str, text: &str) -> ConnectionValues {
        loaded(id, &deserialize_settings(text).unwrap()).values
    }

    fn values(port: &str, numbers: &[(&'static str, u64)]) -> ConnectionValues {
        ConnectionValues {
            port: port.to_string(),
            numbers: numbers.iter().copied().collect(),
        }
    }

    /// `FILE_OF_TODAY` loaded, both supplies' values changed and stored, as the app saves them.
    fn written_by_the_new_build() -> (AppSettings, String) {
        let mut settings = deserialize_settings(FILE_OF_TODAY).unwrap();
        let mut hm = loaded(HM, &settings);
        hm.values = values(
            "/dev/cu.usbserial-88",
            &[("baud", 38_400), ("slave", 9), ("timeout_ms", 700)],
        );
        let mut ips = loaded(IPS, &settings);
        ips.values = values("/dev/cu.usbmodem12", &[("timeout_ms", 1_800)]);
        hm.store_settings(&mut settings);
        ips.store_settings(&mut settings);
        let text = serialize_settings(&settings).unwrap();
        (settings, text)
    }

    #[test]
    fn a_settings_file_of_today_loads_with_every_value() {
        // The text is the one a build of `20a0397` writes for these values.
        assert_eq!(
            toml::to_string_pretty(&settings_of_today()).unwrap(),
            FILE_OF_TODAY
        );
        let settings = deserialize_settings(FILE_OF_TODAY).unwrap();
        let expected = AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: slots_of_today(),
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            selected_tab: "Fnirsi".to_string(),
            tab: None,
            active_devices: None,
            export_dir: Some("/tmp/bench-exports".into()),
            devices: BTreeMap::new(),
        };
        assert_eq!(settings, expected);
        let hm = values(
            "/dev/cu.usbserial-77",
            &[("baud", 19_200), ("slave", 7), ("timeout_ms", 650)],
        );
        assert_eq!(loaded(HM, &settings).values, hm);
        let ips = values("/dev/cu.usbmodem99", &[("timeout_ms", 1_500)]);
        assert_eq!(loaded(IPS, &settings).values, ips);
    }

    #[test]
    fn the_new_file_has_a_table_per_active_supply_and_the_flat_keys_in_step() {
        let (_, text) = written_by_the_new_build();
        assert!(text.contains("\n[devices.hanmatek-hm310t]\n"), "{text}");
        assert!(text.contains("\n[devices.fnirsi-ips3608]\n"), "{text}");
        let file: toml::Table = text.parse().unwrap();
        let table = |id: &str| file["devices"][id].as_table().unwrap().clone();
        let hm: toml::Table = r#"port = "/dev/cu.usbserial-88"
baud = 38400
slave = 9
timeout_ms = 700"#
            .parse()
            .unwrap();
        assert_eq!(table(HM), hm);
        let ips: toml::Table = r#"port = "/dev/cu.usbmodem12"
timeout_ms = 1800"#
            .parse()
            .unwrap();
        assert_eq!(table(IPS), ips);
        // Every key an entry maps holds the value of its table.
        for id in REAL_SUPPLIES {
            let keys = find(id).unwrap().legacy.unwrap().keys;
            assert_eq!(keys.len(), table(id).len(), "{id}");
            for (key, flat) in keys {
                assert_eq!(file.get(*flat), table(id).get(*key), "{id}: {flat}");
            }
        }
    }

    #[test]
    fn a_file_the_new_build_writes_loads_in_a_build_of_today() {
        let (settings, text) = written_by_the_new_build();
        let old: SettingsAt20a0397 = toml::from_str(&text).unwrap();
        assert_eq!(settings.selected_tab, "Fnirsi");
        let expected = SettingsAt20a0397 {
            rigol_host: settings.rigol_host.clone(),
            rigol_port: settings.rigol_port,
            rigol_timeout_ms: settings.rigol_timeout_ms,
            rigol_measurement_slots: settings.rigol_measurement_slots.clone(),
            rigol_waveform_rate_hz: settings.rigol_waveform_rate_hz,
            hanmatek_port: "/dev/cu.usbserial-88".to_string(),
            hanmatek_baud: 38_400,
            hanmatek_slave: 9,
            hanmatek_timeout_ms: 700,
            fnirsi_port: "/dev/cu.usbmodem12".to_string(),
            fnirsi_timeout_ms: 1_800,
            selected_tab: TabAt20a0397::Fnirsi,
            export_dir: settings.export_dir.clone(),
        };
        assert_eq!(old, expected);
        // The values the new build keeps in its flat fields are the same.
        let flat = (
            settings.hanmatek_port.as_str(),
            settings.hanmatek_baud,
            settings.hanmatek_slave,
            settings.hanmatek_timeout_ms,
            settings.fnirsi_port.as_str(),
            settings.fnirsi_timeout_ms,
        );
        let in_old = (
            old.hanmatek_port.as_str(),
            old.hanmatek_baud,
            old.hanmatek_slave,
            old.hanmatek_timeout_ms,
            old.fnirsi_port.as_str(),
            old.fnirsi_timeout_ms,
        );
        assert_eq!(flat, in_old);
        assert_eq!(old.rigol_measurement_slots, slots_of_today());
    }

    #[test]
    fn a_table_value_wins_and_a_missing_or_mistyped_one_falls_back() {
        // A file of today without the IPS3608's keys (a build of before them wrote it).
        let flat = r#"rigol_host = ""
rigol_port = 5555
rigol_timeout_ms = 3000
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#;
        let with = |tables: &str| format!("{flat}\n{tables}");
        let hm_flat = [("baud", 19_200), ("slave", 7), ("timeout_ms", 450)];
        assert_eq!(
            values_from(HM, flat),
            values("/dev/cu.usbserial-77", &hm_flat)
        );

        // The table's value wins; one that is missing, mistyped or negative comes from the flat
        // key.
        let tables = r#"[devices.hanmatek-hm310t]
port = 5
slave = -1
timeout_ms = 900
"#;
        let expected = [("baud", 19_200), ("slave", 7), ("timeout_ms", 900)];
        assert_eq!(
            values_from(HM, &with(tables)),
            values("/dev/cu.usbserial-77", &expected)
        );
        for baud in ["\"fast\"", "9600.0", "true"] {
            let tables = format!("[devices.hanmatek-hm310t]\nbaud = {baud}\n");
            assert_eq!(
                values_from(HM, &with(&tables)),
                values("/dev/cu.usbserial-77", &hm_flat),
                "{baud}"
            );
        }
        let tables = "[devices.hanmatek-hm310t]\nport = \"/dev/cu.usbserial-88\"\nbaud = 4800\n";
        let expected = [("baud", 4_800), ("slave", 7), ("timeout_ms", 450)];
        assert_eq!(
            values_from(HM, &with(tables)),
            values("/dev/cu.usbserial-88", &expected)
        );

        // Neither a table value nor a flat key in the file: the default.
        let ips_default = values("", &[("timeout_ms", 1_000)]);
        assert_eq!(values_from(IPS, flat), ips_default);
        let tables = "[devices.fnirsi-ips3608]\ntimeout_ms = \"slow\"\n";
        assert_eq!(values_from(IPS, &with(tables)), ips_default);
        let tables = "[devices.fnirsi-ips3608]\nport = \"/dev/cu.usbmodem5\"\n";
        assert_eq!(
            values_from(IPS, &with(tables)),
            values("/dev/cu.usbmodem5", &[("timeout_ms", 1_000)])
        );

        // A supply without flat keys: its table, else its default.
        let test_psu = |text: &str| {
            let mut inst = SupplyInstrument::new(&TEST_PSU, None);
            inst.load_settings(&deserialize_settings(text).unwrap());
            inst.values
        };
        assert_eq!(test_psu(flat), values("", &[("unit", 1)]));
        let table = |unit: &str| with(&format!("[devices.test-psu]\nunit = {unit}\n"));
        assert_eq!(test_psu(&table("5")), values("", &[("unit", 5)]));
        assert_eq!(test_psu(&table("\"x\"")), values("", &[("unit", 1)]));
    }

    #[test]
    fn the_table_of_a_device_that_is_not_active_is_kept() {
        let tables = r#"
[devices.some-psu]
port = "/dev/cu.usbserial-9"
volts = [1.5, 3.3]
limits = { voltage = 30.0, current = 5 }

[devices.sim-psu]
unit = 3

[devices.hanmatek-hm310t]
parity = "none"
"#;
        let text = format!("{FILE_OF_TODAY}{tables}");
        let read: toml::Table = text.parse().unwrap();
        let mut settings = deserialize_settings(&text).unwrap();
        // A save: every active supply stores its values.
        for id in REAL_SUPPLIES {
            loaded(id, &settings).store_settings(&mut settings);
        }
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        for id in ["some-psu", "sim-psu"] {
            assert_eq!(written["devices"][id], read["devices"][id], "{id}");
        }
        // A key an active supply does not know stays in its table too.
        assert_eq!(written["devices"][HM]["parity"].as_str(), Some("none"));
        assert_eq!(
            written["devices"][HM]["port"].as_str(),
            Some("/dev/cu.usbserial-77")
        );
    }

    #[test]
    fn a_value_that_does_not_fit_the_flat_key_leaves_it() {
        let text = format!("{FILE_OF_TODAY}\n[devices.hanmatek-hm310t]\nslave = 300\n");
        let mut settings = deserialize_settings(&text).unwrap();
        let hm = loaded(HM, &settings);
        assert_eq!(hm.values.number("slave"), Some(300));
        hm.store_settings(&mut settings);
        assert_eq!(settings.hanmatek_slave, 7);
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        assert_eq!(written["hanmatek_slave"].as_integer(), Some(7));
        assert_eq!(written["devices"][HM]["slave"].as_integer(), Some(300));
        // A build of `20a0397` still loads the file, with the flat key's value.
        let old: SettingsAt20a0397 = toml::from_str(&written.to_string()).unwrap();
        assert_eq!(old.hanmatek_slave, 7);
    }
}
