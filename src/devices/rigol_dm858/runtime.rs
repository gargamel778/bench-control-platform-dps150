//! The multimeter's worker as the app sees it: the commands it takes, the events it sends and the
//! handle that joins them. The worker that holds the connection and polls comes with the driver.

use super::model::{Config, Identity, Reading, Setup};
use crate::core::types::ConnectionState;
use crate::core::worker::{Shutdown, WorkerHandle};

/// What the app asks of the multimeter's worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Opens a connection to the multimeter that `Config` names.
    Connect(Config),
    /// Closes the connection, which frees the multimeter's keys.
    Disconnect,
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
    /// What the multimeter says of itself.
    Identity(Identity),
    /// Its function, range and rate as read; `None` while it is in a function whose setup the
    /// driver does not read.
    Setup(Option<Setup>),
    /// The last reading of a poll.
    Reading(Reading),
    /// A poll that failed, with what went wrong.
    PollFailed(String),
}

/// The app's end of the multimeter's worker.
pub type MultimeterHandle = WorkerHandle<Command, Event>;
