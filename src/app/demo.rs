//! Fixed sample data for the demo mode (`HCP_DEMO`): what the pages show
//! without any instrument. The values follow the UI mockups in
//! `docs/research/ui-redesign-mockups.html`.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use super::capture::DemoVariant;
use super::{HomeControlApp, WaveformStatus};
use crate::core::logging::LogLevel;
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::{Fnb58Reading, Totals};
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::fnirsi::model::{self as fnirsi, FnirsiSnapshot, RegulationMode};
use crate::devices::hanmatek::model::{self as hanmatek, HanmatekSnapshot};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementResult, MeasurementSlotResult, MemoryDepth, RigolSnapshot, RigolWaveform, RunState,
    TimebaseSnapshot, TriggerSlope, TriggerSnapshot, TriggerSource, TriggerSweep,
    default_measurement_slots,
};
use crate::transport::hid::HidDeviceSummary;

const RIGOL_HOST: &str = "192.168.1.50";
const HANMATEK_PORT: &str = "/dev/cu.usbserial-1420";
const FNIRSI_PORT: &str = "/dev/cu.usbmodem14201";
const FNIRSI_ERROR: &str =
    "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
const RECORDING_FILE: &str = "fnb58-20261111-193855.csv";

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
/// is sent to a worker.
pub(crate) fn apply(app: &mut HomeControlApp, variant: DemoVariant) {
    let all_connected = variant == DemoVariant::Connected;
    app.status = "Demo mode".to_string();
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
    app.seed_rigol_inputs(&scope);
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
        let supply = hanmatek_snapshot();
        app.seed_hanmatek_inputs(&supply);
        app.hanmatek_snapshot = Some(supply);
        app.hanmatek_connection = ConnectionState::Connected;
        app.record("hanmatek", LogLevel::Info, "Connected");

        let supply = fnirsi_snapshot();
        app.seed_fnirsi_inputs(&supply);
        app.fnirsi_snapshot = Some(supply);
        app.fnirsi_connection = ConnectionState::Connected;
        app.record("fnirsi", LogLevel::Info, "Connected");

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fnirsi::model::RegulationMode;
    use crate::devices::rigol::model::RunState;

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
}
