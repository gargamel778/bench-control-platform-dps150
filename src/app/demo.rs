//! Fixed sample data for the demo mode (`BCP_DEMO`): what the pages show
//! without any instrument. The values follow the UI mockups in
//! `docs/research/ui-redesign-mockups.html`.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use super::capture::{DemoState, DemoVariant};
use super::supplies::SupplyKind;
use super::{BenchControlApp, ScreenshotStatus, WaveformCursorTarget, WaveformStatus};
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::{Fnb58Reading, Totals};
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::fnirsi::model::{self as fnirsi, FnirsiSnapshot, RegulationMode};
use crate::devices::fnirsi::supply as fnirsi_supply;
use crate::devices::hanmatek::model::{self as hanmatek, HanmatekSnapshot};
use crate::devices::hanmatek::supply as hanmatek_supply;
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementKind, MeasurementResult, MeasurementSlotConfig, MeasurementSlotResult, MemoryDepth,
    RigolSnapshot, RigolWaveform, RunState, TimebaseSnapshot, TriggerSlope, TriggerSnapshot,
    TriggerSource, TriggerSweep, default_measurement_slots,
};
use crate::kinds::supply::{SupplyData, SupplyField, SupplySample};
use crate::transport::hid::HidDeviceSummary;
use crate::ui::console::scope::InspectorTab;
use crate::ui::console::supply::pending::Pending;
use crate::ui::console::supply::spec_of;
use crate::ui::console::supply::trend::{TrendMode, TrendWindow};
use crate::ui::console::supply::values::{StepSize, stepped};

const HANMATEK_PORT_WIDE: &str = "/dev/cu.usbserial-A50285BI";
const FNIRSI_PORT_WIDE: &str = "/dev/cu.usbmodem1420112345";
const RIGOL_HOST: &str = "192.168.1.50";
const HANMATEK_PORT: &str = "/dev/cu.usbserial-1420";
const FNIRSI_PORT: &str = "/dev/cu.usbmodem14201";
const FNIRSI_ERROR: &str =
    "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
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

/// Supply history: the last 15 minutes, two entries per second, ending now.
const SUPPLY_SAMPLES: usize = 1800;
const SUPPLY_FIRST_T: f64 = -899.5;
const SUPPLY_STEP_S: f64 = 0.5;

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

pub(crate) fn hanmatek_snapshot() -> HanmatekSnapshot {
    let preset = |voltage, current| hanmatek::MemoryPreset { voltage, current };
    HanmatekSnapshot {
        output_enabled: true,
        voltage_setpoint: 12.0,
        current_setpoint: 2.0,
        voltage_display: 12.0,
        current_display: 0.482,
        power_display: 5.784,
        protection_status: hanmatek::ProtectionStatus::new(0),
        communication_address: 1,
        ovp: 13.0,
        ocp: 2.5,
        opp: 60.0,
        model_id: 3010,
        buzzer_enabled: Some(true),
        presets: [
            preset(3.3, 1.0),
            preset(5.0, 2.0),
            preset(9.0, 1.0),
            preset(12.0, 2.0),
            preset(15.0, 1.5),
            preset(24.0, 1.0),
        ],
    }
}

/// In constant current: the load asks for more than the 1.2 A limit.
pub(crate) fn fnirsi_snapshot() -> FnirsiSnapshot {
    let preset = |voltage, current| fnirsi::MemoryPreset { voltage, current };
    FnirsiSnapshot {
        model: "IPS3608".to_string(),
        input_voltage: 48.02,
        voltage_setpoint: 5.0,
        current_setpoint: 1.2,
        voltage_output: 4.862,
        current_output: 1.2,
        power_output: 5.834,
        temperature: 31.4,
        presets: [
            preset(3.3, 0.5),
            preset(5.0, 1.2),
            preset(9.0, 2.0),
            preset(12.0, 1.0),
            preset(19.5, 3.25),
            preset(24.0, 0.5),
        ],
        ovp: 6.0,
        ocp: 1.5,
        opp: 50.0,
        otp: 80.0,
        lvp: 10.0,
        brightness: 10,
        volume: 5,
        metering_enabled: true,
        capacity_ah: 0.4213,
        energy_wh: 2.1045,
        output_enabled: true,
        protection: fnirsi::ProtectionState::new(0),
        regulation_mode: RegulationMode::ConstantCurrent,
        max_voltage: 36.0,
        max_current: 8.0,
    }
}

/// The HM310T's demo snapshot as the supply reports it.
pub(crate) fn hanmatek_data() -> SupplyData {
    hanmatek_supply::supply_data(&hanmatek_snapshot())
}

/// The IPS3608's demo snapshot as the supply reports it.
pub(crate) fn fnirsi_data() -> SupplyData {
    fnirsi_supply::supply_data(&fnirsi_snapshot())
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

/// 15 minutes of readings of `kind` that end at its demo snapshot. The load
/// follows the mockup (`psuData`); a fixed ripple stands in for its noise.
pub(crate) fn supply_history(kind: SupplyKind) -> Vec<SupplySample> {
    (0..SUPPLY_SAMPLES)
        .map(|index| {
            let n = index as f64;
            let share = n / (SUPPLY_SAMPLES - 1) as f64;
            let (voltage, current) = match kind {
                SupplyKind::Hanmatek => {
                    let load = if share < 0.4 { 0.300 } else { 0.482 };
                    (
                        12.0 + 0.002 * (n * 1.3).sin(),
                        load + 0.003 * (n * 0.7).sin(),
                    )
                }
                SupplyKind::Fnirsi => ips_reading(share, n),
            };
            SupplySample {
                t: SUPPLY_FIRST_T + SUPPLY_STEP_S * n,
                voltage,
                current,
                power: voltage * current,
            }
        })
        .collect()
}

/// IPS3608 at `share` of the 15 minutes: the load asks for more and more
/// current until the 1.2 A limit holds it and the voltage drops.
fn ips_reading(share: f64, n: f64) -> (f64, f64) {
    const LIMIT: f64 = 1.2;
    let demand = if share < 0.22 {
        0.35
    } else if share < 0.5 {
        0.8
    } else if share < 0.62 {
        0.8 + (share - 0.5) / 0.12 * 0.55
    } else {
        1.35
    };
    if demand > LIMIT {
        let voltage = 5.0 - (demand - LIMIT) * 0.92 + 0.002 * (n * 1.3).sin();
        (voltage, LIMIT + 0.001 * (n * 0.7).sin())
    } else {
        (
            5.0 + 0.0015 * (n * 1.3).sin(),
            demand + 0.004 * (n * 0.7).sin(),
        )
    }
}

pub(crate) fn fnb58_recording() -> RecordingStatus {
    RecordingStatus {
        path: PathBuf::from(RECORDING_FILE),
        rows: 19_200,
    }
}

/// Fill the app state as if the instruments had reported `variant`. Nothing
/// is sent to a worker.
pub(crate) fn apply(app: &mut BenchControlApp, variant: DemoVariant) {
    let all_connected = variant == DemoVariant::Connected;
    app.record(
        "app",
        LogLevel::Info,
        "Demo mode: sample data, no instruments",
    );

    app.settings.rigol_host = RIGOL_HOST.to_string();
    app.settings.hanmatek_port = HANMATEK_PORT.to_string();
    app.hanmatek_ports = vec![HANMATEK_PORT.to_string()];
    app.settings.fnirsi_port = FNIRSI_PORT.to_string();
    app.fnirsi_ports = vec![FNIRSI_PORT.to_string()];

    // The oscilloscope is connected in both variants.
    let mut scope = rigol_snapshot();
    if !all_connected {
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

    if all_connected {
        app.hanmatek_data = Some(hanmatek_data());
        app.hanmatek_connection = ConnectionState::Connected;
        app.supply_fresh[SupplyKind::Hanmatek.index()] = true;
        app.record("hanmatek", LogLevel::Info, "Connected");

        app.fnirsi_data = Some(fnirsi_data());
        app.fnirsi_connection = ConnectionState::Connected;
        app.supply_fresh[SupplyKind::Fnirsi.index()] = true;
        app.record("fnirsi", LogLevel::Info, "Connected");

        for kind in SupplyKind::ALL {
            app.supply_history[kind.index()] = supply_history(kind).into();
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
            "fnb58",
            LogLevel::Info,
            format!("Recording to {RECORDING_FILE}"),
        );
    } else {
        // HM310T: disconnected. IPS3608: failed to connect. FNB58: not found.
        app.record("hanmatek", LogLevel::Info, "Disconnected");
        app.fnirsi_connection = ConnectionState::Error(FNIRSI_ERROR.to_string());
        app.record("fnirsi", LogLevel::Error, FNIRSI_ERROR);
        app.record("fnb58", LogLevel::Warn, "No FNB58 found");
    }
    app.record("rigol", LogLevel::Info, "Waveform CH1, CH2 updated");
}

/// Put the demo data in `states`, in this order (`BCP_STATE`). Call after
/// `apply`. Nothing is sent to a worker.
pub(crate) fn apply_states(app: &mut BenchControlApp, states: &[DemoState]) {
    for state in states {
        match state {
            DemoState::ScopeOff => {
                disconnect_scope(app, ConnectionState::Disconnected);
                app.record("rigol", LogLevel::Info, "Disconnected");
            }
            DemoState::ScopeFailed => {
                disconnect_scope(app, ConnectionState::Error(RIGOL_CONNECT_ERROR.to_string()));
                app.record("rigol", LogLevel::Error, RIGOL_CONNECT_ERROR);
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
                app.record("rigol", LogLevel::Error, RIGOL_WAVEFORM_ERROR);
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
            DemoState::SupplyWide => apply_supply_wide(app),
            DemoState::SupplyOff => {
                app.hanmatek_connection = ConnectionState::Disconnected;
                app.record("hanmatek", LogLevel::Info, "Disconnected");
                app.fnirsi_connection = ConnectionState::Disconnected;
                app.record("fnirsi", LogLevel::Info, "Disconnected");
            }
            DemoState::SupplyTrip => apply_supply_trip(app),
            DemoState::SupplyPending => apply_supply_pending(app),
            DemoState::SupplyArmed => {
                for kind in SupplyKind::ALL {
                    app.console.supplies[kind.index()].armed = Some((2, 0.0));
                }
            }
            DemoState::SupplyPower => {
                for kind in SupplyKind::ALL {
                    let state = &mut app.console.supplies[kind.index()];
                    state.trend = TrendMode::Power;
                    state.window = TrendWindow::Min15;
                }
            }
            DemoState::MeterOff => {
                // What the worker reports after Disconnect: the state, then the end of the
                // recording and its notice.
                app.fnb58_connection = ConnectionState::Disconnected;
                app.record("fnb58", LogLevel::Info, "Disconnected");
                if let Some(status) = app.fnb58_recording.take() {
                    let message = format!(
                        "Recorded {} samples to {}",
                        status.rows,
                        status.path.display()
                    );
                    app.record("fnb58", LogLevel::Info, message);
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

/// Both supplies at values as long as they get: everything at its limit. A trip stays.
fn apply_supply_wide(app: &mut BenchControlApp) {
    if let Some(hm) = app.hanmatek_data.as_mut() {
        let mut wide = hanmatek_snapshot();
        let preset = hanmatek::MemoryPreset {
            voltage: 30.0,
            current: 10.0,
        };
        wide.output_enabled = true;
        wide.voltage_display = 30.0;
        wide.current_display = 10.0;
        wide.power_display = 300.0;
        wide.voltage_setpoint = 30.0;
        wide.current_setpoint = 10.0;
        wide.ovp = 30.0;
        wide.ocp = 10.0;
        wide.opp = 300.0;
        wide.presets = [preset; 6];
        let trips = std::mem::take(&mut hm.trips);
        *hm = SupplyData {
            trips,
            ..hanmatek_supply::supply_data(&wide)
        };
    }
    app.settings.hanmatek_port = HANMATEK_PORT_WIDE.to_string();
    app.hanmatek_ports = vec![HANMATEK_PORT_WIDE.to_string()];

    if let Some(ips) = app.fnirsi_data.as_mut() {
        let mut wide = fnirsi_snapshot();
        let preset = fnirsi::MemoryPreset {
            voltage: 36.0,
            current: 8.2,
        };
        wide.regulation_mode = RegulationMode::ConstantVoltage;
        wide.output_enabled = true;
        wide.voltage_output = 36.0;
        wide.current_output = 8.2;
        wide.power_output = 295.2;
        wide.voltage_setpoint = 36.0;
        wide.current_setpoint = 8.2;
        wide.ovp = 36.0;
        wide.ocp = 8.2;
        wide.opp = 295.2;
        wide.otp = 100.0;
        wide.lvp = 48.0;
        wide.energy_wh = 1234.5678;
        wide.capacity_ah = 1234.5678;
        wide.temperature = 85.5;
        wide.max_voltage = 36.0;
        wide.max_current = 8.2;
        wide.presets = [preset; 6];
        let trips = std::mem::take(&mut ips.trips);
        *ips = SupplyData {
            trips,
            ..fnirsi_supply::supply_data(&wide)
        };
    }
    app.settings.fnirsi_port = FNIRSI_PORT_WIDE.to_string();
    app.fnirsi_ports = vec![FNIRSI_PORT_WIDE.to_string()];
}

/// Both supplies with values that wait for a confirmation, one step below what they report:
/// voltage, current, OVP and OPP stepped and not sent, the voltage the active field; the OCP
/// sent and not confirmed yet.
fn apply_supply_pending(app: &mut BenchControlApp) {
    for kind in SupplyKind::ALL {
        let Some(data) = app.supply_data(kind) else {
            continue;
        };
        let below = |field: SupplyField| {
            let spec = spec_of(app, kind, field);
            stepped(data.value(field), -1, StepSize::Normal, &spec)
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
        let ui = &mut app.console.supplies[kind.index()];
        ui.pending = pending;
        ui.active = Some(SupplyField::Voltage);
    }
}

/// Both supplies tripped: every protection bit of the HM310T, OCP on the
/// IPS3608, outputs off.
fn apply_supply_trip(app: &mut BenchControlApp) {
    if let Some(hm) = app.hanmatek_data.as_mut() {
        let status = hanmatek::ProtectionStatus::new(0b1_1111);
        let trips = status.active_labels().into_iter().map(str::to_string);
        trip(hm, trips.collect());
    }
    if let Some(ips) = app.fnirsi_data.as_mut() {
        trip(ips, vec![fnirsi::ProtectionState::new(2).to_string()]);
    }
}

/// `data` with the protection trips `trips`, the output off and nothing measured.
fn trip(data: &mut SupplyData, trips: Vec<String>) {
    data.trips = trips;
    data.output_on = false;
    data.voltage = 0.0;
    data.current = 0.0;
    data.power = 0.0;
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
    use crate::devices::fnirsi::model::RegulationMode;
    use crate::devices::rigol::model::RunState;
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{Bench, HM, IPS, kind_of, supply_ids};

    /// The app in demo mode with all instruments connected and `states` applied.
    fn app(states: &[DemoState]) -> BenchControlApp {
        Bench::supply(HM, [1440.0, 900.0], states).app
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

    #[test]
    fn the_supply_histories_end_at_the_demo_snapshots() {
        for id in supply_ids() {
            let history = supply_history(kind_of(id));
            assert_eq!(history.len(), 1800);
            assert_eq!((history[0].t, history[1799].t), (-899.5, 0.0));
            let data = app(&[]).supply_data(kind_of(id)).unwrap();
            let last = history[1799];
            assert!((last.voltage - data.voltage).abs() < 0.01, "{id}");
            assert!((last.current - data.current).abs() < 0.01, "{id}");
            assert!(
                history
                    .iter()
                    .all(|s| (s.power - s.voltage * s.current).abs() < 1e-9)
            );
        }
        // The IPS3608 goes into current limit: 5 V first, 1.2 A at the end.
        let ips = supply_history(kind_of(IPS));
        assert!((ips[0].voltage - 5.0).abs() < 0.01 && (ips[0].current - 0.35).abs() < 0.02);
        assert!(ips.iter().all(|s| s.current <= 1.21));
    }

    #[test]
    fn supply_states_put_the_demo_in_rare_views() {
        let wide = app(&[DemoState::SupplyWide]);
        let hm = wide.supply_data(kind_of(HM)).unwrap();
        assert_eq!((hm.voltage, hm.current, hm.power), (30.0, 10.0, 300.0));
        let ips = wide.supply_data(kind_of(IPS)).unwrap();
        assert_eq!(ips.regulation, Some(Regulation::Cv));
        assert_eq!(
            (ips.voltage as f32, ips.current as f32, ips.power as f32),
            (36.0, 8.2, 295.2)
        );

        let off = app(&[DemoState::SupplyOff]);
        let trip = app(&[DemoState::SupplyTrip]);
        for id in supply_ids() {
            let kind = kind_of(id);
            assert!(
                !off.supply_live(kind) && off.supply_data(kind).is_some(),
                "{id}"
            );
            assert_eq!(off.supply_history(kind).len(), 1800, "{id}");
            let data = trip.supply_data(kind).unwrap();
            assert!(!data.output_on && !data.trips.is_empty(), "{id}");
        }
        assert_eq!(trip.supply_data(kind_of(HM)).unwrap().trips.len(), 5);
    }

    #[test]
    fn demo_data_matches_the_mockup() {
        let hm = hanmatek_snapshot();
        assert!(hm.output_enabled);
        assert_eq!(
            (hm.voltage_display, hm.current_display, hm.power_display),
            (12.0, 0.482, 5.784)
        );

        let ips = fnirsi_snapshot();
        assert_eq!(ips.regulation_mode, RegulationMode::ConstantCurrent);
        assert_eq!(
            (ips.voltage_output, ips.current_output, ips.power_output),
            (4.862, 1.2, 5.834)
        );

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
