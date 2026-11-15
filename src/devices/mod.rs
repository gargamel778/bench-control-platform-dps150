//! The device list: one entry per device folder (its `ENTRY`), in the order of
//! the ids, and `STARTER`, the devices that get a tab, in tab order, when neither
//! `BCP_DEVICES` nor `active_devices` in the settings names a device of the list.

use crate::kinds::supply::demo::SupplyDemo;
use crate::kinds::supply::{Connect, SupplyInfo};

pub mod fnb58;
pub mod fnirsi;
pub mod hanmatek;
pub mod rigol;
pub mod sim_psu;

/// How far a device is known to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Its owner tried it on the instrument.
    Verified,
    /// Nobody confirmed it on the instrument.
    #[allow(
        dead_code,
        reason = "no device of the list is experimental; a contributed device starts experimental"
    )]
    Experimental,
    /// No instrument: it runs in memory.
    Simulated,
}

impl Status {
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing shows the status yet"))]
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Experimental => "experimental",
            Self::Simulated => "simulated",
        }
    }
}

/// What the app needs of a supply: what it is, how to open it and what it shows in demo mode.
#[derive(Debug, Clone, Copy)]
pub struct SupplyEntry {
    pub info: &'static SupplyInfo,
    pub connect: Connect,
    pub demo: fn() -> SupplyDemo,
}

/// The kind of a device, which decides its page.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Scope,
    Supply(SupplyEntry),
    Meter,
}

impl Kind {
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing shows the kind yet"))]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scope => "oscilloscope",
            Self::Supply(_) => "power supply",
            Self::Meter => "USB power meter",
        }
    }

    /// The word next to the name in the device's tab.
    pub fn role(&self) -> &'static str {
        match self {
            Self::Scope => "Oscilloscope",
            Self::Supply(_) => "Supply",
            Self::Meter => "USB meter",
        }
    }

    pub fn is_scope(&self) -> bool {
        matches!(self, Self::Scope)
    }

    pub fn is_meter(&self) -> bool {
        matches!(self, Self::Meter)
    }

    pub fn supply(&self) -> Option<&SupplyEntry> {
        match self {
            Self::Supply(supply) => Some(supply),
            Self::Scope | Self::Meter => None,
        }
    }
}

/// What builds before the device list knew a device by.
#[derive(Debug, Clone, Copy)]
pub struct Legacy {
    /// The values of `selected_tab` that open its page; the first is the one written.
    pub tabs: &'static [&'static str],
    /// Its `BCP_TAB` token.
    pub alias: &'static str,
    /// Each connection key with the flat settings key that held it.
    pub keys: &'static [(&'static str, &'static str)],
}

/// A device of the list.
#[derive(Debug, Clone, Copy)]
pub struct DeviceEntry {
    /// Maker and model in lower case, e.g. `fnirsi-ips3608`; never changes.
    pub id: &'static str,
    /// The model, e.g. `IPS3608`.
    pub name: &'static str,
    pub maker: &'static str,
    pub kind: Kind,
    /// The link and the protocol, as the README's device table says them.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "nothing shows the transport yet")
    )]
    pub transport: &'static str,
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing shows the status yet"))]
    pub status: Status,
    /// `None` for a device that came with the list or after it.
    pub legacy: Option<Legacy>,
}

// One entry per line, which rustfmt would join: a new device adds its line and its `pub mod`.
#[rustfmt::skip]
static DEVICES: &[DeviceEntry] = &[
    fnb58::ENTRY,
    fnirsi::ENTRY,
    hanmatek::ENTRY,
    rigol::ENTRY,
    sim_psu::ENTRY,
];

/// Every device the app knows, in the order of the ids.
pub fn devices() -> &'static [DeviceEntry] {
    DEVICES
}

/// The device `id` of the list.
pub fn find(id: &str) -> Option<&'static DeviceEntry> {
    devices().iter().find(|entry| entry.id == id)
}

/// The fallback when neither `BCP_DEVICES` nor `active_devices` in the settings names a device
/// of the list: the devices that get a tab, in tab order. Each has its row in the README's table.
pub const STARTER: [&str; 4] = [
    "rigol-dho924s",
    "hanmatek-hm310t",
    "fnirsi-ips3608",
    "fnirsi-fnb58",
];

#[cfg(test)]
mod tests {
    use super::{Kind, STARTER, SupplyEntry, devices, find, fnirsi, hanmatek};

    #[test]
    fn the_list_holds_the_starter_devices_in_id_order() {
        for id in STARTER {
            assert_eq!(find(id).map(|entry| entry.id), Some(id), "{id}");
        }
        assert!(find("nope").is_none());
        let ids: Vec<&str> = devices().iter().map(|entry| entry.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted, "in the order of the ids, each once");
    }

    #[test]
    fn every_supply_entry_points_at_its_info() {
        for (id, info) in [
            ("hanmatek-hm310t", &hanmatek::INFO),
            ("fnirsi-ips3608", &fnirsi::INFO),
        ] {
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            let Kind::Supply(SupplyEntry { info: listed, .. }) = &entry.kind else {
                panic!("{id} is no supply");
            };
            assert_eq!(*listed, info, "{id}");
        }
    }
}
