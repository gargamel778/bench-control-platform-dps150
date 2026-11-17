//! The Rigol DM858 bench multimeter: its entry in the device list, its values, its driver, its
//! demo data and the commands and events of its worker; in test builds, a fake multimeter.

pub mod demo;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the worker that runs it is not written yet")
)]
pub mod driver;
#[cfg(test)]
pub(crate) mod fake;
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
