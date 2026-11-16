//! Fixed sample data for the demo mode (`BCP_DEMO`): what the pages show
//! without any instrument. The values follow the UI mockups in
//! `docs/research/ui-redesign-mockups.html`. Here the scope and the meter; each
//! supply's demo comes from its driver's folder or its profile (`SupplyEntry::demo`)
//! through its instrument.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use super::capture::{DemoState, DemoVariant};
use super::{BenchControlApp, ScreenshotStatus, WaveformCursorTarget, WaveformStatus};
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::{Fnb58Reading, Totals};
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementKind, MeasurementResult, MeasurementSlotConfig, MeasurementSlotResult, MemoryDepth,
    RigolSnapshot, RigolWaveform, RunState, TimebaseSnapshot, TriggerSlope, TriggerSnapshot,
    TriggerSource, TriggerSweep, default_measurement_slots,
};
use crate::devices::{Kind, fnb58, rigol};
use crate::transport::hid::HidDeviceSummary;
use crate::ui::console::scope::InspectorTab;

const RIGOL_HOST: &str = "192.168.1.50";
const RECORDING_FILE: &str = "fnb58-20261111-193855.csv";
/// A file name of 46 characters in a deep folder.
const RECORDING_PATH_WIDE: &str =
    "/Users/bench/measurements/fnb58-long-bench-run-with-a-long-name-0001.csv";
const RIGOL_CONNECT_ERROR: &str =
    "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)";
const RIGOL_WAVEFORM_ERROR: &str =
    "Waveform refresh failed: timed out waiting for a response from 192.168.1.50:5555";

/// Wide data: a fine-adjusted timebase of 123.5 us/div at -123.4 ms.
const WIDE_SCALE_S: f64 = 123.5e-6;
const WIDE_OFFSET_S: f64 = -123.4e-3;
const WIDE_STEP_S: f64 = 1.235e-6;

/// Waveforms cover the scope screen: 10 divisions of 200 us.
const WAVE_POINTS: usize = 1000;
const WAVE_START_S: f64 = -1e-3;
const WAVE_STEP_S: f64 = 2e-6;

/// Readings of the last minute, 10 per second.
const METER_READINGS: usize = 600;
const METER_VOLTAGE: f64 = 5.0812;
const METER_CURRENT: f64 = 0.4213;

pub(crate) fn rigol_snapshot() -> RigolSnapshot {
    let on = |channel: u8, offset: f64, limit: BandwidthLimit| ChannelSnapshot {
        channel,
        enabled: Field::ok(true),
        scale_volts: Field::ok(1.0),
        offset_volts: Field::ok(offset),
        coupling: Field::ok(ChannelCoupling::Dc),
        probe_ratio: Field::ok(10.0),
        bandwidth_limit: Field::ok(limit),
        inverted: Field::ok(false),
    };
    // What the worker reports for a channel that is off.
    let off = |channel: u8| ChannelSnapshot {
        channel,
        enabled: Field::ok(false),
        scale_volts: Field::err("channel disabled"),
        offset_volts: Field::err("channel disabled"),
        coupling: Field::err("channel disabled"),
        probe_ratio: Field::err("channel disabled"),
        bandwidth_limit: Field::err("channel disabled"),
        inverted: Field::err("channel disabled"),
    };
    let measurements = default_measurement_slots()
        .into_iter()
        .zip([1000.0, 3.36, 2.33, 50.0])
        .map(|(config, value)| MeasurementSlotResult {
            result: Field::ok(MeasurementResult {
                kind: config.kind,
                channel: config.channel,
                value,
            }),
            config,
        })
        .collect();

    RigolSnapshot {
        identity: Some(InstrumentIdentity {
            manufacturer: "RIGOL TECHNOLOGIES".to_string(),
            model: "DHO924S".to_string(),
            serial: "DHO9S254400123".to_string(),
            firmware: "00.01.04".to_string(),
        }),
        run_state: Field::ok(RunState::Run),
        acquire_type: Field::ok(AcquireType::Normal),
        memory_depth: Field::ok(MemoryDepth::K10),
        sample_rate: Field::ok(5e6),
        averages: Field::ok(2),
        timebase: TimebaseSnapshot {
            scale_seconds: Field::ok(200e-6),
            offset_seconds: Field::ok(0.0),
        },
        channels: vec![
            on(1, 0.0, BandwidthLimit::Off),
            on(2, -3.7, BandwidthLimit::Mhz20),
            off(3),
            off(4),
        ],
        trigger: TriggerSnapshot {
            source: Field::ok(TriggerSource::Channel(1)),
            level_volts: Field::ok(1.65),
            sweep_mode: Field::ok(TriggerSweep::Auto),
            slope: Field::ok(TriggerSlope::Rising),
        },
        measurements,
    }
}

/// CH1: a 3.3 V, 1 kHz square wave. CH2: the same behind an RC low-pass.
pub(crate) fn rigol_waveforms() -> Vec<RigolWaveform> {
    let trace = |channel: u8, signal: fn(f64) -> f64| RigolWaveform {
        channel,
        points: (0..WAVE_POINTS)
            .map(|index| {
                let t = WAVE_START_S + index as f64 * WAVE_STEP_S;
                [t, signal(t * 1e3)]
            })
            .collect(),
        sample_count: WAVE_POINTS,
        x_increment: WAVE_STEP_S,
        y_increment: 0.04,
        x_origin: WAVE_START_S,
        y_origin: 0.0,
        fetched_at: SystemTime::now(),
    };
    vec![trace(1, square_wave), trace(2, rc_response)]
}

/// `rigol_snapshot()` with values that are as long as they get: all four
/// channels on, fine-adjusted settings, averaging and long measurements.
pub(crate) fn rigol_snapshot_wide() -> RigolSnapshot {
    let channel = |channel: u8,
                   scale: f64,
                   offset: f64,
                   coupling: ChannelCoupling,
                   probe: f64,
                   limit: BandwidthLimit,
                   inverted: bool| ChannelSnapshot {
        channel,
        enabled: Field::ok(true),
        scale_volts: Field::ok(scale),
        offset_volts: Field::ok(offset),
        coupling: Field::ok(coupling),
        probe_ratio: Field::ok(probe),
        bandwidth_limit: Field::ok(limit),
        inverted: Field::ok(inverted),
    };
    let measurements = wide_measurement_slots()
        .into_iter()
        .zip([-123.4e6, -1.234e-3, 1.25e6, 0.1234])
        .map(|(config, value)| MeasurementSlotResult {
            result: Field::ok(MeasurementResult {
                kind: config.kind,
                channel: config.channel,
                value,
            }),
            config,
        })
        .collect();

    RigolSnapshot {
        run_state: Field::ok(RunState::Single),
        acquire_type: Field::ok(AcquireType::Average),
        memory_depth: Field::ok(MemoryDepth::K100),
        sample_rate: Field::ok(1.25e9),
        averages: Field::ok(65536),
        timebase: TimebaseSnapshot {
            scale_seconds: Field::ok(WIDE_SCALE_S),
            offset_seconds: Field::ok(WIDE_OFFSET_S),
        },
        channels: vec![
            channel(
                1,
                0.1235,
                -0.1503,
                ChannelCoupling::Gnd,
                1000.0,
                BandwidthLimit::Mhz20,
                true,
            ),
            channel(
                2,
                0.5,
                -12.35,
                ChannelCoupling::Dc,
                10.0,
                BandwidthLimit::Off,
                false,
            ),
            channel(
                3,
                2.0,
                1.5,
                ChannelCoupling::Ac,
                1.0,
                BandwidthLimit::Off,
                false,
            ),
            channel(
                4,
                0.02,
                0.0,
                ChannelCoupling::Dc,
                10.0,
                BandwidthLimit::Mhz20,
                false,
            ),
        ],
        trigger: TriggerSnapshot {
            source: Field::ok(TriggerSource::Channel(4)),
            level_volts: Field::ok(-0.1503),
            sweep_mode: Field::ok(TriggerSweep::Normal),
            slope: Field::ok(TriggerSlope::Either),
        },
        measurements,
        ..rigol_snapshot()
    }
}

/// The measurement slots of the wide data.
fn wide_measurement_slots() -> Vec<MeasurementSlotConfig> {
    [
        (4, MeasurementKind::PositiveSlewRate),
        (3, MeasurementKind::PeriodArea),
        (2, MeasurementKind::Frequency),
        (1, MeasurementKind::PeriodicVrms),
    ]
    .into_iter()
    .map(|(channel, kind)| MeasurementSlotConfig { channel, kind })
    .collect()
}

/// Four traces over the ten divisions of `rigol_snapshot_wide()`, each on
/// the screen of its own channel: from `c` to `c + a` divisions off the
/// centre line.
pub(crate) fn rigol_waveforms_wide() -> Vec<RigolWaveform> {
    let scope = rigol_snapshot_wide();
    let x_origin = WIDE_OFFSET_S - 5.0 * WIDE_SCALE_S;
    let trace = |channel: u8, centre: f64, amplitude: f64, shape: fn(f64) -> f64| {
        let settings = &scope.channels[usize::from(channel - 1)];
        let scale = settings.scale_volts.value.unwrap_or(1.0);
        let offset = settings.offset_volts.value.unwrap_or(0.0);
        RigolWaveform {
            channel,
            points: (0..WAVE_POINTS)
                .map(|index| {
                    let t = x_origin + index as f64 * WIDE_STEP_S;
                    let divisions = centre + amplitude * shape(-1.0 + index as f64 * 0.002) / 3.3;
                    [t, divisions * scale - offset]
                })
                .collect(),
            sample_count: WAVE_POINTS,
            x_increment: WIDE_STEP_S,
            y_increment: scale / 25.0,
            x_origin,
            y_origin: 0.0,
            fetched_at: SystemTime::now(),
        }
    };
    vec![
        trace(1, 2.0, 1.5, square_wave),
        trace(2, 0.0, 1.5, rc_response),
        trace(3, -2.0, 1.0, square_wave),
        trace(4, -3.5, 1.0, rc_response),
    ]
}

/// Square wave with a little ringing after each edge; `t_ms` in milliseconds.
fn square_wave(t_ms: f64) -> f64 {
    let phase = t_ms.rem_euclid(1.0);
    let since_edge = if phase < 0.5 { phase } else { phase - 0.5 };
    let edge = (-since_edge / 0.004).exp();
    let ring = 0.34 * (-since_edge / 0.022).exp() * (2.0 * PI * since_edge / 0.036).sin();
    if phase < 0.5 {
        3.3 * (1.0 - edge) + ring
    } else {
        3.3 * edge - ring
    }
}

/// The square wave behind an RC low-pass with RC = 0.16 ms, in steady state.
fn rc_response(t_ms: f64) -> f64 {
    const RC: f64 = 0.16;
    let phase = t_ms.rem_euclid(1.0);
    let half = (-0.5 / RC).exp();
    let high = 3.3 * (1.0 - half) / (1.0 - half * half);
    let low = 3.3 - high;
    if phase < 0.5 {
        3.3 - (3.3 - low) * (-phase / RC).exp()
    } else {
        high * (-(phase - 0.5) / RC).exp()
    }
}

/// One minute of readings: a steady load with short bursts and one pause.
pub(crate) fn fnb58_readings() -> Vec<Fnb58Reading> {
    let totals = Totals {
        energy_wh: 0.128412,
        capacity_ah: 0.025301,
        elapsed_s: 216.0,
        peak_current: 0.5127,
        peak_power: 2.604,
    };
    (0..METER_READINGS)
        .map(|index| {
            let s = index as f64 * 0.1;
            let current = meter_current(s);
            let voltage = METER_VOLTAGE - (current - METER_CURRENT) * 0.16;
            Fnb58Reading {
                t: 156.1 + s,
                voltage,
                current,
                power: voltage * current,
                dp: 0.602,
                dn: 0.598,
                temperature: 27.4,
                totals,
            }
        })
        .collect()
}

/// Load current at `s` seconds into the demo minute.
fn meter_current(s: f64) -> f64 {
    const PAUSED: f64 = 0.10;
    if (27.0..27.5).contains(&s) {
        METER_CURRENT - (s - 27.0) / 0.5 * (METER_CURRENT - PAUSED)
    } else if (27.5..33.0).contains(&s) {
        PAUSED
    } else if (33.0..34.0).contains(&s) {
        PAUSED + (s - 33.0) * (METER_CURRENT - PAUSED)
    } else if (9.5..11.0).contains(&s.rem_euclid(13.0)) {
        0.508
    } else {
        METER_CURRENT
    }
}

pub(crate) fn fnb58_recording() -> RecordingStatus {
    RecordingStatus {
        path: PathBuf::from(RECORDING_FILE),
        rows: 19_200,
    }
}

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
            Kind::Supply(_) => {
                app.with_instrument(entry.id, |instrument, shell| {
                    instrument.apply_demo(shell, variant);
                });
            }
            Kind::Meter => apply_meter(app, variant),
        }
    }
    if scope {
        app.record(rigol::ENTRY.id, LogLevel::Info, "Waveform CH1, CH2 updated");
    }
}

/// The oscilloscope is connected in both variants; with `Mixed` one read failed.
fn apply_scope(app: &mut BenchControlApp, variant: DemoVariant) {
    app.settings.rigol_host = RIGOL_HOST.to_string();
    let mut scope = rigol_snapshot();
    if variant != DemoVariant::Connected {
        scope.sample_rate = Field::err("timeout");
    }
    app.rigol_connection = ConnectionState::Connected;
    app.rigol_snapshot = Some(scope);
    for waveform in rigol_waveforms() {
        let index = usize::from(waveform.channel - 1);
        app.rigol_waveforms[index] = Some(waveform);
    }
    app.rigol_waveform_visible_channels = [true, true, false, false];
    app.rigol_waveform_status = WaveformStatus::Ready;
    app.rigol_waveform_last_fetch = Some(Instant::now());
    app.rigol_waveform_time_cursors = [Some(-500e-6), Some(500e-6)];
}

/// The meter connected and recording; with `Mixed` not found.
fn apply_meter(app: &mut BenchControlApp, variant: DemoVariant) {
    if variant != DemoVariant::Connected {
        app.record(fnb58::ENTRY.id, LogLevel::Warn, "No FNB58 found");
        return;
    }
    let readings = fnb58_readings();
    app.fnb58_devices = vec![HidDeviceSummary {
        product: "FNB58".to_string(),
        serial: "FN58A2301147".to_string(),
    }];
    app.fnb58_reading = readings.last().copied();
    app.fnb58_history = readings.into();
    app.fnb58_recording = Some(fnb58_recording());
    app.fnb58_connection = ConnectionState::Connected;
    app.record(
        fnb58::ENTRY.id,
        LogLevel::Info,
        format!("Recording to {RECORDING_FILE}"),
    );
}

/// Put the demo data in `states`, in this order (`BCP_STATE`). Call after
/// `apply`. Nothing is sent to a worker. A supply state goes to every active
/// supply, in tab order.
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

/// A state of the scope or the meter, which the shell keeps itself.
fn apply_shell_state(app: &mut BenchControlApp, state: DemoState) {
    match state {
        DemoState::ScopeOff => {
            disconnect_scope(app, ConnectionState::Disconnected);
            app.record(rigol::ENTRY.id, LogLevel::Info, "Disconnected");
        }
        DemoState::ScopeFailed => {
            disconnect_scope(app, ConnectionState::Error(RIGOL_CONNECT_ERROR.to_string()));
            app.record(rigol::ENTRY.id, LogLevel::Error, RIGOL_CONNECT_ERROR);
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
            app.rigol_waveform_error = Some(RIGOL_WAVEFORM_ERROR.to_string());
            app.record(rigol::ENTRY.id, LogLevel::Error, RIGOL_WAVEFORM_ERROR);
        }
        DemoState::Wide => apply_wide(app),
        DemoState::Drawer => {
            app.console.scope.drawer_open = true;
            for (command, response) in [
                (":TRIGger:EDGE:LEVel?", "1.650000E+0"),
                (":ACQuire:TYPE?", "NORM"),
                (":TIMebase:MAIN:SCALe 2.0E-4", "OK"),
                (
                    "*IDN?",
                    "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04",
                ),
            ] {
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
        // The supplies' states, with no active supply to take them.
        DemoState::SupplyWide
        | DemoState::SupplyOff
        | DemoState::SupplyTrip
        | DemoState::SupplyPending
        | DemoState::SupplyArmed
        | DemoState::SupplyPower
        | DemoState::SupplyLocked => {}
        DemoState::MeterOff => {
            // What the worker reports after Disconnect: the state, then the end of the
            // recording and its notice.
            app.fnb58_connection = ConnectionState::Disconnected;
            app.record(fnb58::ENTRY.id, LogLevel::Info, "Disconnected");
            if let Some(status) = app.fnb58_recording.take() {
                let message = format!(
                    "Recorded {} samples to {}",
                    status.rows,
                    status.path.display()
                );
                app.record(fnb58::ENTRY.id, LogLevel::Info, message);
                app.fnb58_last_recording = Some(status);
            }
        }
        DemoState::MeterIdle => {
            app.fnb58_recording = None;
            app.fnb58_last_recording = None;
        }
        DemoState::MeterWide => apply_meter_wide(app),
        DemoState::MeterCleared => app.fnb58_history.clear(),
        DemoState::MeterArmed => app.console.meter.reset_armed = Some(0.0),
    }
}

/// The meter at values as long as they get: 48 V and 10 A, totals of more than five days, a
/// recording of 123:45:59 with a long file name, two meters found.
fn apply_meter_wide(app: &mut BenchControlApp) {
    let history: Vec<Fnb58Reading> = fnb58_readings()
        .into_iter()
        .map(|reading| {
            let voltage = reading.voltage + 42.9188;
            let current = reading.current * 10.0 / 0.4213;
            Fnb58Reading {
                voltage,
                current,
                power: voltage * current,
                ..reading
            }
        })
        .collect();
    let t = history.last().map_or(0.0, |reading| reading.t);
    app.fnb58_reading = Some(Fnb58Reading {
        t,
        voltage: 48.0,
        current: 10.0,
        power: 480.0,
        dp: 3.3,
        dn: 3.3,
        temperature: 100.0,
        totals: Totals {
            energy_wh: 1234.56789,
            capacity_ah: 123.45678,
            elapsed_s: 445_559.0,
            peak_current: 10.0,
            peak_power: 480.0,
        },
    });
    app.fnb58_history = history.into();
    app.fnb58_recording = Some(RecordingStatus {
        path: PathBuf::from(RECORDING_PATH_WIDE),
        rows: 44_555_900,
    });
    app.fnb58_devices = ["FN58A2301147", "FN58A2301148"]
        .into_iter()
        .map(|serial| HidDeviceSummary {
            product: "FNB58".to_string(),
            serial: serial.to_string(),
        })
        .collect();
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
    let scope = rigol_snapshot_wide();
    app.settings.rigol_measurement_slots = wide_measurement_slots();
    app.rigol_snapshot = Some(scope);
    for waveform in rigol_waveforms_wide() {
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
    use crate::devices::rigol::model::RunState;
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

    /// The app in demo mode on the meter's page, all instruments connected, `states` applied.
    fn meter_app(states: &[DemoState]) -> BenchControlApp {
        Bench::meter([1440.0, 900.0], states).app
    }

    #[test]
    fn meter_states_put_the_demo_in_rare_views() {
        let off = meter_app(&[DemoState::MeterOff]);
        assert_eq!(off.fnb58_connection, ConnectionState::Disconnected);
        assert_eq!(off.fnb58_recording, None);
        assert_eq!(off.fnb58_last_recording, Some(fnb58_recording()));
        assert!(off.fnb58_reading.is_some() && off.fnb58_history.len() == 600);
        assert!(
            off.logs
                .entries()
                .iter()
                .any(|e| e.message == "Recorded 19200 samples to fnb58-20261111-193855.csv")
        );

        let idle = meter_app(&[DemoState::MeterIdle]);
        assert_eq!(
            (
                idle.fnb58_recording.clone(),
                idle.fnb58_last_recording.clone()
            ),
            (None, None)
        );
        assert_eq!(idle.fnb58_connection, ConnectionState::Connected);

        let wide = meter_app(&[DemoState::MeterWide]);
        let reading = wide.fnb58_reading.unwrap();
        assert_eq!(
            (reading.voltage, reading.current, reading.power),
            (48.0, 10.0, 480.0)
        );
        assert_eq!(wide.fnb58_recording.as_ref().unwrap().rows, 44_555_900);
        assert_eq!(wide.fnb58_devices.len(), 2);
        let last = wide.fnb58_history.back().unwrap();
        assert!((last.voltage - 48.0).abs() < 1e-9 && (last.current - 10.0).abs() < 1e-9);
        assert_eq!(wide.fnb58_history.len(), 600);

        assert!(
            meter_app(&[DemoState::MeterCleared])
                .fnb58_history
                .is_empty()
        );
        assert_eq!(
            meter_app(&[DemoState::MeterArmed])
                .console
                .meter
                .reset_armed,
            Some(0.0)
        );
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
    fn demo_data_matches_the_mockup() {
        // The supplies' values are pinned in their device folders (`the_demo_data_is_todays`),
        // the HM310T's in `src/devices/hm310t_profile.rs` (`the_demo_is_todays`).
        let scope = rigol_snapshot();
        assert_eq!(scope.run_state.value, Some(RunState::Run));
        assert_eq!(scope.timebase.scale_seconds.value, Some(200e-6));
        assert_eq!(scope.trigger.level_volts.value, Some(1.65));
        assert_eq!(scope.channels.len(), 4);
        assert_eq!(scope.channels[1].offset_volts.value, Some(-3.7));
        // Channels that are off look like a real poll result.
        assert_eq!(scope.channels[2].enabled.value, Some(false));
        assert!(scope.channels[2].scale_volts.value.is_none());
        assert_eq!(scope.measurements.len(), 4);
    }

    #[test]
    fn demo_waveforms_and_meter_history_have_the_expected_shape() {
        let waves = rigol_waveforms();
        assert_eq!(
            waves.iter().map(|w| w.channel).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(waves[0].points.len(), 1000);
        let (start, end) = waves[0].time_range().unwrap();
        assert!(
            (start + 1e-3).abs() < 1e-12 && (end - 0.998e-3).abs() < 1e-12,
            "{start} {end}"
        );
        let (low, high) = waves[0].voltage_range().unwrap();
        assert!(
            low > -0.5 && low < 0.0 && high > 3.3 && high < 3.8,
            "{low} {high}"
        );
        let (low, high) = waves[1].voltage_range().unwrap();
        assert!(
            (low - 0.139).abs() < 0.01 && (high - 3.161).abs() < 0.01,
            "{low} {high}"
        );

        let readings = fnb58_readings();
        assert_eq!(readings.len(), 600);
        let last = readings.last().unwrap();
        assert!((last.voltage - 5.0812).abs() < 1e-9);
        assert!((last.current - 0.4213).abs() < 1e-9);
        assert!((last.totals.energy_wh - 0.128412).abs() < 1e-9);
        assert_eq!(fnb58_recording().rows, 19_200);
    }

    #[test]
    fn wide_demo_data_has_long_values_on_four_channels() {
        use crate::devices::rigol::model::AcquireType;
        let scope = rigol_snapshot_wide();
        assert!(
            scope
                .channels
                .iter()
                .all(|channel| channel.enabled.value == Some(true))
        );
        assert_eq!(scope.timebase.scale_seconds.value, Some(123.5e-6));
        assert_eq!(scope.timebase.offset_seconds.value, Some(-123.4e-3));
        assert_eq!(scope.trigger.level_volts.value, Some(-0.1503));
        assert_eq!(scope.sample_rate.value, Some(1.25e9));
        assert_eq!(scope.acquire_type.value, Some(AcquireType::Average));
        assert_eq!(scope.channels[0].probe_ratio.value, Some(1000.0));

        let waves = rigol_waveforms_wide();
        assert_eq!(
            waves.iter().map(|wave| wave.channel).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        for wave in &waves {
            // Every trace lies on the screen of its own channel: within 4 divisions.
            let channel = &scope.channels[usize::from(wave.channel - 1)];
            let scale = channel.scale_volts.value.unwrap();
            let offset = channel.offset_volts.value.unwrap();
            let (low, high) = wave.voltage_range().unwrap();
            assert!((low + offset) / scale > -4.0, "CH{}", wave.channel);
            assert!((high + offset) / scale < 4.0, "CH{}", wave.channel);
            // Ten divisions of 123.5 us around the timebase offset.
            let (start, _) = wave.time_range().unwrap();
            assert!((start - (-123.4e-3 - 5.0 * 123.5e-6)).abs() < 1e-9);
            assert!((wave.x_increment * wave.sample_count as f64 - 1.235e-3).abs() < 1e-12);
        }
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
