pub mod demo;
pub mod driver;
pub mod model;
pub mod supply;

pub use supply::{INFO, connect};

use super::{DeviceEntry, Kind, Legacy, Source, Status, SupplyEntry};

/// The Hanmatek HM310T in the device list.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "hanmatek-hm310t",
    name: "HM310T",
    maker: "Hanmatek",
    kind: Kind::Supply(SupplyEntry {
        info: &INFO,
        source: Source::Driver {
            connect,
            demo: demo::demo,
            revision: 1,
        },
    }),
    transport: "USB serial, Modbus RTU",
    status: Status::Verified,
    legacy: Some(Legacy {
        tabs: &["Hanmatek"],
        alias: "hanmatek",
        keys: &[
            ("port", "hanmatek_port"),
            ("baud", "hanmatek_baud"),
            ("slave", "hanmatek_slave"),
            ("timeout_ms", "hanmatek_timeout_ms"),
        ],
    }),
};
