//! The IPS3608 behind the supply contract: its `INFO`, `connect`, the
//! contract on `FnirsiIps3608` itself, and the one conversion of its
//! snapshot into `SupplyData`.

use std::io;
use std::time::Duration;

use crate::devices::fnirsi::driver::{CURRENT_LIMIT, DeviceError, FnirsiIps3608, VOLTAGE_LIMIT};
use crate::devices::fnirsi::model::{FnirsiSnapshot, MemoryPreset, PRESET_COUNT, RegulationMode};
use crate::kinds::supply::{
    ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, Regulation,
    SupplyData, SupplyDriver, SupplyError, SupplyField, SupplyInfo, Totals, Write, Written,
    recall_cut_short, recall_order,
};

const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
    FieldFormat {
        resolution,
        step,
        decimals,
    }
}

const fn row(label: &'static str) -> InfoRow {
    InfoRow { label, cut: false }
}

pub const INFO: SupplyInfo = SupplyInfo {
    limits: Limits {
        voltage: VOLTAGE_LIMIT as f64,
        current: CURRENT_LIMIT as f64,
        power: (VOLTAGE_LIMIT * CURRENT_LIMIT) as f64,
        ovp: None,
    },
    limits_reported: true,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.1, 1.0, 1),
    ],
    missing: &[],
    readout_decimals: [3, 3, 3],
    slots: PRESET_COUNT,
    has_regulation: true,
    has_totals: true,
    has_buzzer: false,
    has_trips: true,
    protection_rows: &["OTP", "LVP"],
    device_rows: &[
        InfoRow {
            label: "Model",
            cut: true,
        },
        row("Limits"),
        row("Internal rail"),
        row("Temperature"),
        row("Brightness"),
        row("Volume"),
        row("Metering"),
    ],
    settings: &[],
    connection: &[
        Param {
            key: "port",
            label: "Port",
            kind: ParamKind::Port,
            beside: false,
        },
        Param {
            key: "timeout_ms",
            label: "Timeout",
            kind: ParamKind::Number {
                default: 1_000,
                min: 200,
                max: 5_000,
                speed: 10.0,
                suffix: " ms",
            },
            beside: false,
        },
    ],
    // The Artery AT32 CDC bridge in the IPS3608 (shared with the DPS-150).
    usb_ids: Some((0x2E3C, 0x5740)),
    connection_hint: Some("Disconnect hands control back to the front panel."),
    note: None,
};

impl From<DeviceError> for SupplyError {
    fn from(error: DeviceError) -> Self {
        Self(error.to_string())
    }
}

/// Opens the serial port and the PC session, as `FnirsiIps3608::connect` does.
pub fn connect(values: &ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> {
    let timeout = values
        .number("timeout_ms")
        .ok_or_else(|| SupplyError("no value for timeout_ms".to_string()))?;
    let device = FnirsiIps3608::connect(values.port.clone(), Duration::from_millis(timeout))?;
    Ok(Box::new(device))
}

/// The state dump holds everything: both depths read it.
impl<P: io::Read + io::Write + Send> SupplyDriver for FnirsiIps3608<P> {
    fn read(&mut self, _depth: Depth) -> Result<SupplyData, SupplyError> {
        Ok(supply_data(&self.read_snapshot()?))
    }

    fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
        Ok(match write {
            Write::Output(on) => {
                self.set_output_enabled(on)?;
                Written::Done
            }
            Write::Set(field, value) => {
                let value = value as f32;
                let written = match field {
                    SupplyField::Voltage => self.set_voltage_setpoint(value)?,
                    SupplyField::Current => self.set_current_setpoint(value)?,
                    SupplyField::Ovp => self.set_ovp(value)?,
                    SupplyField::Ocp => self.set_ocp(value)?,
                    SupplyField::Opp => self.set_opp(value)?,
                };
                Written::Value(f64::from(written))
            }
            Write::Store {
                slot,
                voltage,
                current,
            } => {
                let preset = MemoryPreset {
                    voltage: voltage as f32,
                    current: current as f32,
                };
                self.set_preset(slot, &preset)?;
                Written::Done
            }
            Write::Recall(slot) => {
                // The presets and the present current setpoint come from a state dump; that
                // decides which of the two goes out first (`recall_order`).
                let snapshot = self.read_snapshot()?;
                let preset = snapshot.presets[usize::from(slot)];
                let present = f64::from(snapshot.current_setpoint);
                let [first, second] = recall_order(f64::from(preset.current), present);
                let set = |device: &mut Self, field| match field {
                    SupplyField::Voltage => device.set_voltage_setpoint(preset.voltage),
                    _ => device.set_current_setpoint(preset.current),
                };
                let written = set(self, first)?;
                set(self, second).map_err(|error| {
                    recall_cut_short(slot, first, f64::from(written), &error.into())
                })?;
                Written::Preset {
                    voltage: f64::from(preset.voltage),
                    current: f64::from(preset.current),
                }
            }
            Write::Buzzer(_) => {
                return Err(SupplyError(
                    "The IPS3608 has no buzzer the driver can switch".to_string(),
                ));
            }
            Write::Setting { .. } => {
                return Err(SupplyError(
                    "The IPS3608 has no setting the driver can change".to_string(),
                ));
            }
        })
    }
}

/// What the supply reports, but never more than the driver writes, so that a
/// value shown as sent is the value written; a report of zero or not a number
/// counts as none. `reported` is the snapshot's (`max_voltage`, `max_current`).
pub(crate) fn limits(reported: Option<(f32, f32)>) -> Limits {
    let limit = |reported: Option<f32>, driver: f64| match reported {
        Some(value) if value.is_finite() && value > 0.0 => f64::from(value).min(driver),
        _ => driver,
    };
    Limits {
        voltage: limit(reported.map(|(voltage, _)| voltage), INFO.limits.voltage),
        current: limit(reported.map(|(_, current)| current), INFO.limits.current),
        power: INFO.limits.power,
        ovp: None,
    }
}

/// The snapshot in the shape of the supply kind.
pub(crate) fn supply_data(snapshot: &FnirsiSnapshot) -> SupplyData {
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
    let on_off = |on: bool| if on { "ON" } else { "OFF" }.to_string();
    SupplyData {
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
        limits: limits(Some((snapshot.max_voltage, snapshot.max_current))),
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
                "{} V / {} A",
                plain(snapshot.max_voltage),
                plain(snapshot.max_current)
            ),
            format!("{:.2} V", snapshot.input_voltage),
            format!("{:.1} \u{00B0}C", snapshot.temperature),
            snapshot.brightness.to_string(),
            snapshot.volume.to_string(),
            on_off(snapshot.metering_enabled),
        ],
        settings: Vec::new(),
    }
}

/// `value` with at most two decimals and no trailing zeros, as the page's header writes the
/// limits: `36`, `8.2`.
fn plain(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use crate::devices::fnirsi::fake::{device_frame, fake_device};
    use crate::devices::fnirsi::model::{MemoryPreset, sample_dump_bytes};

    /// The frames of `ips3608_frames_are_pinned`, as today's driver sends them
    /// (pasted from its first run, checked against the registers of `driver.rs`
    /// and the codec of `src/protocol/fnirsi.rs`).
    pub(super) const IPS3608_FRAMES: &[u8] = &[
        // Connect: open the session, read the model, then the snapshot
        0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02, // open session
        0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF, // read model
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // SetVoltage(5.1), then the snapshot
        0xF1, 0xB1, 0xC1, 0x04, 0x33, 0x33, 0xA3, 0x40, 0x0E, // write voltage setpoint 5.1
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // RecallPreset(M3): the snapshot, set V and I, then the snapshot
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x10, 0x41, 0x16, // write voltage setpoint 9.0
        0xF1, 0xB1, 0xC2, 0x04, 0x00, 0x00, 0x00, 0x40, 0x06, // write current setpoint 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // SavePreset(M4, 12.0 V / 2.0 A), then the snapshot
        0xF1, 0xB1, 0xCB, 0x04, 0x00, 0x00, 0x40, 0x41, 0x50, // write M4 voltage 12.0
        0xF1, 0xB1, 0xCC, 0x04, 0x00, 0x00, 0x00, 0x40, 0x10, // write M4 current 2.0
        0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
        // Disconnect: dropping the driver closes the session
        0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01, // close session
    ];

    /// What the fake IPS3608 answers, in order: the model for `open_session`,
    /// then five state dumps, one per `read_snapshot` of the pinned sequence.
    /// The captured dump holds 5.0 V / 1.0 A in every slot; M3 here holds
    /// 9.0 V / 2.0 A, so the recall shows which slot it read.
    pub(super) fn replies() -> Vec<u8> {
        let mut dump = sample_dump_bytes();
        // M3 at 28 + 2 * 8 (`DUMP_PRESETS` in model.rs): voltage, then current.
        dump[44..48].copy_from_slice(&9.0_f32.to_le_bytes());
        dump[48..52].copy_from_slice(&2.0_f32.to_le_bytes());
        let mut replies = device_frame(0xDE, b"IPS3608");
        for _ in 0..5 {
            replies.extend(device_frame(0xFF, &dump));
        }
        replies
    }

    /// The driver calls of the IPS3608's own worker (its `runtime.rs` until the
    /// shared supply worker), in its order: Connect (`FnirsiIps3608::connect`
    /// opens the session, then one snapshot), SetVoltage with the read-back of
    /// `with_device`, RecallPreset (the preset comes from a snapshot) and
    /// SavePreset, each with its read-back, then Disconnect, which drops the
    /// driver and so closes the session.
    #[test]
    fn ips3608_frames_are_pinned() {
        let (mut device, written) = fake_device(replies());

        device.open_session().unwrap();
        device.read_snapshot().unwrap();
        device.set_voltage_setpoint(5.1).unwrap();
        device.read_snapshot().unwrap();
        let recalled = device.read_snapshot().unwrap().presets[2];
        device.set_voltage_setpoint(recalled.voltage).unwrap();
        device.set_current_setpoint(recalled.current).unwrap();
        device.read_snapshot().unwrap();
        let store = MemoryPreset {
            voltage: 12.0,
            current: 2.0,
        };
        device.set_preset(3, &store).unwrap();
        device.read_snapshot().unwrap();
        drop(device);

        println!("{:02X?}", *written.lock());
        assert_eq!(*written.lock(), IPS3608_FRAMES);
    }
}

#[cfg(test)]
mod contract {
    use std::sync::{Arc, Mutex};

    use super::tests::{IPS3608_FRAMES, replies};
    use super::{INFO, supply_data};
    use crate::core::settings::AppSettings;
    use crate::devices::fnirsi::demo;
    use crate::devices::fnirsi::fake::fake_device;
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, until_data,
    };
    use crate::kinds::supply::{
        ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, Regulation,
        SupplyDriver, SupplyError, SupplyField, Totals, Write, Written,
    };
    use crate::ui::console::supply::side;
    use crate::ui::console::testing::{Bench, IPS};

    /// The sequence of `ips3608_frames_are_pinned`, as the contract's reads
    /// and writes after `connect` opened the session; dropping the driver
    /// closes it.
    #[test]
    fn the_ips3608_contract_sends_the_pinned_frames() {
        let (mut device, written) = fake_device(replies());
        device.open_session().unwrap();
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);

        supply.read(Depth::Full).unwrap();
        supply.write(Write::Set(SupplyField::Voltage, 5.1)).unwrap();
        supply.read(Depth::Fast).unwrap();
        let recalled = supply.write(Write::Recall(2)).unwrap();
        supply.read(Depth::Full).unwrap();
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        supply.write(store).unwrap();
        supply.read(Depth::Full).unwrap();
        drop(supply);

        assert_eq!(*written.lock(), IPS3608_FRAMES);
        // The preset of M3 in `replies()`.
        let preset = Written::Preset {
            voltage: 9.0,
            current: 2.0,
        };
        assert_eq!(recalled, preset);
    }

    /// The same sequence through the one supply worker: Connect, then each write right after
    /// the last event of the command before it, so no poll falls between them; dropping the
    /// handle stops the worker, which drops the driver and so closes the session.
    #[test]
    fn the_ips3608_sends_the_pinned_frames_through_the_worker() {
        let (device, written) = fake_device(replies());
        let device = Mutex::new(Some(device));
        let connector: Connector = Box::new(move |_: &ConnectionValues| {
            let mut device = device.lock().unwrap().take().expect("one connect");
            // What `FnirsiIps3608::connect` does after opening the port.
            device.open_session()?;
            Ok(Box::new(device) as Box<dyn SupplyDriver>)
        });
        let handle = SupplyHandle::spawn("IPS3608", &INFO, connector, Arc::new(|| {}));

        handle.send(SupplyCommand::Connect(INFO.defaults()));
        let connected = until_data(&handle);
        assert_eq!(connected.len(), 3, "{connected:?}");
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        let mut notices = Vec::new();
        for write in [
            Write::Set(SupplyField::Voltage, 5.1),
            Write::Recall(2),
            store,
        ] {
            handle.send(SupplyCommand::Write(write));
            notices.extend(until_data(&handle));
        }
        drop(handle);

        assert_eq!(*written.lock(), IPS3608_FRAMES);
        let notice = |text: &str| SupplyEvent::Notice(text.to_string());
        let notices: Vec<_> = notices
            .into_iter()
            .filter(|event| matches!(event, SupplyEvent::Notice(_)))
            .collect();
        assert_eq!(
            notices,
            [
                notice("Voltage setpoint applied: 5.10 V"),
                // M3 of `replies()`.
                notice("Preset M3 recalled: 9.00 V / 2.000 A"),
                notice("Preset M4 saved: 12.00 V / 2.000 A"),
            ]
        );
    }

    /// A recall that lowers the current writes it first, so that the new voltage never comes out
    /// under the old, higher limit; a second write that fails says which one went out.
    #[test]
    fn a_recall_writes_the_current_first_when_it_lowers_it() {
        use crate::devices::fnirsi::fake::device_frame;
        use crate::devices::fnirsi::model::sample_dump_bytes;

        // The present current setpoint at byte 8 of the dump, M3 at byte 44: voltage, current.
        let dump = |present: f32, current: f32| {
            let mut dump = sample_dump_bytes();
            dump[8..12].copy_from_slice(&present.to_le_bytes());
            dump[44..48].copy_from_slice(&9.0_f32.to_le_bytes());
            dump[48..52].copy_from_slice(&current.to_le_bytes());
            device_frame(0xFF, &dump)
        };
        let read_dump = [0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00];
        let voltage = [0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x10, 0x41, 0x16]; // 9.0 V
        let current = [0xF1, 0xB1, 0xC2, 0x04, 0x00, 0x00, 0x00, 0x40, 0x06]; // 2.0 A
        for (present, first, second) in [(3.0, &current, &voltage), (1.0, &voltage, &current)] {
            let (device, written) = fake_device(dump(present, 2.0));
            let mut supply: Box<dyn SupplyDriver> = Box::new(device);
            let recalled = supply.write(Write::Recall(2)).unwrap();
            let preset = Written::Preset {
                voltage: 9.0,
                current: 2.0,
            };
            assert_eq!(recalled, preset, "{present} A before");
            let bytes = written.lock().clone();
            assert_eq!(
                bytes,
                [&read_dump[..], first, second].concat(),
                "{present} A before"
            );
        }

        // A current the driver refuses, after the voltage went out.
        let (device, written) = fake_device(dump(1.0, f32::NAN));
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);
        let error = supply.write(Write::Recall(2)).unwrap_err();
        let text = "Preset M3: voltage setpoint 9.00 V written, current limit not: invalid current \
                    value NaN: expected a finite, non-negative number";
        assert_eq!(error.to_string(), text);
        let bytes = written.lock().clone();
        assert_eq!(bytes, [&read_dump[..], &voltage].concat());
    }

    /// The writes the sequence of `ips3608_frames_are_pinned` leaves out: the output on and off,
    /// then current, OVP and OCP, once through the contract and once through the driver's own
    /// methods, each over a port of its own. Writes are not acknowledged, so neither port has
    /// anything to answer.
    #[test]
    fn the_ips3608_contract_writes_what_the_driver_methods_write() {
        let (device, contract_bytes) = fake_device(Vec::new());
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);
        for write in [
            Write::Output(true),
            Write::Output(false),
            Write::Set(SupplyField::Current, 1.234),
            Write::Set(SupplyField::Ovp, 14.5),
            Write::Set(SupplyField::Ocp, 2.75),
        ] {
            supply.write(write).unwrap();
        }

        let (mut device, driver_bytes) = fake_device(Vec::new());
        device.set_output_enabled(true).unwrap();
        device.set_output_enabled(false).unwrap();
        device.set_current_setpoint(1.234).unwrap();
        device.set_ovp(14.5).unwrap();
        device.set_ocp(2.75).unwrap();

        // Taken before either driver drops and so closes its session, and copied, so that a
        // failed assert holds no lock the drop of a driver needs.
        let bytes = contract_bytes.lock().clone();
        let driver = driver_bytes.lock().clone();
        assert_eq!(bytes, driver);
        // Five write frames (0xF1 0xB1, register, length, data, checksum), so that two empty
        // streams cannot pass.
        let mut registers = Vec::new();
        let mut rest = bytes.as_slice();
        while let &[0xF1, 0xB1, register, length, ..] = rest {
            registers.push(register);
            rest = rest.get(5 + usize::from(length)..).expect("a whole frame");
        }
        assert!(rest.is_empty(), "not a write frame: {rest:02X?}");
        assert_eq!(registers, [0xDB, 0xDB, 0xC2, 0xD1, 0xD2]);
    }

    #[test]
    fn the_ips3608_reads_what_the_page_got_before() {
        let snapshot = demo::snapshot();
        let data = supply_data(&snapshot);

        // What the page read of the snapshot before (`SupplyData::from_fnirsi`).
        assert!(data.output_on && data.trips.is_empty());
        let readings = (data.voltage, data.current, data.power);
        let f = f64::from;
        assert_eq!(readings, (f(4.862_f32), f(1.2_f32), f(5.834_f32)));
        assert_eq!(data.values, [5.0_f32, 1.2, 6.0, 1.5, 50.0].map(f64::from));
        // The six presets of `demo::snapshot()`, as the f32 the driver reads.
        let presets = [
            (3.3_f32, 0.5_f32),
            (5.0, 1.2),
            (9.0, 2.0),
            (12.0, 1.0),
            (19.5, 3.25),
            (24.0, 0.5),
        ];
        assert_eq!(data.presets, presets.map(|(v, i)| (f(v), f(i))));
        assert_eq!(data.regulation, Some(Regulation::Cc));
        assert_eq!(data.limits, super::limits(Some((36.0, 8.0))));
        let totals = Totals {
            energy_wh: f64::from(2.1045_f32),
            charge_ah: f64::from(0.4213_f32),
        };
        assert_eq!(data.totals, Some(totals));
        assert_eq!(data.buzzer, None);

        // The rows of the page, drawn from the data the demo keeps.
        let bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(IPS).data.as_ref(), Some(&data));
        let (labels, values): (Vec<_>, Vec<_>) =
            side::protection_rows(bench.inst(IPS)).into_iter().unzip();
        assert_eq!(INFO.protection_rows, labels);
        assert_eq!(data.protection_values, values);
        let rows = side::device_rows(bench.inst(IPS));
        let labels: Vec<_> = rows.iter().map(|row| (row.label, row.cut)).collect();
        let info: Vec<_> = INFO
            .device_rows
            .iter()
            .map(|row| (row.label, row.cut))
            .collect();
        assert_eq!(info, labels);
        let values: Vec<_> = rows.into_iter().map(|row| row.value).collect();
        assert_eq!(data.device_values, values);
    }

    #[test]
    fn the_limits_are_what_the_supply_reports_but_never_more_than_the_driver_writes() {
        let driver = super::limits(None);
        assert_eq!(driver, INFO.limits);
        assert_eq!(driver.voltage, 36.0);
        assert_eq!(driver.current, f64::from(8.2_f32));
        assert_eq!(driver.power, f64::from(36.0_f32 * 8.2_f32));
        assert_eq!(super::limits(Some((36.0, 8.0))).current, 8.0);
        assert_eq!(super::limits(Some((60.0, 15.0))), driver);
        // A report of zero or not a number counts as none.
        assert_eq!(super::limits(Some((0.0, f32::NAN))), driver);
    }

    #[test]
    fn the_clamped_value_is_the_one_reported() {
        let (device, written) = fake_device(Vec::new());
        let mut supply: Box<dyn SupplyDriver> = Box::new(device);
        let amps = f64::from(8.2_f32);
        let watts = f64::from(36.0_f32 * 8.2_f32);
        for (field, asked, reported) in [
            (SupplyField::Voltage, 5.1, f64::from(5.1_f32)),
            (SupplyField::Voltage, 40.0, 36.0),
            (SupplyField::Current, 9.0, amps),
            (SupplyField::Ovp, 37.0, 36.0),
            (SupplyField::Ocp, 9.0, amps),
            (SupplyField::Opp, 400.0, watts),
        ] {
            let write = supply.write(Write::Set(field, asked)).unwrap();
            assert_eq!(write, Written::Value(reported), "{field:?} {asked}");
        }
        // The IPS3608 has no buzzer the driver can switch: an error, and nothing is sent. Each
        // count is copied out of the lock before an assert, so that a failure poisons no lock the
        // drop of the driver needs.
        let sent = written.lock().len();
        assert!(supply.write(Write::Buzzer(false)).is_err());
        let after = written.lock().len();
        assert_eq!(after, sent);
        // Nor a setting the driver can change: the same.
        let setting = Write::Setting {
            index: 0,
            value: 1.0,
        };
        let error = supply.write(setting).unwrap_err();
        let text = "The IPS3608 has no setting the driver can change";
        assert_eq!(error, SupplyError(text.to_string()));
        let after = written.lock().len();
        assert_eq!(after, sent);
    }

    #[test]
    fn the_info_holds_todays_values() {
        let limits = Limits {
            voltage: 36.0,
            current: f64::from(8.2_f32),
            power: f64::from(36.0_f32 * 8.2_f32),
            ovp: None,
        };
        assert_eq!(INFO.limits, limits);
        let format = |resolution, step, decimals| FieldFormat {
            resolution,
            step,
            decimals,
        };
        assert_eq!(
            INFO.fields,
            [
                format(0.01, 0.1, 2),
                format(0.001, 0.01, 3),
                format(0.01, 0.1, 2),
                format(0.001, 0.01, 3),
                format(0.1, 1.0, 1),
            ]
        );
        assert_eq!(INFO.readout_decimals, [3, 3, 3]);
        assert_eq!(INFO.slots, 6);
        let flags = (INFO.limits_reported, INFO.has_regulation, INFO.has_totals);
        assert_eq!((flags, INFO.has_buzzer), ((true, true, true), false));
        assert_eq!(INFO.protection_rows, ["OTP", "LVP"]);
        let row = |label, cut| InfoRow { label, cut };
        assert_eq!(
            INFO.device_rows,
            [
                row("Model", true),
                row("Limits", false),
                row("Internal rail", false),
                row("Temperature", false),
                row("Brightness", false),
                row("Volume", false),
                row("Metering", false),
            ]
        );
        let timeout = ParamKind::Number {
            default: 1_000,
            min: 200,
            max: 5_000,
            speed: 10.0,
            suffix: " ms",
        };
        let param = |key, label, kind| Param {
            key,
            label,
            kind,
            beside: false,
        };
        assert_eq!(
            INFO.connection,
            [
                param("port", "Port", ParamKind::Port),
                param("timeout_ms", "Timeout", timeout),
            ]
        );
        assert!(INFO.has_port());
        assert_eq!(INFO.usb_ids, Some((0x2E3C, 0x5740)));
        assert_eq!(
            INFO.connection_hint,
            Some("Disconnect hands control back to the front panel.")
        );
        assert_eq!(INFO.note, None);
        // The defaults are those of today's settings.
        let settings = AppSettings::default();
        let defaults = INFO.defaults();
        assert_eq!(defaults.port, settings.fnirsi_port);
        assert_eq!(
            defaults.number("timeout_ms"),
            Some(settings.fnirsi_timeout_ms)
        );
    }
}
