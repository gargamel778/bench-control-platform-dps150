//! Fixed sample data for the demo mode (`BCP_DEMO`): what the pages show
//! without any instrument. The values follow the UI mockups in
//! `docs/research/ui-redesign-mockups.html`. Here the scope, its data from its folder
//! (`devices::rigol::demo`); every other device's demo comes through its instrument
//! (`Instrument::apply_demo`, `apply_state`): the meter's data from its folder
//! (`devices::fnb58::demo`), each supply's from its driver's folder or its profile
//! (`SupplyEntry::demo`).

use std::time::Instant;

use super::capture::{DemoState, DemoVariant};
use super::{BenchControlApp, ScreenshotStatus, WaveformCursorTarget, WaveformStatus};
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::rigol::demo;
use crate::devices::rigol::model::Field;
use crate::devices::{Kind, rigol};
use crate::ui::console::scope::InspectorTab;

/// Fill the app state as if the instruments had reported `variant`. Nothing
/// is sent to a worker. The active devices in tab order, each with its log
/// lines; the scope's last line closes the list.
pub(crate) fn apply(app: &mut BenchControlApp, variant: DemoVariant) {
    app.record(
        "app",
        LogLevel::Info,
        "Demo mode: sample data, no instruments",
    );
    let mut scope = false;
    for entry in app.active.clone() {
        match entry.kind {
            Kind::Scope => {
                apply_scope(app, variant);
                scope = true;
            }
            Kind::Supply(_) | Kind::Meter => {
                app.with_instrument(entry.id, |instrument, shell| {
                    instrument.apply_demo(shell, variant);
                });
            }
        }
    }
    if scope {
        app.record(rigol::ENTRY.id, LogLevel::Info, "Waveform CH1, CH2 updated");
    }
}

/// The oscilloscope is connected in both variants; with `Mixed` one read failed.
fn apply_scope(app: &mut BenchControlApp, variant: DemoVariant) {
    app.settings.rigol_host = demo::HOST.to_string();
    let mut scope = demo::snapshot();
    if variant != DemoVariant::Connected {
        scope.sample_rate = Field::err("timeout");
    }
    app.rigol_connection = ConnectionState::Connected;
    app.rigol_snapshot = Some(scope);
    for waveform in demo::waveforms() {
        let index = usize::from(waveform.channel - 1);
        app.rigol_waveforms[index] = Some(waveform);
    }
    app.rigol_waveform_visible_channels = [true, true, false, false];
    app.rigol_waveform_status = WaveformStatus::Ready;
    app.rigol_waveform_last_fetch = Some(Instant::now());
    app.rigol_waveform_time_cursors = [Some(-500e-6), Some(500e-6)];
}

/// Put the demo data in `states`, in this order (`BCP_STATE`). Call after
/// `apply`. Nothing is sent to a worker. A state of an instrument's kind goes
/// to it (a supply state to every active supply, in tab order); the scope's
/// to the shell.
pub(crate) fn apply_states(app: &mut BenchControlApp, states: &[DemoState]) {
    for &state in states {
        let (instruments, mut shell) = app.split();
        let mut taken = false;
        for instrument in instruments {
            taken |= instrument.apply_state(&mut shell, state);
        }
        if !taken {
            apply_shell_state(app, state);
        }
    }
}

/// A state of the scope, which the shell keeps itself.
fn apply_shell_state(app: &mut BenchControlApp, state: DemoState) {
    match state {
        DemoState::ScopeOff => {
            disconnect_scope(app, ConnectionState::Disconnected);
            app.record(rigol::ENTRY.id, LogLevel::Info, "Disconnected");
        }
        DemoState::ScopeFailed => {
            let error = ConnectionState::Error(demo::CONNECT_ERROR.to_string());
            disconnect_scope(app, error);
            app.record(rigol::ENTRY.id, LogLevel::Error, demo::CONNECT_ERROR);
        }
        DemoState::NoChannel => {
            app.rigol_waveform_visible_channels = [false; 4];
            app.rigol_waveforms.fill(None);
            app.rigol_waveform_status = WaveformStatus::Idle;
        }
        DemoState::NoWaveform => {
            app.rigol_waveforms.fill(None);
            app.rigol_waveform_time_cursors = [None, None];
            app.rigol_waveform_voltage_cursors = [None, None];
            app.rigol_waveform_status = WaveformStatus::Idle;
            app.rigol_waveform_last_fetch = None;
        }
        DemoState::WaveError => {
            app.rigol_waveform_status = WaveformStatus::Error;
            app.rigol_waveform_error = Some(demo::WAVEFORM_ERROR.to_string());
            app.record(rigol::ENTRY.id, LogLevel::Error, demo::WAVEFORM_ERROR);
        }
        DemoState::Wide => apply_wide(app),
        DemoState::Drawer => {
            app.console.scope.drawer_open = true;
            for (command, response) in demo::CONSOLE {
                app.push_console_entry(command.to_string(), Some(response.to_string()), None);
            }
        }
        DemoState::TabExport => app.console.scope.tab = InspectorTab::Export,
        DemoState::TabDevice => app.console.scope.tab = InspectorTab::Device,
        DemoState::Fit => app.rigol_waveform_screen_view = false,
        DemoState::Armed => {
            app.reset_rigol_waveform_cursors();
            app.rigol_waveform_cursor_target = Some(WaveformCursorTarget::TimeB);
        }
        // The states of the supplies and the meter, with no active instrument to take them.
        DemoState::SupplyWide
        | DemoState::SupplyOff
        | DemoState::SupplyTrip
        | DemoState::SupplyPending
        | DemoState::SupplyArmed
        | DemoState::SupplyPower
        | DemoState::SupplyLocked
        | DemoState::MeterOff
        | DemoState::MeterIdle
        | DemoState::MeterWide
        | DemoState::MeterCleared
        | DemoState::MeterArmed => {}
    }
}

/// What the app does when the scope reports `state` after a disconnect.
fn disconnect_scope(app: &mut BenchControlApp, state: ConnectionState) {
    app.rigol_connection = state;
    app.screenshot_status = ScreenshotStatus::Idle;
    app.rigol_waveform_status = WaveformStatus::Idle;
    app.rigol_waveforms.fill(None);
    app.rigol_waveform_error = None;
    app.rigol_waveform_last_fetch = None;
    app.rigol_waveform_time_cursors = [None, None];
    app.rigol_waveform_voltage_cursors = [None, None];
    app.rigol_waveform_cursor_target = None;
    app.rigol_snapshot = None;
    app.forget_moved_scope_view();
}

/// The wide data of the scope, all four channels shown, focus on CH1.
fn apply_wide(app: &mut BenchControlApp) {
    let scope = demo::snapshot_wide();
    app.settings.rigol_measurement_slots = demo::wide_measurement_slots();
    app.rigol_snapshot = Some(scope);
    for waveform in demo::waveforms_wide() {
        let index = usize::from(waveform.channel - 1);
        app.rigol_waveforms[index] = Some(waveform);
    }
    app.rigol_waveform_visible_channels = [true; 4];
    app.rigol_waveform_channel = 1;
    app.rigol_waveform_status = WaveformStatus::Ready;
    app.rigol_waveform_error = None;
    app.rigol_waveform_last_fetch = Some(Instant::now());
    app.reset_rigol_waveform_cursors();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::logging::LogEntry;
    use crate::devices::fnb58;
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{Bench, HM, IPS, supply_entry, supply_ids};

    /// The app in demo mode with all instruments connected and `states` applied.
    fn app(states: &[DemoState]) -> BenchControlApp {
        supply_app(HM, states)
    }

    /// `app` with the supply `id` active (`Bench::supply`).
    fn supply_app(id: &str, states: &[DemoState]) -> BenchControlApp {
        Bench::supply(id, [1440.0, 900.0], states).app
    }

    /// A bench in demo mode on the meter's page, all instruments connected, `states` applied.
    fn meter_bench(states: &[DemoState]) -> Bench {
        Bench::meter([1440.0, 900.0], states)
    }

    #[test]
    fn meter_states_put_the_demo_in_rare_views() {
        let bench = meter_bench(&[DemoState::MeterOff]);
        let off = bench.meter_inst();
        assert_eq!(off.connection, ConnectionState::Disconnected);
        assert_eq!(off.recording, None);
        assert_eq!(off.last_recording, Some(fnb58::demo::recording()));
        assert!(off.reading.is_some() && off.history.len() == 600);
        assert!(
            bench
                .app
                .logs
                .entries()
                .iter()
                .any(|e| e.message == "Recorded 19200 samples to fnb58-20261111-193855.csv")
        );

        let bench = meter_bench(&[DemoState::MeterIdle]);
        let idle = bench.meter_inst();
        assert_eq!(
            (idle.recording.clone(), idle.last_recording.clone()),
            (None, None)
        );
        assert_eq!(idle.connection, ConnectionState::Connected);

        let bench = meter_bench(&[DemoState::MeterWide]);
        let wide = bench.meter_inst();
        let reading = wide.reading.unwrap();
        assert_eq!(
            (reading.voltage, reading.current, reading.power),
            (48.0, 10.0, 480.0)
        );
        assert_eq!(wide.recording.as_ref().unwrap().rows, 44_555_900);
        assert_eq!(wide.found.len(), 2);
        let last = wide.history.back().unwrap();
        assert!((last.voltage - 48.0).abs() < 1e-9 && (last.current - 10.0).abs() < 1e-9);
        assert_eq!(wide.history.len(), 600);

        let cleared = meter_bench(&[DemoState::MeterCleared]);
        assert!(cleared.meter_inst().history.is_empty());
        let armed = meter_bench(&[DemoState::MeterArmed]);
        assert_eq!(armed.meter_inst().ui.reset_armed, Some(0.0));
    }

    /// Source, level and message of every line of `entries`.
    fn lines(entries: &[LogEntry]) -> Vec<(&str, LogLevel, &str)> {
        let lines = entries.iter();
        lines
            .map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()))
            .collect()
    }

    #[test]
    fn the_demo_logs_the_devices_in_tab_order_and_the_scope_last() {
        use LogLevel::{Error, Info, Warn};
        let connected = app(&[]);
        let entries: Vec<LogEntry> = connected.logs.entries().iter().cloned().collect();
        assert_eq!(
            lines(&entries),
            [
                ("app", Info, "Demo mode: sample data, no instruments"),
                (HM, Info, "Connected"),
                (IPS, Info, "Connected"),
                (
                    "fnirsi-fnb58",
                    Info,
                    "Recording to fnb58-20261111-193855.csv"
                ),
                ("rigol-dho924s", Info, "Waveform CH1, CH2 updated"),
            ]
        );

        let mixed = Bench::supply_mixed(HM, [1440.0, 900.0]).app;
        let entries: Vec<LogEntry> = mixed.logs.entries().iter().cloned().collect();
        let error = "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
        assert_eq!(
            lines(&entries),
            [
                ("app", Info, "Demo mode: sample data, no instruments"),
                (HM, Info, "Disconnected"),
                (IPS, Error, error),
                ("fnirsi-fnb58", Warn, "No FNB58 found"),
                ("rigol-dho924s", Info, "Waveform CH1, CH2 updated"),
            ]
        );

        // A supply state goes to every supply, in tab order, after the demo's lines.
        let off = app(&[DemoState::SupplyOff]);
        let entries: Vec<LogEntry> = off.logs.entries().iter().skip(5).cloned().collect();
        assert_eq!(
            lines(&entries),
            [(HM, Info, "Disconnected"), (IPS, Info, "Disconnected")]
        );
    }

    #[test]
    fn the_supply_histories_end_at_the_demo_data() {
        for id in supply_ids() {
            let app = supply_app(id, &[]);
            let supply = supply_entry(id);
            let samples = supply.demo().history;
            let shown = app.supply(id).unwrap();
            assert!(shown.history.iter().eq(samples.iter()), "{id}");
            assert_eq!((samples[0].t, samples[1799].t), (-899.5, 0.0), "{id}");
            let data = shown.data.as_ref().unwrap();
            let last = samples[1799];
            assert!((last.voltage - data.voltage).abs() < 0.01, "{id}");
            assert!((last.current - data.current).abs() < 0.01, "{id}");
        }
        // The IPS3608 goes into current limit: 5 V first, 1.2 A at the end.
        let app = app(&[]);
        let ips = &app.supply(IPS).unwrap().history;
        assert!((ips[0].voltage - 5.0).abs() < 0.01 && (ips[0].current - 0.35).abs() < 0.02);
        assert!(ips.iter().all(|s| s.current <= 1.21));
    }

    #[test]
    fn supply_states_put_the_demo_in_rare_views() {
        let wide = app(&[DemoState::SupplyWide]);
        let hm = wide.supply(HM).unwrap().data.clone().unwrap();
        assert_eq!((hm.voltage, hm.current, hm.power), (30.0, 10.0, 300.0));
        let ips = wide.supply(IPS).unwrap().data.clone().unwrap();
        assert_eq!(ips.regulation, Some(Regulation::Cv));
        assert_eq!(
            (ips.voltage as f32, ips.current as f32, ips.power as f32),
            (36.0, 8.2, 295.2)
        );
        assert_eq!(
            wide.supply(IPS).unwrap().values.port,
            "/dev/cu.usbmodem1420112345"
        );

        for id in supply_ids() {
            let off = supply_app(id, &[DemoState::SupplyOff]);
            let trip = supply_app(id, &[DemoState::SupplyTrip]);
            // The wide state keeps a trip.
            let trip_wide = supply_app(id, &[DemoState::SupplyTrip, DemoState::SupplyWide]);
            let supply = off.supply(id).unwrap();
            assert!(!supply.live() && supply.data.is_some(), "{id}");
            assert_eq!(supply.history.len(), 1800, "{id}");
            let data = trip.supply(id).unwrap().data.clone().unwrap();
            if supply_entry(id).info.has_trips {
                assert!(!data.output_on && !data.trips.is_empty(), "{id}");
            } else {
                // It reports no trips: the output goes off, with no label.
                assert!(!data.output_on && data.trips.is_empty(), "{id}");
            }
            let wide = trip_wide.supply(id).unwrap().data.clone().unwrap();
            assert_eq!(wide.trips, data.trips, "{id}");
        }
        let trip = app(&[DemoState::SupplyTrip]);
        let hm = trip.supply(HM).unwrap().data.clone().unwrap();
        assert_eq!(hm.trips.len(), 5);
    }

    #[test]
    fn states_change_what_the_scope_page_starts_with() {
        use crate::app::WaveformCursorTarget;
        use crate::app::capture::DemoState;
        use crate::devices::rigol::model::MeasurementKind;
        use crate::ui::console::scope::InspectorTab;
        use crate::ui::console::testing::Bench;
        let app = |states: &[DemoState]| Bench::scope([1440.0, 900.0], states).app;

        let off = app(&[DemoState::ScopeOff]);
        assert_eq!(off.rigol_connection, ConnectionState::Disconnected);
        assert!(off.rigol_snapshot.is_none());
        assert!(off.rigol_waveforms.iter().all(Option::is_none));

        let failed = app(&[DemoState::ScopeFailed]);
        assert!(matches!(&failed.rigol_connection,
            ConnectionState::Error(text) if text.contains("Connection refused")));

        assert!(
            app(&[DemoState::NoChannel])
                .visible_enabled_rigol_waveform_channels()
                .is_empty()
        );

        let empty = app(&[DemoState::NoWaveform]);
        assert!(empty.primary_rigol_waveform().is_none());
        assert_eq!(empty.rigol_waveform_status, WaveformStatus::Idle);

        let error = app(&[DemoState::WaveError]);
        assert_eq!(error.rigol_waveform_status, WaveformStatus::Error);
        assert!(error.rigol_waveform_error.is_some());

        let all = app(&[
            DemoState::Wide,
            DemoState::Drawer,
            DemoState::TabDevice,
            DemoState::Fit,
            DemoState::Armed,
        ]);
        assert_eq!(
            all.visible_enabled_rigol_waveform_channels(),
            vec![1, 2, 3, 4]
        );
        assert_eq!(
            all.settings.rigol_measurement_slots[0].kind,
            MeasurementKind::PositiveSlewRate
        );
        assert!(all.console.scope.drawer_open);
        assert_eq!(all.rigol_console_history.len(), 4);
        assert_eq!(all.console.scope.tab, InspectorTab::Device);
        assert!(!all.rigol_waveform_screen_view);
        assert_eq!(
            all.rigol_waveform_cursor_target,
            Some(WaveformCursorTarget::TimeB)
        );
        assert!(
            all.rigol_waveform_voltage_cursors
                .iter()
                .all(Option::is_some)
        );
    }
}
