pub mod demo;
pub mod driver;
pub mod model;
pub mod recorder;
pub mod runtime;

use super::{DeviceEntry, Kind, Legacy, Status};

/// The FNIRSI FNB58 in the device list.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "fnirsi-fnb58",
    name: "FNB58",
    maker: "FNIRSI",
    kind: Kind::Meter,
    transport: "USB HID",
    status: Status::Verified,
    legacy: Some(Legacy {
        tabs: &["Fnb58"],
        alias: "fnb58",
        keys: &[],
    }),
};
