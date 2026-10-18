//! FNIRSI FNB58 USB HID report codec (FNB48 / FNB48S / C1 family).
//!
//! Every report is 64 bytes in both directions: `0xAA`, a command or packet
//! type, 61 payload bytes, and a CRC-8 (poly `0x39`, init `0x42`, no
//! reflection) over the type and payload. Data packets (type `0x04`) carry
//! four samples taken 10 ms apart.

pub const REPORT_LEN: usize = 64;
pub const PREFIX: u8 = 0xAA;

/// Host requests, named after the community reverse engineering
/// (baryluk/fnirsi-usb-power-data-logger). Its `0x81` probe is left out on
/// purpose: it froze the meter here when sent ahead of `0x82`.
pub const CMD_START: u8 = 0x82;
pub const CMD_KEEPALIVE: u8 = 0x83;

pub const PACKET_DATA: u8 = 0x04;

pub const SAMPLES_PER_PACKET: usize = 4;
pub const SAMPLE_INTERVAL_S: f64 = 0.01;
const SAMPLE_LEN: usize = 15;
const SAMPLES_OFFSET: usize = 2;

pub fn crc8(data: &[u8]) -> u8 {
    data.iter().fold(0x42, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            if crc & 0x80 != 0 {
                (crc << 1) ^ 0x39
            } else {
                crc << 1
            }
        })
    })
}

/// A zero-payload command report, without the HID report-ID byte.
pub fn command(kind: u8) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[0] = PREFIX;
    report[1] = kind;
    report[REPORT_LEN - 1] = crc8(&report[1..REPORT_LEN - 1]);
    report
}

/// Validates prefix, length and CRC; returns the packet type.
pub fn packet_type(report: &[u8]) -> Option<u8> {
    if report.len() != REPORT_LEN || report[0] != PREFIX {
        return None;
    }
    (crc8(&report[1..REPORT_LEN - 1]) == report[REPORT_LEN - 1]).then_some(report[1])
}

/// One 10 ms sample from a data packet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub voltage: f64,
    pub current: f64,
    pub dp: f64,
    pub dn: f64,
    pub temperature: f64,
}

impl Sample {
    pub fn power(&self) -> f64 {
        self.voltage * self.current
    }
}

/// Decodes the four samples of a valid `0x04` data report.
pub fn decode_samples(report: &[u8]) -> Option<[Sample; SAMPLES_PER_PACKET]> {
    if packet_type(report)? != PACKET_DATA {
        return None;
    }
    let u32_at =
        |offset: usize| u32::from_le_bytes(report[offset..offset + 4].try_into().unwrap()) as f64;
    let u16_at =
        |offset: usize| u16::from_le_bytes(report[offset..offset + 2].try_into().unwrap()) as f64;
    Some(std::array::from_fn(|index| {
        let base = SAMPLES_OFFSET + index * SAMPLE_LEN;
        // Byte 12 of each sample is undocumented.
        Sample {
            voltage: u32_at(base) / 100_000.0,
            current: u32_at(base + 4) / 100_000.0,
            dp: u16_at(base + 8) / 1_000.0,
            dn: u16_at(base + 10) / 1_000.0,
            temperature: u16_at(base + 13) / 10.0,
        }
    }))
}

#[cfg(test)]
pub(crate) fn data_report(
    samples: &[(u32, u32, u16, u16, u16); SAMPLES_PER_PACKET],
) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[0] = PREFIX;
    report[1] = PACKET_DATA;
    for (index, (voltage, current, dp, dn, temperature)) in samples.iter().enumerate() {
        let base = SAMPLES_OFFSET + index * SAMPLE_LEN;
        report[base..base + 4].copy_from_slice(&voltage.to_le_bytes());
        report[base + 4..base + 8].copy_from_slice(&current.to_le_bytes());
        report[base + 8..base + 10].copy_from_slice(&dp.to_le_bytes());
        report[base + 10..base + 12].copy_from_slice(&dn.to_le_bytes());
        report[base + 13..base + 15].copy_from_slice(&temperature.to_le_bytes());
    }
    report[REPORT_LEN - 1] = crc8(&report[1..REPORT_LEN - 1]);
    report
}

#[cfg(test)]
mod tests {
    use super::{
        CMD_KEEPALIVE, CMD_START, command, crc8, data_report, decode_samples, packet_type,
    };

    #[test]
    fn commands_carry_the_known_checksums() {
        assert_eq!(command(0x81)[63], 0x8E);
        assert_eq!(command(CMD_START)[63], 0x96);
        assert_eq!(command(CMD_KEEPALIVE)[63], 0x9E);
        assert_eq!(command(CMD_START)[..2], [0xAA, 0x82]);
        assert!(command(CMD_START)[2..63].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn accepts_info_report_captured_from_fnb58() {
        let mut report = [0_u8; 64];
        report[..15].copy_from_slice(&[
            0xAA, 0x03, 0x02, 0x00, 0x00, 0x00, 0x3A, 0x00, 0x3F, 0x00, 0x86, 0xCE, 0x00, 0x00,
            0x17,
        ]);
        report[63] = 0x02;
        // Sent once after the first request; contents undocumented.
        assert_eq!(packet_type(&report), Some(0x03));
        assert_eq!(decode_samples(&report), None);
    }

    #[test]
    fn rejects_bad_checksum_and_short_reports() {
        let mut report = command(CMD_START);
        report[63] ^= 1;
        assert_eq!(packet_type(&report), None);
        assert_eq!(packet_type(&command(CMD_START)[..63]), None);
    }

    #[test]
    fn decodes_four_samples() {
        let report = data_report(&[
            (512_345, 123_456, 600, 0, 254),
            (512_000, 100_000, 601, 1, 254),
            (2_000_000, 300_000, 3_300, 2_700, 255),
            (0, 0, 0, 0, 0),
        ]);
        let samples = decode_samples(&report).unwrap();
        assert!((samples[0].voltage - 5.12345).abs() < 1e-9);
        assert!((samples[0].current - 1.23456).abs() < 1e-9);
        assert!((samples[0].dp - 0.6).abs() < 1e-9);
        assert!((samples[0].temperature - 25.4).abs() < 1e-9);
        assert!((samples[2].power() - 60.0).abs() < 1e-9);
        assert!((samples[2].dn - 2.7).abs() < 1e-9);
        assert_eq!(crc8(&[]), 0x42);
    }
}
