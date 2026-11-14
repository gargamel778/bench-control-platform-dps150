//! Hanmatek worker runtime.
//!
//! The power-supply runtime keeps a live serial connection open and polls the
//! instrument at a fixed interval while connected.

use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;

use crate::core::types::ConnectionState;
use crate::devices::hanmatek::driver::{DeviceError, HanmatekHm310t};
use crate::devices::hanmatek::model::{
    HanmatekConfig, HanmatekSnapshot, MemoryPreset, PRESET_COUNT,
};
use crate::transport::serial::SerialTransport;

const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Commands sent from the UI thread to the Hanmatek worker.
#[derive(Debug, Clone, PartialEq)]
pub enum HanmatekCommand {
    RefreshPorts,
    Connect(HanmatekConfig),
    Disconnect,
    RefreshNow,
    SetOutput(bool),
    SetVoltage(f32),
    SetCurrent(f32),
    SetOvp(f32),
    SetOcp(f32),
    SetOpp(f32),
    SetBuzzer(bool),
    /// Save current V/I setpoints into preset slot (0-based index).
    SavePreset(u8, MemoryPreset),
    /// Load preset slot values into the active setpoints.
    RecallPreset(u8),
    Shutdown,
}

/// Events emitted by the Hanmatek worker back to the UI.
#[derive(Debug, Clone)]
pub enum HanmatekEvent {
    ConnectionStateChanged(ConnectionState),
    PortsUpdated(Vec<String>),
    SnapshotUpdated(HanmatekSnapshot),
    Notice(String),
}

pub struct HanmatekRuntimeHandle {
    sender: Sender<HanmatekCommand>,
    receiver: Receiver<HanmatekEvent>,
    join: Option<JoinHandle<()>>,
}

impl HanmatekRuntimeHandle {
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
    pub fn probe() -> (Self, Receiver<HanmatekCommand>, Sender<HanmatekEvent>) {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();

        let handle = Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
        };
        (handle, command_rx, event_tx)
    }

    pub fn send(&self, command: HanmatekCommand) {
        let _ = self.sender.send(command);
    }

    pub fn receiver(&self) -> &Receiver<HanmatekEvent> {
        &self.receiver
    }
}

impl Drop for HanmatekRuntimeHandle {
    fn drop(&mut self) {
        let _ = self.sender.send(HanmatekCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn worker_loop(
    receiver: Receiver<HanmatekCommand>,
    sender: Sender<HanmatekEvent>,
    repaint_ctx: Context,
) {
    let mut state = WorkerState::default();
    loop {
        // Once connected, the runtime alternates between handling explicit UI
        // commands and polling the instrument for fresh measurements.
        let command = if state.device.is_some() {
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
            Some(HanmatekCommand::Shutdown) => break,
            Some(command) => handle_command(command, &mut state, &sender, &repaint_ctx),
            None => {
                if let (Some(device), Some(extras)) =
                    (state.device.as_mut(), state.extras.as_ref())
                {
                    let extras = extras.clone();
                    match read_snapshot(device, &extras) {
                        Ok(snapshot) => emit(
                            &sender,
                            &repaint_ctx,
                            HanmatekEvent::SnapshotUpdated(snapshot),
                        ),
                        Err(error) => {
                            state.device = None;
                            state.extras = None;
                            emit(
                                &sender,
                                &repaint_ctx,
                                HanmatekEvent::ConnectionStateChanged(ConnectionState::Error(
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

/// Cached values that don't change during normal operation (model, buzzer,
/// presets). These are read once on connect and refreshed after relevant
/// commands to avoid hammering the serial bus on every poll cycle.
#[derive(Clone)]
struct DeviceExtras {
    model_id: u16,
    buzzer_enabled: Option<bool>,
    presets: [MemoryPreset; PRESET_COUNT],
}

impl DeviceExtras {
    fn read(device: &mut HanmatekHm310t<SerialTransport>) -> Result<Self, DeviceError> {
        Ok(Self {
            model_id: device.get_model()?,
            buzzer_enabled: device.try_get_buzzer(),
            presets: device.get_all_presets()?,
        })
    }
}

#[derive(Default)]
struct WorkerState {
    config: Option<HanmatekConfig>,
    device: Option<HanmatekHm310t<SerialTransport>>,
    extras: Option<DeviceExtras>,
}

fn emit(sender: &Sender<HanmatekEvent>, repaint_ctx: &Context, event: HanmatekEvent) {
    let _ = sender.send(event);
    repaint_ctx.request_repaint();
}

fn handle_command(
    command: HanmatekCommand,
    state: &mut WorkerState,
    sender: &Sender<HanmatekEvent>,
    repaint_ctx: &Context,
) {
    match command {
        HanmatekCommand::RefreshPorts => {
            let mut ports = SerialTransport::list_ports()
                .map(|ports| {
                    ports
                        .into_iter()
                        .map(|port| port.port_name)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            ports.sort();
            emit(sender, repaint_ctx, HanmatekEvent::PortsUpdated(ports));
        }
        HanmatekCommand::Connect(config) => {
            emit(
                sender,
                repaint_ctx,
                HanmatekEvent::ConnectionStateChanged(ConnectionState::Connecting),
            );
            match HanmatekHm310t::connect(
                config.port.clone(),
                config.baud,
                config.slave,
                config.timeout(),
            ) {
                Ok(mut device) => match DeviceExtras::read(&mut device)
                    .and_then(|extras| {
                        let snapshot = read_snapshot(&mut device, &extras)?;
                        Ok((extras, snapshot))
                    }) {
                    Ok((extras, snapshot)) => {
                        state.config = Some(config);
                        state.extras = Some(extras);
                        state.device = Some(device);
                        emit(
                            sender,
                            repaint_ctx,
                            HanmatekEvent::ConnectionStateChanged(ConnectionState::Connected),
                        );
                        emit(
                            sender,
                            repaint_ctx,
                            HanmatekEvent::SnapshotUpdated(snapshot),
                        );
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        HanmatekEvent::ConnectionStateChanged(ConnectionState::Error(
                            error.to_string(),
                        )),
                    ),
                },
                Err(error) => emit(
                    sender,
                    repaint_ctx,
                    HanmatekEvent::ConnectionStateChanged(ConnectionState::Error(
                        error.to_string(),
                    )),
                ),
            }
        }
        HanmatekCommand::Disconnect => {
            state.device = None;
            state.extras = None;
            emit(
                sender,
                repaint_ctx,
                HanmatekEvent::ConnectionStateChanged(ConnectionState::Disconnected),
            );
        }
        HanmatekCommand::RefreshNow => {
            if let Some(device) = state.device.as_mut() {
                // Full refresh: re-read extras (presets, buzzer, model) too.
                match DeviceExtras::read(device).and_then(|extras| {
                    let snapshot = read_snapshot(device, &extras)?;
                    Ok((extras, snapshot))
                }) {
                    Ok((extras, snapshot)) => {
                        state.extras = Some(extras);
                        emit(
                            sender,
                            repaint_ctx,
                            HanmatekEvent::SnapshotUpdated(snapshot),
                        );
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        HanmatekEvent::Notice(format!("Refresh failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    repaint_ctx,
                    HanmatekEvent::Notice("Hanmatek is not connected".to_string()),
                );
            }
        }
        HanmatekCommand::SetOutput(enabled) => with_device(state, sender, repaint_ctx, |device| {
            device.set_output_enabled(enabled)?;
            Ok(format!("Output set {}", if enabled { "ON" } else { "OFF" }))
        }),
        HanmatekCommand::SetVoltage(value) => with_device(state, sender, repaint_ctx, |device| {
            device.set_voltage_setpoint(value)?;
            Ok(format!("Voltage setpoint applied: {value:.2} V"))
        }),
        HanmatekCommand::SetCurrent(value) => with_device(state, sender, repaint_ctx, |device| {
            device.set_current_setpoint(value)?;
            Ok(format!("Current setpoint applied: {value:.3} A"))
        }),
        HanmatekCommand::SetOvp(value) => with_device(state, sender, repaint_ctx, |device| {
            device.set_ovp(value)?;
            Ok(format!("OVP applied: {value:.2} V"))
        }),
        HanmatekCommand::SetOcp(value) => with_device(state, sender, repaint_ctx, |device| {
            device.set_ocp(value)?;
            Ok(format!("OCP applied: {value:.2} A"))
        }),
        HanmatekCommand::SetOpp(value) => with_device(state, sender, repaint_ctx, |device| {
            device.set_opp(value)?;
            Ok(format!("OPP applied: {value:.2} W"))
        }),
        HanmatekCommand::SetBuzzer(enabled) => {
            with_device_refresh_extras(state, sender, repaint_ctx, |device| {
                device.set_buzzer(enabled)?;
                Ok(format!(
                    "Buzzer {}",
                    if enabled { "enabled" } else { "disabled" }
                ))
            })
        }
        HanmatekCommand::SavePreset(slot, preset) => {
            with_device_refresh_extras(state, sender, repaint_ctx, |device| {
                device.set_preset(slot, &preset)?;
                Ok(format!(
                    "Preset M{} saved: {:.2} V / {:.3} A",
                    slot + 1,
                    preset.voltage,
                    preset.current
                ))
            })
        }
        HanmatekCommand::RecallPreset(slot) => {
            with_device_refresh_extras(state, sender, repaint_ctx, |device| {
                let preset = device.get_preset(slot)?;
                device.set_voltage_setpoint(preset.voltage)?;
                device.set_current_setpoint(preset.current)?;
                Ok(format!(
                    "Preset M{} recalled: {:.2} V / {:.3} A",
                    slot + 1,
                    preset.voltage,
                    preset.current
                ))
            })
        }
        HanmatekCommand::Shutdown => {}
    }
}

fn with_device<F>(
    state: &mut WorkerState,
    sender: &Sender<HanmatekEvent>,
    repaint_ctx: &Context,
    action: F,
) where
    F: FnOnce(&mut HanmatekHm310t<SerialTransport>) -> Result<String, DeviceError>,
{
    if let (Some(device), Some(extras)) = (state.device.as_mut(), state.extras.as_ref()) {
        let extras = extras.clone();
        match action(device) {
            Ok(message) => {
                emit(sender, repaint_ctx, HanmatekEvent::Notice(message));
                // Read back the full snapshot after every write so the UI reflects
                // device-side clamping or any value the hardware normalizes.
                match read_snapshot(device, &extras) {
                    Ok(snapshot) => emit(
                        sender,
                        repaint_ctx,
                        HanmatekEvent::SnapshotUpdated(snapshot),
                    ),
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        HanmatekEvent::Notice(format!("Readback failed: {error}")),
                    ),
                }
            }
            Err(error) => emit(
                sender,
                repaint_ctx,
                HanmatekEvent::Notice(error.to_string()),
            ),
        }
    } else {
        emit(
            sender,
            repaint_ctx,
            HanmatekEvent::Notice("Hanmatek is not connected".to_string()),
        );
    }
}

/// Like `with_device`, but also re-reads the cached extras (presets, buzzer,
/// model) after the action succeeds.  Used for commands that modify those
/// slow-changing values.
fn with_device_refresh_extras<F>(
    state: &mut WorkerState,
    sender: &Sender<HanmatekEvent>,
    repaint_ctx: &Context,
    action: F,
) where
    F: FnOnce(&mut HanmatekHm310t<SerialTransport>) -> Result<String, DeviceError>,
{
    if let Some(device) = state.device.as_mut() {
        match action(device) {
            Ok(message) => {
                emit(sender, repaint_ctx, HanmatekEvent::Notice(message));
                match DeviceExtras::read(device).and_then(|extras| {
                    let snapshot = read_snapshot(device, &extras)?;
                    Ok((extras, snapshot))
                }) {
                    Ok((extras, snapshot)) => {
                        state.extras = Some(extras);
                        emit(
                            sender,
                            repaint_ctx,
                            HanmatekEvent::SnapshotUpdated(snapshot),
                        );
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        HanmatekEvent::Notice(format!("Readback failed: {error}")),
                    ),
                }
            }
            Err(error) => emit(
                sender,
                repaint_ctx,
                HanmatekEvent::Notice(error.to_string()),
            ),
        }
    } else {
        emit(
            sender,
            repaint_ctx,
            HanmatekEvent::Notice("Hanmatek is not connected".to_string()),
        );
    }
}

fn read_snapshot(
    device: &mut HanmatekHm310t<SerialTransport>,
    extras: &DeviceExtras,
) -> Result<HanmatekSnapshot, DeviceError> {
    Ok(HanmatekSnapshot {
        output_enabled: device.is_output_enabled()?,
        voltage_setpoint: device.get_voltage_setpoint()?,
        current_setpoint: device.get_current_setpoint()?,
        voltage_display: device.get_voltage_display()?,
        current_display: device.get_current_display()?,
        power_display: device.get_power_display()?,
        protection_status: device.get_protection_status()?,
        communication_address: device.get_comm_address()?,
        ovp: device.get_ovp()?,
        ocp: device.get_ocp()?,
        opp: device.get_opp()?,
        model_id: extras.model_id,
        buzzer_enabled: extras.buzzer_enabled,
        presets: extras.presets,
    })
}

#[cfg(test)]
mod tests {
    use super::{HanmatekCommand, HanmatekEvent, HanmatekRuntimeHandle};
    use egui::Context;

    #[test]
    fn reports_unconnected_write_attempt() {
        let runtime = HanmatekRuntimeHandle::spawn(Context::default());
        runtime.send(HanmatekCommand::SetOutput(true));
        match runtime.receiver().recv().unwrap() {
            HanmatekEvent::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
