//! FNIRSI IPS3608 worker runtime.
//!
//! Like the Hanmatek runtime, one worker thread owns the serial session and
//! polls the instrument at a fixed interval while connected.

use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;
use serialport::{SerialPort, SerialPortType};

use crate::core::types::ConnectionState;
use crate::devices::fnirsi::driver::{DeviceError, FnirsiIps3608};
use crate::devices::fnirsi::model::{FnirsiConfig, FnirsiSnapshot, MemoryPreset};
use crate::transport::serial::SerialTransport;

const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// USB IDs of the Artery AT32 CDC bridge in the IPS3608 (shared with the DPS-150).
const USB_VID: u16 = 0x2E3C;
const USB_PID: u16 = 0x5740;

/// Commands sent from the UI thread to the FNIRSI worker.
#[derive(Debug, Clone, PartialEq)]
pub enum FnirsiCommand {
    RefreshPorts,
    Connect(FnirsiConfig),
    Disconnect,
    RefreshNow,
    SetOutput(bool),
    SetVoltage(f32),
    SetCurrent(f32),
    SetOvp(f32),
    SetOcp(f32),
    SetOpp(f32),
    /// Store V/I values into a preset slot (0-based index).
    SavePreset(u8, MemoryPreset),
    /// Load preset slot values into the active setpoints.
    RecallPreset(u8),
    Shutdown,
}

/// Events emitted by the FNIRSI worker back to the UI.
#[derive(Debug, Clone)]
pub enum FnirsiEvent {
    ConnectionStateChanged(ConnectionState),
    PortsUpdated {
        ports: Vec<String>,
        /// First port whose USB IDs match the IPS3608.
        detected: Option<String>,
    },
    SnapshotUpdated(FnirsiSnapshot),
    Notice(String),
}

pub struct FnirsiRuntimeHandle {
    sender: Sender<FnirsiCommand>,
    receiver: Receiver<FnirsiEvent>,
    join: Option<JoinHandle<()>>,
}

impl FnirsiRuntimeHandle {
    pub fn spawn(repaint_ctx: Context) -> Self {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let join = thread::spawn(move || worker_loop(command_rx, event_tx, repaint_ctx));

        Self {
            sender: command_tx,
            receiver: event_rx,
            join: Some(join),
        }
    }

    /// A handle without a worker thread: commands go nowhere and no event
    /// ever arrives. Demo mode uses it, so nothing there reaches an instrument.
    pub fn idle() -> Self {
        let (command_tx, _) = unbounded();
        let (_, event_rx) = unbounded();

        Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
        }
    }

    /// No worker either, but the commands can be read and events delivered
    /// the way a worker does. For tests.
    #[cfg(test)]
    pub fn probe() -> (Self, Receiver<FnirsiCommand>, Sender<FnirsiEvent>) {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();

        let handle = Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
        };
        (handle, command_rx, event_tx)
    }

    pub fn send(&self, command: FnirsiCommand) {
        let _ = self.sender.send(command);
    }

    pub fn receiver(&self) -> &Receiver<FnirsiEvent> {
        &self.receiver
    }
}

impl Drop for FnirsiRuntimeHandle {
    fn drop(&mut self) {
        let _ = self.sender.send(FnirsiCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

type Device = FnirsiIps3608<Box<dyn SerialPort>>;

fn worker_loop(
    receiver: Receiver<FnirsiCommand>,
    sender: Sender<FnirsiEvent>,
    repaint_ctx: Context,
) {
    // Dropping the device closes the session and unlocks the front panel.
    let mut device: Option<Device> = None;
    loop {
        let command = if device.is_some() {
            match receiver.recv_timeout(POLL_INTERVAL) {
                Ok(command) => Some(command),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };

        match command {
            Some(FnirsiCommand::Shutdown) => break,
            Some(command) => handle_command(command, &mut device, &sender, &repaint_ctx),
            None => {
                if let Some(active) = device.as_mut() {
                    match active.read_snapshot() {
                        Ok(snapshot) => emit(
                            &sender,
                            &repaint_ctx,
                            FnirsiEvent::SnapshotUpdated(snapshot),
                        ),
                        Err(error) => {
                            device = None;
                            emit(
                                &sender,
                                &repaint_ctx,
                                FnirsiEvent::ConnectionStateChanged(ConnectionState::Error(
                                    error.to_string(),
                                )),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn emit(sender: &Sender<FnirsiEvent>, repaint_ctx: &Context, event: FnirsiEvent) {
    let _ = sender.send(event);
    repaint_ctx.request_repaint();
}

fn handle_command(
    command: FnirsiCommand,
    device: &mut Option<Device>,
    sender: &Sender<FnirsiEvent>,
    repaint_ctx: &Context,
) {
    match command {
        FnirsiCommand::RefreshPorts => {
            let (ports, detected) = list_ports();
            emit(
                sender,
                repaint_ctx,
                FnirsiEvent::PortsUpdated { ports, detected },
            );
        }
        FnirsiCommand::Connect(config) => {
            // Close any previous session before opening the port again.
            *device = None;
            emit(
                sender,
                repaint_ctx,
                FnirsiEvent::ConnectionStateChanged(ConnectionState::Connecting),
            );
            match FnirsiIps3608::connect(config.port.clone(), config.timeout()).and_then(
                |mut connected| {
                    let snapshot = connected.read_snapshot()?;
                    Ok((connected, snapshot))
                },
            ) {
                Ok((connected, snapshot)) => {
                    *device = Some(connected);
                    emit(
                        sender,
                        repaint_ctx,
                        FnirsiEvent::ConnectionStateChanged(ConnectionState::Connected),
                    );
                    emit(sender, repaint_ctx, FnirsiEvent::SnapshotUpdated(snapshot));
                }
                Err(error) => emit(
                    sender,
                    repaint_ctx,
                    FnirsiEvent::ConnectionStateChanged(ConnectionState::Error(error.to_string())),
                ),
            }
        }
        FnirsiCommand::Disconnect => {
            *device = None;
            emit(
                sender,
                repaint_ctx,
                FnirsiEvent::ConnectionStateChanged(ConnectionState::Disconnected),
            );
        }
        FnirsiCommand::RefreshNow => match device.as_mut().map(|device| device.read_snapshot()) {
            Some(Ok(snapshot)) => emit(sender, repaint_ctx, FnirsiEvent::SnapshotUpdated(snapshot)),
            Some(Err(error)) => emit(
                sender,
                repaint_ctx,
                FnirsiEvent::Notice(format!("Refresh failed: {error}")),
            ),
            None => emit(
                sender,
                repaint_ctx,
                FnirsiEvent::Notice("IPS3608 is not connected".to_string()),
            ),
        },
        FnirsiCommand::SetOutput(enabled) => with_device(device, sender, repaint_ctx, |device| {
            device.set_output_enabled(enabled)?;
            Ok(format!("Output set {}", if enabled { "ON" } else { "OFF" }))
        }),
        FnirsiCommand::SetVoltage(value) => with_device(device, sender, repaint_ctx, |device| {
            let applied = device.set_voltage_setpoint(value)?;
            Ok(format!("Voltage setpoint applied: {applied:.2} V"))
        }),
        FnirsiCommand::SetCurrent(value) => with_device(device, sender, repaint_ctx, |device| {
            let applied = device.set_current_setpoint(value)?;
            Ok(format!("Current setpoint applied: {applied:.3} A"))
        }),
        FnirsiCommand::SetOvp(value) => with_device(device, sender, repaint_ctx, |device| {
            let applied = device.set_ovp(value)?;
            Ok(format!("OVP applied: {applied:.2} V"))
        }),
        FnirsiCommand::SetOcp(value) => with_device(device, sender, repaint_ctx, |device| {
            let applied = device.set_ocp(value)?;
            Ok(format!("OCP applied: {applied:.3} A"))
        }),
        FnirsiCommand::SetOpp(value) => with_device(device, sender, repaint_ctx, |device| {
            let applied = device.set_opp(value)?;
            Ok(format!("OPP applied: {applied:.1} W"))
        }),
        FnirsiCommand::SavePreset(slot, preset) => {
            with_device(device, sender, repaint_ctx, |device| {
                device.set_preset(slot, &preset)?;
                Ok(format!(
                    "Preset M{} saved: {:.2} V / {:.3} A",
                    slot + 1,
                    preset.voltage,
                    preset.current
                ))
            })
        }
        FnirsiCommand::RecallPreset(slot) => with_device(device, sender, repaint_ctx, |device| {
            let preset = device.read_snapshot()?.presets[slot as usize];
            device.set_voltage_setpoint(preset.voltage)?;
            device.set_current_setpoint(preset.current)?;
            Ok(format!(
                "Preset M{} recalled: {:.2} V / {:.3} A",
                slot + 1,
                preset.voltage,
                preset.current
            ))
        }),
        FnirsiCommand::Shutdown => {}
    }
}

/// Runs `action`, then reads back the full state so the UI reflects any
/// device-side clamping.
fn with_device<F>(
    device: &mut Option<Device>,
    sender: &Sender<FnirsiEvent>,
    repaint_ctx: &Context,
    action: F,
) where
    F: FnOnce(&mut Device) -> Result<String, DeviceError>,
{
    let Some(device) = device.as_mut() else {
        emit(
            sender,
            repaint_ctx,
            FnirsiEvent::Notice("IPS3608 is not connected".to_string()),
        );
        return;
    };

    match action(device) {
        Ok(message) => {
            emit(sender, repaint_ctx, FnirsiEvent::Notice(message));
            match device.read_snapshot() {
                Ok(snapshot) => emit(sender, repaint_ctx, FnirsiEvent::SnapshotUpdated(snapshot)),
                Err(error) => emit(
                    sender,
                    repaint_ctx,
                    FnirsiEvent::Notice(format!("Readback failed: {error}")),
                ),
            }
        }
        Err(error) => emit(sender, repaint_ctx, FnirsiEvent::Notice(error.to_string())),
    }
}

fn list_ports() -> (Vec<String>, Option<String>) {
    let infos = SerialTransport::list_ports().unwrap_or_default();
    let mut ports: Vec<String> = infos.iter().map(|info| info.port_name.clone()).collect();
    ports.sort();
    // macOS lists both /dev/cu.* and /dev/tty.*; prefer the callout device.
    let detected = infos
        .iter()
        .filter(|info| {
            matches!(&info.port_type, SerialPortType::UsbPort(usb)
                if usb.vid == USB_VID && usb.pid == USB_PID)
        })
        .map(|info| info.port_name.clone())
        .min_by_key(|name| !name.starts_with("/dev/cu."));
    (ports, detected)
}

#[cfg(test)]
mod tests {
    use super::{FnirsiCommand, FnirsiEvent, FnirsiRuntimeHandle};
    use egui::Context;

    #[test]
    fn reports_unconnected_write_attempt() {
        let runtime = FnirsiRuntimeHandle::spawn(Context::default());
        runtime.send(FnirsiCommand::SetOutput(true));
        match runtime.receiver().recv().unwrap() {
            FnirsiEvent::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
