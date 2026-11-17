//! The Rigol DM858 bench multimeter: its entry in the device list, its values, its driver, its
//! worker and its demo data; in test builds, a fake multimeter.

pub mod demo;
pub mod driver;
#[cfg(test)]
pub(crate) mod fake;
pub mod model;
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
