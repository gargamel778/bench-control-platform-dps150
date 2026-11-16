//! The DHO924S in demo mode: the values of the UI mockups
//! (`docs/research/ui-redesign-mockups.html`). Data only; the app puts it on the page.

use std::f64::consts::PI;
use std::time::SystemTime;

use super::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementKind, MeasurementResult, MeasurementSlotConfig, MeasurementSlotResult, MemoryDepth,
    RigolSnapshot, RigolWaveform, RunState, TimebaseSnapshot, TriggerSlope, TriggerSnapshot,
    TriggerSource, TriggerSweep, default_measurement_slots,
};

/// The address the demo's scope is connected to.
pub const HOST: &str = "192.168.1.50";
/// The connection error of the demo state that failed to connect.
pub const CONNECT_ERROR: &str =
    "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)";
/// The error of the demo state whose waveform refresh failed.
pub const WAVEFORM_ERROR: &str =
    "Waveform refresh failed: timed out waiting for a response from 192.168.1.50:5555";
/// The drawer's console: each command and the scope's response.
pub const CONSOLE: [(&str, &str); 4] = [
    (":TRIGger:EDGE:LEVel?", "1.650000E+0"),
    (":ACQuire:TYPE?", "NORM"),
    (":TIMebase:MAIN:SCALe 2.0E-4", "OK"),
    (
        "*IDN?",
        "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04",
    ),
];

/// Wide data: a fine-adjusted timebase of 123.5 us/div at -123.4 ms.
const WIDE_SCALE_S: f64 = 123.5e-6;
const WIDE_OFFSET_S: f64 = -123.4e-3;
const WIDE_STEP_S: f64 = 1.235e-6;

/// Waveforms cover the scope screen: 10 divisions of 200 us.
const WAVE_POINTS: usize = 1000;
const WAVE_START_S: f64 = -1e-3;
const WAVE_STEP_S: f64 = 2e-6;

pub fn snapshot() -> RigolSnapshot {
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
pub fn waveforms() -> Vec<RigolWaveform> {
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

/// `snapshot()` with values that are as long as they get: all four
/// channels on, fine-adjusted settings, averaging and long measurements.
pub fn snapshot_wide() -> RigolSnapshot {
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
        ..snapshot()
    }
}

/// The measurement slots of the wide data.
pub fn wide_measurement_slots() -> Vec<MeasurementSlotConfig> {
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

/// Four traces over the ten divisions of `snapshot_wide()`, each on
/// the screen of its own channel: from `c` to `c + a` divisions off the
/// centre line.
pub fn waveforms_wide() -> Vec<RigolWaveform> {
    let scope = snapshot_wide();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::rigol::model::BandwidthLimit::{Mhz20, Off};
    use crate::devices::rigol::model::ChannelCoupling::{Ac, Dc, Gnd};
    use crate::devices::rigol::model::MeasurementKind as K;

    /// A read as a `Result`: its value, or its error text.
    fn read<T: Clone>(field: &Field<T>) -> Result<T, String> {
        match (&field.value, &field.error) {
            (Some(value), None) => Ok(value.clone()),
            (None, Some(error)) => Err(error.clone()),
            _ => panic!("a read has a value or an error"),
        }
    }

    /// What the worker reports of a channel.
    #[derive(Debug, PartialEq)]
    struct Channel {
        channel: u8,
        enabled: Result<bool, String>,
        scale: Result<f64, String>,
        offset: Result<f64, String>,
        coupling: Result<ChannelCoupling, String>,
        probe: Result<f64, String>,
        limit: Result<BandwidthLimit, String>,
        inverted: Result<bool, String>,
    }

    fn channels(scope: &RigolSnapshot) -> Vec<Channel> {
        let channels = scope.channels.iter();
        channels
            .map(|channel| Channel {
                channel: channel.channel,
                enabled: read(&channel.enabled),
                scale: read(&channel.scale_volts),
                offset: read(&channel.offset_volts),
                coupling: read(&channel.coupling),
                probe: read(&channel.probe_ratio),
                limit: read(&channel.bandwidth_limit),
                inverted: read(&channel.inverted),
            })
            .collect()
    }

    /// A channel that is on with these settings.
    fn on(
        channel: u8,
        (scale, offset): (f64, f64),
        coupling: ChannelCoupling,
        probe: f64,
        limit: BandwidthLimit,
        inverted: bool,
    ) -> Channel {
        Channel {
            channel,
            enabled: Ok(true),
            scale: Ok(scale),
            offset: Ok(offset),
            coupling: Ok(coupling),
            probe: Ok(probe),
            limit: Ok(limit),
            inverted: Ok(inverted),
        }
    }

    /// A channel that is off, as the worker reports it.
    fn off(channel: u8) -> Channel {
        let disabled = || "channel disabled".to_string();
        Channel {
            channel,
            enabled: Ok(false),
            scale: Err(disabled()),
            offset: Err(disabled()),
            coupling: Err(disabled()),
            probe: Err(disabled()),
            limit: Err(disabled()),
            inverted: Err(disabled()),
        }
    }

    /// A measurement slot: its channel and kind, and the channel, kind and value read.
    type Measurement = (u8, K, Result<(u8, K, f64), String>);

    fn measurements(scope: &RigolSnapshot) -> Vec<Measurement> {
        let slots = scope.measurements.iter();
        slots
            .map(|slot| {
                let result = read(&slot.result).map(|r| (r.channel, r.kind, r.value));
                (slot.config.channel, slot.config.kind, result)
            })
            .collect()
    }

    /// The run state, acquisition, memory depth, sample rate, averages and timebase (scale,
    /// offset) of a snapshot.
    type Acquisition = (RunState, AcquireType, MemoryDepth, f64, u32, f64, f64);

    fn acquisition(scope: &RigolSnapshot) -> Result<Acquisition, String> {
        Ok((
            read(&scope.run_state)?,
            read(&scope.acquire_type)?,
            read(&scope.memory_depth)?,
            read(&scope.sample_rate)?,
            read(&scope.averages)?,
            read(&scope.timebase.scale_seconds)?,
            read(&scope.timebase.offset_seconds)?,
        ))
    }

    /// The trigger: source, level, sweep and slope.
    fn trigger(
        scope: &RigolSnapshot,
    ) -> Result<(TriggerSource, f64, TriggerSweep, TriggerSlope), String> {
        let trigger = &scope.trigger;
        Ok((
            read(&trigger.source)?,
            read(&trigger.level_volts)?,
            read(&trigger.sweep_mode)?,
            read(&trigger.slope)?,
        ))
    }

    /// A trace: its channel, number of points, sample count, x and y increment and origin, and
    /// the points 0, 1, 250 and 999.
    #[derive(Debug, PartialEq)]
    struct Trace {
        channel: u8,
        points: usize,
        samples: usize,
        x: (f64, f64),
        y: (f64, f64),
        at: [[f64; 2]; 4],
    }

    fn traces(waves: &[RigolWaveform]) -> Vec<Trace> {
        let waves = waves.iter();
        waves
            .map(|wave| Trace {
                channel: wave.channel,
                points: wave.points.len(),
                samples: wave.sample_count,
                x: (wave.x_increment, wave.x_origin),
                y: (wave.y_increment, wave.y_origin),
                at: [0, 1, 250, 999].map(|index| wave.points[index]),
            })
            .collect()
    }

    /// A trace of 1000 points and samples, with y from 0.
    fn trace(channel: u8, x: (f64, f64), y_increment: f64, at: [[f64; 2]; 4]) -> Trace {
        Trace {
            channel,
            points: 1000,
            samples: 1000,
            x,
            y: (y_increment, 0.0),
            at,
        }
    }

    #[test]
    fn the_demo_is_todays() {
        // The DHO924S of the mockups: running at 200 us/div, CH1 and CH2 on, triggered on CH1.
        let scope = snapshot();
        let identity = InstrumentIdentity {
            manufacturer: "RIGOL TECHNOLOGIES".to_string(),
            model: "DHO924S".to_string(),
            serial: "DHO9S254400123".to_string(),
            firmware: "00.01.04".to_string(),
        };
        assert_eq!(scope.identity, Some(identity.clone()));
        let normal = (RunState::Run, AcquireType::Normal, MemoryDepth::K10);
        let normal = (normal.0, normal.1, normal.2, 5e6, 2, 200e-6, 0.0);
        assert_eq!(acquisition(&scope), Ok(normal));
        assert_eq!(
            channels(&scope),
            [
                on(1, (1.0, 0.0), Dc, 10.0, Off, false),
                on(2, (1.0, -3.7), Dc, 10.0, Mhz20, false),
                off(3),
                off(4),
            ]
        );
        let edge = (TriggerSweep::Auto, TriggerSlope::Rising);
        let edge = (TriggerSource::Channel(1), 1.65, edge.0, edge.1);
        assert_eq!(trigger(&scope), Ok(edge));
        assert_eq!(
            measurements(&scope),
            [
                (1, K::Frequency, Ok((1, K::Frequency, 1000.0))),
                (1, K::Vpp, Ok((1, K::Vpp, 3.36))),
                (1, K::Vrms, Ok((1, K::Vrms, 2.33))),
                (1, K::DutyCycle, Ok((1, K::DutyCycle, 50.0))),
            ]
        );
        // CH1 a 3.3 V, 1 kHz square wave, CH2 the same behind an RC low-pass, over 10 divisions.
        let screen = (2e-6, -0.001);
        let t = [-0.001, -0.000998, -0.0005, 0.0009979999999999998];
        assert_eq!(
            traces(&waveforms()),
            [
                trace(
                    1,
                    screen,
                    0.04,
                    [
                        [t[0], 0.0],
                        [t[1], 1.4046304278185449],
                        [t[2], 3.3],
                        [t[3], 4.3467206575688324e-11],
                    ]
                ),
                trace(
                    2,
                    screen,
                    0.04,
                    [
                        [t[0], 0.13888950212154239],
                        [t[1], 0.17815744738707417],
                        [t[2], 3.1611104978784574],
                        [t[3], 0.14063651699348104],
                    ]
                ),
            ]
        );

        // Values as long as they get: all four channels on, fine-adjusted settings, averaging.
        let wide = snapshot_wide();
        assert_eq!(wide.identity, Some(identity));
        let average = (RunState::Single, AcquireType::Average, MemoryDepth::K100);
        let average = (
            average.0, average.1, average.2, 1.25e9, 65536, 123.5e-6, -123.4e-3,
        );
        assert_eq!(acquisition(&wide), Ok(average));
        assert_eq!(
            channels(&wide),
            [
                on(1, (0.1235, -0.1503), Gnd, 1000.0, Mhz20, true),
                on(2, (0.5, -12.35), Dc, 10.0, Off, false),
                on(3, (2.0, 1.5), Ac, 1.0, Off, false),
                on(4, (0.02, 0.0), Dc, 10.0, Mhz20, false),
            ]
        );
        let either = (TriggerSweep::Normal, TriggerSlope::Either);
        let either = (TriggerSource::Channel(4), -0.1503, either.0, either.1);
        assert_eq!(trigger(&wide), Ok(either));
        let slots = [
            (4, K::PositiveSlewRate),
            (3, K::PeriodArea),
            (2, K::Frequency),
            (1, K::PeriodicVrms),
        ];
        let slots = slots.map(|(channel, kind)| MeasurementSlotConfig { channel, kind });
        assert_eq!(wide_measurement_slots(), slots);
        assert_eq!(
            measurements(&wide),
            [
                (
                    4,
                    K::PositiveSlewRate,
                    Ok((4, K::PositiveSlewRate, -123.4e6))
                ),
                (3, K::PeriodArea, Ok((3, K::PeriodArea, -1.234e-3))),
                (2, K::Frequency, Ok((2, K::Frequency, 1.25e6))),
                (1, K::PeriodicVrms, Ok((1, K::PeriodicVrms, 0.1234))),
            ]
        );
        // Ten divisions of 123.5 us around -123.4 ms, each trace on the screen of its channel.
        let fine = (1.235e-6, -0.1240175);
        let t = [-0.1240175, -0.124016265, -0.12370875, -0.122783735];
        assert_eq!(
            traces(&waveforms_wide()),
            [
                trace(
                    1,
                    fine,
                    0.00494,
                    [
                        [t[0], 0.3973],
                        [t[1], 0.47615084447072287],
                        [t[2], 0.58255],
                        [t[3], 0.3973000000024401],
                    ]
                ),
                trace(
                    2,
                    fine,
                    0.02,
                    [
                        [t[0], 12.381565795936714],
                        [t[1], 12.390490328951607],
                        [t[2], 13.068434204063285],
                        [t[3], 12.381962844771245],
                    ]
                ),
                trace(
                    3,
                    fine,
                    0.08,
                    [
                        [t[0], -5.5],
                        [t[1], -4.648708831625124],
                        [t[2], -3.5],
                        [t[3], -5.499999999973657],
                    ]
                ),
                trace(
                    4,
                    fine,
                    0.0008,
                    [
                        [t[0], -0.06915824544168762],
                        [t[1], -0.06892025789462379],
                        [t[2], -0.05084175455831238],
                        [t[3], -0.06914765747276679],
                    ]
                ),
            ]
        );

        // The address, the two errors and the drawer's console.
        assert_eq!(HOST, "192.168.1.50");
        assert_eq!(
            CONNECT_ERROR,
            "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)"
        );
        assert_eq!(
            WAVEFORM_ERROR,
            "Waveform refresh failed: timed out waiting for a response from 192.168.1.50:5555"
        );
        assert_eq!(
            CONSOLE,
            [
                (":TRIGger:EDGE:LEVel?", "1.650000E+0"),
                (":ACQuire:TYPE?", "NORM"),
                (":TIMebase:MAIN:SCALe 2.0E-4", "OK"),
                (
                    "*IDN?",
                    "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04"
                ),
            ]
        );
    }

    #[test]
    fn demo_data_matches_the_mockup() {
        let scope = snapshot();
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
    fn demo_waveforms_have_the_expected_shape() {
        let waves = waveforms();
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
    }

    #[test]
    fn wide_demo_data_has_long_values_on_four_channels() {
        let scope = snapshot_wide();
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

        let waves = waveforms_wide();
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
}
