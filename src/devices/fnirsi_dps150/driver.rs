//! FNIRSI DPS-150 driver.
//!
//! The DPS-150 speaks FNIRSI's binary protocol (`src/protocol/fnirsi.rs`) over a USB CDC port.
//! Once a session is open it pushes its readings on its own, every 0.6 to 0.8 s, and its output
//! state, protection code and regulation mode when they change. The driver keeps every value
//! that comes (`Live`) over the last state dump of register `0xFF`: a fast read takes what the
//! port holds and sends nothing, and says when nothing came since the read before (`repeated`);
//! a full read, the first read after a write, and a fast read when no reading came for
//! `STALE_AFTER` read the dump. It sends frames of the types read, write and
//! session only (`send`): never the baud rate, which a CDC port does not need, and never the
//! firmware upgrade.

use std::io::{ErrorKind, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use serialport::SerialPort;
use thiserror::Error;

use crate::devices::fnirsi_dps150::model::{
    Identity, Live, MemoryPreset, PRESET_COUNT, REG_ADDRESS, REG_BRIGHTNESS, REG_CURRENT_SETPOINT,
    REG_FIRMWARE, REG_HARDWARE, REG_LVP, REG_MEASURED, REG_METERING, REG_MODEL, REG_OCP, REG_OPP,
    REG_OTP, REG_OUTPUT, REG_OVP, REG_PRESET_BASE, REG_STATE_DUMP, REG_VOLTAGE_SETPOINT,
    REG_VOLUME, Snapshot, is_dps150, text,
};
use crate::protocol::fnirsi::{
    self, Frame, FrameParser, HOST_HEADER, TYPE_READ, TYPE_SESSION, TYPE_WRITE,
};
use crate::transport::serial::{SerialConfig, SerialError, format_bytes, io_cause, open_port};

/// The rating: 0 to 30 V.
pub const VOLTAGE_LIMIT: f32 = 30.0;
/// The rating: 0 to 5.1 A.
pub const CURRENT_LIMIT: f32 = 5.1;
/// The rating: 150 W.
pub const POWER_LIMIT: f32 = 150.0;
/// The most OTP the driver writes, in degrees C, where the supply reports a higher maximum or none.
pub const OTP_LIMIT: f32 = 100.0;
/// The most LVP the driver writes, where the supply reports a higher maximum or none.
pub const LVP_LIMIT: f32 = 30.0;
/// The brightness levels the driver writes, 0 to 15; nobody confirmed the range at the supply.
pub const BRIGHTNESS_MAX: u8 = 15;
/// The volume levels the driver writes, 0 to 15; nobody confirmed the range at the supply.
pub const VOLUME_MAX: u8 = 15;

/// CDC ignores the line rate; 115200 is the one of the community reference.
const BAUD: u32 = 115_200;
/// Upper bound for one blocking `read`, so reply deadlines are honoured.
const READ_SLICE: Duration = Duration::from_millis(20);
/// Pause after opening the session before the first request.
const SESSION_SETTLE: Duration = Duration::from_millis(100);
/// The longest wait after a write: for its echo, else to space the writes, as the community
/// reference's 50 ms after each command.
const WRITE_GAP: Duration = Duration::from_millis(50);
/// The longest a fast read takes what the port holds.
const DRAIN_LIMIT: Duration = Duration::from_millis(100);
/// A fast read reads the dump when no reading came for this long: three pushes missed.
const STALE_AFTER: Duration = Duration::from_millis(1500);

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
    #[error("the supply on this port reports the model {model:?}, not a DPS-150")]
    OtherModel { model: String },
    #[error("the DPS-150 has no preset M{number}")]
    NoPreset { number: usize },
    #[error("refused to send {frame}: the driver sends reads, writes and the session only")]
    Refused { frame: String },
}

/// The most the driver writes to each value: the rating, each lowered to what the supply
/// reports (`Bounds::of`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub voltage: f32,
    pub current: f32,
    pub ovp: f32,
    pub ocp: f32,
    pub opp: f32,
    pub otp: f32,
    pub lvp: f32,
}

impl Bounds {
    /// What the driver writes at most before the supply reported anything.
    pub const RATED: Self = Self {
        voltage: VOLTAGE_LIMIT,
        current: CURRENT_LIMIT,
        ovp: VOLTAGE_LIMIT,
        ocp: CURRENT_LIMIT,
        opp: POWER_LIMIT,
        otp: OTP_LIMIT,
        lvp: LVP_LIMIT,
    };

    /// `RATED` with the voltage and the current lowered to the most the supply says it gives now,
    /// and each protection to its maximum in the dump's tail; a report of zero or not a number
    /// counts as none, and none raises a value above `RATED`.
    pub fn of(snapshot: &Snapshot) -> Self {
        let rated = Self::RATED;
        let maxima = snapshot.maxima;
        Self {
            voltage: lowered(rated.voltage, Some(snapshot.max_voltage)),
            current: lowered(rated.current, Some(snapshot.max_current)),
            ovp: lowered(rated.ovp, maxima.ovp),
            ocp: lowered(rated.ocp, maxima.ocp),
            opp: lowered(rated.opp, maxima.opp),
            otp: lowered(rated.otp, maxima.otp),
            lvp: lowered(rated.lvp, maxima.lvp),
        }
    }
}

/// `rated`, or `reported` where it is a positive number below it.
fn lowered(rated: f32, reported: Option<f32>) -> f32 {
    match reported {
        Some(value) if value.is_finite() && value > 0.0 => value.min(rated),
        _ => rated,
    }
}

/// `Ok` if a supply takes `value`: finite and not negative (`-0.0` included).
fn accepted(value: f32, field: &'static str) -> Result<(), DeviceError> {
    if value.is_finite() && !value.is_sign_negative() {
        Ok(())
    } else {
        Err(DeviceError::InvalidEngineeringValue { field, value })
    }
}

/// Typed access to the DPS-150 register map on top of a byte stream.
pub struct FnirsiDps150<P: Read + Write> {
    port: P,
    parser: FrameParser,
    timeout: Duration,
    identity: Identity,
    /// The last state dump.
    dump: Option<Snapshot>,
    /// What the supply pushed since that dump.
    live: Live,
    /// When the last reading came: a pushed measurement or a dump.
    measured_at: Option<Instant>,
    /// A write went out since the last dump: the next read reads the dump.
    dump_due: bool,
    /// A dump or a value the supply pushed came since the last read.
    news: bool,
    /// The last read gave what the one before it did: nothing came between them.
    repeated: bool,
    /// The last read failed: what is left of it, in the port and in the parser, goes before the
    /// next request, so that a late reply is never taken for that request's.
    failed: bool,
    /// The session is open: closing it hands the front panel back.
    session_open: bool,
}

impl FnirsiDps150<Box<dyn SerialPort>> {
    /// Opens the port with RTS asserted, as FNIRSI's Windows app does, then the session.
    pub fn connect(port: impl Into<String>, timeout: Duration) -> Result<Self, DeviceError> {
        let mut port = open_port(&SerialConfig::new(port, BAUD, READ_SLICE))?;
        if let Err(error) = port.write_request_to_send(true) {
            tracing::debug!(%error, "DPS-150: RTS not asserted");
        }
        let mut device = Self::new(port, timeout);
        device.open_session()?;
        Ok(device)
    }
}

impl<P: Read + Write> FnirsiDps150<P> {
    pub fn new(port: P, timeout: Duration) -> Self {
        Self {
            port,
            parser: FrameParser::default(),
            timeout,
            identity: Identity::default(),
            dump: None,
            live: Live::default(),
            measured_at: None,
            dump_due: false,
            news: false,
            repeated: false,
            failed: false,
            session_open: false,
        }
    }

    /// Opens the PC session and reads the model; any model but a DPS-150 closes the session and
    /// ends the connect. Then the hardware and firmware versions and the address, each `None`
    /// when no reply comes in time.
    pub fn open_session(&mut self) -> Result<(), DeviceError> {
        self.send(&fnirsi::session_request(true))?;
        self.session_open = true;
        thread::sleep(SESSION_SETTLE);
        let model = text(&self.read_register(REG_MODEL)?.data);
        if !is_dps150(&model) {
            self.close_session();
            return Err(DeviceError::OtherModel { model });
        }
        let hardware = self.read_optional(REG_HARDWARE)?.map(|data| text(&data));
        let firmware = self.read_optional(REG_FIRMWARE)?.map(|data| text(&data));
        let address = self.read_optional(REG_ADDRESS)?;
        self.identity = Identity {
            model,
            hardware,
            firmware,
            address: address.and_then(|data| data.first().copied()),
        };
        Ok(())
    }

    /// What the supply said of itself at connect.
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Reads the state dump; what the supply pushed before it gives way to it.
    pub fn read_snapshot(&mut self) -> Result<Snapshot, DeviceError> {
        let frame = self.read_register(REG_STATE_DUMP)?;
        let snapshot = Snapshot::from_dump(&frame.data).ok_or(DeviceError::ShortDump {
            len: frame.data.len(),
        })?;
        self.keep_dump(snapshot.clone());
        self.news = false;
        self.repeated = false;
        Ok(snapshot)
    }

    /// The last dump with what the supply pushed since, taken from what the port holds; nothing
    /// is sent. The dump instead when none was read yet, a write went out since the last one, or
    /// no reading came for `STALE_AFTER`.
    pub fn read_live(&mut self) -> Result<Snapshot, DeviceError> {
        if !self.dump_due {
            self.drain(DRAIN_LIMIT)?;
            let fresh = self
                .measured_at
                .is_some_and(|at| at.elapsed() <= STALE_AFTER);
            if let Some(snapshot) = self.current().filter(|_| fresh) {
                self.repeated = !std::mem::take(&mut self.news);
                return Ok(snapshot);
            }
        }
        self.read_snapshot()
    }

    /// Whether the last read gave what the read before it did: a fast read between two pushes,
    /// with no dump and no pushed value since the read before.
    pub fn repeated(&self) -> bool {
        self.repeated
    }

    /// The last dump with what the supply pushed since; `None` before the first dump.
    fn current(&self) -> Option<Snapshot> {
        self.dump.as_ref().map(|dump| self.live.over(dump))
    }

    /// The most the driver writes now: the rating, lowered by the last dump and what the supply
    /// pushed since.
    pub fn bounds(&self) -> Bounds {
        self.current()
            .map_or(Bounds::RATED, |snapshot| Bounds::of(&snapshot))
    }

    pub fn set_output_enabled(&mut self, enabled: bool) -> Result<(), DeviceError> {
        self.write_u8(REG_OUTPUT, u8::from(enabled))
    }

    pub fn set_voltage_setpoint(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().voltage;
        self.write_f32(REG_VOLTAGE_SETPOINT, value, max, "voltage")
    }

    pub fn set_current_setpoint(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().current;
        self.write_f32(REG_CURRENT_SETPOINT, value, max, "current")
    }

    pub fn set_ovp(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().ovp;
        self.write_f32(REG_OVP, value, max, "ovp")
    }

    pub fn set_ocp(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().ocp;
        self.write_f32(REG_OCP, value, max, "ocp")
    }

    pub fn set_opp(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().opp;
        self.write_f32(REG_OPP, value, max, "opp")
    }

    /// Over-temperature protection in degrees C, in steps of 1 in FNIRSI's Windows app.
    pub fn set_otp(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().otp;
        self.write_f32(REG_OTP, value, max, "otp")
    }

    /// Low input voltage protection in V, in steps of 0.01 in FNIRSI's Windows app.
    pub fn set_lvp(&mut self, value: f32) -> Result<f32, DeviceError> {
        let max = self.bounds().lvp;
        self.write_f32(REG_LVP, value, max, "lvp")
    }

    /// The display's brightness, at most `BRIGHTNESS_MAX`; returns the level written.
    pub fn set_brightness(&mut self, level: u8) -> Result<u8, DeviceError> {
        let level = level.min(BRIGHTNESS_MAX);
        self.write_u8(REG_BRIGHTNESS, level)?;
        Ok(level)
    }

    /// The beeper's volume, at most `VOLUME_MAX`; returns the level written. The community
    /// reference writes it; FNIRSI's Windows app only reads it.
    pub fn set_volume(&mut self, level: u8) -> Result<u8, DeviceError> {
        let level = level.min(VOLUME_MAX);
        self.write_u8(REG_VOLUME, level)?;
        Ok(level)
    }

    /// Energy and charge metering on or off; while it and the output are on, the supply pushes
    /// its charge and energy.
    pub fn set_metering(&mut self, on: bool) -> Result<(), DeviceError> {
        self.write_u8(REG_METERING, u8::from(on))
    }

    /// Stores `preset` in slot `slot` (0 for M1), each value clamped as the setpoints are; both
    /// are checked before either goes out. Returns the values written.
    pub fn set_preset(
        &mut self,
        slot: u8,
        preset: &MemoryPreset,
    ) -> Result<MemoryPreset, DeviceError> {
        let index = usize::from(slot);
        if index >= PRESET_COUNT {
            return Err(DeviceError::NoPreset { number: index + 1 });
        }
        accepted(preset.voltage, "preset_voltage")?;
        accepted(preset.current, "preset_current")?;
        let bounds = self.bounds();
        let register = REG_PRESET_BASE + slot * 2;
        let voltage = self.write_f32(register, preset.voltage, bounds.voltage, "preset_voltage")?;
        let current = self.write_f32(
            register + 1,
            preset.current,
            bounds.current,
            "preset_current",
        )?;
        Ok(MemoryPreset { voltage, current })
    }

    fn write_f32(
        &mut self,
        register: u8,
        value: f32,
        max: f32,
        field: &'static str,
    ) -> Result<f32, DeviceError> {
        accepted(value, field)?;
        let clamped = value.min(max);
        self.write(&fnirsi::write_f32_request(register, clamped), register)?;
        Ok(clamped)
    }

    fn write_u8(&mut self, register: u8, value: u8) -> Result<(), DeviceError> {
        self.write(&fnirsi::write_u8_request(register, value), register)
    }

    /// Sends a write and waits up to `WRITE_GAP` for its echo, a frame of the same register: the
    /// community reference documents one, none came at a DPS-150 on firmware V1.2 for a write of
    /// a setting, and none is needed.
    /// The next read reads the dump, which shows what the supply kept.
    fn write(&mut self, frame: &[u8], register: u8) -> Result<(), DeviceError> {
        self.send(frame)?;
        let echoed = self.await_echo(register);
        // After the wait, so that a dump taken in it cannot stand for one read after the write.
        self.dump_due = true;
        tracing::trace!(register, echoed = echoed.as_ref().ok(), "DPS-150 write");
        echoed.map(|_| ())
    }

    /// Takes what comes until a frame of `register` or the end of `WRITE_GAP`; true for the
    /// former.
    fn await_echo(&mut self, register: u8) -> Result<bool, DeviceError> {
        let deadline = Instant::now() + WRITE_GAP;
        let mut scratch = [0_u8; 512];
        loop {
            while let Some(frame) = self.parser.next_frame() {
                self.take(&frame);
                if frame.register == register {
                    return Ok(true);
                }
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            self.read_into(&mut scratch)?;
        }
    }

    /// Writes `frame` if it is the host's and of the type read, write or session; any other,
    /// the firmware upgrade's `0xC0` and the baud rate's `0xB0` among them, is refused unsent.
    fn send(&mut self, frame: &[u8]) -> Result<(), DeviceError> {
        if !matches!(
            frame,
            [HOST_HEADER, TYPE_READ | TYPE_WRITE | TYPE_SESSION, ..]
        ) {
            return Err(DeviceError::Refused {
                frame: format_bytes(frame),
            });
        }
        tracing::debug!(frame = %format_bytes(frame), "DPS-150 TX");
        self.port.write_all(frame)?;
        self.port.flush()?;
        Ok(())
    }

    /// Closes the session if it is open. Best effort: the port may already be gone after an
    /// unplug.
    fn close_session(&mut self) {
        if self.session_open {
            self.session_open = false;
            let _ = self.send(&fnirsi::session_request(false));
        }
    }

    /// Keeps what a frame the supply sent says: a state dump, or a value it pushes. Any other,
    /// such as the echo of a write of a setpoint, is left to the next dump.
    fn take(&mut self, frame: &Frame) {
        if frame.register == REG_STATE_DUMP {
            match Snapshot::from_dump(&frame.data) {
                Some(snapshot) => self.keep_dump(snapshot),
                None => {
                    tracing::debug!(len = frame.data.len(), "DPS-150: short state dump dropped")
                }
            }
        } else if self.live.take(frame.register, &frame.data) {
            self.news = true;
            if frame.register == REG_MEASURED {
                self.measured_at = Some(Instant::now());
            }
        }
    }

    fn keep_dump(&mut self, snapshot: Snapshot) {
        self.dump = Some(snapshot);
        self.live = Live::default();
        self.measured_at = Some(Instant::now());
        self.dump_due = false;
        self.news = true;
    }

    /// Takes the frames the parser holds.
    fn take_parsed(&mut self) {
        while let Some(frame) = self.parser.next_frame() {
            self.take(&frame);
        }
    }

    /// Takes what the port holds: until it has nothing within `READ_SLICE`, or for at most
    /// `limit` while the supply keeps sending.
    fn drain(&mut self, limit: Duration) -> Result<(), DeviceError> {
        self.take_parsed();
        let deadline = Instant::now() + limit;
        let mut scratch = [0_u8; 512];
        while Instant::now() < deadline && self.read_into(&mut scratch)? {
            self.take_parsed();
        }
        Ok(())
    }

    /// One read of the port into the parser: true if bytes came, false if none came within
    /// `READ_SLICE`.
    fn read_into(&mut self, scratch: &mut [u8]) -> Result<bool, DeviceError> {
        match self.port.read(scratch) {
            Ok(0) => Ok(false),
            Ok(read) => {
                self.parser.push(&scratch[..read]);
                Ok(true)
            }
            Err(error) if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The reply to a read of `register`, or `None` when none came in time.
    fn read_optional(&mut self, register: u8) -> Result<Option<Vec<u8>>, DeviceError> {
        match self.read_register(register) {
            Ok(frame) => Ok(Some(frame.data)),
            Err(DeviceError::Timeout { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Requests one register and waits for its reply, taking the frames the supply pushes in
    /// between. After a failed read it first takes what is left in the port and drops the part
    /// of a frame the parser holds.
    fn read_register(&mut self, register: u8) -> Result<Frame, DeviceError> {
        if self.failed {
            self.drain(self.timeout)?;
            self.parser = FrameParser::default();
        }
        let read = self.exchange(register);
        self.failed = read.is_err();
        read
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
                self.take(&frame);
            }
            if Instant::now() >= deadline {
                return Err(DeviceError::Timeout {
                    register,
                    timeout: self.timeout,
                });
            }
            self.read_into(&mut scratch)?;
        }
    }
}

impl<P: Read + Write> Drop for FnirsiDps150<P> {
    fn drop(&mut self) {
        // Closing the session hands control back to the front panel.
        self.close_session();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        BRIGHTNESS_MAX, Bounds, CURRENT_LIMIT, DeviceError, FnirsiDps150, LVP_LIMIT, OTP_LIMIT,
        POWER_LIMIT, VOLTAGE_LIMIT, VOLUME_MAX,
    };
    use crate::devices::fnirsi_dps150::fake::{device_frame, fake_device, floats, host_frames};
    use crate::devices::fnirsi_dps150::model::{
        Identity, Maxima, MemoryPreset, ProtectionState, REG_BRIGHTNESS, REG_LVP, REG_METERING,
        REG_OTP, REG_VOLUME, RegulationMode, Snapshot, is_dps150,
    };
    use crate::protocol::fnirsi::{write_f32_request, write_u8_request};
    use crate::transport::serial::format_bytes;

    const OPEN: [u8; 6] = [0xF1, 0xC1, 0x00, 0x01, 0x01, 0x02];
    const CLOSE: [u8; 6] = [0xF1, 0xC1, 0x00, 0x01, 0x00, 0x01];
    const READ_DUMP: [u8; 6] = [0xF1, 0xA1, 0xFF, 0x01, 0x00, 0x00];

    #[test]
    fn opens_the_session_and_reads_the_identity_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        device.open_session().unwrap();
        let identity = Identity {
            model: "DPS-150".to_string(),
            hardware: Some("V1.0".to_string()),
            firmware: Some("V1.1".to_string()),
            address: Some(1),
        };
        assert_eq!(*device.identity(), identity);
        let expected = [
            &OPEN[..],
            &[0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF], // read the model
            &[0xF1, 0xA1, 0xDF, 0x01, 0x00, 0xE0], // read the hardware version
            &[0xF1, 0xA1, 0xE0, 0x01, 0x00, 0xE1], // read the firmware version
            &[0xF1, 0xA1, 0xE1, 0x01, 0x00, 0xE2], // read the address
        ]
        .concat();
        assert_eq!(line.written(), expected);

        drop(device);
        assert_eq!(line.written(), [&expected[..], &CLOSE].concat());
    }

    #[test]
    fn another_model_ends_the_connect_and_closes_the_session() {
        let (mut device, line) = fake_device();
        line.lock().model = "IPS3608";
        let error = device.open_session().unwrap_err();
        assert!(
            matches!(&error, DeviceError::OtherModel { model } if model == "IPS3608"),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "the supply on this port reports the model \"IPS3608\", not a DPS-150"
        );
        let read_model = [0xF1, 0xA1, 0xDE, 0x01, 0x00, 0xDF];
        let expected = [&OPEN[..], &read_model, &CLOSE].concat();
        assert_eq!(line.written(), expected);
        // Closed once: dropping the driver sends nothing more.
        drop(device);
        assert_eq!(line.written(), expected);
    }

    #[test]
    fn no_reply_to_the_model_ends_the_connect() {
        let (mut device, line) = fake_device();
        line.lock().silent = true;
        let error = device.open_session().unwrap_err();
        assert!(matches!(error, DeviceError::Timeout { register: 0xDE, .. }));
        drop(device);
        let written = line.written();
        assert!(written.ends_with(&CLOSE), "{written:02X?}");
    }

    #[test]
    fn a_version_or_an_address_without_a_reply_is_none() {
        let (mut device, line) = fake_device();
        {
            let mut supply = line.lock();
            supply.hardware = None;
            supply.firmware = None;
            supply.address = None;
        }
        device.open_session().unwrap();
        let identity = Identity {
            model: "DPS-150".to_string(),
            ..Identity::default()
        };
        assert_eq!(*device.identity(), identity);
        // Each was asked for once.
        let registers: Vec<u8> = host_frames(&line.written())
            .into_iter()
            .map(|(_, register, _)| register)
            .collect();
        assert_eq!(registers, [0x00, 0xDE, 0xDF, 0xE0, 0xE1]);
    }

    #[test]
    fn a_full_read_takes_the_dump_between_pushed_frames() {
        let (mut device, line) = fake_device();
        line.push(device_frame(0xC4, &floats(&[30.5])));
        line.push(device_frame(0xC3, &floats(&[1.0, 2.0, 2.0])));
        let snapshot = device.read_snapshot().unwrap();
        // The dump came after the pushed frames: its values stand.
        let fake = crate::devices::fnirsi_dps150::fake::snapshot();
        assert_eq!(snapshot, fake);
        assert_eq!(device.read_live().unwrap(), fake);
        assert_eq!(line.written(), READ_DUMP);
    }

    /// The frames the supply pushes, the regular ones and those it sends when a state changes,
    /// with the registers and forms of the community reference; a fast read takes them and
    /// sends nothing.
    #[test]
    fn a_fast_read_takes_what_the_supply_pushed_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        let dump = device.read_snapshot().unwrap();
        line.lock().written.clear();
        for (register, data) in [
            (0xC0, floats(&[20.3])),
            (0xC3, floats(&[4.98, 0.62, 3.09])),
            (0xC4, floats(&[31.0])),
            (0xE2, floats(&[20.1])),
            (0xE3, floats(&[5.1])),
            (0xD9, floats(&[0.12])),
            (0xDA, floats(&[0.6])),
            (0xDB, vec![1]),
            (0xDC, vec![2]),
            (0xDD, vec![0]),
        ] {
            line.push(device_frame(register, &data));
        }
        let live = device.read_live().unwrap();
        assert!(line.written().is_empty(), "{:02X?}", line.written());
        let expected = crate::devices::fnirsi_dps150::model::Snapshot {
            input_voltage: 20.3,
            voltage_output: 4.98,
            current_output: 0.62,
            power_output: 3.09,
            temperature: 31.0,
            max_voltage: 20.1,
            max_current: 5.1,
            charge_ah: 0.12,
            energy_wh: 0.6,
            output_enabled: true,
            protection: ProtectionState::new(2),
            regulation: RegulationMode::ConstantCurrent,
            ..dump
        };
        assert_eq!(live, expected);
        // Half a frame waits for its rest; nothing pushed since: the same values.
        line.push(device_frame(0xDC, &[0])[..3].to_vec());
        assert_eq!(device.read_live().unwrap(), expected);
        line.push(device_frame(0xDC, &[0])[3..].to_vec());
        assert!(device.read_live().unwrap().protection.is_ok());
        assert!(line.written().is_empty());
    }

    #[test]
    fn a_fast_read_reads_the_dump_after_a_write_and_without_a_reading_for_1_5_s() {
        let (mut device, line) = fake_device();
        // Before any dump, a fast read reads one.
        device.read_live().unwrap();
        assert_eq!(line.written(), READ_DUMP);

        device.set_voltage_setpoint(7.5).unwrap();
        line.lock().written.clear();
        assert_eq!(device.read_live().unwrap().voltage_setpoint, 7.5);
        assert_eq!(line.written(), READ_DUMP, "the read after a write");
        line.lock().written.clear();
        device.read_live().unwrap();
        assert!(line.written().is_empty(), "the next one sends nothing");

        // No reading for 2 s: the dump.
        device.measured_at = Instant::now().checked_sub(Duration::from_secs(2));
        device.read_live().unwrap();
        assert_eq!(line.written(), READ_DUMP);
        // A pushed reading keeps it fresh.
        line.lock().written.clear();
        device.measured_at = Instant::now().checked_sub(Duration::from_secs(2));
        line.push(device_frame(0xC3, &floats(&[7.5, 0.1, 0.75])));
        assert_eq!(device.read_live().unwrap().voltage_output, 7.5);
        assert!(line.written().is_empty());
    }

    /// A fast read with nothing pushed since the read before repeats it, and says so; a pushed
    /// reading, a pushed change of state and a dump each end the repeat.
    #[test]
    fn a_fast_read_without_a_push_repeats_the_last_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        let dump = device.read_snapshot().unwrap();
        assert!(!device.repeated(), "a dump");
        assert_eq!(device.read_live().unwrap(), dump);
        assert!(device.repeated(), "nothing pushed since the dump");
        line.push(device_frame(0xC3, &floats(&[4.98, 0.62, 3.09])));
        let pushed = device.read_live().unwrap();
        assert!(!device.repeated(), "a pushed reading");
        assert_eq!(device.read_live().unwrap(), pushed);
        assert!(device.repeated(), "nothing pushed since that reading");
        line.push(device_frame(0xDB, &[1]));
        assert!(device.read_live().unwrap().output_enabled);
        assert!(!device.repeated(), "a pushed output state");
        device.read_live().unwrap();
        assert!(device.repeated());
        // After a write the read reads the dump.
        device.set_voltage_setpoint(7.5).unwrap();
        device.read_live().unwrap();
        assert!(!device.repeated(), "the dump after a write");
    }

    /// The write of 12.3 V and its echo, as the community reference documents both: the echo is
    /// taken and nothing of it is left for a later read; without one the write works the same.
    #[test]
    fn a_write_takes_its_echo_as_the_community_reference_documents() {
        let frame = [0xF1, 0xB1, 0xC1, 0x04, 0xCD, 0xCC, 0x44, 0x41, 0xE3];
        for echo in [true, false] {
            let (mut device, line) = fake_device();
            line.lock().echo = echo;
            assert_eq!(device.set_voltage_setpoint(12.3).unwrap(), 12.3);
            assert_eq!(line.written(), frame, "echo {echo}");
            assert!(line.lock().incoming.is_empty(), "echo {echo}");
            assert_eq!(device.parser.next_frame(), None, "echo {echo}");
            assert_eq!(line.lock().state.voltage_setpoint, 12.3, "echo {echo}");
        }
    }

    #[test]
    fn switches_the_output_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        device.set_output_enabled(true).unwrap();
        device.set_output_enabled(false).unwrap();
        let expected = [
            0xF1, 0xB1, 0xDB, 0x01, 0x01, 0xDD, // RUN
            0xF1, 0xB1, 0xDB, 0x01, 0x00, 0xDC, // STOP
        ];
        assert_eq!(line.written(), expected);
    }

    #[test]
    fn stores_a_preset_in_its_register_pair_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        // M2 = 5.5 V / 0.5 A, the current as the example's float, just under 0.5.
        let current = f32::from_le_bytes([0xFD, 0xFF, 0xFF, 0x3E]);
        let preset = MemoryPreset {
            voltage: 5.5,
            current,
        };
        assert_eq!(device.set_preset(1, &preset).unwrap(), preset);
        let expected = [
            0xF1, 0xB1, 0xC7, 0x04, 0x00, 0x00, 0xB0, 0x40, 0xBB, // M2 voltage
            0xF1, 0xB1, 0xC8, 0x04, 0xFD, 0xFF, 0xFF, 0x3E, 0x05, // M2 current
        ];
        assert_eq!(line.written(), expected);
        assert_eq!(line.lock().state.presets[1], preset);

        // There is no M7; a value no supply takes goes out for neither half.
        line.lock().written.clear();
        let error = device.set_preset(6, &preset).unwrap_err();
        assert_eq!(error.to_string(), "the DPS-150 has no preset M7");
        let bad = MemoryPreset {
            voltage: 5.0,
            current: -1.0,
        };
        assert!(device.set_preset(0, &bad).is_err());
        assert!(line.written().is_empty());
    }

    #[test]
    fn sets_otp_brightness_and_volume_as_the_community_reference_documents() {
        let (mut device, line) = fake_device();
        assert_eq!(device.set_otp(64.0).unwrap(), 64.0);
        assert_eq!(device.set_brightness(12).unwrap(), 12);
        assert_eq!(device.set_volume(9).unwrap(), 9);
        let expected = [
            0xF1, 0xB1, 0xD4, 0x04, 0x00, 0x00, 0x80, 0x42, 0x9A, // OTP 64
            0xF1, 0xB1, 0xD6, 0x01, 0x0C, 0xE3, // brightness 12
            0xF1, 0xB1, 0xD7, 0x01, 0x09, 0xE1, // volume 9
        ];
        assert_eq!(line.written(), expected);
        let state = line.lock().state.clone();
        assert_eq!((state.otp, state.brightness, state.volume), (64.0, 12, 9));

        // Above 15, each is written as 15.
        line.lock().written.clear();
        assert_eq!(device.set_brightness(200).unwrap(), BRIGHTNESS_MAX);
        assert_eq!(device.set_volume(16).unwrap(), 15);
        let expected = [
            0xF1, 0xB1, 0xD6, 0x01, 0x0F, 0xE6, // brightness 15
            0xF1, 0xB1, 0xD7, 0x01, 0x0F, 0xE7, // volume 15
        ];
        assert_eq!(line.written(), expected);
    }

    #[test]
    fn switches_metering_as_the_windows_app_documents() {
        let (mut device, line) = fake_device();
        device.set_metering(true).unwrap();
        device.set_metering(false).unwrap();
        let expected = [
            0xF1, 0xB1, 0xD8, 0x01, 0x01, 0xDA, // on
            0xF1, 0xB1, 0xD8, 0x01, 0x00, 0xD9, // off
        ];
        assert_eq!(line.written(), expected);
    }

    #[test]
    fn the_bounds_are_the_rating_lowered_by_what_the_supply_reports() {
        let mut snapshot = crate::devices::fnirsi_dps150::fake::snapshot();
        // The fake reports 19.9 V and 5.1 A; maxima of 31 V, 5.2 A, 160 W, 99 and 25 V.
        let bounds = Bounds::of(&snapshot);
        let expected = Bounds {
            voltage: 19.9,
            current: CURRENT_LIMIT,
            ovp: VOLTAGE_LIMIT,
            ocp: CURRENT_LIMIT,
            opp: POWER_LIMIT,
            otp: 99.0,
            lvp: 25.0,
        };
        assert_eq!(bounds, expected);
        // Nothing reported, or zero, or not a number: the rating.
        snapshot.max_voltage = 0.0;
        snapshot.max_current = f32::NAN;
        snapshot.maxima = Maxima::default();
        assert_eq!(Bounds::of(&snapshot), Bounds::RATED);
        let rated = Bounds::RATED;
        let values = [rated.otp, rated.lvp, rated.opp];
        assert_eq!(values, [OTP_LIMIT, LVP_LIMIT, POWER_LIMIT]);
        assert_eq!((OTP_LIMIT, LVP_LIMIT), (100.0, 30.0));
        // Reported above the rating: the rating.
        snapshot.max_voltage = 36.0;
        snapshot.max_current = 8.2;
        assert_eq!(Bounds::of(&snapshot), Bounds::RATED);
    }

    #[test]
    fn every_write_is_clamped_to_the_bounds_of_the_last_read() {
        let (mut device, line) = fake_device();
        // Before any read: the rating.
        assert_eq!(device.set_voltage_setpoint(31.0).unwrap(), VOLTAGE_LIMIT);
        assert_eq!(device.set_otp(150.0).unwrap(), OTP_LIMIT);
        device.read_snapshot().unwrap();
        for (field, asked, written) in [
            ("voltage", 25.0, 19.9),
            ("current", 6.0, CURRENT_LIMIT),
            ("ovp", 35.0, VOLTAGE_LIMIT),
            ("ocp", 6.0, CURRENT_LIMIT),
            ("opp", 200.0, POWER_LIMIT),
            ("otp", 120.0, 99.0),
            ("lvp", 40.0, 25.0),
            ("lvp", 4.25, 4.25),
        ] {
            let result = match field {
                "voltage" => device.set_voltage_setpoint(asked),
                "current" => device.set_current_setpoint(asked),
                "ovp" => device.set_ovp(asked),
                "ocp" => device.set_ocp(asked),
                "opp" => device.set_opp(asked),
                "otp" => device.set_otp(asked),
                _ => device.set_lvp(asked),
            };
            assert_eq!(result.unwrap(), written, "{field} {asked}");
        }
        let preset = MemoryPreset {
            voltage: 24.0,
            current: 5.5,
        };
        let stored = device.set_preset(0, &preset).unwrap();
        let clamped = MemoryPreset {
            voltage: 19.9,
            current: CURRENT_LIMIT,
        };
        assert_eq!(stored, clamped);
        // A lower maximum the supply pushed after the dump counts from the next write on.
        device.read_live().unwrap();
        assert_eq!(device.set_voltage_setpoint(15.0).unwrap(), 15.0);
        device.read_live().unwrap();
        line.push(device_frame(0xE2, &floats(&[12.0])));
        device.read_live().unwrap();
        assert_eq!(device.set_voltage_setpoint(15.0).unwrap(), 12.0);
    }

    #[test]
    fn a_value_no_supply_takes_is_refused_and_nothing_is_sent() {
        let (mut device, line) = fake_device();
        for bad in [-0.1, -0.0, f32::NAN, f32::INFINITY] {
            assert!(device.set_voltage_setpoint(bad).is_err(), "{bad}");
            assert!(device.set_current_setpoint(bad).is_err(), "{bad}");
            assert!(device.set_ovp(bad).is_err(), "{bad}");
            assert!(device.set_ocp(bad).is_err(), "{bad}");
            assert!(device.set_opp(bad).is_err(), "{bad}");
            assert!(device.set_otp(bad).is_err(), "{bad}");
            assert!(device.set_lvp(bad).is_err(), "{bad}");
            let preset = MemoryPreset {
                voltage: bad,
                current: 1.0,
            };
            assert!(device.set_preset(0, &preset).is_err(), "{bad}");
        }
        let error = device.set_lvp(-1.0).unwrap_err();
        assert!(matches!(
            error,
            DeviceError::InvalidEngineeringValue { field: "lvp", .. }
        ));
        assert!(line.written().is_empty());
    }

    /// Every operation of the driver, each frame it sends taken apart: each is the host's, of
    /// the type read, write or session; none is a firmware upgrade (`0xC0`) or a baud rate
    /// (`0xB0`).
    #[test]
    fn no_frame_the_driver_sends_is_a_firmware_upgrade_or_a_baud_rate() {
        let (mut device, line) = fake_device();
        line.lock().echo = true;
        device.open_session().unwrap();
        device.read_snapshot().unwrap();
        device.read_live().unwrap();
        device.set_output_enabled(true).unwrap();
        device.set_output_enabled(false).unwrap();
        device.set_voltage_setpoint(5.0).unwrap();
        device.set_current_setpoint(1.0).unwrap();
        device.set_ovp(6.0).unwrap();
        device.set_ocp(1.2).unwrap();
        device.set_opp(20.0).unwrap();
        device.set_otp(70.0).unwrap();
        device.set_lvp(4.5).unwrap();
        device.set_brightness(8).unwrap();
        device.set_volume(3).unwrap();
        device.set_metering(true).unwrap();
        let preset = MemoryPreset {
            voltage: 3.3,
            current: 0.5,
        };
        for slot in 0..6 {
            device.set_preset(slot, &preset).unwrap();
        }
        device.read_live().unwrap();
        // Refused ones leave nothing.
        let _ = device.set_preset(6, &preset);
        let _ = device.set_voltage_setpoint(f32::NAN);
        drop(device);

        let frames = host_frames(&line.written());
        let mut types: Vec<u8> = frames.iter().map(|(kind, _, _)| *kind).collect();
        assert!(
            !types.contains(&0xC0) && !types.contains(&0xB0),
            "{types:02X?}"
        );
        types.sort_unstable();
        types.dedup();
        assert_eq!(types, [0xA1, 0xB1, 0xC1]);
        // The session frames only open and close it.
        let sessions: Vec<_> = frames
            .iter()
            .filter(|(kind, _, _)| *kind == 0xC1)
            .map(|(_, register, data)| (*register, data.clone()))
            .collect();
        assert_eq!(sessions, [(0x00, vec![1]), (0x00, vec![0])]);
    }

    #[test]
    fn send_refuses_a_frame_of_any_other_type_or_header() {
        let (mut device, line) = fake_device();
        for frame in [
            &[0xF1, 0xC0, 0x00, 0x01, 0x00, 0x01][..], // firmware upgrade
            &[0xF1, 0xB0, 0x00, 0x01, 0x05, 0x06],     // baud rate 115200
            &[0xF0, 0xB1, 0xDB, 0x01, 0x01, 0xDD],     // the device's header
            &[0xF1],
            &[],
        ] {
            let error = device.send(frame).unwrap_err();
            assert!(matches!(error, DeviceError::Refused { .. }), "{frame:02X?}");
        }
        assert_eq!(
            device.send(&[0xF1, 0xC0, 0x00]).unwrap_err().to_string(),
            "refused to send F1 C0 00: the driver sends reads, writes and the session only"
        );
        assert!(line.written().is_empty());
    }

    #[test]
    fn a_failed_read_or_write_has_the_text_of_the_serial_transport() {
        use std::io::{Error, ErrorKind};

        use crate::transport::serial::SerialError;

        for (kind, text) in [
            (ErrorKind::BrokenPipe, "Broken pipe"),
            (ErrorKind::Other, "No such device or address"),
            (ErrorKind::TimedOut, "Operation timed out"),
        ] {
            let device = DeviceError::Io(Error::new(kind, text)).to_string();
            let source = Error::new(kind, text);
            assert_eq!(device, SerialError::Io { source }.to_string(), "{text}");
        }
    }

    /// A dump that arrives after its deadline is taken before the next request, and the next
    /// read gets its own reply.
    #[test]
    fn a_reply_after_its_deadline_is_not_taken_for_the_next_one() {
        let (mut device, line) = fake_device();
        line.lock().silent = true;
        assert!(matches!(
            device.read_snapshot(),
            Err(DeviceError::Timeout { register: 0xFF, .. })
        ));
        // The late reply arrives, half a frame of a push after it; then the supply holds 2.0 V.
        let mut late = crate::devices::fnirsi_dps150::fake::snapshot();
        late.voltage_setpoint = 1.0;
        line.push(device_frame(0xFF, &late.to_dump()));
        line.push(device_frame(0xC3, &floats(&[1.0, 1.0, 1.0]))[..5].to_vec());
        {
            let mut supply = line.lock();
            supply.silent = false;
            supply.state.voltage_setpoint = 2.0;
        }
        assert_eq!(device.read_snapshot().unwrap().voltage_setpoint, 2.0);
        assert_eq!(device.read_snapshot().unwrap().voltage_setpoint, 2.0);
    }

    #[test]
    fn missing_reply_times_out() {
        let (mut device, line) = fake_device();
        line.lock().silent = true;
        line.push(device_frame(0xC3, &[0; 12]));
        let error = device.read_snapshot().unwrap_err();
        assert!(matches!(error, DeviceError::Timeout { register: 0xFF, .. }));
    }

    #[test]
    fn drop_closes_an_open_session_only() {
        let (device, line) = fake_device();
        drop(device);
        assert!(line.written().is_empty());

        let (mut device, line) = fake_device();
        device.open_session().unwrap();
        line.lock().written.clear();
        drop(device);
        assert_eq!(line.written(), CLOSE);
    }

    /// The port of the hardware tests, from `DPS150_PORT`.
    fn hardware_port() -> String {
        std::env::var("DPS150_PORT").expect("set DPS150_PORT to the DPS-150's port")
    }

    /// Reads a real DPS-150 and changes nothing: the session, the identity, a dump and a few
    /// seconds of what it pushes, each printed:
    /// `DPS150_PORT=/dev/cu.usbmodemXXXX cargo test dps150_hardware_reads -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a DPS-150 on DPS150_PORT"]
    fn dps150_hardware_reads() {
        let mut device =
            FnirsiDps150::connect(hardware_port(), Duration::from_millis(1000)).expect("connect");
        let identity = device.identity().clone();
        println!("identity: {identity:?}");
        assert!(is_dps150(&identity.model), "model {:?}", identity.model);
        let snapshot = device.read_snapshot().expect("state dump");
        println!("dump: {snapshot:?}");
        println!("bounds: {:?}", device.bounds());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(500));
            let live = device.read_live().expect("fast read");
            println!(
                "{:?}: {:.3} V {:.3} A {:.3} W, in {:.2} V, {:.1} C, {}, {}, live {:?}",
                start.elapsed(),
                live.voltage_output,
                live.current_output,
                live.power_output,
                live.input_voltage,
                live.temperature,
                live.regulation,
                live.protection,
                device.live
            );
        }
    }

    /// Talks to a real DPS-150: refuses while the output is on; otherwise nudges each setting by
    /// one step to the side that protects more (brightness and volume down a level, OTP down
    /// 1 degree, LVP up 0.1 V, metering switched), waits up to 500 ms for each write's echo and
    /// prints it, reads the dump, then restores every setting through the driver's setters and
    /// writes nothing else:
    /// `DPS150_PORT=/dev/cu.usbmodemXXXX cargo test dps150_hardware_settings -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a DPS-150 on DPS150_PORT"]
    fn dps150_hardware_settings_round_trip() {
        let mut device =
            FnirsiDps150::connect(hardware_port(), Duration::from_millis(1000)).expect("connect");
        let before = device.read_snapshot().expect("state dump");
        println!("before: {before:?}");
        assert!(!before.output_enabled, "turn the output off first");
        assert!(
            before.brightness <= BRIGHTNESS_MAX && before.volume <= VOLUME_MAX,
            "a level above what the driver writes could not be restored"
        );
        let down = |level: u8| if level > 0 { level - 1 } else { 1 };
        let otp = before.otp - 1.0;
        assert!(
            before.temperature + 10.0 < otp,
            "OTP {otp} is too near the temperature"
        );
        let lvp = before.lvp + 0.1;
        assert!(
            lvp + 2.0 < before.input_voltage,
            "LVP {lvp} is too near the input"
        );
        let nudges = [
            (
                "brightness",
                write_u8_request(REG_BRIGHTNESS, down(before.brightness)),
            ),
            ("volume", write_u8_request(REG_VOLUME, down(before.volume))),
            (
                "metering",
                write_u8_request(REG_METERING, u8::from(!before.metering_enabled)),
            ),
            ("otp", write_f32_request(REG_OTP, otp)),
            ("lvp", write_f32_request(REG_LVP, lvp)),
        ];

        let nudged = nudge_each(&mut device, &nudges);
        let restored = restore(&mut device, &before).and_then(|()| device.read_snapshot());
        println!("nudged: {nudged:?}");
        println!("restored: {restored:?}");

        let restored = restored.expect("restore and read back");
        assert_eq!(restored.brightness, before.brightness);
        assert_eq!(restored.volume, before.volume);
        assert_eq!(restored.metering_enabled, before.metering_enabled);
        assert!((restored.otp - before.otp).abs() < 0.005);
        assert!((restored.lvp - before.lvp).abs() < 0.005);
        assert!(!restored.output_enabled);
        let nudged = nudged.expect("nudge and read back");
        assert_eq!(nudged.brightness, down(before.brightness));
        assert_eq!(nudged.volume, down(before.volume));
        assert_eq!(nudged.metering_enabled, !before.metering_enabled);
        assert!((nudged.otp - otp).abs() < 0.005);
        assert!((nudged.lvp - lvp).abs() < 0.005);
        assert!(!nudged.output_enabled);
    }

    /// Sends each write frame, built by the codec the setters use, and waits up to 500 ms for a
    /// frame of its register, printing what came and when; then reads the dump.
    fn nudge_each<P: std::io::Read + std::io::Write>(
        device: &mut FnirsiDps150<P>,
        nudges: &[(&str, Vec<u8>)],
    ) -> Result<Snapshot, DeviceError> {
        let mut scratch = [0_u8; 512];
        for (name, frame) in nudges {
            let register = frame[2];
            device.send(frame)?;
            let sent = Instant::now();
            let mut echo = None;
            while echo.is_none() && sent.elapsed() < Duration::from_millis(500) {
                device.read_into(&mut scratch)?;
                while let Some(reply) = device.parser.next_frame() {
                    device.take(&reply);
                    if echo.is_none() && reply.register == register {
                        echo = Some((sent.elapsed(), reply.kind, reply.data));
                    }
                }
            }
            device.dump_due = true;
            match echo {
                Some((after, kind, data)) => println!(
                    "{name}: sent {}; echo after {after:?}: type {kind:02X}, data {}",
                    format_bytes(frame),
                    format_bytes(&data)
                ),
                None => println!("{name}: sent {}; no echo in 500 ms", format_bytes(frame)),
            }
        }
        device.read_snapshot()
    }

    /// Writes back every setting of `before` through the setters, each tried whatever the one
    /// before it did.
    fn restore<P: std::io::Read + std::io::Write>(
        device: &mut FnirsiDps150<P>,
        before: &Snapshot,
    ) -> Result<(), DeviceError> {
        let results = [
            device.set_brightness(before.brightness).map(drop),
            device.set_volume(before.volume).map(drop),
            device.set_metering(before.metering_enabled),
            device.set_otp(before.otp).map(drop),
            device.set_lvp(before.lvp).map(drop),
        ];
        results.into_iter().collect()
    }
}
