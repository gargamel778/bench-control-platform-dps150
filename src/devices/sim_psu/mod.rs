//! The simulated supply `sim-psu`: a supply in memory (`model.rs`), its driver (`driver.rs`) and
//! its demo (`demo.rs`). The supply to copy: a new supply is its folder like this one, its page in
//! `docs/devices/` and two lines in `src/devices/mod.rs`.

pub mod demo;
pub mod driver;
pub mod model;

pub use driver::{INFO, connect};

use super::{DeviceEntry, Kind, Status, SupplyEntry};

/// The Sim PSU in the device list. Active only where `BCP_DEVICES` or the settings name it.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "sim-psu",
    name: "Sim PSU",
    maker: "Simulated",
    kind: Kind::Supply(SupplyEntry {
        info: &INFO,
        connect,
        demo: demo::demo,
    }),
    transport: "none (simulated in memory)",
    status: Status::Simulated,
    legacy: None,
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::ENTRY;
    use crate::core::types::ConnectionState;
    use crate::devices::{Kind, SupplyEntry};
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, next_event, until_data,
    };
    use crate::kinds::supply::{Regulation, SupplyData, SupplyField, Write};

    /// The notice of `handle`'s next write and the data read back after it; a poll's data that
    /// came before the notice is skipped.
    fn written(handle: &SupplyHandle) -> (String, SupplyData) {
        let notice = loop {
            match next_event(handle) {
                SupplyEvent::Notice(text) => break text,
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{event:?} before the notice"),
            }
        };
        match next_event(handle) {
            SupplyEvent::DataUpdated(data) => (notice, *data),
            event => panic!("{event:?} after the notice {notice:?}"),
        }
    }

    /// Through the one supply worker, as the app starts it: Connect, every kind of write once
    /// with its notice and the data read back, a trip by an OCP below the load's current, and
    /// Disconnect.
    #[test]
    fn sim_psu_runs_end_to_end_through_the_worker() {
        let Kind::Supply(SupplyEntry { info, connect, .. }) = ENTRY.kind else {
            panic!("{} is no supply", ENTRY.id);
        };
        let connector: Connector = Box::new(connect);
        let handle = SupplyHandle::spawn(ENTRY.name, info, connector, Arc::new(|| {}));
        let state = SupplyEvent::ConnectionStateChanged;

        // Connect: no port to open; the model starts with the output off and no trip.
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
        assert_eq!((data.voltage, data.current, data.power), (0.0, 0.0, 0.0));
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

        // On: 12 V into the 10 ohm load, 1.2 A below the 1.5 A setpoint.
        let (notice, data) = write(Write::Output(true));
        assert_eq!(notice, "Output set ON");
        assert!(data.output_on && data.trips.is_empty());
        let reading = (data.voltage, data.current, data.regulation);
        assert_eq!(reading, (12.0, 1.2, Some(Regulation::Cv)));
        assert!((data.power - 14.4).abs() < 1e-9, "{}", data.power);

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
        assert_eq!(
            (data.output_on, data.voltage, data.current),
            (true, 9.0, 0.9)
        );

        // The OCP below the 0.9 A the load draws: the output goes off with the trip.
        let (notice, data) = write(Write::Set(SupplyField::Ocp, 0.5));
        assert_eq!(notice, "OCP applied: 0.500 A");
        assert!(!data.output_on, "{data:?}");
        assert_eq!(data.trips, ["OCP"]);
        assert_eq!((data.voltage, data.current, data.power), (0.0, 0.0, 0.0));

        // No buzzer: the refusal is the notice, and nothing is read back.
        handle.send(SupplyCommand::Write(Write::Buzzer(true)));
        let refused = loop {
            match next_event(&handle) {
                SupplyEvent::Notice(text) => break text,
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{event:?} before the refusal"),
            }
        };
        assert_eq!(refused, "The Sim PSU has no buzzer");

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
    }
}
