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

    pub fn is_ok(&self) -> bool {
        self.raw == 0
    }

    /// Returns named labels for any active protection bits.
    pub fn active_labels(&self) -> Vec<&'static str> {
        let known_bits: &[(u16, &str)] = &[
            (0, "OVP"),
            (1, "OCP"),
            (2, "OPP"),
        ];
        let mut labels: Vec<&str> = known_bits
            .iter()
            .filter(|(bit, _)| self.raw & (1 << bit) != 0)
            .map(|(_, label)| *label)
            .collect();
        // Flag any unknown bits beyond bit 2
        for bit in 3..16 {
            if self.raw & (1 << bit) != 0 {
                labels.push("UNKNOWN");
                break;
            }
        }
        labels
    }
}

impl fmt::Display for ProtectionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_ok() {
            write!(f, "OK")
        } else {
            write!(f, "{}", self.active_labels().join(" | "))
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
