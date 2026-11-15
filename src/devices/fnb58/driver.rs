//! FNIRSI FNB58 USB power meter driver.
//!
//! The FNB58 is a composite USB device (mass storage, CDC, HID); only the HID
//! interface carries measurements. After one `0x82` request it streams 25
//! reports/s of four 10 ms samples and keeps going while it gets a `0x83`
//! keepalive about once per second.
//!
//! The firmware freezes (display included, until a power cycle) when output
//! reports arrive back to back, and the `0x81` request is reported to reboot
//! or freeze some firmware versions. The driver therefore never sends `0x81`
//! and spaces every write by at least `WRITE_GAP` from the previous one. The
//! caller keeps the time of that write and lends it to every call that may
//! write, so the gap holds across connections too. There is no stop request;
//! the meter stops streaming on its own once keepalives stop.

use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::protocol::fnb58::{self, CMD_KEEPALIVE, CMD_START, REPORT_LEN, Sample};
use crate::transport::hid::ReportPort;

pub const USB_VID: u16 = 0x2E3C;
pub const USB_PID: u16 = 0x5558;

/// Keepalive period; firmware tested here streams without gaps at 1 s.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(1);
/// Minimum spacing between output reports (other FNB58 tools use 50-100 ms).
pub(crate) const WRITE_GAP: Duration = Duration::from_millis(100);
/// Upper bound for draining reports left over from an earlier session.
const DRAIN_LIMIT: usize = 256;

#[derive(Debug, Error)]
pub enum DeviceError {
    #[error("USB HID I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("no data from the FNB58 for {0:?}; replug it if this persists")]
    Stalled(Duration),
}

pub struct Fnb58<P: ReportPort> {
    port: P,
    stall_timeout: Duration,
    last_data: Instant,
}

impl<P: ReportPort> Fnb58<P> {
    pub fn new(port: P, stall_timeout: Duration) -> Self {
        Self {
            port,
            stall_timeout,
            last_data: Instant::now(),
        }
    }

    /// Drops reports still queued from an earlier session (the meter keeps
    /// streaming for a while after a disconnect), then requests the stream.
    /// `last_write` is the time of the previous write to a meter, by this
    /// device or an earlier one; every write here updates it.
    pub fn start(&mut self, last_write: &mut Option<Instant>) -> Result<(), DeviceError> {
        // Wait before draining, so that the start follows the drain at once.
        wait_for_write_gap(*last_write);
        let mut report = [0; REPORT_LEN];
        for _ in 0..DRAIN_LIMIT {
            if self.port.read_report(&mut report, Duration::ZERO)? == 0 {
                break;
            }
        }
        self.send(CMD_START, last_write)?;
        self.last_data = Instant::now();
        Ok(())
    }

    /// Waits until samples arrive after `start`, or the stall timeout.
    pub fn wait_for_stream(
        &mut self,
        window: Duration,
        last_write: &mut Option<Instant>,
    ) -> Result<Vec<Sample>, DeviceError> {
        loop {
            let samples = self.read_samples(window, last_write)?;
            if !samples.is_empty() {
                return Ok(samples);
            }
        }
    }

    /// Collects the samples that arrive within `window`, sending the
    /// keepalive when it is due. Non-data and corrupt reports are skipped.
    pub fn read_samples(
        &mut self,
        window: Duration,
        last_write: &mut Option<Instant>,
    ) -> Result<Vec<Sample>, DeviceError> {
        let deadline = Instant::now() + window;
        let mut samples = Vec::new();
        let mut report = [0; REPORT_LEN];
        loop {
            if last_write.is_none_or(|sent| sent.elapsed() >= KEEPALIVE_INTERVAL) {
                self.send(CMD_KEEPALIVE, last_write)?;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let read = self.port.read_report(&mut report, remaining)?;
            if let Some(batch) = fnb58::decode_samples(&report[..read]) {
                samples.extend(batch);
                self.last_data = Instant::now();
            }
        }
        if samples.is_empty() && self.last_data.elapsed() >= self.stall_timeout {
            return Err(DeviceError::Stalled(self.stall_timeout));
        }
        Ok(samples)
    }

    fn send(&mut self, kind: u8, last_write: &mut Option<Instant>) -> Result<(), DeviceError> {
        wait_for_write_gap(*last_write);
        tracing::debug!(kind, "FNB58 TX");
        let result = self.port.write_report(&fnb58::command(kind));
        // A failed write still counts for pacing.
        *last_write = Some(Instant::now());
        result.map_err(DeviceError::from)
    }
}

/// Sleeps until `WRITE_GAP` after `last_write` is over.
fn wait_for_write_gap(last_write: Option<Instant>) {
    if let Some(sent) = last_write {
        let since = sent.elapsed();
        if since < WRITE_GAP {
            thread::sleep(WRITE_GAP - since);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::io;
    use std::rc::Rc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{DeviceError, Fnb58, KEEPALIVE_INTERVAL, USB_PID, USB_VID, WRITE_GAP};
    use crate::protocol::fnb58::{CMD_KEEPALIVE, CMD_START, command, data_report};
    use crate::transport::hid::{HidPort, ReportPort};

    /// Serves queued reports, records every report written and when it was
    /// first read.
    struct FakePort {
        incoming: VecDeque<Vec<u8>>,
        written: Rc<RefCell<Vec<u8>>>,
        first_read: Option<Instant>,
    }

    impl ReportPort for FakePort {
        fn write_report(&mut self, report: &[u8]) -> io::Result<()> {
            assert_eq!(report.len(), 64);
            self.written.borrow_mut().push(report[1]);
            Ok(())
        }

        fn read_report(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
            self.first_read.get_or_insert_with(Instant::now);
            match self.incoming.pop_front() {
                Some(report) => {
                    buf[..report.len()].copy_from_slice(&report);
                    Ok(report.len())
                }
                None => {
                    std::thread::sleep(timeout);
                    Ok(0)
                }
            }
        }
    }

    fn fake_device(incoming: Vec<Vec<u8>>) -> (Fnb58<FakePort>, Rc<RefCell<Vec<u8>>>) {
        let written = Rc::new(RefCell::new(Vec::new()));
        let port = FakePort {
            incoming: incoming.into(),
            written: Rc::clone(&written),
            first_read: None,
        };
        (Fnb58::new(port, Duration::from_millis(30)), written)
    }

    fn data(voltage: u32) -> Vec<u8> {
        data_report(&[(voltage, 10_000, 600, 0, 250); 4]).to_vec()
    }

    #[test]
    fn start_drains_old_reports_and_sends_only_the_start_request() {
        let (mut device, written) = fake_device(vec![data(500_000), data(500_000)]);
        device.start(&mut None).unwrap();
        assert_eq!(*written.borrow(), vec![CMD_START]);
        assert!(device.port.incoming.is_empty());
    }

    #[test]
    fn start_keeps_the_write_gap_to_a_write_of_an_earlier_device() {
        let (mut device, written) = fake_device(Vec::new());
        let earlier = Instant::now();
        let mut last_write = Some(earlier);
        device.start(&mut last_write).unwrap();
        assert_eq!(*written.borrow(), vec![CMD_START]);
        // The start waited for the gap and is now the last write.
        assert!(last_write.unwrap().duration_since(earlier) >= WRITE_GAP);
    }

    #[test]
    fn start_waits_for_the_gap_before_it_drains() {
        let (mut device, _) = fake_device(vec![data(500_000)]);
        let earlier = Instant::now();
        device.start(&mut Some(earlier)).unwrap();
        // Reports that arrive during the wait are drained, not read later.
        let first_read = device.port.first_read.unwrap();
        assert!(first_read.duration_since(earlier) >= WRITE_GAP);
    }

    #[test]
    fn reads_samples_and_skips_other_reports() {
        let mut corrupt = data(900_000);
        corrupt[63] ^= 1;
        let info = command(0x03).to_vec();
        let (mut device, written) = fake_device(vec![data(500_000), info, corrupt, data(512_000)]);
        let mut last_write = Some(Instant::now());

        let samples = device
            .read_samples(Duration::from_millis(20), &mut last_write)
            .unwrap();
        assert_eq!(samples.len(), 8);
        assert!((samples[0].voltage - 5.0).abs() < 1e-9);
        assert!((samples[7].voltage - 5.12).abs() < 1e-9);
        assert!((samples[7].current - 0.1).abs() < 1e-9);
        assert!(written.borrow().is_empty());
    }

    #[test]
    fn sends_paced_keepalive_when_due() {
        let (mut device, written) = fake_device(vec![data(500_000)]);
        let sent = Instant::now();
        let mut last_write = sent.checked_sub(KEEPALIVE_INTERVAL);
        device
            .read_samples(Duration::from_millis(5), &mut last_write)
            .unwrap();
        assert_eq!(*written.borrow(), vec![CMD_KEEPALIVE]);

        // A second write right away waits for the write gap.
        device.send(CMD_KEEPALIVE, &mut last_write).unwrap();
        assert!(sent.elapsed() >= WRITE_GAP);
    }

    #[test]
    fn silence_beyond_the_stall_timeout_is_an_error() {
        let (mut device, _) = fake_device(Vec::new());
        let mut last_write = Some(Instant::now());
        let err = device
            .read_samples(Duration::from_millis(40), &mut last_write)
            .unwrap_err();
        assert!(matches!(err, DeviceError::Stalled(_)));
    }

    /// Streams from a real FNB58 for 2 s:
    /// `cargo test fnb58_hardware_stream -- --ignored`.
    #[test]
    #[ignore = "needs an FNB58 on USB"]
    fn fnb58_hardware_stream() {
        // This test does not know the last write of a test run just before
        // it (the README runs both back to back), so keep the gap to it.
        thread::sleep(2 * WRITE_GAP);
        let port = HidPort::open(USB_VID, USB_PID).unwrap();
        let mut device = Fnb58::new(port, Duration::from_secs(2));
        let mut last_write = None;
        device.start(&mut last_write).unwrap();
        let mut samples = device
            .wait_for_stream(Duration::from_millis(100), &mut last_write)
            .unwrap();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(2) {
            samples.extend(
                device
                    .read_samples(Duration::from_millis(100), &mut last_write)
                    .unwrap(),
            );
        }
        // 100 samples/s.
        assert!(samples.len() >= 180, "only {} samples", samples.len());
        for sample in &samples {
            assert!((0.0..=50.0).contains(&sample.voltage), "{sample:?}");
            assert!((-10.0..=100.0).contains(&sample.temperature), "{sample:?}");
        }
    }
}
