//! The bridge from the supply page, which still takes a `SupplyKind`, to its supply by device id
//! (`BenchControlApp::supply`). For the page and the tests only; it goes when the page draws its
//! instrument.

use crate::devices::{DeviceEntry, fnirsi, hanmatek};
use crate::kinds::supply::SupplyInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SupplyKind {
    Hanmatek,
    Fnirsi,
}

impl SupplyKind {
    pub(crate) const ALL: [SupplyKind; 2] = [SupplyKind::Hanmatek, SupplyKind::Fnirsi];

    /// The supply's entry in the device list.
    fn entry(self) -> &'static DeviceEntry {
        match self {
            Self::Hanmatek => &hanmatek::ENTRY,
            Self::Fnirsi => &fnirsi::ENTRY,
        }
    }

    /// The supply's device id.
    pub(crate) fn id(self) -> &'static str {
        self.entry().id
    }

    /// The supply whose device id is `id`; `None` for any other id.
    pub(crate) fn from_id(id: &str) -> Option<SupplyKind> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    pub(crate) fn name(self) -> &'static str {
        self.entry().name
    }

    pub(crate) fn maker(self) -> &'static str {
        self.entry().maker
    }

    /// What the supply is: limits, fields, rows and connection.
    pub(crate) fn info(self) -> &'static SupplyInfo {
        match self {
            Self::Hanmatek => &hanmatek::INFO,
            Self::Fnirsi => &fnirsi::INFO,
        }
    }

    /// The tab of the supply's page. Only tests switch tabs by supply.
    #[cfg(test)]
    pub(crate) fn tab(self) -> crate::core::types::AppTab {
        crate::core::types::AppTab::Device(self.id())
    }
}
