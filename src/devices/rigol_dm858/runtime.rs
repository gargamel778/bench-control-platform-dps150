//! The multimeter's worker as the app sees it: the commands it takes, the events it sends and the
//! handle that joins them. The worker that holds the connection and polls comes with the driver.

use super::model::{Config, Reading};
use crate::core::types::ConnectionState;
use crate::core::worker::{Shutdown, WorkerHandle};

/// What the app asks of the multimeter's worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Opens a connection to the multimeter that `Config` names.
    Connect(Config),
    /// Ends the worker; the handle sends it when it is dropped.
    Shutdown,
}

impl Shutdown for Command {
    const SHUTDOWN: Self = Self::Shutdown;
}

/// What the multimeter's worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    ConnectionStateChanged(ConnectionState),
    /// The last reading of a poll.
    Reading(Reading),
}

/// The app's end of the multimeter's worker.
pub type MultimeterHandle = WorkerHandle<Command, Event>;
