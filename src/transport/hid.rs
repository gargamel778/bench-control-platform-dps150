//! USB HID transport for devices that exchange fixed-size reports.

use std::io;
use std::time::Duration;

use hidapi::{HidApi, HidDevice, HidError};

/// Report-level access, so drivers can be tested without hardware.
pub trait ReportPort {
    /// Sends one output report, without the report-ID byte.
    fn write_report(&mut self, report: &[u8]) -> io::Result<()>;

    /// Reads one input report into `buf`. Returns `Ok(0)` when none arrived
    /// within `timeout`.
    fn read_report(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
}

/// One enumerated HID device that matched a VID/PID filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidDeviceSummary {
    pub product: String,
    pub serial: String,
}

/// An opened HID device (exclusive on macOS, hidapi's default there).
pub struct HidPort {
    device: HidDevice,
}

impl HidPort {
    /// Opens the first device with this VID/PID.
    pub fn open(vid: u16, pid: u16) -> io::Result<Self> {
        let api = HidApi::new().map_err(hid_error)?;
        let device = api.open(vid, pid).map_err(|error| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("cannot open USB HID device {vid:04X}:{pid:04X}: {error}"),
            )
        })?;
        Ok(Self { device })
    }
}

impl ReportPort for HidPort {
    fn write_report(&mut self, report: &[u8]) -> io::Result<()> {
        // hidapi expects the report ID first; 0 for devices without IDs.
        let mut frame = Vec::with_capacity(report.len() + 1);
        frame.push(0);
        frame.extend_from_slice(report);
        let sent = self.device.write(&frame).map_err(hid_error)?;
        if sent < report.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                format!("HID write sent {sent} of {} bytes", frame.len()),
            ));
        }
        Ok(())
    }

    fn read_report(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        self.device.read_timeout(buf, millis).map_err(hid_error)
    }
}

/// Lists attached HID devices with this VID/PID.
pub fn find_devices(vid: u16, pid: u16) -> io::Result<Vec<HidDeviceSummary>> {
    let api = HidApi::new().map_err(hid_error)?;
    Ok(api
        .device_list()
        .filter(|info| info.vendor_id() == vid && info.product_id() == pid)
        .map(|info| HidDeviceSummary {
            product: info.product_string().unwrap_or_default().to_string(),
            serial: info.serial_number().unwrap_or_default().to_string(),
        })
        .collect())
}

fn hid_error(error: HidError) -> io::Error {
    match error {
        HidError::IoError { error } => error,
        other => io::Error::other(other.to_string()),
    }
}
