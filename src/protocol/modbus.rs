//! Modbus RTU client and frame helpers.
//!
//! The Hanmatek integration currently uses only holding-register reads and
//! single-register writes, but the transport and parser are structured so new
//! serial Modbus devices can reuse this layer.

use std::time::{Duration, Instant};

#[cfg(test)]
use std::collections::{BTreeMap, VecDeque};
#[cfg(test)]
use std::sync::{Arc, Mutex};

use thiserror::Error;

use crate::transport::serial::{SerialError, Transport, format_bytes};

const FN_READ_HOLDING_REGISTERS: u8 = 0x03;
const FN_WRITE_SINGLE_REGISTER: u8 = 0x06;

#[derive(Debug, Error)]
pub enum ModbusError {
    #[error(transparent)]
    Serial(#[from] SerialError),
    #[error("invalid register count {count}; expected 1..=125")]
    InvalidRegisterCount { count: u16 },
    #[error("short Modbus frame: expected at least {expected} bytes, received {actual}")]
    ShortFrame { expected: usize, actual: usize },
    #[error("CRC mismatch: expected {expected:#06x}, actual {actual:#06x}")]
    InvalidCrc { expected: u16, actual: u16 },
    #[error("unexpected slave address in response: expected {expected}, actual {actual}")]
    UnexpectedSlave { expected: u8, actual: u8 },
    #[error("unexpected function code in response: expected {expected:#04x}, actual {actual:#04x}")]
    UnexpectedFunction { expected: u8, actual: u8 },
    #[error("malformed payload: {details}")]
    MalformedPayload { details: String },
    #[error("Modbus exception {code:#04x}: {message}")]
    Exception { code: u8, message: &'static str },
}

pub struct ModbusClient<T: Transport> {
    slave: u8,
    timeout: Duration,
    transport: T,
}

impl<T: Transport> ModbusClient<T> {
    pub fn new(transport: T, slave: u8, timeout: Duration) -> Self {
        Self {
            slave,
            timeout,
            transport,
        }
    }

    #[cfg(test)]
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn read_holding_register(&mut self, address: u16) -> Result<u16, ModbusError> {
        let values = self.read_holding_registers(address, 1)?;
        Ok(values[0])
    }

    pub fn read_holding_registers(
        &mut self,
        address: u16,
        count: u16,
    ) -> Result<Vec<u16>, ModbusError> {
        if !(1..=125).contains(&count) {
            return Err(ModbusError::InvalidRegisterCount { count });
        }

        let request = build_read_request(self.slave, address, count);
        let minimum_response_len = 5 + count as usize * 2;
        let response = self.exchange(
            &request,
            minimum_response_len,
            FN_READ_HOLDING_REGISTERS,
            Some(count),
        )?;

        let byte_count = response[2] as usize;
        let payload = &response[3..3 + byte_count];
        Ok(payload
            .chunks_exact(2)
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect())
    }

    pub fn write_single_register(&mut self, address: u16, value: u16) -> Result<(), ModbusError> {
        let request = build_write_single_request(self.slave, address, value);
        let response = self.exchange(&request, 8, FN_WRITE_SINGLE_REGISTER, None)?;

        let echoed_address = u16::from_be_bytes([response[2], response[3]]);
        let echoed_value = u16::from_be_bytes([response[4], response[5]]);
        if echoed_address != address || echoed_value != value {
            return Err(ModbusError::MalformedPayload {
                details: format!(
                    "write response echoed address/value {:04X}/{:04X} instead of {:04X}/{:04X}",
                    echoed_address, echoed_value, address, value
                ),
            });
        }

        Ok(())
    }

    fn exchange(
        &mut self,
        request: &[u8],
        minimum_response_len: usize,
        expected_function: u8,
        expected_count: Option<u16>,
    ) -> Result<Vec<u8>, ModbusError> {
        let started = Instant::now();
        let response =
            self.transport
                .send_and_receive(request, minimum_response_len, self.timeout)?;
        let parsed = parse_response(self.slave, expected_function, &response, expected_count)?;
        tracing::debug!(
            slave = self.slave,
            function = expected_function,
            elapsed_ms = started.elapsed().as_millis(),
            request = %format_bytes(request),
            response = %format_bytes(&response),
            "modbus exchange complete"
        );
        Ok(parsed)
    }
}

pub fn build_read_request(slave: u8, address: u16, count: u16) -> Vec<u8> {
    let mut frame = vec![slave, FN_READ_HOLDING_REGISTERS];
    frame.extend_from_slice(&address.to_be_bytes());
    frame.extend_from_slice(&count.to_be_bytes());
    append_crc(&mut frame);
    frame
}

pub fn build_write_single_request(slave: u8, address: u16, value: u16) -> Vec<u8> {
    let mut frame = vec![slave, FN_WRITE_SINGLE_REGISTER];
    frame.extend_from_slice(&address.to_be_bytes());
    frame.extend_from_slice(&value.to_be_bytes());
    append_crc(&mut frame);
    frame
}

pub fn parse_response(
    expected_slave: u8,
    expected_function: u8,
    response: &[u8],
    expected_count: Option<u16>,
) -> Result<Vec<u8>, ModbusError> {
    if response.len() < 5 {
        return Err(ModbusError::ShortFrame {
            expected: 5,
            actual: response.len(),
        });
    }

    // Validate the CRC before trusting any framing fields so garbage bytes or
    // partial serial reads do not look like valid payloads.
    let data_len = response.len() - 2;
    let actual_crc = u16::from_le_bytes([response[data_len], response[data_len + 1]]);
    let expected_crc = crc16_modbus(&response[..data_len]);
    if actual_crc != expected_crc {
        return Err(ModbusError::InvalidCrc {
            expected: expected_crc,
            actual: actual_crc,
        });
    }

    let actual_slave = response[0];
    if actual_slave != expected_slave {
        return Err(ModbusError::UnexpectedSlave {
            expected: expected_slave,
            actual: actual_slave,
        });
    }

    let actual_function = response[1];
    if actual_function == (expected_function | 0x80) {
        let code = *response.get(2).ok_or(ModbusError::ShortFrame {
            expected: 5,
            actual: response.len(),
        })?;
        return Err(ModbusError::Exception {
            code,
            message: exception_message(code),
        });
    }

    if actual_function != expected_function {
        return Err(ModbusError::UnexpectedFunction {
            expected: expected_function,
            actual: actual_function,
        });
    }

    match expected_function {
        FN_READ_HOLDING_REGISTERS => {
            let byte_count = response[2] as usize;
            let expected_len = 3 + byte_count + 2;
            if response.len() != expected_len {
                return Err(ModbusError::ShortFrame {
                    expected: expected_len,
                    actual: response.len(),
                });
            }
            if let Some(count) = expected_count {
                let expected_byte_count = count as usize * 2;
                if byte_count != expected_byte_count {
                    return Err(ModbusError::MalformedPayload {
                        details: format!(
                            "expected {} data bytes for {} registers, got {}",
                            expected_byte_count, count, byte_count
                        ),
                    });
                }
            }
        }
        FN_WRITE_SINGLE_REGISTER => {
            if response.len() != 8 {
                return Err(ModbusError::ShortFrame {
                    expected: 8,
                    actual: response.len(),
                });
            }
        }
        _ => {}
    }

    Ok(response.to_vec())
}

pub fn append_crc(frame: &mut Vec<u8>) {
    let crc = crc16_modbus(frame);
    frame.extend_from_slice(&crc.to_le_bytes());
}

/// Standard Modbus CRC-16 implementation used for RTU frames.
pub fn crc16_modbus(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for byte in bytes {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn exception_message(code: u8) -> &'static str {
    match code {
        0x01 => "illegal function",
        0x02 => "illegal data address",
        0x03 => "illegal data value",
        0x04 => "slave device failure",
        0x05 => "acknowledge",
        0x06 => "slave device busy",
        0x08 => "memory parity error",
        0x0A => "gateway path unavailable",
        0x0B => "gateway target failed to respond",
        _ => "unknown Modbus exception",
    }
}

#[cfg(test)]
#[derive(Default)]
pub struct FakeTransport {
    responses: VecDeque<Result<Vec<u8>, SerialError>>,
    pub requests: Vec<Vec<u8>>,
}

#[cfg(test)]
impl FakeTransport {
    pub fn with_responses(responses: Vec<Result<Vec<u8>, SerialError>>) -> Self {
        Self {
            responses: responses.into(),
            requests: Vec::new(),
        }
    }
}

#[cfg(test)]
impl Transport for FakeTransport {
    fn send_and_receive(
        &mut self,
        request: &[u8],
        _minimum_response_len: usize,
        _timeout: Duration,
    ) -> Result<Vec<u8>, SerialError> {
        self.requests.push(request.to_vec());
        self.responses.pop_front().unwrap_or_else(|| Ok(Vec::new()))
    }
}

/// A Modbus RTU slave over a register map. It answers reads of holding
/// registers and single-register writes to its address, keeps what is
/// written, reads a register it does not hold as 0 and records every request
/// in `log`. A read or a write that touches a register of `refusing` gets
/// exception 0x02. Any other request gets no answer (a timeout).
#[cfg(test)]
pub struct FakeModbusDevice {
    slave: u8,
    pub registers: BTreeMap<u16, u16>,
    pub log: Arc<Mutex<Vec<Vec<u8>>>>,
    refused: Vec<u16>,
}

#[cfg(test)]
impl FakeModbusDevice {
    pub fn new(slave: u8, registers: &[(u16, u16)]) -> Self {
        Self {
            slave,
            registers: registers.iter().copied().collect(),
            log: Arc::default(),
            refused: Vec::new(),
        }
    }

    /// The same device, which answers a read or a write that touches one of
    /// `registers` with exception 0x02 (illegal data address), as a slave does
    /// for a register it lacks.
    pub fn refusing(mut self, registers: &[u16]) -> Self {
        self.refused.extend_from_slice(registers);
        self
    }
}

#[cfg(test)]
impl Transport for FakeModbusDevice {
    fn send_and_receive(
        &mut self,
        request: &[u8],
        _minimum_response_len: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, SerialError> {
        self.log.lock().unwrap().push(request.to_vec());
        let valid = request.len() == 8
            && request[0] == self.slave
            && u16::from_le_bytes([request[6], request[7]]) == crc16_modbus(&request[..6]);
        if !valid {
            return Err(SerialError::Timeout { timeout });
        }
        let address = u16::from_be_bytes([request[2], request[3]]);
        // The register count of a read, the new content of a write.
        let value = u16::from_be_bytes([request[4], request[5]]);
        match request[1] {
            FN_READ_HOLDING_REGISTERS => {
                let mut touched = (0..value).map(|offset| address.wrapping_add(offset));
                if touched.any(|register| self.refused.contains(&register)) {
                    let mut response = vec![self.slave, FN_READ_HOLDING_REGISTERS | 0x80, 0x02];
                    append_crc(&mut response);
                    return Ok(response);
                }
                let mut response = vec![self.slave, FN_READ_HOLDING_REGISTERS, (value * 2) as u8];
                for offset in 0..value {
                    let register = address.wrapping_add(offset);
                    let content = self.registers.get(&register).copied().unwrap_or(0);
                    response.extend_from_slice(&content.to_be_bytes());
                }
                append_crc(&mut response);
                Ok(response)
            }
            FN_WRITE_SINGLE_REGISTER => {
                if self.refused.contains(&address) {
                    let mut response = vec![self.slave, FN_WRITE_SINGLE_REGISTER | 0x80, 0x02];
                    append_crc(&mut response);
                    return Ok(response);
                }
                self.registers.insert(address, value);
                Ok(request.to_vec())
            }
            _ => Err(SerialError::Timeout { timeout }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::{
        FakeModbusDevice, FakeTransport, ModbusClient, ModbusError, build_read_request,
        build_write_single_request, crc16_modbus, parse_response,
    };
    use crate::transport::serial::{SerialError, Transport};

    #[test]
    fn a_refused_register_answers_illegal_data_address() {
        const TIMEOUT: Duration = Duration::from_millis(250);
        let device = FakeModbusDevice::new(1, &[(0x0010, 1200), (0x0011, 7)]).refusing(&[0x0011]);
        let log = Arc::clone(&device.log);
        let mut client = ModbusClient::new(device, 1, TIMEOUT);

        // A read that touches the refused register gets the exception, one that does not its
        // answer.
        let error = client.read_holding_registers(0x0010, 2).unwrap_err();
        assert!(
            matches!(error, ModbusError::Exception { code: 0x02, .. }),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "Modbus exception 0x02: illegal data address"
        );
        assert_eq!(client.read_holding_register(0x0010).unwrap(), 1200);
        // Both are logged.
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                build_read_request(1, 0x0010, 2),
                build_read_request(1, 0x0010, 1),
            ]
        );

        // The exception frame: function code 0x03 | 0x80, the code, the CRC.
        let mut device = FakeModbusDevice::new(1, &[]).refusing(&[0x0011]);
        let request = build_read_request(1, 0x0011, 1);
        let response = device.send_and_receive(&request, 7, TIMEOUT).unwrap();
        assert_eq!(response, [0x01, 0x83, 0x02, 0xC0, 0xF1]);
    }

    #[test]
    fn the_fake_device_answers_reads_and_writes_and_records_them() {
        let device = FakeModbusDevice::new(1, &[(0x0010, 1200)]);
        let log = Arc::clone(&device.log);
        let mut client = ModbusClient::new(device, 1, Duration::from_millis(250));

        // 0x0011 is not in the map, so it reads 0.
        assert_eq!(
            client.read_holding_registers(0x0010, 2).unwrap(),
            vec![1200, 0]
        );
        client.write_single_register(0x0030, 1210).unwrap();
        assert_eq!(client.read_holding_register(0x0030).unwrap(), 1210);

        assert_eq!(
            *log.lock().unwrap(),
            vec![
                build_read_request(1, 0x0010, 2),
                build_write_single_request(1, 0x0030, 1210),
                build_read_request(1, 0x0030, 1),
            ]
        );
    }

    #[test]
    fn crc_matches_known_vector() {
        let crc = crc16_modbus(&[0x01, 0x03, 0x00, 0x01, 0x00, 0x01]);
        assert_eq!(crc, 0xCAD5);
    }

    #[test]
    fn builds_read_request_frame() {
        assert_eq!(
            build_read_request(1, 0x0010, 2),
            vec![0x01, 0x03, 0x00, 0x10, 0x00, 0x02, 0xC5, 0xCE]
        );
    }

    #[test]
    fn builds_write_request_frame() {
        assert_eq!(
            build_write_single_request(1, 0x0030, 0x01F4),
            vec![0x01, 0x06, 0x00, 0x30, 0x01, 0xF4, 0x89, 0xD2]
        );
    }

    #[test]
    fn parses_valid_read_response() {
        let response = vec![0x01, 0x03, 0x02, 0x12, 0x34, 0xB5, 0x33];
        let parsed = parse_response(1, 0x03, &response, Some(1)).unwrap();
        assert_eq!(parsed, response);
    }

    #[test]
    fn reads_single_register_through_client() {
        let fake =
            FakeTransport::with_responses(vec![Ok(vec![0x01, 0x03, 0x02, 0x00, 0x01, 0x79, 0x84])]);
        let mut client = ModbusClient::new(fake, 1, Duration::from_millis(250));
        let value = client.read_holding_register(0x0001).unwrap();
        assert_eq!(value, 1);
    }

    #[test]
    fn writes_single_register_through_client() {
        let fake = FakeTransport::with_responses(vec![Ok(vec![
            0x01, 0x06, 0x00, 0x30, 0x01, 0xF4, 0x89, 0xD2,
        ])]);
        let mut client = ModbusClient::new(fake, 1, Duration::from_millis(250));
        client.write_single_register(0x0030, 0x01F4).unwrap();
        assert_eq!(client.transport_mut().requests.len(), 1);
    }

    #[test]
    fn propagates_transport_timeout() {
        let fake = FakeTransport::with_responses(vec![Err(SerialError::Timeout {
            timeout: Duration::from_millis(250),
        })]);
        let mut client = ModbusClient::new(fake, 1, Duration::from_millis(250));
        let err = client.read_holding_register(0x0001).unwrap_err();
        assert!(matches!(
            err,
            super::ModbusError::Serial(SerialError::Timeout { .. })
        ));
    }
}
