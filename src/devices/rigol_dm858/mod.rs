//! The Rigol DM858 bench multimeter: its entry in the device list, its values, its demo data and
//! the commands and events of its worker.

pub mod demo;
pub mod model;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the worker that takes the commands and sends the events is not written yet"
    )
)]
pub mod runtime;

use super::{DeviceEntry, Kind, Status};

/// The Rigol DM858 in the device list.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "rigol-dm858",
    name: "DM858",
    maker: "Rigol",
    kind: Kind::Multimeter,
    transport: "LAN, SCPI over TCP",
    status: Status::Experimental,
    legacy: None,
};
