//! FNIRSI IPS3608 driver.
//!
//! The IPS3608 speaks FNIRSI's DPS-150 binary protocol over a USB CDC port.
//! Once a session is open the device pushes telemetry frames on its own
//! (~550 ms period). This driver skips those and polls the `0xFF` full-state
//! dump instead, which carries every value the UI shows in a single reply.

use std::io::{ErrorKind, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use serialport::SerialPort;
use thiserror::Error;

use crate::devices::fnirsi::model::{FnirsiSnapshot, MemoryPreset, PRESET_COUNT, is_ips3608};
use crate::protocol::fnirsi::{self, Frame, FrameParser};
use crate::transport::serial::{SerialConfig, SerialError, format_bytes, io_cause, open_port};

const REG_VOLTAGE_SETPOINT: u8 = 0xC1;
const REG_CURRENT_SETPOINT: u8 = 0xC2;
/// M1 voltage; each slot is a voltage/current register pair.
const REG_PRESET_BASE: u8 = 0xC5;
const REG_OVP: u8 = 0xD1;
const REG_OCP: u8 = 0xD2;
const REG_OPP: u8 = 0xD3;
const REG_OUTPUT: u8 = 0xDB;
const REG_MODEL: u8 = 0xDE;
const REG_STATE_DUMP: u8 = 0xFF;

pub const VOLTAGE_LIMIT: f32 = 36.0;
pub const CURRENT_LIMIT: f32 = 8.2;

/// CDC ignores the line rate; 9600 matches the vendor software.
const BAUD: u32 = 9_600;
/// Upper bound for one blocking `read`, so reply deadlines are honoured.
const READ_SLICE: Duration = Duration::from_millis(20);
/// Pause after opening the session before the first request.
const SESSION_SETTLE: Duration = Duration::from_millis(100);
/// Spacing after each write; other IPS3608 tools use 50-100 ms.
const WRITE_GAP: Duration = Duration::from_millis(50);

#[derive(Debug, Error)]
pub enum DeviceError {
    #[error(transparent)]
    Serial(#[from] SerialError),
    /// The same text as `SerialError::Io`.
    #[error("serial I/O failed: {}", io_cause(.0))]
    Io(#[from] std::io::Error),
    #[error("no reply for register {register:#04x} within {timeout:?}")]
    Timeout { register: u8, timeout: Duration },
    #[error("state dump too short: {len} bytes")]
    ShortDump { len: usize },
    #[error("invalid {field} value {value}: expected a finite, non-negative number")]
    InvalidEngineeringValue { field: &'static str, value: f32 },
    #[error("the supply on this port reports the model {model:?}, not an IPS3608")]
    OtherModel { model: String },
}

/// Typed access to the IPS3608 register map on top of a byte stream.
pub struct FnirsiIps3608<P: Read + Write> {
    port: P,
    parser: FrameParser,
    timeout: Duration,
    model: String,
    /// The last read failed: what is left of it, in the port and in the parser, goes before the
    /// next request, so that a late reply is never taken for that request's.
    failed: bool,
}

impl FnirsiIps3608<Box<dyn SerialPort>> {
    pub fn connect(port: impl Into<String>, timeout: Duration) -> Result<Self, DeviceError> {
        let port = open_port(&SerialConfig::new(port, BAUD, READ_SLICE))?;
        let mut device = Self::new(port, timeout);
        device.open_session()?;
        Ok(device)
    }
}

impl<P: Read + Write> FnirsiIps3608<P> {
    pub fn new(port: P, timeout: Duration) -> Self {
        Self {
            port,
            parser: FrameParser::default(),
            timeout,
            model: String::new(),
            failed: false,
        }
    }

    /// Opens the PC session and reads the model name. Other IPS3608 tools
    /// report the front panel stays locked until the session is closed (see
    /// `Drop`); at the bench on 2026-11-19 it did nothing while the app was
    /// connected. Any model but an IPS3608's ends the connect, and dropping
    /// the driver closes the session again: the DPS-150 shares the USB id.
    pub fn open_session(&mut self) -> Result<(), DeviceError> {
        self.send(&fnirsi::session_request(true))?;
        thread::sleep(SESSION_SETTLE);
        let frame = self.read_register(REG_MODEL)?;
        let model = String::from_utf8_lossy(&frame.data).trim().to_string();
        if !is_ips3608(&model) {
            return Err(DeviceError::OtherModel { model });
        }
        self.model = model;
        Ok(())
    }

    pub fn read_snapshot(&mut self) -> Result<FnirsiSnapshot, DeviceError> {
        let frame = self.read_register(REG_STATE_DUMP)?;
        FnirsiSnapshot::from_dump(self.model.clone(), &frame.data).ok_or(DeviceError::ShortDump {
            len: frame.data.len(),
        })
    }

    pub fn set_output_enabled(&mut self, enabled: bool) -> Result<(), DeviceError> {
        self.write(&fnirsi::write_u8_request(REG_OUTPUT, u8::from(enabled)))
    }

    pub fn set_voltage_setpoint(&mut self, value: f32) -> Result<f32, DeviceError> {
        self.write_f32(REG_VOLTAGE_SETPOINT, value, VOLTAGE_LIMIT, "voltage")
    }

    pub fn set_current_setpoint(&mut self, value: f32) -> Result<f32, DeviceError> {
        self.write_f32(REG_CURRENT_SETPOINT, value, CURRENT_LIMIT, "current")
    }

    pub fn set_ovp(&mut self, value: f32) -> Result<f32, DeviceError> {
        self.write_f32(REG_OVP, value, VOLTAGE_LIMIT, "ovp")
    }

    pub fn set_ocp(&mut self, value: f32) -> Result<f32, DeviceError> {
        self.write_f32(REG_OCP, value, CURRENT_LIMIT, "ocp")
    }

    pub fn set_opp(&mut self, value: f32) -> Result<f32, DeviceError> {
        // 36 V x 8.2 A = 295.2 W, which is also the factory OPP setting.
        self.write_f32(REG_OPP, value, VOLTAGE_LIMIT * CURRENT_LIMIT, "opp")
    }

    pub fn set_preset(&mut self, slot: u8, preset: &MemoryPreset) -> Result<(), DeviceError> {
        assert!((slot as usize) < PRESET_COUNT, "preset slot out of range");
        let register = REG_PRESET_BASE + slot * 2;
        self.write_f32(register, preset.voltage, VOLTAGE_LIMIT, "preset_voltage")?;
        self.write_f32(
            register + 1,
            preset.current,
            CURRENT_LIMIT,
            "preset_current",
        )?;
        Ok(())
    }

    fn write_f32(
        &mut self,
        register: u8,
        value: f32,
        max: f32,
        field: &'static str,
    ) -> Result<f32, DeviceError> {
        if !value.is_finite() || value.is_sign_negative() {
            return Err(DeviceError::InvalidEngineeringValue { field, value });
        }
        let clamped = value.min(max);
        self.write(&fnirsi::write_f32_request(register, clamped))?;
        Ok(clamped)
    }

    /// Float writes are not acknowledged; callers read the state dump back.
    fn write(&mut self, frame: &[u8]) -> Result<(), DeviceError> {
        self.send(frame)?;
        thread::sleep(WRITE_GAP);
        Ok(())
    }

    fn send(&mut self, frame: &[u8]) -> Result<(), DeviceError> {
        tracing::debug!(frame = %format_bytes(frame), "FNIRSI TX");
        self.port.write_all(frame)?;
        self.port.flush()?;
        Ok(())
    }

    /// Requests one register and waits for its reply, discarding the
    /// telemetry frames the device pushes in between. After a failed read it
    /// first drops what is left of that one.
    fn read_register(&mut self, register: u8) -> Result<Frame, DeviceError> {
        if self.failed {
            self.drop_leftovers()?;
        }
        let read = self.exchange(register);
        self.failed = read.is_err();
        read
    }

    /// The bytes the port holds now and the parser's bytes and frames: nothing
    /// in them answers a request still to be sent. Reads until the port has
    /// nothing within `READ_SLICE`, or for at most the reply timeout while the
    /// device keeps pushing.
    fn drop_leftovers(&mut self) -> Result<(), DeviceError> {
        self.parser = FrameParser::default();
        let deadline = Instant::now() + self.timeout;
        let mut scratch = [0_u8; 512];
        while Instant::now() < deadline {
            match self.port.read(&mut scratch) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error)
                    if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) =>
                {
                    break;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn exchange(&mut self, register: u8) -> Result<Frame, DeviceError> {
        self.send(&fnirsi::read_request(register))?;
        let deadline = Instant::now() + self.timeout;
        let mut scratch = [0_u8; 512];
        loop {
            while let Some(frame) = self.parser.next_frame() {
                if frame.register == register {
                    return Ok(frame);
                }
            }
            if Instant::now() >= deadline {
                return Err(DeviceError::Timeout {
                    register,
                    timeout: self.timeout,
                });
            }
            match self.port.read(&mut scratch) {
                Ok(read) => self.parser.push(&scratch[..read]),
                Err(error)
                    if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl<P: Read + Write> Drop for FnirsiIps3608<P> {
    fn drop(&mut self) {
        // Closing the session hands control back to the front panel. Best
        // effort: the port may already be gone after an unplug.
        let _ = self.send(&fnirsi::session_request(false));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{DeviceError, FnirsiIps3608};
    use crate::devices::fnirsi::fake::{device_frame, fake_device};
    use crate::devices::fnirsi::model::{MemoryPreset, sample_dump_bytes};

    #[test]
    fn reads_model_and_dump_between_pushed_telemetry() {
        let mut incoming = device_frame(0xC4, &30.9_f32.to_le_bytes());
        incoming.extend(device_frame(0xDE, b"IPS3608"));
        incoming.extend(device_frame(0xC3, &[0; 12]));
        incoming.extend(device_frame(0xFF, &sample_dump_bytes()));
        let (mut device, written) = fake_device(incoming);

        device.open_session().unwrap();
        let snapshot = device.read_snapshot().unwrap();
        assert_eq!(snapshot.model, "IPS3608");
        assert!((snapshot.ovp - 36.0).abs() < 1e-3);

        assert_eq!(
            *written.lock(),
            vec![
                0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02, // open session
                0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF, // read model
                0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00, // read state dump
            ]
        );
    }

    /// A supply that shares the USB id, here one that answers as a DPS-150, ends the connect;
    /// dropping the driver, as `connect` does then, closes the session.
    #[test]
    fn another_model_ends_the_connect_and_closes_the_session() {
        let (mut device, written) = fake_device(device_frame(0xDE, b"DPS-150"));
        let error = device.open_session().unwrap_err();
        assert!(
            matches!(&error, DeviceError::OtherModel { model } if model == "DPS-150"),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "the supply on this port reports the model \"DPS-150\", not an IPS3608"
        );
        drop(device);
        assert_eq!(
            *written.lock(),
            vec![
                0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02, // open session
                0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF, // read model
                0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01, // close session
            ]
        );
    }

    #[test]
    fn a_failed_read_or_write_has_the_text_of_the_serial_transport() {
        use std::io::{Error, ErrorKind};

        use crate::transport::serial::SerialError;

        let cases = [
            (ErrorKind::BrokenPipe, "Broken pipe"),
            (ErrorKind::Other, "No such device or address"),
            (ErrorKind::TimedOut, "Operation timed out"),
        ];
        for (kind, text) in cases {
            let device = DeviceError::Io(Error::new(kind, text)).to_string();
            let source = Error::new(kind, text);
            assert_eq!(device, SerialError::Io { source }.to_string(), "{text}");
        }
        // The text of the IPS3608's log at the bench on 2026-11-19, "serial I/O failed: Broken
        // pipe", now says what happened.
        let pulled = DeviceError::Io(Error::new(ErrorKind::BrokenPipe, "Broken pipe"));
        assert_eq!(
            pulled.to_string(),
            "serial I/O failed: the port is gone (Broken pipe)"
        );
    }

    #[test]
    fn missing_reply_times_out() {
        let (mut device, _) = fake_device(device_frame(0xC3, &[0; 12]));
        let err = device.read_snapshot().unwrap_err();
        assert!(matches!(err, DeviceError::Timeout { register: 0xFF, .. }));
    }

    /// A dump that arrives after its deadline is dropped before the next request: the next read
    /// gets its own reply, and every later one too.
    #[test]
    fn a_reply_after_its_deadline_is_not_taken_for_the_next_one() {
        let dump = |voltage: f32| {
            let mut dump = sample_dump_bytes();
            // The voltage setpoint at byte 4 of the dump (`DUMP_VOLTAGE_SETPOINT` in model.rs).
            dump[4..8].copy_from_slice(&voltage.to_le_bytes());
            device_frame(0xFF, &dump)
        };
        let (mut device, _) = fake_device(Vec::new());
        assert!(matches!(
            device.read_snapshot(),
            Err(DeviceError::Timeout { register: 0xFF, .. })
        ));
        // The late reply arrives, half a frame of the next push after it; then each request gets
        // its own reply.
        device.port.incoming.extend(dump(1.0));
        device.port.incoming.extend(&dump(9.9)[..5]);
        device.port.answers.extend([dump(2.0), dump(3.0)]);
        assert_eq!(device.read_snapshot().unwrap().voltage_setpoint, 2.0);
        assert_eq!(device.read_snapshot().unwrap().voltage_setpoint, 3.0);
    }

    #[test]
    fn voltage_writes_are_clamped_to_limit() {
        let (mut device, written) = fake_device(Vec::new());
        assert_eq!(device.set_voltage_setpoint(40.0).unwrap(), 36.0);
        assert_eq!(
            *written.lock(),
            vec![0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x10, 0x42, 0x17]
        );
    }

    #[test]
    fn invalid_negative_current_is_rejected() {
        let (mut device, written) = fake_device(Vec::new());
        let err = device.set_current_setpoint(-0.1).unwrap_err();
        assert!(matches!(
            err,
            DeviceError::InvalidEngineeringValue {
                field: "current",
                ..
            }
        ));
        assert!(written.lock().is_empty());
    }

    #[test]
    fn preset_writes_target_register_pair() {
        let (mut device, written) = fake_device(Vec::new());
        device
            .set_preset(
                5,
                &MemoryPreset {
                    voltage: 5.0,
                    current: 1.0,
                },
            )
            .unwrap();
        assert_eq!(
            *written.lock(),
            vec![
                0xF1, 0xB1, 0xCF, 0x04, 0x00, 0x00, 0xA0, 0x40, 0xB3, // M6 voltage
                0xF1, 0xB1, 0xD0, 0x04, 0x00, 0x00, 0x80, 0x3F, 0x93, // M6 current
            ]
        );
    }

    #[test]
    fn drop_closes_the_session() {
        let (device, written) = fake_device(Vec::new());
        drop(device);
        assert_eq!(*written.lock(), vec![0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01]);
    }

    /// Talks to a real IPS3608:
    /// `FNIRSI_PORT=/dev/cu.usbmodemXXXX cargo test hardware_round_trip -- --ignored`.
    /// Nudges the voltage setpoint and restores it; refuses while the output is on.
    #[test]
    #[ignore = "needs an IPS3608 on FNIRSI_PORT"]
    fn hardware_round_trip() {
        let port = std::env::var("FNIRSI_PORT").expect("set FNIRSI_PORT");
        let mut device = FnirsiIps3608::connect(port, Duration::from_millis(1000)).unwrap();
        let before = device.read_snapshot().unwrap();
        assert!(before.model.starts_with("IPS"), "model {}", before.model);
        assert!(!before.output_enabled, "turn the output off first");
        let nudged = if before.voltage_setpoint < 30.0 {
            before.voltage_setpoint + 0.5
        } else {
            before.voltage_setpoint - 0.5
        };
        device.set_voltage_setpoint(nudged).unwrap();
        let after = device.read_snapshot().unwrap();
        device
            .set_voltage_setpoint(before.voltage_setpoint)
            .unwrap();
        let restored = device.read_snapshot().unwrap();

        assert!((after.voltage_setpoint - nudged).abs() < 1e-3);
        assert!((restored.voltage_setpoint - before.voltage_setpoint).abs() < 1e-3);
    }
}
