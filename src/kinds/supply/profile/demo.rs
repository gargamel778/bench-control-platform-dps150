//! A profile's demo: its `[demo]` values, or the defaults of the format for what it leaves out,
//! written into the profile's registers by the engine's encoder and read back with the engine's
//! decoder, so that the demo shows what a read of those registers shows.

use std::collections::BTreeMap;

use super::Profile;
use super::engine::{counts, decode, encode, encode_preset, words};
use crate::kinds::supply::demo::{SupplyDemo, history};
use crate::kinds::supply::{SupplyError, SupplyField};

/// The ports of a demo whose profile names none.
const PORT: &str = "/dev/cu.usbserial-1420";
const WIDE_PORT: &str = "/dev/cu.usbserial-A50285BI";

/// The values of one demo state, in the units the page shows.
#[derive(Clone)]
struct Values {
    output: bool,
    /// The measured voltage, current and power.
    measured: [f64; 3],
    /// Each set value by `SupplyField::index`; one the profile lacks is not written.
    set: [f64; 5],
    presets: Vec<(f64, f64)>,
    buzzer: bool,
    /// The value of each info row.
    info: Vec<u16>,
}

/// The demo of `profile`: its data and its wide state through its registers, every protection
/// label as the trip, disconnected in the mixed demo, and the trend at the measured voltage and
/// current, with the step of `[demo] trend` if it has one.
pub(super) fn demo(profile: &'static Profile) -> SupplyDemo {
    let demo = &profile.file.demo;
    let values = values(profile);
    // The format's checks rule an error out, and a test encodes the demo of every profile; demo
    // mode shows the registers at 0 and warns rather than stop.
    let [data, wide] = states(profile, &values).unwrap_or_else(|error| {
        let id = &profile.file.id;
        tracing::warn!("{id}: the demo values do not encode: {error}");
        Default::default()
    });
    let protection = profile.file.protection.as_ref();
    // The values as the file gives them, not as their registers round them.
    let [voltage, current, _] = values.measured;
    let trend = demo.trend.as_ref();
    SupplyDemo {
        port: demo.port.as_deref().unwrap_or(PORT),
        wide_port: demo.wide_port.as_deref().unwrap_or(WIDE_PORT),
        data: decode(profile, &data),
        wide: decode(profile, &wide),
        trip: protection.map_or_else(Vec::new, |protection| protection.bits.clone()),
        mixed: None,
        history: history(|share, n| {
            let load = match trend {
                Some(trend) if share < trend.at => trend.current_before,
                _ => current,
            };
            (
                voltage + 0.002 * (n * 1.3).sin(),
                load + 0.003 * (n * 0.7).sin(),
            )
        }),
    }
}

/// The registers of the demo's data and of its wide state, every value at its limit, as the
/// engine encodes them.
fn states(profile: &Profile, values: &Values) -> Result<[BTreeMap<u16, u16>; 2], SupplyError> {
    let limits = profile.info.limits;
    let (volts, amps, watts) = (limits.voltage, limits.current, limits.power);
    let wide = Values {
        measured: [volts, amps, watts],
        set: [volts, amps, volts, amps, watts],
        presets: vec![(volts, amps); values.presets.len()],
        ..values.clone()
    };
    Ok([encoded(profile, values)?, encoded(profile, &wide)?])
}

/// The registers of the demo: a read of them shows the demo's data.
#[cfg(test)]
pub(super) fn registers(profile: &Profile) -> Result<BTreeMap<u16, u16>, SupplyError> {
    encoded(profile, &values(profile))
}

/// The values of `[demo]`, and the defaults of the format for those it leaves out.
fn values(profile: &Profile) -> Values {
    let (file, limits) = (&profile.file, profile.info.limits);
    let demo = &file.demo;
    let set = &demo.set;
    let (voltage, current) = (
        set.voltage.unwrap_or(limits.voltage * 0.4),
        set.current.unwrap_or(limits.current * 0.2),
    );
    let measured = &demo.measured;
    let (reading_voltage, reading_current) = (
        measured.voltage.unwrap_or(voltage),
        measured.current.unwrap_or(limits.current * 0.05),
    );
    let reading_power = measured.power.unwrap_or(reading_voltage * reading_current);
    let presets = match (&demo.presets, &file.presets) {
        (Some(given), _) => given
            .iter()
            .filter_map(|preset| match *preset.as_slice() {
                [voltage, current] => Some((voltage, current)),
                _ => None,
            })
            .collect(),
        (None, Some(presets)) => {
            let count = presets.count;
            let slot = |n: usize| {
                let voltage = limits.voltage * (n + 1) as f64 / (count + 1) as f64;
                (voltage, limits.current * 0.2)
            };
            (0..count).map(slot).collect()
        }
        (None, None) => Vec::new(),
    };
    let expected = file.info.iter().map(|row| row.expect.unwrap_or(0));
    Values {
        output: demo.output.unwrap_or(true),
        measured: [reading_voltage, reading_current, reading_power],
        set: [
            voltage,
            current,
            set.ovp.unwrap_or(limits.voltage),
            set.ocp.unwrap_or(limits.current),
            set.opp.unwrap_or(limits.power),
        ],
        presets,
        buzzer: demo.buzzer.unwrap_or(true),
        info: demo.info.clone().unwrap_or_else(|| expected.collect()),
    }
}

/// `values` in the profile's registers, as the engine encodes them; the protection register
/// holds no trip. An error if an encoder refuses a value: the format's checks keep every demo
/// value within its limit and its registers, so none does.
fn encoded(profile: &Profile, values: &Values) -> Result<BTreeMap<u16, u16>, SupplyError> {
    let (file, info) = (&profile.file, &profile.info);
    let limits = info.limits;
    let mut writes = vec![(file.output.register, u16::from(values.output))];
    let measured = file.measured.values().into_iter().zip(values.measured);
    let measured = measured.zip([limits.voltage, limits.current, limits.power]);
    for (((key, value), reading), limit) in measured {
        if let Some(value) = value {
            let scaled = counts(reading, limit, value.scale, value.words, key)?;
            writes.extend(words(value.register, value.words, scaled));
        }
    }
    let fields = SupplyField::ALL
        .into_iter()
        .filter(|&field| info.has(field));
    for field in fields {
        let value = values.set[field.index()];
        writes.extend(encode(profile, field, value)?);
    }
    for (slot, &(voltage, current)) in (0..).zip(&values.presets) {
        writes.extend(encode_preset(profile, slot, voltage, current)?);
    }
    if let Some(buzzer) = &file.buzzer {
        writes.push((buzzer.register, u16::from(values.buzzer)));
    }
    if let Some(protection) = &file.protection {
        writes.push((protection.register, 0));
    }
    let rows = file.info.iter().map(|row| row.register);
    writes.extend(rows.zip(values.info.iter().copied()));
    Ok(writes.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{encoded, registers, states, values};
    use crate::kinds::supply::SupplyField;
    use crate::kinds::supply::demo::history;
    use crate::kinds::supply::profile::engine::decode;
    use crate::kinds::supply::profile::engine::tests::REGISTERS;
    use crate::kinds::supply::profile::tests::{
        ACME_PS0305, ACME_PS3005, ACME_PS6010, acme_at_the_bounds, edited,
    };
    use crate::kinds::supply::profile::{Profile, profiles};

    /// The made-up supply that uses every key of the format.
    fn full() -> &'static Profile {
        Profile::load("acme-ps6010", ACME_PS6010).unwrap()
    }

    /// The made-up supply with only what the format requires: no `[demo]`.
    fn bare() -> &'static Profile {
        Profile::load("acme-ps3005", ACME_PS3005).unwrap()
    }

    #[test]
    fn demo_values_pass_through_their_registers() {
        let profile = full();
        // The engine's test registers hold the full test profile's `[demo]` values.
        let expected: BTreeMap<u16, u16> = REGISTERS.iter().copied().collect();
        assert_eq!(registers(profile), Ok(expected.clone()));

        let demo = profile.demo();
        assert_eq!(demo.data, decode(profile, &expected));
        let f = f64::from;
        assert_eq!(demo.data.current, f(1.25_f32));
        assert_eq!((demo.data.voltage, demo.data.power), (24.0, 30.0));
        assert_eq!(demo.data.values, [24.0, 2.0, 26.0, 2.5, 100.0]);
        let presets = [(5.0_f32, 1.0_f32), (12.0, 2.0), (24.0, 2.0), (48.0, 1.0)];
        let presets: Vec<(f64, f64)> = presets.iter().map(|&(v, c)| (f(v), f(c))).collect();
        assert_eq!(demo.data.presets, presets);
        assert_eq!(demo.data.device_values, ["6010", "112"]);
        assert_eq!(demo.data.buzzer, Some(false));
        assert!(demo.data.output_on && demo.data.trips.is_empty());
        assert_eq!(
            (demo.port, demo.wide_port),
            ("/dev/cu.usbserial-AC01", "/dev/cu.usbserial-AC0123456789")
        );
        assert_eq!(demo.mixed, None, "disconnected in the mixed demo");
    }

    #[test]
    fn the_demo_of_every_profile_encodes_without_an_error() {
        let bounds = acme_at_the_bounds();
        let tests = [
            ("acme-ps6010", ACME_PS6010),
            ("acme-ps3005", ACME_PS3005),
            ("acme-ps0305", ACME_PS0305),
            ("acme-ps9999", bounds.as_str()),
        ];
        let tests = tests.map(|(id, text)| Profile::load(id, text).unwrap());
        for profile in profiles().iter().copied().chain(tests) {
            let id = &profile.file.id;
            states(profile, &values(profile)).unwrap_or_else(|error| panic!("{id}: {error}"));
        }

        // An encoder's error is returned, not dropped: a value no checked profile gives.
        let mut negative = values(full());
        negative.set[SupplyField::Voltage.index()] = -1.0;
        assert!(encoded(full(), &negative).is_err());
    }

    #[test]
    fn a_profile_without_demo_gets_plain_values() {
        let demo = bare().demo();
        let data = &demo.data;
        // 40 % and 20 % of the limits 30 V and 5 A; the reading 5 % of the current limit.
        let set = (
            data.value(SupplyField::Voltage),
            data.value(SupplyField::Current),
        );
        assert_eq!(set, (12.0, 1.0));
        assert_eq!((data.voltage, data.current, data.power), (12.0, 0.25, 3.0));
        assert!(data.output_on);
        assert_eq!(data.values, [12.0, 1.0, 0.0, 0.0, 0.0]);
        assert!(data.presets.is_empty() && data.device_values.is_empty());
        assert_eq!(data.buzzer, None, "no buzzer");
        assert_eq!(
            (demo.port, demo.wide_port),
            ("/dev/cu.usbserial-1420", "/dev/cu.usbserial-A50285BI")
        );
    }

    #[test]
    fn the_defaults_fill_what_the_demo_leaves_out() {
        let text = edited(
            "output = true\nmeasured = { voltage = 24.0, current = 1.25, power = 30.0 }\n",
            "",
        );
        let text = text
            .replacen(
                "presets = [[5.0, 1.0], [12.0, 2.0], [24.0, 2.0], [48.0, 1.0]]\n",
                "",
                1,
            )
            .replacen("buzzer = false\ninfo = [6010, 112]\n", "", 1);
        let profile = Profile::load("acme-ps6010", &text).unwrap();
        let data = profile.demo().data;
        // The set voltage as the reading, 5 % of the 10 A limit, their product as the power.
        assert_eq!((data.voltage, data.current, data.power), (24.0, 0.5, 12.0));
        // Slot n at (n + 1) / 5 of the 60 V limit, each at 20 % of the current limit.
        let presets = [(12.0, 2.0), (24.0, 2.0), (36.0, 2.0), (48.0, 2.0)];
        assert_eq!(data.presets, presets);
        // The expected model, 0 for the row without one.
        assert_eq!(data.device_values, ["6010", "0"]);
        assert!(data.output_on);
        assert_eq!(data.buzzer, Some(true));
    }

    #[test]
    fn the_wide_state_is_every_value_at_its_limit() {
        let wide = full().demo().wide;
        assert_eq!(
            (wide.voltage, wide.current, wide.power),
            (60.0, 10.0, 600.0)
        );
        assert_eq!(wide.values, [60.0, 10.0, 60.0, 10.0, 600.0]);
        assert_eq!(wide.presets, [(60.0, 10.0); 4]);
        // The rest as in the demo.
        assert!(wide.output_on && wide.trips.is_empty());
        assert_eq!(wide.buzzer, Some(false));
        assert_eq!(wide.device_values, ["6010", "112"]);

        // The power of a supply without a power reading: the voltage times the current.
        let wide = bare().demo().wide;
        assert_eq!((wide.voltage, wide.current, wide.power), (30.0, 5.0, 150.0));
        assert_eq!(wide.values, [30.0, 5.0, 0.0, 0.0, 0.0]);
        assert!(wide.presets.is_empty());
    }

    #[test]
    fn the_trip_state_has_every_protection_label() {
        assert_eq!(full().demo().trip, ["OVP", "OCP", "OTP"]);
        assert!(bare().demo().trip.is_empty(), "no trips");
    }

    #[test]
    fn the_trend_steps_where_the_profile_says() {
        // The full test profile's `[demo]`: 24.0 V; 0.5 A, then 1.25 A from a quarter of the 15
        // minutes on.
        let trend = |share: f64, n: f64| {
            let current = if share < 0.25 { 0.5 } else { 1.25 };
            (
                24.0 + 0.002 * (n * 1.3).sin(),
                current + 0.003 * (n * 0.7).sin(),
            )
        };
        let samples = full().demo().history;
        for n in [0_u32, 449, 450, 1799] {
            let x = f64::from(n);
            let sample = &samples[n as usize];
            assert_eq!(
                (sample.voltage, sample.current),
                trend(x / 1799.0, x),
                "{n}"
            );
        }
        assert!(samples[449].current < 0.51 && samples[450].current > 1.24);
        assert_eq!(samples, history(trend));

        // Without a trend: no step, at the derived 12 V and 0.25 A.
        let flat = history(|_, n| {
            (
                12.0 + 0.002 * (n * 1.3).sin(),
                0.25 + 0.003 * (n * 0.7).sin(),
            )
        });
        assert_eq!(bare().demo().history, flat);
    }
}
