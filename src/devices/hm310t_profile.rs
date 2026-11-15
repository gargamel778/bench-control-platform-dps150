//! Test only: the HM310T as a profile (`profiles/hanmatek-hm310t.toml`), run by the profile
//! engine, against its hand-written driver (`src/devices/hanmatek/`): what it is, every write
//! byte for byte, the reads with the differences the profile accepts, what the page gets, every
//! value the page can send, and the demo.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::devices::hanmatek::driver::HanmatekHm310t;
    use crate::devices::hanmatek::supply::Hm310tSupply;
    use crate::devices::hanmatek::supply::tests::{DEMO_REGISTERS, HM310T_REQUESTS};
    use crate::devices::{DeviceEntry, hanmatek, profile_entry};
    use crate::kinds::supply::profile::Profile;
    use crate::kinds::supply::profile::engine::ProfileSupply;
    use crate::kinds::supply::{Depth, SupplyDriver, SupplyField, Write};
    use crate::protocol::modbus::{FakeModbusDevice, build_read_request};

    /// The HM310T's profile, as the app will read it.
    const PROFILE: &str = include_str!("../../profiles/hanmatek-hm310t.toml");
    const SLAVE: u8 = 1;
    const TIMEOUT: Duration = Duration::from_millis(250);

    /// The driver's requests for the five writes the pinned sequence leaves out: the output on
    /// and off, the current 1.234 A, OVP 14.5 V and OCP 2.75 A (pasted from their first run).
    const HM310T_WRITES: &[&[u8]] = &[
        &[0x01, 0x06, 0x00, 0x01, 0x00, 0x01, 0x19, 0xCA], // write output = 1
        &[0x01, 0x06, 0x00, 0x01, 0x00, 0x00, 0xD8, 0x0A], // write output = 0
        &[0x01, 0x06, 0x00, 0x31, 0x04, 0xD2, 0x5A, 0x98], // write current setpoint = 1234
        &[0x01, 0x06, 0x00, 0x20, 0x05, 0xAA, 0x0B, 0x2F], // write OVP = 1450
        &[0x01, 0x06, 0x00, 0x21, 0x01, 0x13, 0x99, 0x9D], // write OCP = 275
    ];

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;

    fn profile() -> &'static Profile {
        let profile = Profile::load("hanmatek-hm310t", PROFILE);
        profile.unwrap_or_else(|problems| panic!("{problems:#?}"))
    }

    /// What `log` holds since the last call, which empties it.
    fn taken(log: &Log) -> Vec<Vec<u8>> {
        std::mem::take(&mut *log.lock().unwrap())
    }

    /// The profile's supply over `device`, connected (which sends nothing: no info row has
    /// `expect`), and the log of its requests.
    fn by_profile(device: FakeModbusDevice) -> (Box<dyn SupplyDriver>, Log) {
        let log = Arc::clone(&device.log);
        let supply = ProfileSupply::connect(profile(), device, SLAVE, TIMEOUT).unwrap();
        (Box::new(supply), log)
    }

    /// The driver behind the supply contract over `device`, without the probe of its connect,
    /// and the log of its requests.
    fn by_driver(device: FakeModbusDevice) -> (Box<dyn SupplyDriver>, Log) {
        let log = Arc::clone(&device.log);
        let device = HanmatekHm310t::new(device, SLAVE, TIMEOUT);
        (Box::new(Hm310tSupply::new(device)), log)
    }

    /// `DEMO_REGISTERS` with `changes`.
    fn registers(changes: &[(u16, u16)]) -> Vec<(u16, u16)> {
        let mut registers: BTreeMap<u16, u16> = DEMO_REGISTERS.iter().copied().collect();
        registers.extend(changes.iter().copied());
        registers.into_iter().collect()
    }

    /// The sequence of `the_hm310t_contract_sends_the_pinned_requests`: the full read after
    /// connect, one poll, two values with a fast read back, then store, recall and buzzer with a
    /// full one.
    fn pinned_sequence(supply: &mut dyn SupplyDriver) {
        supply.read(Depth::Full).unwrap();
        supply.read(Depth::Fast).unwrap();
        supply
            .write(Write::Set(SupplyField::Voltage, 12.1))
            .unwrap();
        supply.read(Depth::Fast).unwrap();
        supply.write(Write::Set(SupplyField::Opp, 61.0)).unwrap();
        supply.read(Depth::Fast).unwrap();
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        supply.write(store).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Recall(2)).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Buzzer(false)).unwrap();
        supply.read(Depth::Full).unwrap();
    }

    /// The requests of the profile's supply over `DEMO_REGISTERS` for the pinned sequence.
    fn profile_requests() -> Vec<Vec<u8>> {
        let (mut supply, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        pinned_sequence(supply.as_mut());
        taken(&log)
    }

    /// The single-register writes (function code `0x06`) of `requests`, in order.
    fn writes<R: AsRef<[u8]>>(requests: &[R]) -> Vec<Vec<u8>> {
        let requests = requests.iter().map(AsRef::as_ref);
        let writes = requests.filter(|request| request[1] == 0x06);
        writes.map(<[u8]>::to_vec).collect()
    }

    /// `requests`, today's requests of the pinned sequence, as the profile sends them: without
    /// the first, the probe of `HanmatekHm310t::connect` (a read of the output); without the read
    /// of the comm address in each fast part; with that read right after each read of the model,
    /// the first info row of a full read.
    fn accepted(requests: &[&[u8]]) -> Vec<Vec<u8>> {
        let probe = build_read_request(SLAVE, 0x0001, 1);
        let model = build_read_request(SLAVE, 0x0003, 1);
        let comm_address = build_read_request(SLAVE, 0x9999, 1);
        let (&first, rest) = requests.split_first().expect("no requests");
        assert_eq!(first, probe, "the first request is the probe");
        let mut accepted = Vec::new();
        for &request in rest {
            if request == comm_address {
                continue;
            }
            accepted.push(request.to_vec());
            if request == model {
                accepted.push(comm_address.clone());
            }
        }
        accepted
    }

    #[test]
    fn the_profile_describes_what_the_driver_is() {
        let profile = profile();
        assert_eq!(*profile.info(), hanmatek::INFO);
        let texts = |entry: &DeviceEntry| {
            let status = entry.status;
            (entry.id, entry.name, entry.maker, entry.transport, status)
        };
        let entry = profile_entry(profile, None);
        assert_eq!(texts(&entry), texts(&hanmatek::ENTRY));
    }

    #[test]
    fn every_write_is_the_drivers_byte_for_byte() {
        let today = writes(HM310T_REQUESTS);
        assert_eq!(today.len(), 8);
        assert_eq!(writes(&profile_requests()), today);

        // The five writes the sequence leaves out, through the profile and through the driver's
        // own methods, each on a fake of its own.
        let (mut supply, profile_log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        for write in [
            Write::Output(true),
            Write::Output(false),
            Write::Set(SupplyField::Current, 1.234),
            Write::Set(SupplyField::Ovp, 14.5),
            Write::Set(SupplyField::Ocp, 2.75),
        ] {
            supply.write(write).unwrap();
        }
        let device = FakeModbusDevice::new(SLAVE, DEMO_REGISTERS);
        let driver_log = Arc::clone(&device.log);
        let mut device = HanmatekHm310t::new(device, SLAVE, TIMEOUT);
        device.set_output_enabled(true).unwrap();
        device.set_output_enabled(false).unwrap();
        device.set_current_setpoint(1.234).unwrap();
        device.set_ovp(14.5).unwrap();
        device.set_ocp(2.75).unwrap();

        let (by_profile, by_driver) = (taken(&profile_log), taken(&driver_log));
        assert_eq!(by_profile, by_driver);
        assert_eq!(by_driver, HM310T_WRITES);
    }

    #[test]
    fn the_reads_differ_only_as_accepted() {
        let probe = build_read_request(SLAVE, 0x0001, 1);
        assert_eq!(probe, [0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA]);
        // Today's requests: the probe, then 7 fast parts (the 3 fast reads and the end of the 4
        // full reads), each with one read of the comm address, and one read of the model in
        // each full read.
        let comm_address = build_read_request(SLAVE, 0x9999, 1);
        let model = build_read_request(SLAVE, 0x0003, 1);
        let count = |request: &[u8]| HM310T_REQUESTS.iter().filter(|&&r| r == request).count();
        assert_eq!(HM310T_REQUESTS.len(), 119);
        assert_eq!((count(&comm_address), count(&model)), (7, 4));

        let accepted = accepted(HM310T_REQUESTS);
        assert_eq!(accepted.len(), 119 - 1 - 7 + 4);
        assert_eq!(profile_requests(), accepted);
    }

    #[test]
    fn the_page_gets_what_it_got_before() {
        // Every reading, set value and preset at its limit: 30 V, 10 A, 300 W.
        let mut at_limits = vec![
            (0x0010, 3_000),  // voltage display 30.00 V
            (0x0011, 10_000), // current display 10.000 A
            (0x0012, 0x0004), // power display, high word
            (0x0013, 0x93E0), // power display, low word: 300000, 300.000 W
            (0x0020, 3_000),  // OVP 30.00 V
            (0x0021, 1_000),  // OCP 10.00 A
            (0x0022, 0),      // OPP, high word
            (0x0023, 30_000), // OPP, low word: 300.00 W
            (0x0030, 3_000),  // voltage setpoint 30.00 V
            (0x0031, 10_000), // current setpoint 10.000 A
        ];
        for slot in 0..6 {
            let base = 0x1000 + 0x10 * slot;
            at_limits.extend([(base, 3_000), (base + 1, 10_000)]);
        }
        // Each case: its registers and the one the fake refuses, if any.
        let cases = [
            ("the demo", registers(&[]), None),
            ("the output off", registers(&[(0x0001, 0)]), None),
            ("every trip", registers(&[(0x0002, 0b1_1111)]), None),
            ("bit 5", registers(&[(0x0002, 0b10_0000)]), None),
            ("at the limits", registers(&at_limits), None),
            ("the buzzer refused", registers(&[]), Some(0x8804)),
        ];
        let info = profile().info();
        for (case, registers, refused) in cases {
            let refused = refused.as_slice();
            let device = || FakeModbusDevice::new(SLAVE, &registers).refusing(refused);
            let (mut driver, _) = by_driver(device());
            let (mut supply, _) = by_profile(device());

            let full = supply.read(Depth::Full).unwrap();
            assert_eq!(full, driver.read(Depth::Full).unwrap(), "{case}: full");
            let fast = supply.read(Depth::Fast).unwrap();
            assert_eq!(fast, driver.read(Depth::Fast).unwrap(), "{case}: fast");
            for field in SupplyField::ALL {
                let spec = info.field_spec(field, full.limits);
                let today = hanmatek::INFO.field_spec(field, full.limits);
                assert_eq!(spec, today, "{case}: {field:?}");
            }

            // What makes the case, so that two reads that both missed it cannot pass.
            let made = match case {
                "the output off" => !full.output_on,
                "every trip" => full.trips == ["OVP", "OCP", "OPP", "OTP", "SCP"],
                "bit 5" => full.trips == ["UNKNOWN"],
                "at the limits" => {
                    (full.voltage, full.current, full.power) == (30.0, 10.0, 300.0)
                        && full.values == [30.0, 10.0, 30.0, 10.0, 300.0]
                        && full.presets == [(30.0, 10.0); 6]
                }
                "the buzzer refused" => (full.buzzer, fast.buzzer) == (None, None),
                _ => full.output_on && full.trips.is_empty() && full.buzzer == Some(true),
            };
            assert!(made, "{case}: {full:?}");
        }
    }

    #[test]
    fn the_comm_address_above_255_is_shown_now() {
        let registers = registers(&[(0x9999, 300)]);
        let (mut driver, _) = by_driver(FakeModbusDevice::new(SLAVE, &registers));
        let error = driver.read(Depth::Full).unwrap_err();
        assert_eq!(
            error.to_string(),
            "unsupported communication address value 300"
        );

        let (mut supply, _) = by_profile(FakeModbusDevice::new(SLAVE, &registers));
        let data = supply.read(Depth::Full).unwrap();
        assert_eq!(data.device_values, ["3010", "300"]);
    }

    /// Every value from 0 to `limit` in steps of 1 / `scale` and in steps of `resolution`, then
    /// the limit plus half a resolution, 1.5 times the limit, -0, -0.01 and NaN.
    fn sweep(limit: f64, scale: u32, resolution: f64) -> Vec<f64> {
        let scale = f64::from(scale);
        let counts = (limit * scale).round() as u32;
        let mut values: Vec<f64> = (0..=counts).map(|k| f64::from(k) / scale).collect();
        let steps = (limit / resolution).round() as u32;
        values.extend((0..=steps).map(|k| f64::from(k) * resolution));
        values.extend([limit + resolution / 2.0, limit * 1.5, -0.0, -0.01, f64::NAN]);
        values
    }

    #[test]
    fn every_value_the_page_can_send_encodes_as_before() {
        let file = &profile().file;
        let info = &hanmatek::INFO;
        let (mut driver, driver_log) = by_driver(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        let (mut supply, profile_log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        // Sends `write` to both: the same requests and the same answer, a value or a refusal.
        // True if both refused.
        let mut refused = |write: Write| {
            let today = driver.write(write);
            let sent = taken(&driver_log);
            let answer = supply.write(write);
            assert_eq!(taken(&profile_log), sent, "{write:?}");
            assert_eq!(answer, today, "{write:?}");
            answer.is_err()
        };

        let scales = file
            .set
            .values()
            .map(|(_, value)| value.map(|value| value.scale));
        for (field, size) in SupplyField::ALL
            .into_iter()
            .zip([36_008, 20_007, 6_007, 2_007, 60_007])
        {
            let spec = info.field_spec(field, info.limits);
            let scale = scales[field.index()].unwrap();
            let mut values = sweep(spec.max, scale, spec.resolution);
            if field == SupplyField::Voltage {
                values.extend((0..=30_000).map(|k| f64::from(k) / 1_000.0));
            }
            assert_eq!(values.len(), size, "{field:?}");
            let refusals = values
                .iter()
                .filter(|&&value| refused(Write::Set(field, value)))
                .count();
            // -0, -0.01 and NaN.
            assert_eq!(refusals, 3, "{field:?}");
        }

        let presets = file.presets.as_ref().unwrap();
        let fields = [SupplyField::Voltage, SupplyField::Current];
        let preset_values = [&presets.voltage, &presets.current];
        for ((field, value), size) in fields.into_iter().zip(preset_values).zip([6_007, 20_007]) {
            let spec = info.field_spec(field, info.limits);
            let values = sweep(spec.max, value.scale, spec.resolution);
            assert_eq!(values.len(), size, "preset {field:?}");
            // Each slot in turn; the other value of the slot is one within the limits.
            let refusals = values.into_iter().enumerate().filter(|&(index, value)| {
                let slot = u8::try_from(index % 6).unwrap();
                let store = match field {
                    SupplyField::Voltage => Write::Store {
                        slot,
                        voltage: value,
                        current: 1.0,
                    },
                    _ => Write::Store {
                        slot,
                        voltage: 5.0,
                        current: value,
                    },
                };
                refused(store)
            });
            assert_eq!(refusals.count(), 3, "preset {field:?}");
        }
    }

    #[test]
    fn the_demo_is_todays() {
        let demo = profile().demo();
        let today = hanmatek::demo::demo();
        assert_eq!((demo.port, demo.wide_port), (today.port, today.wide_port));
        assert_eq!(demo.data, today.data);
        assert_eq!(demo.wide, today.wide);
        assert_eq!(demo.trip, today.trip);
        assert_eq!(demo.mixed, today.mixed);
        assert_eq!(demo.history.len(), 1_800);
        assert_eq!(demo.history, today.history);
    }
}
