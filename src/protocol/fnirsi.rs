//! FNIRSI binary frame codec (DPS-150 / IPS3608 family).
//!
//! Frames are `header, type, register, len, data[len], checksum` where the
//! host sends header `0xF1`, the device answers with `0xF0`, and the checksum
//! is the 8-bit sum of `register`, `len`, and every data byte. Floats are
//! little-endian IEEE-754 in engineering units (V, A, W, °C).

pub const HOST_HEADER: u8 = 0xF1;
pub const DEVICE_HEADER: u8 = 0xF0;

pub const TYPE_READ: u8 = 0xA1;
pub const TYPE_WRITE: u8 = 0xB1;
pub const TYPE_SESSION: u8 = 0xC1;

/// Header, type, register, length, and checksum bytes around the payload.
const FRAME_OVERHEAD: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: u8,
    pub register: u8,
    pub data: Vec<u8>,
}

pub fn checksum(register: u8, data: &[u8]) -> u8 {
    data.iter()
        .fold(register.wrapping_add(data.len() as u8), |sum, byte| {
            sum.wrapping_add(*byte)
        })
}

pub fn encode(kind: u8, register: u8, data: &[u8]) -> Vec<u8> {
    debug_assert!(data.len() <= u8::MAX as usize, "FNIRSI payload too long");
    let mut frame = Vec::with_capacity(data.len() + FRAME_OVERHEAD);
    frame.extend_from_slice(&[HOST_HEADER, kind, register, data.len() as u8]);
    frame.extend_from_slice(data);
    frame.push(checksum(register, data));
    frame
}

pub fn read_request(register: u8) -> Vec<u8> {
    encode(TYPE_READ, register, &[0])
}

pub fn write_f32_request(register: u8, value: f32) -> Vec<u8> {
    encode(TYPE_WRITE, register, &value.to_le_bytes())
}

pub fn write_u8_request(register: u8, value: u8) -> Vec<u8> {
    encode(TYPE_WRITE, register, &[value])
}

pub fn session_request(open: bool) -> Vec<u8> {
    encode(TYPE_SESSION, 0x00, &[u8::from(open)])
}

pub fn read_f32(data: &[u8], offset: usize) -> Option<f32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(f32::from_le_bytes(bytes.try_into().ok()?))
}

/// Incremental parser for the device-to-host byte stream.
///
/// The device pushes telemetry frames unsolicited, so replies to explicit
/// reads arrive interleaved with them. Corrupt frames are dropped by
/// resynchronising on the next header byte.
#[derive(Debug, Default)]
pub struct FrameParser {
    buffer: Vec<u8>,
}

impl FrameParser {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    pub fn next_frame(&mut self) -> Option<Frame> {
        loop {
            let start = self.buffer.iter().position(|byte| *byte == DEVICE_HEADER)?;
            self.buffer.drain(..start);
            if self.buffer.len() < FRAME_OVERHEAD {
                return None;
            }

            let len = self.buffer[3] as usize;
            let total = len + FRAME_OVERHEAD;
            if self.buffer.len() < total {
                return None;
            }

            let register = self.buffer[2];
            let data = &self.buffer[4..4 + len];
            if checksum(register, data) != self.buffer[total - 1] {
                tracing::debug!(register, "dropping FNIRSI frame with bad checksum");
                self.buffer.drain(..1);
                continue;
            }

            let frame = Frame {
                kind: self.buffer[1],
                register,
                data: data.to_vec(),
            };
            self.buffer.drain(..total);
            return Some(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Frame, FrameParser, TYPE_READ, checksum, read_f32, read_request, session_request,
        write_f32_request, write_u8_request,
    };

    #[test]
    fn encodes_known_frames() {
        assert_eq!(
            session_request(true),
            vec![0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02]
        );
        assert_eq!(
            session_request(false),
            vec![0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01]
        );
        assert_eq!(read_request(0xFF), vec![0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00]);
        assert_eq!(
            write_u8_request(0xDB, 1),
            vec![0xF1, 0xB1, 0xDB, 0x01, 0x01, 0xDD]
        );
        // Captured from the vendor software: set 12.0 V.
        assert_eq!(
            write_f32_request(0xC1, 12.0),
            vec![0xF1, 0xB1, 0xC1, 0x04, 0x00, 0x00, 0x40, 0x41, 0x46]
        );
    }

    #[test]
    fn checksum_wraps() {
        assert_eq!(checksum(0xFF, &[0x01]), 0x01);
    }

    #[test]
    fn parses_frames_split_across_reads_and_skips_noise() {
        let mut parser = FrameParser::default();
        parser.push(&[0x00, 0x12, 0xF0, 0xA1, 0xDE, 0x07, b'I', b'P']);
        assert_eq!(parser.next_frame(), None);
        parser.push(&[b'S', b'3', b'6', b'0', b'8', 0xA2]);
        assert_eq!(
            parser.next_frame(),
            Some(Frame {
                kind: TYPE_READ,
                register: 0xDE,
                data: b"IPS3608".to_vec(),
            })
        );
        assert_eq!(parser.next_frame(), None);
    }

    #[test]
    fn resyncs_after_bad_checksum() {
        let mut parser = FrameParser::default();
        // Corrupt temperature frame followed by a valid output-state frame.
        parser.push(&[0xF0, 0xA1, 0xC4, 0x04, 0x00, 0x00, 0x00, 0x00, 0x99]);
        parser.push(&[0xF0, 0xA1, 0xDB, 0x01, 0x01, 0xDD]);
        let frame = parser.next_frame().unwrap();
        assert_eq!(frame.register, 0xDB);
        assert_eq!(frame.data, vec![0x01]);
    }

    #[test]
    fn decodes_live_float_triplet() {
        let mut parser = FrameParser::default();
        parser.push(&[
            0xF0, 0xA1, 0xC3, 0x0C, 0x00, 0x00, 0xA0, 0x40, 0x00, 0x00, 0x80, 0x3F, 0x00, 0x00,
            0xA0, 0x40, 0x4E,
        ]);
        let frame = parser.next_frame().unwrap();
        assert_eq!(read_f32(&frame.data, 0), Some(5.0));
        assert_eq!(read_f32(&frame.data, 4), Some(1.0));
        assert_eq!(read_f32(&frame.data, 8), Some(5.0));
        assert_eq!(read_f32(&frame.data, 9), None);
    }
}
