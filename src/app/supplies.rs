//! What the supply console needs from the app: both supplies' snapshots in
//! one shape, their limits, one way to send to either, and their history.

use std::collections::VecDeque;
use std::time::Duration;

use eframe::egui::Context;

use super::BenchControlApp;
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::fnirsi::model::{FnirsiSnapshot, RegulationMode};
use crate::devices::fnirsi::runtime::FnirsiCommand;
use crate::devices::hanmatek::model::HanmatekSnapshot;
use crate::devices::hanmatek::runtime::HanmatekCommand;
use crate::devices::{fnirsi, hanmatek};
use crate::kinds::supply::{
    Limits, Regulation, SupplyAction, SupplyData, SupplyField, SupplyInfo, SupplySample, Totals,
    push_sample,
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

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hanmatek => "HM310T",
            Self::Fnirsi => "IPS3608",
        }
    }

    pub(crate) fn maker(self) -> &'static str {
        match self {
            Self::Hanmatek => "Hanmatek",
            Self::Fnirsi => "FNIRSI",
        }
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
        use crate::core::types::AppTab;
        match self {
            Self::Hanmatek => AppTab::Hanmatek,
            Self::Fnirsi => AppTab::Fnirsi,
        }
    }

    /// What the supply is: limits, fields, rows and connection.
    pub(crate) fn info(self) -> &'static SupplyInfo {
        match self {
            Self::Hanmatek => &hanmatek::INFO,
            Self::Fnirsi => &fnirsi::INFO,
        }
    }
}

/// Today's page reads the snapshots through these; each fills every field the
/// way its driver's `supply_data` does.
impl SupplyData {
    pub(crate) fn from_hanmatek(snapshot: &HanmatekSnapshot) -> Self {
        Self {
            output_on: snapshot.output_enabled,
            voltage: f64::from(snapshot.voltage_display),
            current: f64::from(snapshot.current_display),
            power: f64::from(snapshot.power_display),
            values: [
                snapshot.voltage_setpoint,
                snapshot.current_setpoint,
                snapshot.ovp,
                snapshot.ocp,
                snapshot.opp,
            ]
            .map(f64::from),
            presets: snapshot
                .presets
                .iter()
                .map(|preset| (f64::from(preset.voltage), f64::from(preset.current)))
                .collect(),
            trips: snapshot
                .protection_status
                .active_labels()
                .into_iter()
                .map(str::to_string)
                .collect(),
            regulation: None,
            limits: supply_limits(SupplyKind::Hanmatek, None),
            totals: None,
            buzzer: snapshot.buzzer_enabled,
            protection_values: Vec::new(),
            device_values: vec![
                snapshot.model_id.to_string(),
                snapshot.communication_address.to_string(),
            ],
        }
    }

    pub(crate) fn from_fnirsi(snapshot: &FnirsiSnapshot) -> Self {
        let trips = if snapshot.protection.is_ok() {
            Vec::new()
        } else {
            vec![snapshot.protection.to_string()]
        };
        let regulation = match snapshot.regulation_mode {
            RegulationMode::ConstantVoltage => Regulation::Cv,
            RegulationMode::ConstantCurrent => Regulation::Cc,
            mode @ RegulationMode::Unknown(_) => Regulation::Unknown(mode.to_string()),
        };
        Self {
            output_on: snapshot.output_enabled,
            voltage: f64::from(snapshot.voltage_output),
            current: f64::from(snapshot.current_output),
            power: f64::from(snapshot.power_output),
            values: [
                snapshot.voltage_setpoint,
                snapshot.current_setpoint,
                snapshot.ovp,
                snapshot.ocp,
                snapshot.opp,
            ]
            .map(f64::from),
            presets: snapshot
                .presets
                .iter()
                .map(|preset| (f64::from(preset.voltage), f64::from(preset.current)))
                .collect(),
            trips,
            regulation: Some(regulation),
            limits: supply_limits(
                SupplyKind::Fnirsi,
                Some((snapshot.max_voltage, snapshot.max_current)),
            ),
            totals: Some(Totals {
                energy_wh: f64::from(snapshot.energy_wh),
                charge_ah: f64::from(snapshot.capacity_ah),
            }),
            buzzer: None,
            protection_values: vec![
                format!("{:.0} \u{00B0}C", snapshot.otp),
                format!("{:.1} V", snapshot.lvp),
            ],
            device_values: vec![
                snapshot.model.clone(),
                format!(
                    "{:.1} V / {:.2} A",
                    snapshot.max_voltage, snapshot.max_current
                ),
                format!("{:.2} V", snapshot.input_voltage),
                format!("{:.1} \u{00B0}C", snapshot.temperature),
                snapshot.brightness.to_string(),
                snapshot.volume.to_string(),
                if snapshot.metering_enabled {
                    "ON"
                } else {
                    "OFF"
                }
                .to_string(),
            ],
        }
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

    /// The last snapshot of `kind`, also one of an earlier connection.
    pub(crate) fn supply_data(&self, kind: SupplyKind) -> Option<SupplyData> {
        match kind {
            SupplyKind::Hanmatek => self
                .hanmatek_snapshot
                .as_ref()
                .map(SupplyData::from_hanmatek),
            SupplyKind::Fnirsi => self.fnirsi_snapshot.as_ref().map(SupplyData::from_fnirsi),
        }
    }

    /// Connected, and a snapshot arrived since the supply last connected (deviation 31).
    pub(crate) fn supply_live(&self, kind: SupplyKind) -> bool {
        *self.supply_connection(kind) == ConnectionState::Connected
            && self.supply_fresh[kind.index()]
    }

    pub(crate) fn supply_history(&self, kind: SupplyKind) -> &VecDeque<SupplySample> {
        &self.supply_history[kind.index()]
    }

    /// The readings of the snapshot of `kind` as one entry at `now` (egui time).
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
        match (kind, action) {
            (SupplyKind::Hanmatek, SupplyAction::ScanPorts) => self.refresh_hanmatek_ports(),
            (SupplyKind::Hanmatek, SupplyAction::Connect) => self.connect_hanmatek(),
            (SupplyKind::Hanmatek, SupplyAction::Disconnect) => self.disconnect_hanmatek(),
            (SupplyKind::Hanmatek, SupplyAction::Refresh) => self.refresh_hanmatek(),
            (SupplyKind::Hanmatek, SupplyAction::Output(on)) => self.set_hanmatek_output(on),
            (SupplyKind::Hanmatek, SupplyAction::Recall(slot)) => self.recall_hanmatek_preset(slot),
            (SupplyKind::Hanmatek, SupplyAction::Store(slot)) => self.save_hanmatek_preset(slot),
            (SupplyKind::Hanmatek, SupplyAction::Buzzer(on)) => self.set_hanmatek_buzzer(on),
            (SupplyKind::Fnirsi, SupplyAction::ScanPorts) => self.refresh_fnirsi_ports(),
            (SupplyKind::Fnirsi, SupplyAction::Connect) => self.connect_fnirsi(),
            (SupplyKind::Fnirsi, SupplyAction::Disconnect) => self.disconnect_fnirsi(),
            (SupplyKind::Fnirsi, SupplyAction::Refresh) => self.refresh_fnirsi(),
            (SupplyKind::Fnirsi, SupplyAction::Output(on)) => self.set_fnirsi_output(on),
            (SupplyKind::Fnirsi, SupplyAction::Recall(slot)) => self.recall_fnirsi_preset(slot),
            (SupplyKind::Fnirsi, SupplyAction::Store(slot)) => self.save_fnirsi_preset(slot),
            // The IPS3608 has no buzzer the driver can switch.
            (SupplyKind::Fnirsi, SupplyAction::Buzzer(_)) => {}
            (kind, SupplyAction::Set(field, value)) => self.send_supply_value(kind, field, value),
        }
    }

    /// Send `value` as `field` of `kind`, unless the drivers would reject it:
    /// not finite or sign-negative (`-0.0` included) as the `f32` they get.
    fn send_supply_value(&mut self, kind: SupplyKind, field: SupplyField, value: f64) {
        let value = value as f32;
        if !value.is_finite() || value.is_sign_negative() {
            return;
        }
        match kind {
            SupplyKind::Hanmatek => self.hanmatek_runtime.send(match field {
                SupplyField::Voltage => HanmatekCommand::SetVoltage(value),
                SupplyField::Current => HanmatekCommand::SetCurrent(value),
                SupplyField::Ovp => HanmatekCommand::SetOvp(value),
                SupplyField::Ocp => HanmatekCommand::SetOcp(value),
                SupplyField::Opp => HanmatekCommand::SetOpp(value),
            }),
            SupplyKind::Fnirsi => self.fnirsi_runtime.send(match field {
                SupplyField::Voltage => FnirsiCommand::SetVoltage(value),
                SupplyField::Current => FnirsiCommand::SetCurrent(value),
                SupplyField::Ovp => FnirsiCommand::SetOvp(value),
                SupplyField::Ocp => FnirsiCommand::SetOcp(value),
                SupplyField::Opp => FnirsiCommand::SetOpp(value),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::ConnectionState;
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::hanmatek::model::ProtectionStatus;
    use crate::devices::hanmatek::runtime::HanmatekEvent;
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
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench
            .app
            .hanmatek_snapshot
            .as_mut()
            .unwrap()
            .protection_status = ProtectionStatus::new(0b101);
        bench.app.fnirsi_snapshot.as_mut().unwrap().protection = ProtectionState::new(2);
        assert_eq!(
            bench.app.supply_data(kind_of(HM)).unwrap().trips,
            ["OVP", "OPP"]
        );
        assert_eq!(bench.app.supply_data(kind_of(IPS)).unwrap().trips, ["OCP"]);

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
        let mut snapshot = bench.app.hanmatek_snapshot.clone().unwrap();
        // Two snapshots read in one frame (a readback right after a poll): one entry, the newest.
        snapshot.voltage_display = 8.0;
        bench
            .hanmatek_events
            .send(HanmatekEvent::SnapshotUpdated(snapshot.clone()))
            .unwrap();
        snapshot.voltage_display = 9.0;
        bench
            .hanmatek_events
            .send(HanmatekEvent::SnapshotUpdated(snapshot))
            .unwrap();
        bench.frame();
        let now = bench.ctx().input(|input| input.time);
        let last = *bench.app.supply_history(kind).back().unwrap();
        assert_eq!((last.t, last.voltage), (now, 9.0));
        assert_eq!(bench.app.supply_history(kind).len(), 1801);
        // A frame without a snapshot adds nothing.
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
}
