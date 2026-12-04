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
    /// The port's name is left out: the log line starts with the device's id, and the page's
    /// Connection section shows the port.
    #[error("serial I/O failed: {}", io_cause(.source))]
    Io {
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

    fn io_error(source: std::io::Error) -> SerialError {
        SerialError::Io { source }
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
            .map_err(|source| Self::io_error(source.into()))?;
        self.port.write_all(request).map_err(Self::io_error)?;
        self.port.flush().map_err(Self::io_error)?;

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
                Err(error) => return Err(Self::io_error(error)),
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

/// What the system says when a serial port's device is gone, as the `serialport` crate passes it
/// on. On macOS and Linux the crate builds every I/O error with `io::Error::new` from its own
/// kind and nix's text of the errno (`posix/tty.rs`, `posix/poll.rs` and `posix/error.rs` of
/// serialport 4.9), so no raw OS error is left to compare: the kind and the text are.
///
/// Seen at the bench on 2026-11-19 on macOS, as log texts, when the USB plugs were pulled:
/// - "Broken pipe" (the IPS3608). The crate gives it as `ErrorKind::BrokenPipe` when `poll`
///   reports `POLLHUP` or `POLLNVAL` before a read or a write (`wait_fd` in `posix/poll.rs`), and
///   as `ErrorKind::Other` with that text for an `EPIPE` from `write`.
/// - "No such device or address" (the HM310T): `ENXIO`, which the crate gives as
///   `ErrorKind::Other` with nix's text (`From<nix::Error>` in `posix/error.rs`).
///
/// Not seen, taken from the OS's error list: "No such device", `ENODEV`, which the crate gives
/// the same way. On Windows the crate's errors differ, and none of them is counted here.
const GONE: [&str; 3] = ["Broken pipe", "No such device or address", "No such device"];

/// Whether a failed read or write of a serial port says that the port is gone, as when its USB
/// plug is pulled. A timeout or any other error is not.
pub fn port_is_gone(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::BrokenPipe => true,
        ErrorKind::Other => GONE.contains(&error.to_string().as_str()),
        _ => false,
    }
}

/// The cause of a failed read or write of a serial port as an error text gives it: "the port is
/// gone (<system text>)" for one that `port_is_gone`, else the system's text. It has no ": ",
/// so that a tab, which shows the part after the last ": ", shows all of it.
pub fn io_cause(error: &std::io::Error) -> String {
    if port_is_gone(error) {
        format!("the port is gone ({error})")
    } else {
        error.to_string()
    }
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
    use std::io::{Error, ErrorKind};
    use std::time::Duration;

    use super::{SerialError, format_bytes, port_is_gone};

    #[test]
    fn formats_hex_bytes() {
        assert_eq!(format_bytes(&[0x01, 0x03, 0xAF]), "01 03 AF");
    }

    /// The errors as the `serialport` crate builds them on macOS and Linux: its kind and nix's
    /// text of the errno, no raw OS error.
    fn io(kind: ErrorKind, text: &str) -> SerialError {
        SerialError::Io {
            source: Error::new(kind, text),
        }
    }

    #[test]
    fn a_pulled_port_reads_as_gone_with_the_systems_text() {
        let cases = [
            // The two texts seen at the bench on 2026-11-19 on macOS.
            (ErrorKind::BrokenPipe, "Broken pipe"),
            (ErrorKind::Other, "Broken pipe"),
            (ErrorKind::Other, "No such device or address"),
            // From the OS's error list, not seen.
            (ErrorKind::Other, "No such device"),
        ];
        for (kind, text) in cases {
            assert!(port_is_gone(&Error::new(kind, text)), "{kind:?} {text}");
            assert_eq!(
                io(kind, text).to_string(),
                format!("serial I/O failed: the port is gone ({text})")
            );
        }
    }

    #[test]
    fn a_timeout_and_other_io_errors_keep_their_own_text() {
        let cases = [
            (ErrorKind::TimedOut, "Operation timed out"),
            (ErrorKind::Other, "I/O error"),
            (ErrorKind::PermissionDenied, "Permission denied"),
            (ErrorKind::NotFound, "No such device"),
        ];
        for (kind, text) in cases {
            assert!(!port_is_gone(&Error::new(kind, text)), "{kind:?} {text}");
            assert_eq!(
                io(kind, text).to_string(),
                format!("serial I/O failed: {text}")
            );
        }
        let timeout = SerialError::Timeout {
            timeout: Duration::from_millis(300),
        };
        assert_eq!(timeout.to_string(), "serial read timed out after 300ms");
    }
}
