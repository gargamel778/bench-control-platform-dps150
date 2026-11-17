//! The device list: one entry per driver folder (its `ENTRY`) and one per profile of
//! `profiles/`, in the order of the ids, and `STARTER`, the devices that get a tab, in tab order,
//! when neither `BCP_DEVICES` nor `active_devices` in the settings names a device of the list.

use std::sync::LazyLock;

use crate::kinds::supply::demo::SupplyDemo;
use crate::kinds::supply::profile::{Profile, profiles};
use crate::kinds::supply::worker::Connector;
use crate::kinds::supply::{Connect, SupplyInfo};

pub mod fnb58;
pub mod fnirsi;
#[cfg(test)]
mod hm310t_profile;
pub mod rigol;
pub mod rigol_dm858;
pub mod sim_psu;

/// How far a device is known to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Its owner tried it on the instrument.
    Verified,
    /// Nobody confirmed it on the instrument.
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

/// What the app needs of a supply: what it is, and its driver or its profile, which open it and
/// give what it shows in demo mode.
#[derive(Debug, Clone, Copy)]
pub struct SupplyEntry {
    pub info: &'static SupplyInfo,
    pub source: Source,
}

/// What runs a supply.
#[derive(Debug, Clone, Copy)]
pub enum Source {
    /// A driver of its device folder: how to open it, its demo, and its revision, which the
    /// driver's author raises when the driver's writes change.
    Driver {
        connect: Connect,
        demo: fn() -> SupplyDemo,
        revision: u32,
    },
    /// A checked profile, which the profile engine runs.
    Profile(&'static Profile),
}

impl SupplyEntry {
    /// How the supply's worker opens it.
    pub fn connector(&self) -> Connector {
        match self.source {
            Source::Driver { connect, .. } => Box::new(connect),
            Source::Profile(profile) => Box::new(move |values| profile.open(values)),
        }
    }

    /// What the supply shows in demo mode.
    pub fn demo(&self) -> SupplyDemo {
        match self.source {
            Source::Driver { demo, .. } => demo(),
            Source::Profile(profile) => profile.demo(),
        }
    }

    /// What the supply runs on: `revision <n>` of its driver, or the profile's mark. The unlock of
    /// an experimental supply vouches for it.
    pub fn mark(&self) -> String {
        match self.source {
            Source::Driver { revision, .. } => format!("revision {revision}"),
            Source::Profile(profile) => profile.mark().to_string(),
        }
    }
}

/// The kind of a device, which decides its page.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Scope,
    Supply(SupplyEntry),
    Meter,
    Multimeter,
}

impl Kind {
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing shows the kind yet"))]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scope => "oscilloscope",
            Self::Supply(_) => "power supply",
            Self::Meter => "USB power meter",
            Self::Multimeter => "bench multimeter",
        }
    }

    /// The word next to the name in the device's tab.
    pub fn role(&self) -> &'static str {
        match self {
            Self::Scope => "Oscilloscope",
            Self::Supply(_) => "Supply",
            Self::Meter => "USB meter",
            Self::Multimeter => "Multimeter",
        }
    }

    pub fn is_scope(&self) -> bool {
        matches!(self, Self::Scope)
    }

    pub fn is_meter(&self) -> bool {
        matches!(self, Self::Meter)
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the demo states that ask for it are not written yet"
        )
    )]
    pub fn is_multimeter(&self) -> bool {
        matches!(self, Self::Multimeter)
    }

    pub fn supply(&self) -> Option<&SupplyEntry> {
        match self {
            Self::Supply(supply) => Some(supply),
            Self::Scope | Self::Meter | Self::Multimeter => None,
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
    /// Each key of its settings table with the flat settings key that held it.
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
    /// An experimental supply starts in readings only.
    pub status: Status,
    /// `None` for a device that came with the list or after it.
    pub legacy: Option<Legacy>,
}

// One entry per line, which rustfmt would join: a new driver adds its line and its `pub mod`.
#[rustfmt::skip]
static DRIVERS: &[DeviceEntry] = &[
    fnb58::ENTRY,
    fnirsi::ENTRY,
    rigol::ENTRY,
    rigol_dm858::ENTRY,
    sim_psu::ENTRY,
];

/// What builds before the device list knew a profile's supply by, by the profile's id.
const PROFILE_LEGACY: &[(&str, Legacy)] = &[(
    "hanmatek-hm310t",
    Legacy {
        tabs: &["Hanmatek"],
        alias: "hanmatek",
        keys: &[
            ("port", "hanmatek_port"),
            ("baud", "hanmatek_baud"),
            ("slave", "hanmatek_slave"),
            ("timeout_ms", "hanmatek_timeout_ms"),
        ],
    },
)];

/// Every device the app knows: the drivers and an entry per profile, in the order of the ids.
pub fn devices() -> &'static [DeviceEntry] {
    static DEVICES: LazyLock<Vec<DeviceEntry>> = LazyLock::new(|| {
        let mut devices = DRIVERS.to_vec();
        devices.extend(profiles().iter().map(|&profile| {
            let id = profile.file.id.as_str();
            let legacy = PROFILE_LEGACY.iter().find(|(named, _)| *named == id);
            profile_entry(profile, legacy.map(|&(_, legacy)| legacy))
        }));
        devices.sort_by_key(|entry| entry.id);
        devices
    });
    &DEVICES
}

/// The device `id` of the list.
pub fn find(id: &str) -> Option<&'static DeviceEntry> {
    devices().iter().find(|entry| entry.id == id)
}

/// The entry of the supply run from `profile`: the texts and the `SupplyInfo` the profile keeps,
/// and `legacy`, what builds before the device list knew the supply by.
pub fn profile_entry(profile: &'static Profile, legacy: Option<Legacy>) -> DeviceEntry {
    let file = &profile.file;
    let status = match file.status.as_str() {
        "verified" => Status::Verified,
        "experimental" => Status::Experimental,
        // The format's checks allow only these two: a third is a mistake of the format's.
        other => unreachable!("{}: the format allows no status {other:?}", file.id),
    };
    DeviceEntry {
        id: &file.id,
        name: &file.name,
        maker: &file.maker,
        kind: Kind::Supply(SupplyEntry {
            info: profile.info(),
            source: Source::Profile(profile),
        }),
        transport: &file.transport,
        status,
        legacy,
    }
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
    use super::{
        DRIVERS, Kind, Legacy, PROFILE_LEGACY, STARTER, Source, Status, SupplyEntry, devices, find,
        fnirsi, profile_entry,
    };
    use crate::kinds::supply::ConnectionValues;
    use crate::kinds::supply::profile::tests::{ACME_PS3005, ACME_PS6010};
    use crate::kinds::supply::profile::{Profile, profiles};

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
        let hm310t = profiles()
            .iter()
            .find(|profile| profile.file.id == "hanmatek-hm310t")
            .expect("the HM310T's profile");
        for (id, info) in [
            ("hanmatek-hm310t", hm310t.info()),
            ("fnirsi-ips3608", &fnirsi::INFO),
        ] {
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            let Kind::Supply(SupplyEntry { info: listed, .. }) = &entry.kind else {
                panic!("{id} is no supply");
            };
            assert_eq!(*listed, info, "{id}");
        }
    }

    #[test]
    fn a_profile_becomes_an_entry() {
        let profile = Profile::load("acme-ps6010", ACME_PS6010).unwrap();
        let entry = profile_entry(profile, None);
        let texts = (entry.id, entry.name, entry.maker, entry.transport);
        let expected = ("acme-ps6010", "PS6010", "Acme", "USB serial, Modbus RTU");
        assert_eq!(texts, expected);
        assert_eq!(entry.status, Status::Verified);
        assert!(entry.legacy.is_none());
        let Kind::Supply(supply) = entry.kind else {
            panic!("{:?} is no supply", entry.kind);
        };
        // The info and the profile the profile keeps, not copies.
        assert!(std::ptr::eq(supply.info, profile.info()));
        assert!(matches!(supply.source, Source::Profile(source) if std::ptr::eq(source, profile)));
        assert_eq!(supply.mark(), profile.mark());
        assert_eq!(supply.demo().data, profile.demo().data);
        // Its connector opens the profile's port; without the numbers it opens nothing.
        let values = ConnectionValues {
            port: "/dev/cu.usbserial-AC01".to_string(),
            numbers: Default::default(),
        };
        let refused = (supply.connector())(&values).err().map(|error| error.0);
        assert_eq!(refused.as_deref(), Some("no value for baud"));

        let bare = profile_entry(Profile::load("acme-ps3005", ACME_PS3005).unwrap(), None);
        assert_eq!(
            (bare.id, bare.status),
            ("acme-ps3005", Status::Experimental)
        );
    }

    #[test]
    fn the_list_holds_the_drivers_and_the_profiles_in_id_order() {
        assert_eq!(devices().len(), DRIVERS.len() + profiles().len());
        for driver in DRIVERS {
            let id = driver.id;
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            let source = entry.kind.supply().map(|supply| supply.source);
            assert!(!matches!(source, Some(Source::Profile(_))), "{id}");
        }
        assert!(!profiles().is_empty(), "no profile");
        for &profile in profiles() {
            let id = profile.file.id.as_str();
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            let Some(supply) = entry.kind.supply() else {
                panic!("{id} is no supply");
            };
            let source = supply.source;
            assert!(
                matches!(source, Source::Profile(source) if std::ptr::eq(source, profile)),
                "{id}"
            );
            assert!(std::ptr::eq(supply.info, profile.info()), "{id}");
            assert_eq!(supply.mark(), profile.mark(), "{id}");
        }
        let ids: Vec<&str> = devices().iter().map(|entry| entry.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted, "in the order of the ids, each once");
    }

    #[test]
    fn every_profile_legacy_names_a_profile() {
        assert!(!PROFILE_LEGACY.is_empty());
        for (id, legacy) in PROFILE_LEGACY {
            let named = profiles().iter().any(|profile| profile.file.id == *id);
            assert!(named, "{id} names no profile");
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            let carried = entry
                .legacy
                .unwrap_or_else(|| panic!("{id} carries no legacy"));
            let parts = |legacy: &Legacy| (legacy.tabs, legacy.alias, legacy.keys);
            assert_eq!(parts(&carried), parts(legacy), "{id}");
        }
        // A profile without one carries none.
        for &profile in profiles() {
            let id = profile.file.id.as_str();
            if PROFILE_LEGACY.iter().all(|(named, _)| *named != id) {
                assert!(find(id).unwrap().legacy.is_none(), "{id}");
            }
        }
    }

    #[test]
    fn the_mark_of_a_driver_is_its_revision() {
        for id in ["sim-psu", "fnirsi-ips3608"] {
            let supply = find(id).and_then(|entry| entry.kind.supply());
            let supply = supply.unwrap_or_else(|| panic!("{id} is no supply of the list"));
            assert!(matches!(supply.source, Source::Driver { .. }), "{id}");
            assert_eq!(supply.mark(), "revision 1", "{id}");
        }
    }
}
