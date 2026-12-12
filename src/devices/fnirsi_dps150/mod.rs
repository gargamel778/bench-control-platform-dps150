//! The FNIRSI DPS-150: its register map and state dump (`model.rs`), its driver on the serial
//! port (`driver.rs`), the supply contract on that driver (`supply.rs`) and its demo
//! (`demo.rs`). The steps it was added by are way 2 of `docs/contributing/adding-a-device.md`.

pub mod demo;
pub mod driver;
pub mod model;
pub mod supply;

pub use supply::{INFO, connect};

use super::{DeviceEntry, Kind, Source, Status, SupplyEntry};

/// The FNIRSI DPS-150 in the device list. Nobody has confirmed it on the instrument, so it starts
/// in readings only. Its author raises `revision` when the driver's writes change.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "fnirsi-dps150",
    name: "DPS-150",
    maker: "FNIRSI",
    kind: Kind::Supply(SupplyEntry {
        info: &INFO,
        source: Source::Driver {
            connect,
            demo: demo::demo,
            revision: 1,
        },
    }),
    transport: "USB CDC serial, FNIRSI binary protocol",
    status: Status::Experimental,
    legacy: None,
};

/// A DPS-150 behind its serial port, shared by the tests of the folder.
#[cfg(test)]
pub(crate) mod fake {
    use std::collections::VecDeque;
    use std::io::{ErrorKind, Read, Write};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    use crate::devices::fnirsi_dps150::driver::FnirsiDps150;
    use crate::devices::fnirsi_dps150::model::{
        Maxima, MemoryPreset, PRESET_COUNT, ProtectionState, REG_ADDRESS, REG_BRIGHTNESS,
        REG_CURRENT_SETPOINT, REG_FIRMWARE, REG_HARDWARE, REG_LVP, REG_METERING, REG_MODEL,
        REG_OCP, REG_OPP, REG_OTP, REG_OUTPUT, REG_OVP, REG_PRESET_BASE, REG_STATE_DUMP,
        REG_VOLTAGE_SETPOINT, REG_VOLUME, RegulationMode, Snapshot,
    };
    use crate::protocol::fnirsi::{
        DEVICE_HEADER, HOST_HEADER, TYPE_READ, TYPE_WRITE, checksum, read_f32,
    };

    /// A DPS-150 as its port shows it. It answers a read of the model, a version, the address or
    /// the state dump from what it holds, each as the community reference documents, keeps each
    /// write in `state`, and with `echo` sends a write back as the community reference documents.
    /// Bytes queued in `incoming` come before its answers, as frames it pushed. Every byte
    /// written is kept in `written`.
    pub(crate) struct FakeSupply {
        pub(crate) state: Snapshot,
        pub(crate) model: &'static str,
        /// `None`: no reply to its read.
        pub(crate) hardware: Option<&'static str>,
        pub(crate) firmware: Option<&'static str>,
        pub(crate) address: Option<u8>,
        pub(crate) echo: bool,
        /// Answers no read, as a supply that does not reply.
        pub(crate) silent: bool,
        pub(crate) incoming: VecDeque<u8>,
        pub(crate) written: Vec<u8>,
        /// Written bytes of a frame not whole yet.
        pending: Vec<u8>,
    }

    impl FakeSupply {
        fn answer(&mut self, kind: u8, register: u8, data: &[u8]) {
            match kind {
                TYPE_WRITE => {
                    self.keep(register, data);
                    if self.echo {
                        self.incoming.extend(device_frame(register, data));
                    }
                }
                TYPE_READ if !self.silent => {
                    let text = |text: Option<&str>| text.map(|text| text.as_bytes().to_vec());
                    let reply = match register {
                        REG_MODEL => text(Some(self.model)),
                        REG_HARDWARE => text(self.hardware),
                        REG_FIRMWARE => text(self.firmware),
                        REG_ADDRESS => self.address.map(|address| vec![address]),
                        REG_STATE_DUMP => Some(self.state.to_dump()),
                        _ => None,
                    };
                    if let Some(reply) = reply {
                        self.incoming.extend(device_frame(register, &reply));
                    }
                }
                _ => {}
            }
        }

        /// Keeps a write in `state`.
        fn keep(&mut self, register: u8, data: &[u8]) {
            let state = &mut self.state;
            let presets = REG_PRESET_BASE..REG_PRESET_BASE + 2 * PRESET_COUNT as u8;
            match (register, read_f32(data, 0), data.first().copied()) {
                (REG_VOLTAGE_SETPOINT, Some(value), _) => state.voltage_setpoint = value,
                (REG_CURRENT_SETPOINT, Some(value), _) => state.current_setpoint = value,
                (REG_OVP, Some(value), _) => state.ovp = value,
                (REG_OCP, Some(value), _) => state.ocp = value,
                (REG_OPP, Some(value), _) => state.opp = value,
                (REG_OTP, Some(value), _) => state.otp = value,
                (REG_LVP, Some(value), _) => state.lvp = value,
                (REG_BRIGHTNESS, None, Some(level)) => state.brightness = level,
                (REG_VOLUME, None, Some(level)) => state.volume = level,
                (REG_METERING, None, Some(on)) => state.metering_enabled = on != 0,
                (REG_OUTPUT, None, Some(on)) => state.output_enabled = on != 0,
                (register, Some(value), _) if presets.contains(&register) => {
                    let offset = usize::from(register - REG_PRESET_BASE);
                    let preset = &mut state.presets[offset / 2];
                    if offset % 2 == 0 {
                        preset.voltage = value;
                    } else {
                        preset.current = value;
                    }
                }
                _ => {}
            }
        }
    }

    /// The fake supply, shared by the driver's port and the test. `Send`, so that a driver on it
    /// moves to the worker's thread.
    #[derive(Clone)]
    pub(crate) struct Line(Arc<Mutex<FakeSupply>>);

    impl Line {
        /// The supply; a test that failed while it held it does not keep the next one out, so
        /// that dropping the driver, which closes the session, cannot fail a second time.
        pub(crate) fn lock(&self) -> MutexGuard<'_, FakeSupply> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// A copy of the bytes written so far.
        pub(crate) fn written(&self) -> Vec<u8> {
            self.lock().written.clone()
        }

        /// Queues bytes the supply sends on its own.
        pub(crate) fn push(&self, bytes: Vec<u8>) {
            self.lock().incoming.extend(bytes);
        }
    }

    /// The driver's end of the line: it reads what the supply sent, and reports a timeout once
    /// that runs out, as a quiet port does.
    pub(crate) struct FakePort(Line);

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut supply = self.0.lock();
            if supply.incoming.is_empty() {
                return Err(ErrorKind::TimedOut.into());
            }
            let count = buf.len().min(supply.incoming.len());
            for (slot, byte) in buf.iter_mut().zip(supply.incoming.drain(..count)) {
                *slot = byte;
            }
            Ok(count)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut supply = self.0.lock();
            supply.written.extend_from_slice(buf);
            supply.pending.extend_from_slice(buf);
            while let Some((kind, register, data)) = take_frame(&mut supply.pending) {
                supply.answer(kind, register, &data);
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The first whole frame of the host's in `bytes`, taken out of them with what comes before.
    fn take_frame(bytes: &mut Vec<u8>) -> Option<(u8, u8, Vec<u8>)> {
        let start = bytes.iter().position(|byte| *byte == HOST_HEADER)?;
        bytes.drain(..start);
        let len = usize::from(*bytes.get(3)?);
        if bytes.len() < len + 5 {
            return None;
        }
        let frame = (bytes[1], bytes[2], bytes[4..4 + len].to_vec());
        bytes.drain(..len + 5);
        Some(frame)
    }

    /// The host's frames of `bytes`, each as its type, register and data; panics on bytes that
    /// are no whole frame of the host's with its checksum.
    pub(crate) fn host_frames(bytes: &[u8]) -> Vec<(u8, u8, Vec<u8>)> {
        let mut frames = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let &[HOST_HEADER, kind, register, len, ..] = rest else {
                panic!("not a frame of the host's: {rest:02X?}");
            };
            let end = 4 + usize::from(len);
            let data = rest
                .get(4..end)
                .unwrap_or_else(|| panic!("cut: {rest:02X?}"));
            let sum = checksum(register, data);
            assert_eq!(rest.get(end), Some(&sum), "checksum of {rest:02X?}");
            frames.push((kind, register, data.to_vec()));
            rest = &rest[end + 1..];
        }
        frames
    }

    /// A frame the supply sends: header `0xF0`, type `0xA1`.
    pub(crate) fn device_frame(register: u8, data: &[u8]) -> Vec<u8> {
        let mut frame = vec![DEVICE_HEADER, TYPE_READ, register, data.len() as u8];
        frame.extend_from_slice(data);
        frame.push(checksum(register, data));
        frame
    }

    /// `values` as little-endian float32, one after the other.
    pub(crate) fn floats(values: &[f32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// What the fake supply holds at the start: 20.1 V in, 19.9 V and 5.1 A it gives, the output
    /// off; its maxima of OVP, OCP and OPP above the rating, of OTP and LVP below it. M3 holds
    /// 9.0 V / 2.0 A.
    pub(crate) fn snapshot() -> Snapshot {
        let preset = |voltage, current| MemoryPreset { voltage, current };
        Snapshot {
            input_voltage: 20.1,
            voltage_setpoint: 5.0,
            current_setpoint: 1.0,
            voltage_output: 0.0,
            current_output: 0.0,
            power_output: 0.0,
            temperature: 25.5,
            presets: [
                preset(3.3, 0.5),
                preset(5.0, 1.0),
                preset(9.0, 2.0),
                preset(12.0, 1.0),
                preset(15.0, 0.5),
                preset(19.0, 0.3),
            ],
            ovp: 6.0,
            ocp: 1.5,
            opp: 50.0,
            otp: 80.0,
            lvp: 4.5,
            brightness: 10,
            volume: 5,
            metering_enabled: false,
            charge_ah: 0.0,
            energy_wh: 0.0,
            output_enabled: false,
            protection: ProtectionState::new(0),
            regulation: RegulationMode::ConstantVoltage,
            max_voltage: 19.9,
            max_current: 5.1,
            maxima: Maxima {
                ovp: Some(31.0),
                ocp: Some(5.2),
                opp: Some(160.0),
                otp: Some(99.0),
                lvp: Some(25.0),
            },
        }
    }

    /// A driver on a fake DPS-150 that holds `snapshot()`, with a reply deadline of 50 ms, and
    /// the line to the fake.
    pub(crate) fn fake_device() -> (FnirsiDps150<FakePort>, Line) {
        let supply = FakeSupply {
            state: snapshot(),
            model: "DPS-150",
            hardware: Some("V1.0"),
            firmware: Some("V1.1"),
            address: Some(1),
            echo: false,
            silent: false,
            incoming: VecDeque::new(),
            written: Vec::new(),
            pending: Vec::new(),
        };
        let line = Line(Arc::new(Mutex::new(supply)));
        let port = FakePort(line.clone());
        (FnirsiDps150::new(port, Duration::from_millis(50)), line)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::ENTRY;
    use super::fake::{device_frame, fake_device, floats, host_frames};
    use crate::core::types::ConnectionState;
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, next_event, until_data, written,
    };
    use crate::kinds::supply::{ConnectionValues, Regulation, SupplyDriver, SupplyField, Write};

    /// Through the one supply worker, as the app starts it, on a fake DPS-150 that echoes each
    /// write: Connect, every kind of write once with its notice and the data read back, each
    /// setting, a write above what the supply gives now, a trip and CC that the supply pushes,
    /// the buzzer it lacks, and Disconnect.
    #[test]
    fn fnirsi_dps150_runs_end_to_end_through_the_worker() {
        let entry = ENTRY;
        let Some(supply) = entry.kind.supply() else {
            panic!("{} is no supply", entry.id);
        };
        let info = supply.info;
        let (device, line) = fake_device();
        line.lock().echo = true;
        let device = Mutex::new(Some(device));
        let connector: Connector = Box::new(move |_: &ConnectionValues| {
            let mut device = device.lock().unwrap().take().expect("one connect");
            // What `FnirsiDps150::connect` does after opening the port.
            device.open_session()?;
            Ok(Box::new(device) as Box<dyn SupplyDriver>)
        });
        let handle = SupplyHandle::spawn(entry.name, info, connector, Arc::new(|| {}));
        let state = SupplyEvent::ConnectionStateChanged;

        // Connect: the identity, then the dump; the output off and no trip.
        handle.send(SupplyCommand::Connect(info.defaults()));
        let connected = until_data(&handle);
        assert_eq!(
            connected[..2],
            [
                state(ConnectionState::Connecting),
                state(ConnectionState::Connected)
            ]
        );
        let SupplyEvent::DataUpdated(data) = &connected[2] else {
            panic!("{connected:?}");
        };
        assert!(!data.output_on && data.trips.is_empty(), "{data:?}");
        assert_eq!(data.device_values[0], "V1.1, hardware V1.0");
        assert_eq!(data.limits.voltage, f64::from(19.9_f32));
        assert_eq!(data.presets.len(), 6);

        let write = |write: Write| {
            handle.send(SupplyCommand::Write(write));
            written(&handle)
        };
        for (field, value, text) in [
            (
                SupplyField::Voltage,
                12.0,
                "Voltage setpoint applied: 12.00 V",
            ),
            (
                SupplyField::Current,
                1.5,
                "Current setpoint applied: 1.500 A",
            ),
            (SupplyField::Ovp, 13.0, "OVP applied: 13.00 V"),
            (SupplyField::Ocp, 2.0, "OCP applied: 2.000 A"),
            (SupplyField::Opp, 20.0, "OPP applied: 20.0 W"),
        ] {
            let (notice, data) = write(Write::Set(field, value));
            assert_eq!(notice, text);
            assert_eq!(data.value(field), value, "{text}");
        }
        for (index, value, text) in [
            (0, 70.0, "OTP applied: 70 \u{00B0}C"),
            (1, 4.25, "LVP applied: 4.25 V"),
            (2, 8.0, "Brightness applied: 8"),
            (3, 3.0, "Volume applied: 3"),
            (4, 1.0, "Metering enabled"),
        ] {
            let (notice, data) = write(Write::Setting { index, value });
            assert_eq!(notice, text);
            assert_eq!(data.settings[index].value, value, "{text}");
            assert!(!data.output_on, "{text}");
        }
        // Above the 19.9 V the supply gives now: the notice and the data say what went out.
        let (notice, data) = write(Write::Set(SupplyField::Voltage, 25.0));
        assert_eq!(notice, "Voltage setpoint applied: 19.90 V");
        assert_eq!(data.value(SupplyField::Voltage), f64::from(19.9_f32));

        let (notice, data) = write(Write::Output(true));
        assert_eq!(notice, "Output set ON");
        assert!(data.output_on && data.trips.is_empty());

        let store = Write::Store {
            slot: 3,
            voltage: 9.0,
            current: 1.0,
        };
        let (notice, data) = write(store);
        assert_eq!(notice, "Preset M4 saved: 9.00 V / 1.000 A");
        assert_eq!(data.presets[3], (9.0, 1.0));

        let (notice, data) = write(Write::Recall(3));
        assert_eq!(notice, "Preset M4 recalled: 9.00 V / 1.000 A");
        assert_eq!(data.values, [9.0, 1.0, 13.0, 2.0, 20.0]);
        assert!(data.output_on, "a recall leaves the output as it was");

        // The supply pushes a reading, the output off, an OCP trip and CC: a poll shows them, and
        // sends no write.
        let sent = line.written().len();
        line.push(device_frame(0xC3, &floats(&[8.5, 1.0, 8.5])));
        line.push(device_frame(0xDB, &[0]));
        line.push(device_frame(0xDC, &[2]));
        line.push(device_frame(0xDD, &[0]));
        let polled = loop {
            match next_event(&handle) {
                SupplyEvent::DataUpdated(data) if !data.trips.is_empty() => break *data,
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{event:?} before the poll"),
            }
        };
        assert_eq!(polled.trips, ["OCP"]);
        assert_eq!(polled.regulation, Some(Regulation::Cc));
        assert!(!polled.output_on);
        assert_eq!((polled.voltage, polled.current), (8.5, 1.0));
        // A poll reads at most the dump, when no reading came for a while.
        let since = line.written()[sent..].to_vec();
        let reads = host_frames(&since);
        assert!(
            reads.iter().all(|frame| *frame == (0xA1, 0xFF, vec![0])),
            "{reads:02X?}"
        );

        // No buzzer: the refusal is the notice, and nothing is read back.
        handle.send(SupplyCommand::Write(Write::Buzzer(true)));
        let refused = loop {
            match next_event(&handle) {
                SupplyEvent::Notice(text) => break text,
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{event:?} before the refusal"),
            }
        };
        assert_eq!(refused, "The DPS-150 has no buzzer the driver can switch");

        handle.send(SupplyCommand::Disconnect);
        loop {
            match next_event(&handle) {
                SupplyEvent::DataUpdated(_) => {}
                event => {
                    assert_eq!(event, state(ConnectionState::Disconnected));
                    break;
                }
            }
        }
        drop(handle);

        // The session opened first and closed last, frames of the types read, write and session
        // only, and the writes in the order sent: the recall lowers the current, so it goes first.
        let frames = host_frames(&line.written());
        assert_eq!(frames.first(), Some(&(0xC1, 0x00, vec![1])));
        assert_eq!(frames.last(), Some(&(0xC1, 0x00, vec![0])));
        let kinds = frames.iter().map(|(kind, _, _)| *kind);
        assert!(kinds.clone().all(|kind| matches!(kind, 0xA1 | 0xB1 | 0xC1)));
        let writes: Vec<u8> = frames
            .iter()
            .filter(|(kind, _, _)| *kind == 0xB1)
            .map(|(_, register, _)| *register)
            .collect();
        let expected = [
            0xC1, 0xC2, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xC1, 0xDB, 0xCB, 0xCC,
            0xC2, 0xC1,
        ];
        assert_eq!(writes, expected);
    }
}
