//! High-level device descriptors and capability metadata.
//!
//! This module is the lightest-weight place to register new supported device
//! families before wiring their full runtime and UI integration.

pub mod fnb58;
pub mod fnirsi;
pub mod hanmatek;
pub mod rigol;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    LanScpi,
    SerialModbus,
    SerialFnirsi,
    UsbHid,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityTag {
    Connect,
    Identity,
    Status,
    Console,
    Screenshot,
    WaveformExport,
    LiveTelemetry,
    OutputControl,
    SetpointControl,
    ProtectionControl,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct DeviceDescriptor {
    pub id: &'static str,
    pub display_name: &'static str,
    pub transport_kind: TransportKind,
    pub capabilities: &'static [CapabilityTag],
}

const RIGOL_CAPABILITIES: &[CapabilityTag] = &[
    CapabilityTag::Connect,
    CapabilityTag::Identity,
    CapabilityTag::Status,
    CapabilityTag::Console,
    CapabilityTag::Screenshot,
    CapabilityTag::WaveformExport,
];

const HANMATEK_CAPABILITIES: &[CapabilityTag] = &[
    CapabilityTag::Connect,
    CapabilityTag::Status,
    CapabilityTag::LiveTelemetry,
    CapabilityTag::OutputControl,
    CapabilityTag::SetpointControl,
    CapabilityTag::ProtectionControl,
];

const FNIRSI_CAPABILITIES: &[CapabilityTag] = &[
    CapabilityTag::Connect,
    CapabilityTag::Identity,
    CapabilityTag::Status,
    CapabilityTag::LiveTelemetry,
    CapabilityTag::OutputControl,
    CapabilityTag::SetpointControl,
    CapabilityTag::ProtectionControl,
];

const FNB58_CAPABILITIES: &[CapabilityTag] = &[
    CapabilityTag::Connect,
    CapabilityTag::Status,
    CapabilityTag::LiveTelemetry,
];

#[allow(dead_code)]
pub fn supported_devices() -> Vec<DeviceDescriptor> {
    vec![
        DeviceDescriptor {
            id: "rigol-dho924s",
            display_name: "Rigol DHO924S Oscilloscope",
            transport_kind: TransportKind::LanScpi,
            capabilities: RIGOL_CAPABILITIES,
        },
        DeviceDescriptor {
            id: "hanmatek-hm310t",
            display_name: "Hanmatek HM310T Power Supply",
            transport_kind: TransportKind::SerialModbus,
            capabilities: HANMATEK_CAPABILITIES,
        },
        DeviceDescriptor {
            id: "fnirsi-ips3608",
            display_name: "FNIRSI IPS3608 Power Supply",
            transport_kind: TransportKind::SerialFnirsi,
            capabilities: FNIRSI_CAPABILITIES,
        },
        DeviceDescriptor {
            id: "fnirsi-fnb58",
            display_name: "FNIRSI FNB58 USB Power Meter",
            transport_kind: TransportKind::UsbHid,
            capabilities: FNB58_CAPABILITIES,
        },
    ]
}
