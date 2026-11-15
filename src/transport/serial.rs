//! Serial transports: request/response framing for Modbus RTU devices and raw
//! port access for devices that stream frames unsolicited.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serialport::{ClearBuffer, DataBits, Parity, SerialPort, StopBits, available_ports};
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct SerialConfig {
    pub port: String,
    pub baud: u32,
    pub timeout: Duration,
}

impl SerialConfig {
    pub fn new(port: impl Into<String>, baud: u32, timeout: Duration) -> Self {
        Self {
            port: port.into(),
            baud,
            timeout,
        }
    }
}

#[derive(Debug, Error)]
pub enum SerialError {
    #[error("failed to open serial port `{port}`: {source}")]
    Open {
        port: String,
        #[source]
        source: serialport::Error,
    },
    #[error("serial I/O on `{port}` failed: {source}")]
    Io {
        port: String,
        #[source]
        source: std::io::Error,
    },
    #[error("serial read timed out after {timeout:?}")]
    Timeout { timeout: Duration },
}

pub trait Transport {
    fn send_and_receive(
        &mut self,
        request: &[u8],
        minimum_response_len: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, SerialError>;
}

/// Concrete serial transport backed by the `serialport` crate.
pub struct SerialTransport {
    config: SerialConfig,
    port: Box<dyn SerialPort>,
}

impl SerialTransport {
    pub fn open(config: SerialConfig) -> Result<Self, SerialError> {
        let port = open_port(&config)?;
        Ok(Self { config, port })
    }

    pub fn list_ports() -> Result<Vec<serialport::SerialPortInfo>, serialport::Error> {
        available_ports()
    }

    fn io_error(&self, source: std::io::Error) -> SerialError {
        SerialError::Io {
            port: self.config.port.clone(),
            source,
        }
    }
}

impl Transport for SerialTransport {
    fn send_and_receive(
        &mut self,
        request: &[u8],
        minimum_response_len: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, SerialError> {
        self.port
            .set_timeout(timeout)
            .map_err(|source| SerialError::Open {
                port: self.config.port.clone(),
                source,
            })?;
        self.port
            .clear(ClearBuffer::All)
            .map_err(|source| self.io_error(source.into()))?;
        self.port
            .write_all(request)
            .map_err(|source| self.io_error(source))?;
        self.port.flush().map_err(|source| self.io_error(source))?;

        let started = Instant::now();
        let mut response = Vec::with_capacity(minimum_response_len.max(8));
        let mut scratch = [0_u8; 256];

        loop {
            match self.port.read(&mut scratch) {
                Ok(0) => {}
                Ok(read) => {
                    response.extend_from_slice(&scratch[..read]);
                    if response.len() >= minimum_response_len {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    // A timeout after some bytes were already received is treated
                    // as end-of-frame so upper layers can validate the payload.
                    if response.is_empty() {
                        return Err(SerialError::Timeout { timeout });
                    }
                    break;
                }
                Err(error) => return Err(self.io_error(error)),
            }

            if started.elapsed() >= timeout {
                if response.is_empty() {
                    return Err(SerialError::Timeout { timeout });
                }
                break;
            }
        }

        Ok(response)
    }
}

/// Opens an 8N1 port without flow control. The configured timeout bounds each
/// individual `read` call.
pub fn open_port(config: &SerialConfig) -> Result<Box<dyn SerialPort>, SerialError> {
    serialport::new(&config.port, config.baud)
        .data_bits(DataBits::Eight)
        .parity(Parity::None)
        .stop_bits(StopBits::One)
        .timeout(config.timeout)
        .open()
        .map_err(|source| SerialError::Open {
            port: config.port.clone(),
            source,
        })
}

pub fn format_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn formats_hex_bytes() {
        assert_eq!(format_bytes(&[0x01, 0x03, 0xAF]), "01 03 AF");
    }
}
