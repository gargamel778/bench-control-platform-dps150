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
            (3, "OTP"),
            (4, "SCP"),
        ];
        let mut labels: Vec<&str> = known_bits
            .iter()
            .filter(|(bit, _)| self.raw & (1 << bit) != 0)
            .map(|(_, label)| *label)
            .collect();
        // Flag any unknown bits beyond bit 4
        for bit in 5..16 {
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

/// Number of memory preset slots on the device.
pub const PRESET_COUNT: usize = 6;

/// A single memory preset slot (M1–M6) stored on the device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryPreset {
    pub voltage: f32,
    pub current: f32,
}

impl Default for MemoryPreset {
    fn default() -> Self {
        Self {
            voltage: 0.0,
            current: 0.0,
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
    pub model_id: u16,
    /// `None` when the device doesn't expose the buzzer register.
    pub buzzer_enabled: Option<bool>,
    pub presets: [MemoryPreset; PRESET_COUNT],
}
