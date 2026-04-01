use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTab {
    Overview,
    Rigol,
    Hanmatek,
    Logs,
}

impl AppTab {
    pub const ALL: [AppTab; 4] = [
        AppTab::Overview,
        AppTab::Rigol,
        AppTab::Hanmatek,
        AppTab::Logs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Rigol => "Oscilloscope",
            Self::Hanmatek => "Power Supply",
            Self::Logs => "Logs",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Overview => "\u{25C9}",   // ◉
            Self::Rigol => "\u{223F}",      // ∿
            Self::Hanmatek => "\u{26A1}",   // ⚡
            Self::Logs => "\u{2630}",       // ☰
        }
    }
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
