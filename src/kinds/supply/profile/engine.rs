//! The profile engine: the one driver that runs a supply from its profile over the Modbus RTU
//! client. It computes as the hand-written drivers do, in `f32`; it reads in a fixed order, one
//! request per value, and keeps what a full read got (info rows, buzzer, presets) for the fast
//! reads after it. It writes only what the app asks for, nothing at connect.

use std::collections::BTreeMap;
use std::time::Duration;

use super::Profile;
use super::format::{Presets, ProfileFile, Protection, SetValue};
use crate::kinds::supply::{
    Depth, SupplyData, SupplyDriver, SupplyError, SupplyField, Write, Written, recall_cut_short,
    recall_order,
};
use crate::protocol::modbus::{ModbusClient, ModbusError};
use crate::transport::serial::Transport;

/// A supply run from its profile: the client on its port and what the reads got.
pub struct ProfileSupply<T: Transport> {
    profile: &'static Profile,
    client: ModbusClient<T>,
    /// Every register the reads got, each as last read. A read adds its answers only when all of
    /// its requests succeeded; a fast read leaves the info rows, the buzzer and the presets of
    /// the last full read. Empty until the first full read.
    registers: BTreeMap<u16, u16>,
}

impl From<ModbusError> for SupplyError {
    fn from(error: ModbusError) -> Self {
        Self(error.to_string())
    }
}

impl<T: Transport> ProfileSupply<T> {
    /// Over a port that is open. Only if an info row has `expect` is its register read, once,
    /// and another value refuses the connection; without one nothing is sent, and the first
    /// full read is the first exchange.
    pub fn connect(
        profile: &'static Profile,
        transport: T,
        slave: u8,
        timeout: Duration,
    ) -> Result<Self, SupplyError> {
        let mut client = ModbusClient::new(transport, slave, timeout);
        let mut rows = profile.file.info.iter();
        let identity = rows.find_map(|row| row.expect.map(|expect| (row, expect)));
        if let Some((row, expect)) = identity {
            let value = client.read_holding_register(row.register)?;
            if value != expect {
                let (name, label) = (&profile.file.name, &row.label);
                let refused = format!("{name}: {label} is {value}, the profile expects {expect}");
                return Err(SupplyError(refused));
            }
        }
        Ok(Self {
            profile,
            client,
            registers: BTreeMap::new(),
        })
    }

    /// Each `(register, value)` with one single-register write, in order.
    fn send(&mut self, writes: &[(u16, u16)]) -> Result<(), SupplyError> {
        for &(register, value) in writes {
            self.client.write_single_register(register, value)?;
        }
        Ok(())
    }

    /// Writes `field`; the value written: the one asked for, at most the field's limit.
    fn set(&mut self, field: SupplyField, value: f64) -> Result<f64, SupplyError> {
        self.send(&encode(self.profile, field, value)?)?;
        Ok(f64::from(value as f32).min(limit(self.profile, field)))
    }
}

impl<T: Transport + Send> SupplyDriver for ProfileSupply<T> {
    fn read(&mut self, depth: Depth) -> Result<SupplyData, SupplyError> {
        // Before the first full read, a fast read reads fully: only a full read gets the info
        // rows, the buzzer and the presets.
        let depth = if self.registers.is_empty() {
            Depth::Full
        } else {
            depth
        };
        let buzzer = self.profile.file.buzzer.as_ref();
        let buzzer = buzzer.map(|buzzer| buzzer.register);
        let mut answers = BTreeMap::new();
        let mut not_available = None;
        for (address, count) in requests(self.profile, depth) {
            match self.client.read_holding_registers(address, count) {
                Ok(words) => {
                    let registers = (0..count).map(|offset| address + offset);
                    answers.extend(registers.zip(words));
                }
                // A supply that does not answer for its buzzer shows it as not available.
                Err(_) if Some(address) == buzzer => not_available = buzzer,
                Err(error) => return Err(error.into()),
            }
        }
        self.registers.extend(answers);
        if let Some(register) = not_available {
            self.registers.remove(&register);
        }
        Ok(decode(self.profile, &self.registers))
    }

    fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
        let profile = self.profile;
        let file = &profile.file;
        Ok(match write {
            Write::Output(on) => {
                self.send(&[(file.output.register, u16::from(on))])?;
                Written::Done
            }
            Write::Set(field, value) => Written::Value(self.set(field, value)?),
            Write::Store {
                slot,
                voltage,
                current,
            } => {
                self.send(&encode_preset(profile, slot, voltage, current)?)?;
                Written::Done
            }
            // The slot, then the present current setpoint, read now: it decides which of the two
            // goes out first (`recall_order`).
            Write::Recall(number) => {
                let presets = slots(profile, number)?;
                let slot = usize::from(number);
                let (address, count) = slot_request(presets, slot);
                let words = self.client.read_holding_registers(address, count)?;
                let word = |register: u16| u32::from(words[usize::from(register - address)]);
                let (voltage_register, current_register) = slot_registers(presets, slot);
                let voltage = scaled(word(voltage_register), presets.voltage.scale);
                let current = scaled(word(current_register), presets.current.scale);
                // A set value is one register: the format refuses two.
                let set = &file.set.current;
                let present = self.client.read_holding_register(set.register)?;
                let present = scaled(u32::from(present), set.scale);
                let [first, second] = recall_order(current, present);
                let value = |field| match field {
                    SupplyField::Voltage => voltage,
                    _ => current,
                };
                let written = self.set(first, value(first))?;
                self.set(second, value(second))
                    .map_err(|error| recall_cut_short(number, first, written, &error))?;
                Written::Preset { voltage, current }
            }
            Write::Buzzer(on) => {
                let Some(buzzer) = &file.buzzer else {
                    return Err(SupplyError(format!("{} has no buzzer", file.name)));
                };
                self.send(&[(buzzer.register, u16::from(on))])?;
                Written::Done
            }
            // The format has no settings.
            Write::Setting { .. } => {
                return Err(SupplyError(format!("{} has no settings", file.name)));
            }
        })
    }
}

/// The reads of `depth`, each `(address, count)`: fast = the output, the set voltage and current,
/// the measured voltage, current and power, the protection, OVP, OCP and OPP; full = the info
/// rows in the file's order, the buzzer, each preset slot, then the fast reads. Only what the
/// profile has, one request each.
pub(crate) fn requests(profile: &Profile, depth: Depth) -> Vec<(u16, u16)> {
    let file = &profile.file;
    let (set, measured) = (&file.set, &file.measured);
    let mut requests = Vec::new();
    if depth == Depth::Full {
        requests.extend(file.info.iter().map(|row| (row.register, 1)));
        requests.extend(file.buzzer.iter().map(|buzzer| (buzzer.register, 1)));
        if let Some(presets) = &file.presets {
            requests.extend((0..presets.count).map(|slot| slot_request(presets, slot)));
        }
    }
    let span = |register: u16, words: u8| (register, u16::from(words));
    requests.push((file.output.register, 1));
    let setpoints = [&set.voltage, &set.current];
    requests.extend(setpoints.map(|value| span(value.register, value.words)));
    let readings = measured.values().into_iter().filter_map(|(_, value)| value);
    requests.extend(readings.map(|value| span(value.register, value.words)));
    requests.extend(file.protection.iter().map(|trips| (trips.register, 1)));
    let protection = [&set.ovp, &set.ocp, &set.opp].into_iter().flatten();
    requests.extend(protection.map(|value| span(value.register, value.words)));
    requests
}

/// What the supply reports, from `registers`; a register they lack reads 0. A missing measured
/// power is the measured voltage times the current.
pub(crate) fn decode(profile: &Profile, registers: &BTreeMap<u16, u16>) -> SupplyData {
    let file = &profile.file;
    let raw = |register: u16| registers.get(&register).copied().unwrap_or(0);
    // One register, or two with the high word first.
    let value = |register: u16, words: u8, scale: u32| {
        let counts = match words {
            2 => (u32::from(raw(register)) << 16) | u32::from(raw(register + 1)),
            _ => u32::from(raw(register)),
        };
        scaled(counts, scale)
    };
    let measured = &file.measured;
    let (voltage, current) = (&measured.voltage, &measured.current);
    let voltage = value(voltage.register, voltage.words, voltage.scale);
    let current = value(current.register, current.words, current.scale);
    let power = match &measured.power {
        Some(power) => value(power.register, power.words, power.scale),
        None => voltage * current,
    };
    let values = SupplyField::ALL.map(|field| {
        let set = set_value(file, field);
        set.map_or(0.0, |set| value(set.register, set.words, set.scale))
    });
    let presets = file.presets.iter().flat_map(|presets| {
        (0..presets.count).map(|slot| {
            let (voltage, current) = slot_registers(presets, slot);
            (
                scaled(u32::from(raw(voltage)), presets.voltage.scale),
                scaled(u32::from(raw(current)), presets.current.scale),
            )
        })
    });
    let protection = file.protection.as_ref();
    let tripped = protection.map(|protection| trips(protection, raw(protection.register)));
    let buzzer = file.buzzer.as_ref();
    let buzzer = buzzer.and_then(|buzzer| registers.get(&buzzer.register));
    let rows = file.info.iter().map(|row| raw(row.register).to_string());
    SupplyData {
        output_on: raw(file.output.register) != 0,
        voltage,
        current,
        power,
        values,
        presets: presets.collect(),
        trips: tripped.unwrap_or_default(),
        regulation: None,
        limits: profile.info.limits,
        totals: None,
        buzzer: buzzer.map(|&raw| raw != 0),
        protection_values: Vec::new(),
        device_values: rows.collect(),
        settings: Vec::new(),
    }
}

/// The writes of `field` at `value`, the high word first: `value` as an `f32`, refused when it
/// is not finite or is negative, clamped to the field's limit, scaled and rounded. A field the
/// profile lacks is refused.
pub(crate) fn encode(
    profile: &Profile,
    field: SupplyField,
    value: f64,
) -> Result<Vec<(u16, u16)>, SupplyError> {
    let file = &profile.file;
    let set = set_value(file, field);
    let set = set.ok_or_else(|| SupplyError(format!("{} has no {}", file.name, field.label())))?;
    let counts = counts(
        value,
        limit(profile, field),
        set.scale,
        set.words,
        field.key(),
    )?;
    Ok(words(set.register, set.words, counts))
}

/// The writes of preset `slot` at `voltage` and `current`: each refused and clamped as `encode`
/// does it, scaled and rounded into the one register of its slot. A slot the profile does not
/// have is refused.
pub(crate) fn encode_preset(
    profile: &Profile,
    slot: u8,
    voltage: f64,
    current: f64,
) -> Result<Vec<(u16, u16)>, SupplyError> {
    let presets = slots(profile, slot)?;
    let limits = profile.info.limits;
    let (voltage_scale, current_scale) = (presets.voltage.scale, presets.current.scale);
    let voltage = counts(voltage, limits.voltage, voltage_scale, 1, "preset_voltage")?;
    let current = counts(current, limits.current, current_scale, 1, "preset_current")?;
    let (voltage_register, current_register) = slot_registers(presets, usize::from(slot));
    Ok(vec![
        (voltage_register, voltage as u16),
        (current_register, current as u16),
    ])
}

/// `counts` in `words` registers from `register`, the high word first.
pub(super) fn words(register: u16, words: u8, counts: u32) -> Vec<(u16, u16)> {
    match words {
        2 => vec![
            (register, (counts >> 16) as u16),
            (register + 1, counts as u16),
        ],
        _ => vec![(register, counts as u16)],
    }
}

/// The preset table, if it has `slot`.
fn slots(profile: &Profile, slot: u8) -> Result<&Presets, SupplyError> {
    let file = &profile.file;
    let presets = file.presets.as_ref();
    let presets = presets.filter(|presets| usize::from(slot) < presets.count);
    presets.ok_or_else(|| {
        let number = u32::from(slot) + 1;
        SupplyError(format!("{} has no preset M{number}", file.name))
    })
}

/// The set value of `field`; `None` for a protection value the profile lacks.
fn set_value(file: &ProfileFile, field: SupplyField) -> Option<&SetValue> {
    let set = &file.set;
    match field {
        SupplyField::Voltage => Some(&set.voltage),
        SupplyField::Current => Some(&set.current),
        SupplyField::Ovp => set.ovp.as_ref(),
        SupplyField::Ocp => set.ocp.as_ref(),
        SupplyField::Opp => set.opp.as_ref(),
    }
}

/// The most the engine writes into `field`: the limit of its quantity.
fn limit(profile: &Profile, field: SupplyField) -> f64 {
    profile.info.field_spec(field, profile.info.limits).max
}

/// `value` in counts of `scale`, in `f32` as the hand-written drivers compute it: refused when it
/// is not finite or is negative (`-0` included), clamped to `limit`, scaled and rounded; refused
/// as well if the counts do not fit `words` registers, which the format's checks rule out.
pub(super) fn counts(
    value: f64,
    limit: f64,
    scale: u32,
    words: u8,
    field: &str,
) -> Result<u32, SupplyError> {
    let value = value as f32;
    let invalid = || {
        SupplyError(format!(
            "invalid {field} value {value}: expected a finite, non-negative number"
        ))
    };
    if !value.is_finite() || value.is_sign_negative() {
        return Err(invalid());
    }
    let counts = (value.min(limit as f32) * scale as f32).round();
    let most = if words == 2 {
        u32::MAX
    } else {
        u32::from(u16::MAX)
    };
    if counts > most as f32 {
        return Err(invalid());
    }
    Ok(counts as u32)
}

/// `counts` of `scale` as a value, in `f32` as the hand-written drivers compute it.
fn scaled(counts: u32, scale: u32) -> f64 {
    f64::from(counts as f32 / scale as f32)
}

/// The registers of preset `slot` (from 0): its voltage's, its current's.
fn slot_registers(presets: &Presets, slot: usize) -> (u16, u16) {
    let start = presets.base + slot as u16 * presets.stride;
    (
        start + presets.voltage.offset,
        start + presets.current.offset,
    )
}

/// The one read of preset `slot`: from the lower of its two registers to the higher.
fn slot_request(presets: &Presets, slot: usize) -> (u16, u16) {
    let (voltage, current) = slot_registers(presets, slot);
    (voltage.min(current), voltage.abs_diff(current) + 1)
}

/// The labels of the set bits of `raw`, and one `UNKNOWN` for any set bit beyond them.
fn trips(protection: &Protection, raw: u16) -> Vec<String> {
    let set = |bit: usize| (raw >> bit) & 1 == 1;
    let labels = protection.bits.iter().enumerate();
    let mut trips: Vec<String> = labels
        .filter(|&(bit, _)| set(bit))
        .map(|(_, label)| label.clone())
        .collect();
    if (protection.bits.len()..16).any(set) {
        trips.push("UNKNOWN".to_string());
    }
    trips
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::{ProfileSupply, decode, encode, requests};
    use crate::kinds::supply::profile::Profile;
    use crate::kinds::supply::profile::tests::{ACME_PS3005, ACME_PS6010};
    use crate::kinds::supply::{
        Depth, Limits, SupplyData, SupplyDriver, SupplyError, SupplyField, Write, Written,
    };
    use crate::protocol::modbus::{
        FakeModbusDevice, build_read_request, build_write_single_request,
    };

    const SLAVE: u8 = 7;
    const TIMEOUT: Duration = Duration::from_millis(300);

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;
    type Supply = ProfileSupply<FakeModbusDevice>;

    /// The made-up supply that uses every key of the format.
    fn full() -> &'static Profile {
        Profile::load("acme-ps6010", ACME_PS6010).unwrap()
    }

    /// The made-up supply with only what the format requires.
    fn bare() -> &'static Profile {
        Profile::load("acme-ps3005", ACME_PS3005).unwrap()
    }

    /// The registers of the full test profile, holding its demo values.
    pub(crate) const REGISTERS: &[(u16, u16)] = &[
        (0x0000, 6010),   // Model
        (0x0001, 112),    // Firmware
        (0x0100, 1),      // output on
        (0x0101, 0),      // no trip
        (0x0102, 0),      // buzzer off
        (0x0110, 0),      // measured voltage, high word
        (0x0111, 24_000), // measured voltage, low word: 24.000 V
        (0x0112, 1_250),  // measured current 1.250 A
        (0x0113, 0),      // measured power, high word
        (0x0114, 3_000),  // measured power, low word: 30.00 W
        (0x0120, 2_400),  // set voltage 24.00 V
        (0x0121, 2_000),  // set current 2.000 A
        (0x0122, 2_600),  // OVP 26.00 V
        (0x0123, 2_500),  // OCP 2.500 A
        (0x0124, 1_000),  // OPP 100.0 W
        (0x0200, 500),    // M1 5.00 V
        (0x0202, 1_000),  // M1 1.000 A
        (0x0204, 1_200),  // M2 12.00 V
        (0x0206, 2_000),  // M2 2.000 A
        (0x0208, 2_400),  // M3 24.00 V
        (0x020A, 2_000),  // M3 2.000 A
        (0x020C, 4_800),  // M4 48.00 V
        (0x020E, 1_000),  // M4 1.000 A
    ];

    /// The fast read of the full test profile: output, set voltage and current, the measured
    /// voltage, current and power, protection, OVP, OCP and OPP.
    const FAST: [(u16, u16); 10] = [
        (0x0100, 1),
        (0x0120, 1),
        (0x0121, 1),
        (0x0110, 2),
        (0x0112, 1),
        (0x0113, 2),
        (0x0101, 1),
        (0x0122, 1),
        (0x0123, 1),
        (0x0124, 1),
    ];

    /// The full read: the info rows, the buzzer, the four slots, then the fast read.
    fn full_reads() -> Vec<(u16, u16)> {
        let mut reads = vec![(0x0000, 1), (0x0001, 1), (0x0102, 1)];
        reads.extend((0..4).map(|n| (0x0200 + 4 * n, 3)));
        reads.extend(FAST);
        reads
    }

    fn read(address: u16, count: u16) -> Vec<u8> {
        build_read_request(SLAVE, address, count)
    }

    fn write(address: u16, value: u16) -> Vec<u8> {
        build_write_single_request(SLAVE, address, value)
    }

    fn reads(requests: &[(u16, u16)]) -> Vec<Vec<u8>> {
        requests
            .iter()
            .map(|&(address, count)| read(address, count))
            .collect()
    }

    /// What `log` holds since the last call, which empties it.
    fn taken(log: &Log) -> Vec<Vec<u8>> {
        std::mem::take(&mut *log.lock().unwrap())
    }

    /// `profile`'s supply over a fake with `registers`, after `connect`, and the log of its
    /// requests.
    fn over(profile: &'static Profile, registers: &[(u16, u16)]) -> (Supply, Log) {
        let device = FakeModbusDevice::new(SLAVE, registers);
        let log = Arc::clone(&device.log);
        let supply = ProfileSupply::connect(profile, device, SLAVE, TIMEOUT).unwrap();
        (supply, log)
    }

    /// The full test profile's supply over `REGISTERS`, connected, with an empty log.
    fn connected() -> (Supply, Log) {
        let (supply, log) = over(full(), REGISTERS);
        taken(&log);
        (supply, log)
    }

    fn device(supply: &mut Supply) -> &mut FakeModbusDevice {
        supply.client.transport_mut()
    }

    /// Has the fake behind `supply` refuse `registers` from now on.
    fn refuse(supply: &mut Supply, registers: &[u16]) {
        let device = device(supply);
        let fake = std::mem::replace(device, FakeModbusDevice::new(SLAVE, &[]));
        *device = fake.refusing(registers);
    }

    #[test]
    fn connect_sends_nothing_without_an_expected_identity() {
        let (_, log) = over(bare(), &[]);
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn connect_checks_the_identity_and_refuses_another() {
        let (_, log) = over(full(), &[(0x0000, 6010)]);
        assert_eq!(*log.lock().unwrap(), [read(0x0000, 1)]);

        let device = FakeModbusDevice::new(SLAVE, &[(0x0000, 6011)]);
        let log = Arc::clone(&device.log);
        let refused = ProfileSupply::connect(full(), device, SLAVE, TIMEOUT).err();
        assert_eq!(
            refused,
            Some(SupplyError(
                "PS6010: Model is 6011, the profile expects 6010".to_string()
            ))
        );
        // One request, the read of the identity; no write.
        assert_eq!(*log.lock().unwrap(), [read(0x0000, 1)]);
    }

    #[test]
    fn reads_follow_the_fixed_order() {
        let (mut supply, log) = over(full(), REGISTERS);
        assert_eq!(taken(&log), [read(0x0000, 1)]);

        supply.read(Depth::Full).unwrap();
        assert_eq!(taken(&log), reads(&full_reads()));
        supply.read(Depth::Fast).unwrap();
        assert_eq!(taken(&log), reads(&FAST));

        assert_eq!(requests(full(), Depth::Fast), FAST);
        assert_eq!(requests(full(), Depth::Full), full_reads());
    }

    #[test]
    fn a_full_read_decodes_every_register() {
        let (mut supply, _) = connected();
        let presets = [(5.0, 1.0), (12.0, 2.0), (24.0, 2.0), (48.0, 1.0)];
        let expected = SupplyData {
            output_on: true,
            voltage: 24.0,
            current: 1.25,
            power: 30.0,
            values: [24.0, 2.0, 26.0, 2.5, 100.0],
            presets: presets.to_vec(),
            trips: Vec::new(),
            regulation: None,
            limits: Limits {
                voltage: 60.0,
                current: 10.0,
                power: 600.0,
                ovp: None,
            },
            totals: None,
            buzzer: Some(false),
            protection_values: Vec::new(),
            device_values: vec!["6010".to_string(), "112".to_string()],
            settings: Vec::new(),
        };
        assert_eq!(supply.read(Depth::Full).unwrap(), expected);
        let registers = REGISTERS.iter().copied().collect();
        assert_eq!(decode(full(), &registers), expected);
    }

    #[test]
    fn a_fast_read_takes_the_rest_from_the_last_full_read() {
        let (mut supply, _) = connected();
        let before = supply.read(Depth::Full).unwrap();
        // M2 12.10 V, another model, the buzzer on.
        let changed = [(0x0204, 1_210), (0x0000, 6011), (0x0102, 1)];
        device(&mut supply).registers.extend(changed);

        let fast = supply.read(Depth::Fast).unwrap();
        assert_eq!(fast.presets, before.presets);
        assert_eq!(fast.device_values, before.device_values);
        assert_eq!(fast.buzzer, Some(false));

        let full = supply.read(Depth::Full).unwrap();
        let m2 = (f64::from(1_210_f32 / 100_f32), 2.0);
        assert_eq!(full.presets[1], m2);
        assert_eq!(full.device_values, ["6011", "112"]);
        assert_eq!(full.buzzer, Some(true));

        // Before the first full read, a fast read reads fully.
        let (mut fresh, log) = connected();
        fresh.read(Depth::Fast).unwrap();
        assert_eq!(taken(&log), reads(&full_reads()));
    }

    #[test]
    fn a_failed_read_keeps_the_cache() {
        let (mut supply, _) = connected();
        let before = supply.read(Depth::Full).unwrap();
        // M1 6.00 V, read before the refused current of M4.
        device(&mut supply).registers.insert(0x0200, 600);
        refuse(&mut supply, &[0x020E]);

        let error = supply.read(Depth::Full).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Modbus exception 0x02: illegal data address"
        );
        let after = supply.read(Depth::Fast).unwrap();
        assert_eq!(after.presets, before.presets);
        assert_eq!(after, before);
    }

    #[test]
    fn a_refused_buzzer_reads_as_not_available() {
        let device = FakeModbusDevice::new(SLAVE, REGISTERS).refusing(&[0x0102]);
        let log = Arc::clone(&device.log);
        let mut supply = ProfileSupply::connect(full(), device, SLAVE, TIMEOUT).unwrap();
        assert_eq!(taken(&log), [read(0x0000, 1)]);
        let data = supply.read(Depth::Full).unwrap();
        assert_eq!(data.buzzer, None);
        assert_eq!(data.presets.len(), 4);
        assert!(log.lock().unwrap().contains(&read(0x0102, 1)));
        // The read goes on past the refused buzzer: every request of a full read, in order, and
        // every value but the buzzer as the registers hold it.
        assert_eq!(taken(&log), reads(&full_reads()));
        let registers = REGISTERS.iter().copied().collect();
        let expected = SupplyData {
            buzzer: None,
            ..decode(full(), &registers)
        };
        assert_eq!(data, expected);
        assert_eq!(supply.read(Depth::Fast).unwrap().buzzer, None);

        // A buzzer that read before and is refused now is not available either.
        let (mut supply, _) = connected();
        assert_eq!(supply.read(Depth::Full).unwrap().buzzer, Some(false));
        refuse(&mut supply, &[0x0102]);
        assert_eq!(supply.read(Depth::Full).unwrap().buzzer, None);
        assert_eq!(supply.read(Depth::Fast).unwrap().buzzer, None);
    }

    #[test]
    fn two_words_are_read_together_high_first() {
        let (mut supply, log) = connected();
        // 0x0001_86A0 is 100000: 100.000 V.
        let voltage = [(0x0110, 0x0001), (0x0111, 0x86A0)];
        device(&mut supply).registers.extend(voltage);
        let data = supply.read(Depth::Full).unwrap();
        assert_eq!(data.voltage, f64::from(100_000_f32 / 1_000_f32));
        assert!(taken(&log).contains(&read(0x0110, 2)));

        // A set value is one register, one write: OPP clamped to the power limit, 600 W, 6000.
        let written = supply.write(Write::Set(SupplyField::Opp, 6553.6)).unwrap();
        assert_eq!(written, Written::Value(600.0));
        assert_eq!(taken(&log), [write(0x0124, 6_000)]);
    }

    #[test]
    fn values_are_clamped_refused_and_reported() {
        let (mut supply, log) = connected();
        let written = supply
            .write(Write::Set(SupplyField::Voltage, 75.0))
            .unwrap();
        assert_eq!(written, Written::Value(60.0));
        assert_eq!(taken(&log), [write(0x0120, 6_000)]);
        // Below the limit, the value as the f32 it was written from.
        let written = supply
            .write(Write::Set(SupplyField::Voltage, 12.1))
            .unwrap();
        assert_eq!(written, Written::Value(f64::from(12.1_f32)));
        assert_eq!(taken(&log), [write(0x0120, 1_210)]);

        for (value, shown) in [(-0.1, "-0.1"), (f64::NAN, "NaN"), (-0.0, "-0")] {
            let error = supply
                .write(Write::Set(SupplyField::Current, value))
                .unwrap_err();
            let text =
                format!("invalid current value {shown}: expected a finite, non-negative number");
            assert_eq!(error, SupplyError(text));
        }
        assert!(taken(&log).is_empty());

        let (mut supply, log) = over(bare(), &[]);
        let error = supply.write(Write::Set(SupplyField::Opp, 1.0)).unwrap_err();
        assert_eq!(error, SupplyError("PS3005 has no OPP".to_string()));
        assert!(encode(bare(), SupplyField::Ovp, 1.0).is_err());
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn store_and_recall_use_their_slot() {
        let (mut supply, log) = connected();
        let store = Write::Store {
            slot: 1,
            voltage: 12.0,
            current: 2.0,
        };
        assert_eq!(supply.write(store).unwrap(), Written::Done);
        assert_eq!(taken(&log), [write(0x0204, 1_200), write(0x0206, 2_000)]);
        // Clamped to the limits.
        let store = Write::Store {
            slot: 0,
            voltage: 75.0,
            current: 12.0,
        };
        assert_eq!(supply.write(store).unwrap(), Written::Done);
        assert_eq!(taken(&log), [write(0x0200, 6_000), write(0x0202, 10_000)]);

        // M3 holds the present current, 2.000 A: the voltage first.
        let written = supply.write(Write::Recall(2)).unwrap();
        let preset = Written::Preset {
            voltage: 24.0,
            current: 2.0,
        };
        assert_eq!(written, preset);
        let recall = [
            read(0x0208, 3),
            read(0x0121, 1),
            write(0x0120, 2_400),
            write(0x0121, 2_000),
        ];
        assert_eq!(taken(&log), recall);

        // A value a slot does not take, and a slot the profile does not have: nothing is sent.
        let refused = [
            (
                Write::Store {
                    slot: 0,
                    voltage: -1.0,
                    current: 1.0,
                },
                "invalid preset_voltage value -1: expected a finite, non-negative number",
            ),
            (
                Write::Store {
                    slot: 0,
                    voltage: 1.0,
                    current: f64::NAN,
                },
                "invalid preset_current value NaN: expected a finite, non-negative number",
            ),
            (
                Write::Store {
                    slot: 4,
                    voltage: 1.0,
                    current: 1.0,
                },
                "PS6010 has no preset M5",
            ),
            (Write::Recall(4), "PS6010 has no preset M5"),
        ];
        for (write, text) in refused {
            let error = supply.write(write).unwrap_err();
            assert_eq!(error, SupplyError(text.to_string()), "{write:?}");
        }
        assert!(taken(&log).is_empty());
    }

    /// A recall that lowers the current writes it first, so that the new voltage never comes out
    /// under the old, higher limit; one that raises or keeps it writes the voltage first.
    #[test]
    fn a_recall_writes_the_current_first_when_it_lowers_it() {
        let (mut supply, log) = connected();
        // The present current setpoint: 2.000 A. M1 5.00 V / 1.000 A lowers it.
        supply.write(Write::Recall(0)).unwrap();
        let recall = [
            read(0x0200, 3),
            read(0x0121, 1),
            write(0x0121, 1_000),
            write(0x0120, 500),
        ];
        assert_eq!(taken(&log), recall);
        // Now 1.000 A: M2 12.00 V / 2.000 A raises it.
        supply.write(Write::Recall(1)).unwrap();
        let recall = [
            read(0x0204, 3),
            read(0x0121, 1),
            write(0x0120, 1_200),
            write(0x0121, 2_000),
        ];
        assert_eq!(taken(&log), recall);
        // The output is never written.
        assert_eq!(device(&mut supply).registers.get(&0x0100), Some(&1));
    }

    #[test]
    fn a_recall_whose_second_write_fails_says_which_was_written() {
        let (mut supply, log) = connected();
        refuse(&mut supply, &[0x0120]);
        // M1 lowers the current: the current goes out, the voltage is refused.
        let error = supply.write(Write::Recall(0)).unwrap_err();
        let text = "Preset M1: current limit 1.000 A written, voltage setpoint not: Modbus \
                    exception 0x02: illegal data address";
        assert_eq!(error, SupplyError(text.to_string()));
        let recall = [
            read(0x0200, 3),
            read(0x0121, 1),
            write(0x0121, 1_000),
            write(0x0120, 500),
        ];
        assert_eq!(taken(&log), recall);

        // Now 1.000 A: M2 raises it, so the voltage goes first. A first write that fails leaves
        // the second unsent, and its error as it is.
        let error = supply.write(Write::Recall(1)).unwrap_err();
        let text = "Modbus exception 0x02: illegal data address";
        assert_eq!(error, SupplyError(text.to_string()));
        assert_eq!(
            taken(&log),
            [read(0x0204, 3), read(0x0121, 1), write(0x0120, 1_200)]
        );
    }

    #[test]
    fn the_buzzer_and_the_output_write_one_or_zero() {
        let (mut supply, log) = connected();
        for on_off in [
            Write::Output(true),
            Write::Output(false),
            Write::Buzzer(true),
            Write::Buzzer(false),
        ] {
            assert_eq!(supply.write(on_off).unwrap(), Written::Done);
        }
        let writes = [
            write(0x0100, 1),
            write(0x0100, 0),
            write(0x0102, 1),
            write(0x0102, 0),
        ];
        assert_eq!(taken(&log), writes);

        let (mut supply, log) = over(bare(), &[]);
        let error = supply.write(Write::Buzzer(true)).unwrap_err();
        assert_eq!(error, SupplyError("PS3005 has no buzzer".to_string()));
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn trips_name_their_bits_and_one_unknown() {
        let trips = |raw: u16| decode(full(), &BTreeMap::from([(0x0101, raw)])).trips;
        assert_eq!(trips(0b1001_0101), ["OVP", "OTP", "UNKNOWN"]);
        assert!(trips(0).is_empty());
        assert_eq!(trips(0b010), ["OCP"]);
        assert_eq!(trips(0x8000), ["UNKNOWN"]);
    }

    #[test]
    fn a_bare_profile_reads_what_it_has() {
        let registers = [
            (0x0008, 1_200), // set voltage 12.00 V
            (0x0009, 1_000), // set current 1.000 A
            (0x0010, 1_199), // measured voltage 11.99 V
            (0x0011, 250),   // measured current 0.250 A
            (0x0012, 1),     // output on
        ];
        let (mut supply, log) = over(bare(), &registers);
        let data = supply.read(Depth::Full).unwrap();
        let five = [
            (0x0012, 1),
            (0x0008, 1),
            (0x0009, 1),
            (0x0010, 1),
            (0x0011, 1),
        ];
        assert_eq!(*log.lock().unwrap(), reads(&five));

        let voltage = f64::from(1_199_f32 / 100_f32);
        let current = f64::from(250_f32 / 1_000_f32);
        let expected = SupplyData {
            output_on: true,
            voltage,
            current,
            power: voltage * current,
            values: [12.0, 1.0, 0.0, 0.0, 0.0],
            presets: Vec::new(),
            trips: Vec::new(),
            regulation: None,
            limits: Limits {
                voltage: 30.0,
                current: 5.0,
                power: 150.0,
                ovp: None,
            },
            totals: None,
            buzzer: None,
            protection_values: Vec::new(),
            device_values: Vec::new(),
            settings: Vec::new(),
        };
        assert_eq!(data, expected);
    }

    #[test]
    fn info_rows_show_their_register_as_a_number() {
        let registers = BTreeMap::from([(0x0000, 6010), (0x0001, 65_535)]);
        assert_eq!(decode(full(), &registers).device_values, ["6010", "65535"]);
    }
}
