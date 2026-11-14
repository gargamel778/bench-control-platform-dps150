//! What the supply console needs from the app: both supplies' snapshots in
//! one shape, their limits, one way to send to either, and their history.

use std::collections::VecDeque;
use std::time::Duration;

use eframe::egui::Context;

use super::BenchControlApp;
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::fnirsi::driver as fnirsi_driver;
use crate::devices::fnirsi::model::{FnirsiSnapshot, RegulationMode};
use crate::devices::fnirsi::runtime::FnirsiCommand;
use crate::devices::hanmatek::driver as hanmatek_driver;
use crate::devices::hanmatek::model::HanmatekSnapshot;
use crate::devices::hanmatek::runtime::HanmatekCommand;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SupplyField {
    Voltage,
    Current,
    Ovp,
    Ocp,
    Opp,
}

impl SupplyField {
    pub(crate) const ALL: [SupplyField; 5] = [
        SupplyField::Voltage,
        SupplyField::Current,
        SupplyField::Ovp,
        SupplyField::Ocp,
        SupplyField::Opp,
    ];

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Voltage => 0,
            Self::Current => 1,
            Self::Ovp => 2,
            Self::Ocp => 3,
            Self::Opp => 4,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Voltage => "voltage",
            Self::Current => "current",
            Self::Ovp => "ovp",
            Self::Ocp => "ocp",
            Self::Opp => "opp",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Voltage => "voltage setpoint",
            Self::Current => "current limit",
            Self::Ovp => "OVP",
            Self::Ocp => "OCP",
            Self::Opp => "OPP",
        }
    }
}

/// Everything the console can ask of a supply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SupplyAction {
    ScanPorts,
    Connect,
    Disconnect,
    Refresh,
    Output(bool),
    Set(SupplyField, f64),
    Recall(u8),
    Store(u8),
    Buzzer(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Regulation {
    Cv,
    Cc,
    Unknown(String),
}

/// Upper limits of a supply's setpoints and of its OPP.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Limits {
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
}

/// What a supply reported last, in one shape for both.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SupplyData {
    pub output_on: bool,
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
    /// Reported setpoints and protection values, by `SupplyField::index`.
    pub values: [f64; 5],
    pub presets: [(f64, f64); 6],
    /// Labels of the active protection trips; empty: OK.
    pub trips: Vec<String>,
    /// `None` on the HM310T, whose snapshot has no regulation mode.
    pub regulation: Option<Regulation>,
    pub limits: Limits,
}

impl SupplyData {
    pub(crate) fn value(&self, field: SupplyField) -> f64 {
        self.values[field.index()]
    }

    fn from_hanmatek(snapshot: &HanmatekSnapshot) -> Self {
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
                .map(|preset| (f64::from(preset.voltage), f64::from(preset.current))),
            trips: snapshot
                .protection_status
                .active_labels()
                .into_iter()
                .map(str::to_string)
                .collect(),
            regulation: None,
            limits: supply_limits(SupplyKind::Hanmatek, None),
        }
    }

    fn from_fnirsi(snapshot: &FnirsiSnapshot) -> Self {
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
                .map(|preset| (f64::from(preset.voltage), f64::from(preset.current))),
            trips,
            regulation: Some(regulation),
            limits: supply_limits(
                SupplyKind::Fnirsi,
                Some((snapshot.max_voltage, snapshot.max_current)),
            ),
        }
    }
}

/// One entry of a supply's history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SupplySample {
    pub t: f64,
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
}

/// How far back a supply's history reaches, in seconds.
pub(crate) const SUPPLY_HISTORY_SECS: f64 = 900.0;
/// The most entries a supply's history keeps (deviation 20).
pub(crate) const MAX_SUPPLY_HISTORY: usize = 3_600;

/// Appends `sample`, then drops from the front what is older than 900 s before it or beyond the cap.
pub(crate) fn push_sample(history: &mut VecDeque<SupplySample>, sample: SupplySample) {
    history.push_back(sample);
    let oldest = sample.t - SUPPLY_HISTORY_SECS;
    while history.len() > MAX_SUPPLY_HISTORY
        || history.front().is_some_and(|first| first.t < oldest)
    {
        history.pop_front();
    }
}

/// Deviation 16. `reported` is the IPS3608's (`max_voltage`, `max_current`); ignored for the HM310T.
pub(crate) fn supply_limits(kind: SupplyKind, reported: Option<(f32, f32)>) -> Limits {
    match kind {
        SupplyKind::Hanmatek => {
            use hanmatek_driver::{CURRENT_LIMIT, VOLTAGE_LIMIT};
            Limits {
                voltage: f64::from(VOLTAGE_LIMIT),
                current: f64::from(CURRENT_LIMIT),
                power: f64::from(VOLTAGE_LIMIT * CURRENT_LIMIT),
            }
        }
        SupplyKind::Fnirsi => {
            use fnirsi_driver::{CURRENT_LIMIT, VOLTAGE_LIMIT};
            // What the supply reports, but never more than the driver writes;
            // a report of zero or not a number counts as none.
            let limit = |reported: Option<f32>, driver: f32| match reported {
                Some(value) if value.is_finite() && value > 0.0 => f64::from(value.min(driver)),
                _ => f64::from(driver),
            };
            Limits {
                voltage: limit(reported.map(|(voltage, _)| voltage), VOLTAGE_LIMIT),
                current: limit(reported.map(|(_, current)| current), CURRENT_LIMIT),
                power: f64::from(VOLTAGE_LIMIT * CURRENT_LIMIT),
            }
        }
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
                let spec = values::field_spec(kind, field, data.limits);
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
    use crate::devices::fnirsi::runtime::FnirsiEvent;
    use crate::devices::hanmatek::model::ProtectionStatus;
    use crate::devices::hanmatek::runtime::HanmatekEvent;
    use crate::ui::console::testing::{Bench, Driver};

    #[test]
    fn limits_come_from_the_drivers_and_from_what_the_ips3608_reports() {
        use SupplyKind::*;
        let hm = supply_limits(Hanmatek, None);
        assert_eq!((hm.voltage, hm.current, hm.power), (30.0, 10.0, 300.0));
        assert_eq!(supply_limits(Hanmatek, Some((99.0, 99.0))), hm);

        let ips = supply_limits(Fnirsi, None);
        assert_eq!(ips.voltage, 36.0);
        assert_eq!(ips.current, f64::from(8.2_f32));
        assert_eq!(ips.power, f64::from(36.0_f32 * 8.2_f32));
        // What the supply reports, but never more than the driver writes.
        assert_eq!(supply_limits(Fnirsi, Some((36.0, 8.0))).current, 8.0);
        assert_eq!(supply_limits(Fnirsi, Some((60.0, 15.0))), ips);
        assert_eq!(supply_limits(Fnirsi, Some((0.0, f32::NAN))), ips);
    }

    #[test]
    fn both_snapshots_read_as_one_shape() {
        let bench = Bench::supply(SupplyKind::Hanmatek, [1440.0, 900.0], &[]);
        let hm = bench.app.supply_data(SupplyKind::Hanmatek).unwrap();
        assert!(hm.output_on && hm.trips.is_empty() && hm.regulation.is_none());
        assert_eq!(hm.values.map(|v| v as f32), [12.0, 2.0, 13.0, 2.5, 60.0]);
        assert_eq!(
            (hm.voltage as f32, hm.current as f32, hm.power as f32),
            (12.0, 0.482, 5.784)
        );
        assert_eq!(hm.presets[3], (12.0, 2.0));
        assert_eq!(hm.limits, supply_limits(SupplyKind::Hanmatek, None));

        let ips = bench.app.supply_data(SupplyKind::Fnirsi).unwrap();
        assert_eq!(ips.values.map(|v| v as f32), [5.0, 1.2, 6.0, 1.5, 50.0]);
        assert_eq!(ips.regulation, Some(Regulation::Cc));
        assert_eq!((ips.limits.voltage, ips.limits.current), (36.0, 8.0)); // the demo reports 8 A
        assert_eq!(ips.value(SupplyField::Ocp) as f32, 1.5);
    }

    #[test]
    fn trips_and_missing_data() {
        let mut bench = Bench::supply(SupplyKind::Hanmatek, [1440.0, 900.0], &[]);
        bench
            .app
            .hanmatek_snapshot
            .as_mut()
            .unwrap()
            .protection_status = ProtectionStatus::new(0b101);
        bench.app.fnirsi_snapshot.as_mut().unwrap().protection = ProtectionState::new(2);
        assert_eq!(
            bench.app.supply_data(SupplyKind::Hanmatek).unwrap().trips,
            ["OVP", "OPP"]
        );
        assert_eq!(
            bench.app.supply_data(SupplyKind::Fnirsi).unwrap().trips,
            ["OCP"]
        );

        let mixed = Bench::supply_mixed(SupplyKind::Hanmatek, [1440.0, 900.0]);
        for kind in SupplyKind::ALL {
            assert_eq!(mixed.app.supply_data(kind), None);
            assert!(!mixed.app.supply_live(kind));
        }
        // A snapshot alone is not live.
        let mut stale = Bench::supply(SupplyKind::Fnirsi, [1440.0, 900.0], &[]);
        stale.app.fnirsi_connection = ConnectionState::Disconnected;
        assert!(stale.app.supply_data(SupplyKind::Fnirsi).is_some());
        assert!(!stale.app.supply_live(SupplyKind::Fnirsi));
    }

    #[test]
    fn a_supply_is_live_only_with_a_snapshot_of_this_connection() {
        // The worker reports "Connected" and then the first snapshot; a frame can fall between them.
        let mut bench = Bench::supply(SupplyKind::Hanmatek, [1440.0, 900.0], &[]);
        assert!(
            bench.app.supply_live(SupplyKind::Hanmatek)
                && bench.app.supply_live(SupplyKind::Fnirsi)
        );
        let connected = || ConnectionState::Connected;

        let snapshot = bench.app.hanmatek_snapshot.clone().unwrap();
        bench
            .hanmatek_events
            .send(HanmatekEvent::ConnectionStateChanged(connected()))
            .unwrap();
        bench.frame();
        assert!(!bench.app.supply_live(SupplyKind::Hanmatek));
        assert!(bench.app.supply_data(SupplyKind::Hanmatek).is_some()); // the old values are still there
        assert!(bench.app.supply_live(SupplyKind::Fnirsi));
        bench
            .hanmatek_events
            .send(HanmatekEvent::SnapshotUpdated(snapshot))
            .unwrap();
        bench.frame();
        assert!(bench.app.supply_live(SupplyKind::Hanmatek));

        let snapshot = bench.app.fnirsi_snapshot.clone().unwrap();
        bench
            .fnirsi_events
            .send(FnirsiEvent::ConnectionStateChanged(connected()))
            .unwrap();
        bench.frame();
        assert!(!bench.app.supply_live(SupplyKind::Fnirsi));
        // Both in one frame, as the worker sends them: live at once.
        bench
            .fnirsi_events
            .send(FnirsiEvent::ConnectionStateChanged(connected()))
            .unwrap();
        bench
            .fnirsi_events
            .send(FnirsiEvent::SnapshotUpdated(snapshot))
            .unwrap();
        bench.frame();
        assert!(bench.app.supply_live(SupplyKind::Fnirsi));
    }

    #[test]
    fn the_history_keeps_15_minutes_and_at_most_3600_entries() {
        let sample = |t: f64| SupplySample {
            t,
            voltage: 12.0,
            current: 0.5,
            power: 6.0,
        };
        let mut history = VecDeque::new();
        for step in 0..=4000 {
            push_sample(&mut history, sample(f64::from(step) * 0.5)); // 0 to 2000 s
        }
        assert_eq!(history.len(), 1801);
        assert_eq!(
            (history.front().unwrap().t, history.back().unwrap().t),
            (1100.0, 2000.0)
        );

        let mut fast = VecDeque::new();
        for step in 0..5000 {
            push_sample(&mut fast, sample(f64::from(step) * 0.125)); // 625 s, eight a second
        }
        assert_eq!(fast.len(), MAX_SUPPLY_HISTORY);
        assert_eq!(
            (fast.front().unwrap().t, fast.back().unwrap().t),
            (175.0, 624.875)
        );
    }

    #[test]
    fn a_snapshot_adds_one_entry_and_connecting_starts_the_history_again() {
        let mut bench = Bench::supply(SupplyKind::Hanmatek, [1440.0, 900.0], &[]);
        let kind = SupplyKind::Hanmatek;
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
            .send(HanmatekEvent::SnapshotUpdated(snapshot.clone()))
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
        assert_eq!(bench.app.supply_history(SupplyKind::Fnirsi).len(), 1800);

        let connected = HanmatekEvent::ConnectionStateChanged(ConnectionState::Connected);
        bench.hanmatek_events.send(connected).unwrap();
        bench
            .hanmatek_events
            .send(HanmatekEvent::SnapshotUpdated(snapshot))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.supply_history(kind).len(), 1);

        // The same path for the IPS3608.
        let snapshot = bench.app.fnirsi_snapshot.clone().unwrap();
        bench
            .fnirsi_events
            .send(FnirsiEvent::SnapshotUpdated(snapshot))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.supply_history(SupplyKind::Fnirsi).len(), 1801);
    }

    #[test]
    fn every_action_sends_its_command_to_its_supply_only() {
        use SupplyAction::*;
        for kind in SupplyKind::ALL {
            let other = SupplyKind::ALL[1 - kind.index()];
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            let (set_v, set_a) = match kind {
                SupplyKind::Hanmatek => ("12.0", "2.0"),
                SupplyKind::Fnirsi => ("5.0", "1.2"),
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
                assert_eq!(bench.sent_to(kind), [expected], "{kind:?} {action:?}");
            }
            bench.app.supply_act(kind, Connect);
            let sent = bench.sent_to(kind);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{sent:?}"
            );
            bench.app.supply_act(kind, Buzzer(false));
            let buzzer: &[&str] = if kind == SupplyKind::Hanmatek {
                &["SetBuzzer(false)"]
            } else {
                &[]
            };
            assert_eq!(bench.sent_to(kind), buzzer);
            // Never a value the drivers would reject, and never the other supply.
            for bad in [f64::NAN, f64::INFINITY, -1.0, -0.0] {
                bench.app.supply_act(kind, Set(SupplyField::Voltage, bad));
            }
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
            assert_eq!(bench.sent_to(other), Vec::<String>::new());
        }
    }
}
