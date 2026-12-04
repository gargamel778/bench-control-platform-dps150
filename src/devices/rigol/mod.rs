pub mod demo;
pub mod driver;
#[cfg(test)]
pub(crate) mod fake;
pub mod model;
pub mod runtime;

use super::{DeviceEntry, Kind, Legacy, Status};

/// The Rigol DHO924S in the device list.
pub const ENTRY: DeviceEntry = DeviceEntry {
    id: "rigol-dho924s",
    name: "DHO924S",
    maker: "Rigol",
    kind: Kind::Scope,
    transport: "LAN, SCPI over TCP",
    status: Status::Verified,
    legacy: Some(Legacy {
        tabs: &["Rigol", "Overview"],
        alias: "rigol",
        keys: &[
            ("host", "rigol_host"),
            ("port", "rigol_port"),
            ("timeout_ms", "rigol_timeout_ms"),
            ("measurement_slots", "rigol_measurement_slots"),
            ("waveform_rate_hz", "rigol_waveform_rate_hz"),
        ],
    }),
};
