use std::sync::Arc;

/// Asks the UI to draw a frame, so that it drains the new event. Every worker calls it after
/// each event it sends.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A page of the app: a device's, by its id in the device list, or the Logs page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Device(&'static str),
    Logs,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

impl ConnectionState {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }
}
