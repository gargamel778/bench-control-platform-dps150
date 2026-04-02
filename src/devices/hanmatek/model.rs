//! Hanmatek device configuration and snapshot types.

use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HanmatekConfig {
    pub port: String,
    pub baud: u32,
    pub slave: u8,
    pub timeout_ms: u64,
}

impl HanmatekConfig {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectionStatus {
    raw: u16,
}

impl ProtectionStatus {
    pub fn new(raw: u16) -> Self {
        Self { raw }
    }

    pub fn active_bits(&self) -> Vec<String> {
        (0..16)
            .filter(|bit| self.raw & (1 << bit) != 0)
            .map(|bit| format!("bit{bit}"))
            .collect()
    }
}

impl fmt::Display for ProtectionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bits = self.active_bits();
        if bits.is_empty() {
            write!(
                f,
                "0x{:04X} (no active protection bits; decoding provisional)",
                self.raw
            )
        } else {
            write!(
                f,
                "0x{:04X} (active: {}; decoding provisional)",
                self.raw,
                bits.join(", ")
            )
        }
    }
}

/// Snapshot of the values shown on the Hanmatek page.
#[derive(Debug, Clone)]
pub struct HanmatekSnapshot {
    pub output_enabled: bool,
    pub voltage_setpoint: f32,
    pub current_setpoint: f32,
    pub voltage_display: f32,
    pub current_display: f32,
    pub power_display: f32,
    pub protection_status: ProtectionStatus,
    pub communication_address: u8,
    pub ovp: f32,
    pub ocp: f32,
    pub opp: f32,
}
