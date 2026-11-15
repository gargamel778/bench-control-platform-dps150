//! Hanmatek HM310T driver.
//!
//! This driver maps engineering values from the UI onto the device's Modbus
//! register map and vice versa.

use std::time::Duration;

use thiserror::Error;

use crate::devices::hanmatek::model::{MemoryPreset, PRESET_COUNT, ProtectionStatus};
use crate::protocol::modbus::{ModbusClient, ModbusError};
use crate::transport::serial::{SerialConfig, SerialError, SerialTransport, Transport};

const REG_OUTPUT: u16 = 0x0001;
const REG_PROTECTION_STATUS: u16 = 0x0002;
const REG_MODEL: u16 = 0x0003;
const REG_VOLTAGE_DISPLAY: u16 = 0x0010;
const REG_CURRENT_DISPLAY: u16 = 0x0011;
const REG_POWER_DISPLAY_HIGH: u16 = 0x0012;
const REG_OVP: u16 = 0x0020;
const REG_OCP: u16 = 0x0021;
const REG_OPP_HIGH: u16 = 0x0022;
const REG_VOLTAGE_SETPOINT: u16 = 0x0030;
const REG_CURRENT_SETPOINT: u16 = 0x0031;
const REG_PRESET_BASE: u16 = 0x1000;
const REG_PRESET_STRIDE: u16 = 0x0010;
const REG_BUZZER: u16 = 0x8804;
const REG_COMM_ADDRESS: u16 = 0x9999;

pub const VOLTAGE_LIMIT: f32 = 30.0;
pub const CURRENT_LIMIT: f32 = 10.0;
#[derive(Debug, Error)]
pub enum DeviceError {
    #[error(transparent)]
    Serial(#[from] SerialError),
    #[error(transparent)]
    Modbus(#[from] ModbusError),
    #[error("invalid {field} value {value}: expected a finite, non-negative number")]
    InvalidEngineeringValue { field: &'static str, value: f32 },
    #[error("unsupported communication address value {value}")]
    InvalidCommAddress { value: u16 },
}

/// Typed access to the HM310T register map on top of a generic transport.
pub struct HanmatekHm310t<T: Transport> {
    client: ModbusClient<T>,
}

impl HanmatekHm310t<SerialTransport> {
    pub fn connect(
        port: impl Into<String>,
        baud: u32,
        slave: u8,
        timeout: Duration,
    ) -> Result<Self, DeviceError> {
        let transport = SerialTransport::open(SerialConfig::new(port, baud, timeout))?;
        let mut device = Self::new(transport, slave, timeout);
        device.is_output_enabled()?;
        Ok(device)
    }
}

impl<T: Transport> HanmatekHm310t<T> {
    pub fn new(transport: T, slave: u8, timeout: Duration) -> Self {
        Self {
            client: ModbusClient::new(transport, slave, timeout),
        }
    }

    pub fn is_output_enabled(&mut self) -> Result<bool, DeviceError> {
        Ok(self.client.read_holding_register(REG_OUTPUT)? != 0)
    }

    pub fn set_output_enabled(&mut self, enabled: bool) -> Result<(), DeviceError> {
        self.client
            .write_single_register(REG_OUTPUT, if enabled { 1 } else { 0 })?;
        Ok(())
    }

    pub fn get_voltage_setpoint(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_VOLTAGE_SETPOINT)? as f32 / 100.0)
    }

    pub fn set_voltage_setpoint(&mut self, value: f32) -> Result<u16, DeviceError> {
        let encoded = clamp_and_encode(value, VOLTAGE_LIMIT, 100.0, "voltage")?;
        self.client
            .write_single_register(REG_VOLTAGE_SETPOINT, encoded)?;
        Ok(encoded)
    }

    pub fn get_current_setpoint(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_CURRENT_SETPOINT)? as f32 / 1000.0)
    }

    pub fn set_current_setpoint(&mut self, value: f32) -> Result<u16, DeviceError> {
        let encoded = clamp_and_encode(value, CURRENT_LIMIT, 1000.0, "current")?;
        self.client
            .write_single_register(REG_CURRENT_SETPOINT, encoded)?;
        Ok(encoded)
    }

    pub fn get_voltage_display(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_VOLTAGE_DISPLAY)? as f32 / 100.0)
    }

    pub fn get_current_display(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_CURRENT_DISPLAY)? as f32 / 1000.0)
    }

    pub fn get_power_display(&mut self) -> Result<f32, DeviceError> {
        Ok(self.read_u32(REG_POWER_DISPLAY_HIGH)? as f32 / 1000.0)
    }

    pub fn get_protection_status(&mut self) -> Result<ProtectionStatus, DeviceError> {
        Ok(ProtectionStatus::new(
            self.client.read_holding_register(REG_PROTECTION_STATUS)?,
        ))
    }

    pub fn get_comm_address(&mut self) -> Result<u8, DeviceError> {
        let value = self.client.read_holding_register(REG_COMM_ADDRESS)?;
        u8::try_from(value).map_err(|_| DeviceError::InvalidCommAddress { value })
    }

    pub fn get_ovp(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_OVP)? as f32 / 100.0)
    }

    pub fn set_ovp(&mut self, value: f32) -> Result<u16, DeviceError> {
        let encoded = clamp_and_encode(value, VOLTAGE_LIMIT, 100.0, "ovp")?;
        self.client.write_single_register(REG_OVP, encoded)?;
        Ok(encoded)
    }

    pub fn get_ocp(&mut self) -> Result<f32, DeviceError> {
        Ok(self.client.read_holding_register(REG_OCP)? as f32 / 100.0)
    }

    pub fn set_ocp(&mut self, value: f32) -> Result<u16, DeviceError> {
        let encoded = clamp_and_encode(value, CURRENT_LIMIT, 100.0, "ocp")?;
        self.client.write_single_register(REG_OCP, encoded)?;
        Ok(encoded)
    }

    pub fn get_opp(&mut self) -> Result<f32, DeviceError> {
        Ok(self.read_u32(REG_OPP_HIGH)? as f32 / 100.0)
    }

    pub fn set_opp(&mut self, value: f32) -> Result<(), DeviceError> {
        let max = VOLTAGE_LIMIT * CURRENT_LIMIT; // 300 W
        let clamped = validate_and_clamp(value, max, "opp")?;
        let encoded = (clamped * 100.0).round() as u32;
        let high = ((encoded >> 16) & 0xFFFF) as u16;
        let low = (encoded & 0xFFFF) as u16;
        self.client.write_single_register(REG_OPP_HIGH, high)?;
        self.client.write_single_register(REG_OPP_HIGH + 1, low)?;
        Ok(())
    }

    pub fn get_model(&mut self) -> Result<u16, DeviceError> {
        Ok(self.client.read_holding_register(REG_MODEL)?)
    }

    /// Returns `None` when the device doesn't expose the buzzer register
    /// (e.g. some models only allow access via the hidden config menu).
    pub fn try_get_buzzer(&mut self) -> Option<bool> {
        self.client
            .read_holding_register(REG_BUZZER)
            .ok()
            .map(|v| v != 0)
    }

    pub fn set_buzzer(&mut self, enabled: bool) -> Result<(), DeviceError> {
        self.client
            .write_single_register(REG_BUZZER, if enabled { 1 } else { 0 })?;
        Ok(())
    }

    pub fn get_preset(&mut self, slot: u8) -> Result<MemoryPreset, DeviceError> {
        assert!((slot as usize) < PRESET_COUNT, "preset slot out of range");
        let base = REG_PRESET_BASE + (slot as u16) * REG_PRESET_STRIDE;
        let regs = self.client.read_holding_registers(base, 2)?;
        Ok(MemoryPreset {
            voltage: regs[0] as f32 / 100.0,
            current: regs[1] as f32 / 1000.0,
        })
    }

    pub fn set_preset(&mut self, slot: u8, preset: &MemoryPreset) -> Result<(), DeviceError> {
        assert!((slot as usize) < PRESET_COUNT, "preset slot out of range");
        let base = REG_PRESET_BASE + (slot as u16) * REG_PRESET_STRIDE;
        let v = clamp_and_encode(preset.voltage, VOLTAGE_LIMIT, 100.0, "preset_voltage")?;
        let i = clamp_and_encode(preset.current, CURRENT_LIMIT, 1000.0, "preset_current")?;
        self.client.write_single_register(base, v)?;
        self.client.write_single_register(base + 1, i)?;
        Ok(())
    }

    pub fn get_all_presets(&mut self) -> Result<[MemoryPreset; PRESET_COUNT], DeviceError> {
        let mut presets = [MemoryPreset::default(); PRESET_COUNT];
        for (i, preset) in presets.iter_mut().enumerate() {
            *preset = self.get_preset(i as u8)?;
        }
        Ok(presets)
    }

    fn read_u32(&mut self, high_register: u16) -> Result<u32, DeviceError> {
        let values = self.client.read_holding_registers(high_register, 2)?;
        Ok(join_u32(values[0], values[1]))
    }
}

fn clamp_and_encode(
    value: f32,
    max: f32,
    scale: f32,
    field: &'static str,
) -> Result<u16, DeviceError> {
    // The device expects scaled integer register values. Clamping here keeps UI
    // inputs safe while still preserving the user's intent near the supported limit.
    let clamped = validate_and_clamp(value, max, field)?;
    let encoded = (clamped * scale).round();
    if encoded < 0.0 || encoded > u16::MAX as f32 {
        return Err(DeviceError::InvalidEngineeringValue { field, value });
    }
    Ok(encoded as u16)
}

fn validate_and_clamp(value: f32, max: f32, field: &'static str) -> Result<f32, DeviceError> {
    if !value.is_finite() || value.is_sign_negative() {
        return Err(DeviceError::InvalidEngineeringValue { field, value });
    }
    Ok(value.min(max))
}

pub fn join_u32(high: u16, low: u16) -> u32 {
    ((high as u32) << 16) | low as u32
}

#[cfg(test)]
pub fn split_u32(value: u32) -> (u16, u16) {
    (((value >> 16) & 0xFFFF) as u16, (value & 0xFFFF) as u16)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{DeviceError, HanmatekHm310t, join_u32, split_u32};
    use crate::protocol::modbus::FakeTransport;

    #[test]
    fn joins_and_splits_u32_values() {
        assert_eq!(join_u32(0x1234, 0x5678), 0x1234_5678);
        assert_eq!(split_u32(0x1234_5678), (0x1234, 0x5678));
    }

    #[test]
    fn voltage_writes_are_clamped_to_limit() {
        let fake = FakeTransport::with_responses(vec![Ok(vec![
            0x01, 0x06, 0x00, 0x30, 0x0B, 0xB8, 0x8E, 0x87,
        ])]);
        let mut device = HanmatekHm310t::new(fake, 1, Duration::from_millis(250));
        let encoded = device.set_voltage_setpoint(40.0).unwrap();
        assert_eq!(encoded, 3000);
    }

    #[test]
    fn invalid_negative_current_is_rejected() {
        let fake = FakeTransport::default();
        let mut device = HanmatekHm310t::new(fake, 1, Duration::from_millis(250));
        let err = device.set_current_setpoint(-0.1).unwrap_err();
        assert!(matches!(
            err,
            DeviceError::InvalidEngineeringValue {
                field: "current",
                ..
            }
        ));
    }

    #[test]
    fn reads_power_display_from_two_registers() {
        let fake = FakeTransport::with_responses(vec![Ok(vec![
            0x01, 0x03, 0x04, 0x00, 0x00, 0x13, 0x88, 0xF7, 0x65,
        ])]);
        let mut device = HanmatekHm310t::new(fake, 1, Duration::from_millis(250));
        let power = device.get_power_display().unwrap();
        assert!((power - 5.0).abs() < f32::EPSILON);
    }
}
