//! The supply kind: the contract every supply driver implements
//! (`SupplyDriver`), what a supply is (`SupplyInfo`) and what it reports
//! (`SupplyData`).

use std::fmt;

mod model;
pub mod worker;

pub use model::*;

/// A failed read or write: the driver's error text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupplyError(pub String);

impl fmt::Display for SupplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SupplyError {}

/// A connected supply. Each call does its I/O at once; dropping the driver
/// ends the connection.
pub trait SupplyDriver: Send {
    fn read(&mut self, depth: Depth) -> Result<SupplyData, SupplyError>;
    fn write(&mut self, write: Write) -> Result<Written, SupplyError>;
}

/// Opens a supply with the values of its connection parameters.
#[expect(dead_code, reason = "no device list holds a supply's connect yet")]
pub type Connect = fn(&ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError>;
