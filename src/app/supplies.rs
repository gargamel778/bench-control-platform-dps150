//! What the supply console needs from the app: both supplies' data in one
//! shape, their limits, their workers, one way to send to either, and their
//! history.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::Context;

use super::BenchControlApp;
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::{DeviceEntry, SupplyEntry, fnirsi, hanmatek};
use crate::kinds::supply::worker::{Connector, SupplyCommand, SupplyEvent, SupplyHandle, Wake};
use crate::kinds::supply::{
    Limits, SupplyAction, SupplyData, SupplyField, SupplyInfo, SupplySample, Write, push_sample,
};
use crate::ui::console::supply::pending::{self, CONFIRM_TIMEOUT, Outcome, Pending};
use crate::ui::console::supply::values;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SupplyKind {
    Hanmatek,
    Fnirsi,
}

impl SupplyKind {
    pub(crate) const ALL: [SupplyKind; 2] = [SupplyKind::Hanmatek, SupplyKind::Fnirsi];

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Hanmatek => 0,
            Self::Fnirsi => 1,
        }
    }

    /// The supply's entry in the device list.
    fn entry(self) -> &'static DeviceEntry {
        match self {
            Self::Hanmatek => &hanmatek::ENTRY,
            Self::Fnirsi => &fnirsi::ENTRY,
        }
    }

    /// What the list holds for the supply: its info and its connect.
    fn supply(self) -> &'static SupplyEntry {
        let entry = self.entry();
        let supply = entry.kind.supply();
        supply.unwrap_or_else(|| unreachable!("{} is listed as a supply", entry.id))
    }

    /// The supply's device id.
    pub(crate) fn id(self) -> &'static str {
        self.entry().id
    }

    /// The supply whose device id is `id`; `None` for any other id.
    pub(crate) fn from_id(id: &str) -> Option<SupplyKind> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub(crate) fn name(self) -> &'static str {
        self.entry().name
    }

    pub(crate) fn maker(self) -> &'static str {
        self.entry().maker
    }

    /// The source of the supply's lines in the log.
    pub(crate) fn log_source(self) -> &'static str {
        match self {
            Self::Hanmatek => "hanmatek",
            Self::Fnirsi => "fnirsi",
        }
    }

    /// The tab of the supply's page. Only tests switch tabs by supply.
    #[cfg(test)]
    pub(crate) fn tab(self) -> crate::core::types::AppTab {
        crate::core::types::AppTab::Device(self.id())
    }

    /// What the supply is: limits, fields, rows and connection.
    pub(crate) fn info(self) -> &'static SupplyInfo {
        self.supply().info
    }

    /// The supply's worker; each of its events asks `ctx` for a repaint.
    pub(crate) fn spawn(self, ctx: &Context) -> SupplyHandle {
        let connect: Connector = Box::new(self.supply().connect);
        let ctx = ctx.clone();
        let wake: Wake = Arc::new(move || ctx.request_repaint());
        SupplyHandle::spawn(self.name(), self.info(), connect, wake)
    }
}

/// Deviation 16. `reported` is the IPS3608's (`max_voltage`, `max_current`); ignored for the HM310T.
pub(crate) fn supply_limits(kind: SupplyKind, reported: Option<(f32, f32)>) -> Limits {
    match kind {
        SupplyKind::Hanmatek => kind.info().limits,
        SupplyKind::Fnirsi => fnirsi::supply::limits(reported),
    }
}

impl BenchControlApp {
    pub(crate) fn supply_connection(&self, kind: SupplyKind) -> &ConnectionState {
        match kind {
            SupplyKind::Hanmatek => &self.hanmatek_connection,
            SupplyKind::Fnirsi => &self.fnirsi_connection,
        }
    }

    fn supply_connection_mut(&mut self, kind: SupplyKind) -> &mut ConnectionState {
        match kind {
            SupplyKind::Hanmatek => &mut self.hanmatek_connection,
            SupplyKind::Fnirsi => &mut self.fnirsi_connection,
        }
    }

    pub(crate) fn supply_handle(&self, kind: SupplyKind) -> &SupplyHandle {
        match kind {
            SupplyKind::Hanmatek => &self.hanmatek_runtime,
            SupplyKind::Fnirsi => &self.fnirsi_runtime,
        }
    }

    fn supply_ports_mut(&mut self, kind: SupplyKind) -> &mut Vec<String> {
        match kind {
            SupplyKind::Hanmatek => &mut self.hanmatek_ports,
            SupplyKind::Fnirsi => &mut self.fnirsi_ports,
        }
    }

    /// The port of `kind` in the settings.
    fn supply_port_mut(&mut self, kind: SupplyKind) -> &mut String {
        match kind {
            SupplyKind::Hanmatek => &mut self.settings.hanmatek_port,
            SupplyKind::Fnirsi => &mut self.settings.fnirsi_port,
        }
    }

    /// What `kind` reported last, also in an earlier connection.
    pub(crate) fn supply_data(&self, kind: SupplyKind) -> Option<SupplyData> {
        match kind {
            SupplyKind::Hanmatek => self.hanmatek_data.clone(),
            SupplyKind::Fnirsi => self.fnirsi_data.clone(),
        }
    }

    pub(crate) fn supply_data_mut(&mut self, kind: SupplyKind) -> &mut Option<SupplyData> {
        match kind {
            SupplyKind::Hanmatek => &mut self.hanmatek_data,
            SupplyKind::Fnirsi => &mut self.fnirsi_data,
        }
    }

    /// Connected, and data arrived since the supply last connected (deviation 31).
    pub(crate) fn supply_live(&self, kind: SupplyKind) -> bool {
        *self.supply_connection(kind) == ConnectionState::Connected
            && self.supply_fresh[kind.index()]
    }

    pub(crate) fn supply_history(&self, kind: SupplyKind) -> &VecDeque<SupplySample> {
        &self.supply_history[kind.index()]
    }

    /// The readings of the data of `kind` as one entry at `now` (egui time).
    pub(crate) fn record_supply_sample(&mut self, kind: SupplyKind, now: f64) {
        let Some(data) = self.supply_data(kind) else {
            return;
        };
        let sample = SupplySample {
            t: now,
            voltage: data.voltage,
            current: data.current,
            power: data.power,
        };
        push_sample(&mut self.supply_history[kind.index()], sample);
    }

    /// Takes every pending event of the worker of `kind`. Several reports of data in one frame
    /// give one history entry, the newest.
    pub(crate) fn drain_supply_events(&mut self, kind: SupplyKind, ctx: &Context) {
        let source = kind.log_source();
        let mut sampled = false;
        while let Ok(event) = self.supply_handle(kind).receiver().try_recv() {
            match event {
                SupplyEvent::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record(source, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.supply_fresh[kind.index()] = false;
                            self.supply_history[kind.index()].clear();
                            sampled = false;
                            self.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record(source, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    *self.supply_connection_mut(kind) = state;
                }
                SupplyEvent::PortsUpdated { ports, detected } => {
                    *self.supply_ports_mut(kind) = ports;
                    if let Some(port) = detected
                        && self.supply_port_mut(kind).trim().is_empty()
                    {
                        let message = format!("Detected {} on {port}", kind.name());
                        self.record(source, LogLevel::Info, message);
                        *self.supply_port_mut(kind) = port;
                        self.mark_settings_dirty();
                    }
                }
                SupplyEvent::DataUpdated(data) => {
                    *self.supply_data_mut(kind) = Some(*data);
                    self.supply_fresh[kind.index()] = true;
                    sampled = true;
                }
                SupplyEvent::Notice(message) => {
                    self.record(source, LogLevel::Info, message);
                }
            }
        }
        if sampled {
            let now = ctx.input(|input| input.time);
            self.record_supply_sample(kind, now);
        }
    }

    /// Ends the pending values of both supplies that are confirmed or timed out, and all of a
    /// supply that is not live. Runs every frame, on any page (deviation 5).
    pub(crate) fn settle_supply_values(&mut self, ctx: &Context) {
        let now = ctx.input(|input| input.time);
        let mut repaint_in: Option<f64> = None;
        for kind in SupplyKind::ALL {
            let data = match self.supply_data(kind) {
                Some(data) if self.supply_live(kind) => data,
                _ => {
                    self.console.supplies[kind.index()].reset();
                    continue;
                }
            };
            for field in SupplyField::ALL {
                let Some(value) = self.console.supplies[kind.index()].pending[field.index()] else {
                    continue;
                };
                let spec = kind.info().field_spec(field, data.limits);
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
                            kind.name(),
                            field.label(),
                            values::text(value.value(), &spec)
                        );
                        self.record(kind.log_source(), LogLevel::Warn, message);
                    }
                }
                self.console.supplies[kind.index()].pending[field.index()] = None;
            }
        }
        if let Some(seconds) = repaint_in {
            ctx.request_repaint_after(Duration::from_secs_f64(seconds));
        }
    }

    pub(crate) fn supply_act(&mut self, kind: SupplyKind, action: SupplyAction) {
        let command = match action {
            SupplyAction::ScanPorts => SupplyCommand::RefreshPorts,
            SupplyAction::Connect => {
                match kind {
                    SupplyKind::Hanmatek => self.connect_hanmatek(),
                    SupplyKind::Fnirsi => self.connect_fnirsi(),
                }
                return;
            }
            SupplyAction::Disconnect => SupplyCommand::Disconnect,
            SupplyAction::Refresh => SupplyCommand::Refresh,
            SupplyAction::Output(on) => SupplyCommand::Write(Write::Output(on)),
            SupplyAction::Set(field, value) => {
                self.send_supply_value(kind, field, value);
                return;
            }
            SupplyAction::Recall(slot) => SupplyCommand::Write(Write::Recall(slot)),
            // The set values of the data become the preset; nothing without data.
            SupplyAction::Store(slot) => {
                let Some(data) = self.supply_data(kind) else {
                    return;
                };
                SupplyCommand::Write(Write::Store {
                    slot,
                    voltage: data.value(SupplyField::Voltage),
                    current: data.value(SupplyField::Current),
                })
            }
            // A supply without a buzzer the driver can switch gets nothing.
            SupplyAction::Buzzer(on) if kind.info().has_buzzer => {
                SupplyCommand::Write(Write::Buzzer(on))
            }
            SupplyAction::Buzzer(_) => return,
        };
        self.supply_handle(kind).send(command);
    }

    /// Send `value` as `field` of `kind`, unless the drivers would reject it:
    /// not finite or sign-negative (`-0.0` included) as the `f32` they write.
    fn send_supply_value(&mut self, kind: SupplyKind, field: SupplyField, value: f64) {
        let written = value as f32;
        if !written.is_finite() || written.is_sign_negative() {
            return;
        }
        let command = SupplyCommand::Write(Write::Set(field, value));
        self.supply_handle(kind).send(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;
    use crate::core::types::ConnectionState;
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::hanmatek::model::ProtectionStatus;
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{Bench, Driver, HM, IPS, REAL_SUPPLIES, kind_of, supply_ids};

    #[test]
    fn limits_come_from_the_drivers_and_from_what_the_ips3608_reports() {
        let hm = supply_limits(kind_of(HM), None);
        assert_eq!((hm.voltage, hm.current, hm.power), (30.0, 10.0, 300.0));
        assert_eq!(supply_limits(kind_of(HM), Some((99.0, 99.0))), hm);

        let ips = supply_limits(kind_of(IPS), None);
        assert_eq!(ips.voltage, 36.0);
        assert_eq!(ips.current, f64::from(8.2_f32));
        assert_eq!(ips.power, f64::from(36.0_f32 * 8.2_f32));
        // What the supply reports, but never more than the driver writes.
        assert_eq!(supply_limits(kind_of(IPS), Some((36.0, 8.0))).current, 8.0);
        assert_eq!(supply_limits(kind_of(IPS), Some((60.0, 15.0))), ips);
        assert_eq!(supply_limits(kind_of(IPS), Some((0.0, f32::NAN))), ips);
    }

    #[test]
    fn both_snapshots_read_as_one_shape() {
        let bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm = bench.app.supply_data(kind_of(HM)).unwrap();
        assert!(hm.output_on && hm.trips.is_empty() && hm.regulation.is_none());
        assert_eq!(hm.values.map(|v| v as f32), [12.0, 2.0, 13.0, 2.5, 60.0]);
        assert_eq!(
            (hm.voltage as f32, hm.current as f32, hm.power as f32),
            (12.0, 0.482, 5.784)
        );
        assert_eq!(hm.presets[3], (12.0, 2.0));
        assert_eq!(hm.limits, supply_limits(kind_of(HM), None));

        let ips = bench.app.supply_data(kind_of(IPS)).unwrap();
        assert_eq!(ips.values.map(|v| v as f32), [5.0, 1.2, 6.0, 1.5, 50.0]);
        assert_eq!(ips.regulation, Some(Regulation::Cc));
        assert_eq!((ips.limits.voltage, ips.limits.current), (36.0, 8.0)); // the demo reports 8 A
        assert_eq!(ips.value(SupplyField::Ocp) as f32, 1.5);
    }

    #[test]
    fn trips_and_missing_data() {
        let mut hm = demo::hanmatek_snapshot();
        hm.protection_status = ProtectionStatus::new(0b101);
        assert_eq!(hanmatek::supply::supply_data(&hm).trips, ["OVP", "OPP"]);
        let mut ips = demo::fnirsi_snapshot();
        ips.protection = ProtectionState::new(2);
        assert_eq!(fnirsi::supply::supply_data(&ips).trips, ["OCP"]);

        let mixed = Bench::supply_mixed(HM, [1440.0, 900.0]);
        for id in supply_ids() {
            assert_eq!(mixed.app.supply_data(kind_of(id)), None, "{id}");
            assert!(!mixed.app.supply_live(kind_of(id)), "{id}");
        }
        // A snapshot alone is not live.
        let mut stale = Bench::supply(IPS, [1440.0, 900.0], &[]);
        stale.app.fnirsi_connection = ConnectionState::Disconnected;
        assert!(stale.app.supply_data(kind_of(IPS)).is_some());
        assert!(!stale.app.supply_live(kind_of(IPS)));
    }

    #[test]
    fn a_supply_is_live_only_with_a_snapshot_of_this_connection() {
        // The worker reports "Connected" and then the first snapshot; a frame can fall between them.
        for id in supply_ids() {
            let other = supply_ids().into_iter().find(|other| *other != id).unwrap();
            let live = |bench: &Bench, id: &str| bench.app.supply_live(kind_of(id));
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert!(live(&bench, id) && live(&bench, other), "{id}");

            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!live(&bench, id), "{id}");
            // The old values are still there.
            assert!(bench.app.supply_data(kind_of(id)).is_some(), "{id}");
            assert!(live(&bench, other), "{id}");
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
    fn a_snapshot_adds_one_entry_and_connecting_starts_the_history_again() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let kind = kind_of(HM);
        assert_eq!(bench.app.supply_history(kind).len(), 1800);
        let mut data = bench.app.supply_data(kind).unwrap();
        // Two reports read in one frame (a readback right after a poll): one entry, the newest.
        data.voltage = 8.0;
        bench.deliver_data(HM, data.clone());
        data.voltage = 9.0;
        bench.deliver_data(HM, data);
        bench.frame();
        let now = bench.ctx().input(|input| input.time);
        let last = *bench.app.supply_history(kind).back().unwrap();
        assert_eq!((last.t, last.voltage), (now, 9.0));
        assert_eq!(bench.app.supply_history(kind).len(), 1801);
        // A frame without data adds nothing.
        bench.frame();
        assert_eq!(bench.app.supply_history(kind).len(), 1801);
        // The other supply's history is its own.
        assert_eq!(bench.app.supply_history(kind_of(IPS)).len(), 1800);

        bench.deliver_connection(HM, ConnectionState::Connected);
        bench.deliver_same_data(HM);
        bench.frame();
        assert_eq!(bench.app.supply_history(kind).len(), 1);

        // The same path for the IPS3608.
        bench.deliver_same_data(IPS);
        bench.frame();
        assert_eq!(bench.app.supply_history(kind_of(IPS)).len(), 1801);
    }

    #[test]
    fn every_action_sends_its_command_to_its_supply_only() {
        use SupplyAction::*;
        for id in REAL_SUPPLIES {
            let other = REAL_SUPPLIES
                .into_iter()
                .find(|other| *other != id)
                .unwrap();
            let kind = kind_of(id);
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
                bench.app.supply_act(kind, action);
                assert_eq!(bench.sent_to(id), [expected], "{id} {action:?}");
            }
            bench.app.supply_act(kind, Connect);
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{sent:?}"
            );
            bench.app.supply_act(kind, Buzzer(false));
            let buzzer: &[&str] = match id {
                HM => &["SetBuzzer(false)"],
                IPS => &[],
                _ => unreachable!("{id}"),
            };
            assert_eq!(bench.sent_to(id), buzzer);
            // Never a value the drivers would reject, and never the other supply.
            for bad in [f64::NAN, f64::INFINITY, -1.0, -0.0] {
                bench.app.supply_act(kind, Set(SupplyField::Voltage, bad));
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            assert_eq!(bench.sent_to(other), Vec::<String>::new());
        }
    }

    #[test]
    fn connect_sends_the_settings_as_connection_values() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.app.settings.hanmatek_baud = 19_200;
        bench.app.settings.hanmatek_slave = 7;
        bench.app.settings.hanmatek_timeout_ms = 650;
        bench.app.settings.fnirsi_port = " /dev/cu.usbmodem99 ".to_string();
        bench.app.settings.fnirsi_timeout_ms = 1_500;
        bench.app.supply_act(kind_of(HM), SupplyAction::Connect);
        bench.app.supply_act(kind_of(IPS), SupplyAction::Connect);
        let numbers = r#"{"baud": 19200, "slave": 7, "timeout_ms": 650}"#;
        let port = r#""/dev/cu.usbserial-1420""#;
        let hm = format!("Connect(ConnectionValues {{ port: {port}, numbers: {numbers} }})");
        assert_eq!(bench.sent_to(HM), [hm]);
        let ips = r#"Connect(ConnectionValues { port: "/dev/cu.usbmodem99", numbers: {"timeout_ms": 1500} })"#;
        assert_eq!(bench.sent_to(IPS), [ips]);
        // Every number the drivers' `connect` reads.
        for id in REAL_SUPPLIES {
            let info = kind_of(id).info();
            let keys: Vec<_> = info.defaults().numbers.into_keys().collect();
            let expected = match id {
                HM => vec!["baud", "slave", "timeout_ms"],
                IPS => vec!["timeout_ms"],
                _ => unreachable!("{id}"),
            };
            assert_eq!(keys, expected, "{id}");
        }
    }

    #[test]
    fn a_scan_fills_an_empty_port_with_the_detected_one() {
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let ports = vec![
            "/dev/cu.usbmodem7".to_string(),
            "/dev/cu.usbmodem8".to_string(),
        ];
        let found = |detected: &str| SupplyEvent::PortsUpdated {
            ports: ports.clone(),
            detected: Some(detected.to_string()),
        };
        // A saved port stays.
        bench.deliver(IPS, found("/dev/cu.usbmodem8"));
        bench.frame();
        assert_eq!(bench.app.fnirsi_ports, ports);
        assert_eq!(bench.app.settings.fnirsi_port, "/dev/cu.usbmodem14201");

        bench.app.settings.fnirsi_port.clear();
        bench.deliver(IPS, found("/dev/cu.usbmodem8"));
        bench.frame();
        assert_eq!(bench.app.settings.fnirsi_port, "/dev/cu.usbmodem8");
        let last = &bench.app.logs.entries().back().unwrap();
        assert_eq!(
            (last.source.as_str(), last.message.as_str()),
            ("fnirsi", "Detected IPS3608 on /dev/cu.usbmodem8")
        );

        // The same for the HM310T (its worker detects none: it has no USB ids).
        bench.app.settings.hanmatek_port.clear();
        let none = SupplyEvent::PortsUpdated {
            ports: ports.clone(),
            detected: None,
        };
        bench.deliver(HM, none);
        bench.deliver(HM, found("/dev/cu.usbmodem7"));
        bench.frame();
        assert_eq!(bench.app.hanmatek_ports, ports);
        assert_eq!(bench.app.settings.hanmatek_port, "/dev/cu.usbmodem7");
    }
}
