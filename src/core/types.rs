use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTab {
    Overview,
    Rigol,
    Hanmatek,
    Fnirsi,
    Fnb58,
    Logs,
}

impl AppTab {
    pub const ALL: [AppTab; 6] = [
        AppTab::Overview,
        AppTab::Rigol,
        AppTab::Hanmatek,
        AppTab::Fnirsi,
        AppTab::Fnb58,
        AppTab::Logs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Rigol => "Oscilloscope",
            Self::Hanmatek => "HM310T PSU",
            Self::Fnirsi => "IPS3608 PSU",
            Self::Fnb58 => "FNB58 Meter",
            Self::Logs => "Logs",
        }
    }

    pub fn icon(self) -> &'static str {
        use egui_material_icons::icons::*;
        match self {
            Self::Overview => ICON_DASHBOARD,
            Self::Rigol => ICON_SHOW_CHART,
            Self::Hanmatek => ICON_ELECTRIC_BOLT,
            Self::Fnirsi => ICON_POWER,
            Self::Fnb58 => ICON_USB,
            Self::Logs => ICON_RECEIPT_LONG,
        }
    }
}

/// Which of the two interfaces is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiMode {
    /// Movable cards (`ui::card_layout` and the page modules next to it).
    #[serde(alias = "classic")]
    Classic,
    /// Fixed pages (`ui::console`).
    #[default]
    #[serde(alias = "new")]
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

impl Default for ConnectionState {
    fn default() -> Self {
        Self::Disconnected
    }
}

impl ConnectionState {
    pub fn label(&self) -> &str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Error(_) => "Error",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Error(message) => Some(message.as_str()),
            _ => None,
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }
}
