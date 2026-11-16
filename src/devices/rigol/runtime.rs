//! Rigol worker runtime.
//!
//! The runtime isolates all blocking scope communication on a dedicated thread.
//! The UI talks to it through `RigolCommand` and consumes `RigolEvent` updates
//! during `BenchControlApp::update`.
//!
//! # DHO900 TCP/SCPI connection model
//!
//! The DHO900 firmware (tested on DHO924S, FW 00.01.02) has a key constraint:
//! **back-to-back SCPI queries on a single TCP connection reliably time out.**
//! The second `query_text` call on the same socket never receives a response.
//!
//! Write-only *commands* interleaved with queries *do* work — this is why
//! waveform capture (`capture_waveform`) can run 6-10+ SCPI exchanges on one
//! connection: it sends several `:WAVeform:` setup commands (no response)
//! between each query.
//!
//! For the status snapshot — which is entirely queries — each field must open
//! its own short-lived connection.  A small inter-query delay
//! ([`INTER_QUERY_DELAY`]) prevents the firmware from leaking responses across
//! rapidly-cycled sockets ("response scrambling").
//!
//! To keep snapshot time reasonable, disabled channels are detected early and
//! their detail queries are skipped entirely.

use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;

use crate::core::types::ConnectionState;
use crate::devices::rigol::driver::{Dho900, RigolError};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementSlotConfig, MeasurementSlotResult, MemoryDepth, RigolConfig, RigolSnapshot,
    RigolWaveform, TimebaseSnapshot, TriggerSlope, TriggerSnapshot, TriggerSource, TriggerSweep,
    WaveformPreamble, default_measurement_slots, normalize_measurement_slots,
};
use crate::protocol::scpi::ScpiClient;
use crate::transport::tcp::TcpConnection;

const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Commands sent from the UI thread to the Rigol worker thread.
#[derive(Debug, Clone, PartialEq)]
pub enum RigolCommand {
    Connect(RigolConfig),
    Disconnect,
    RefreshStatus,
    RefreshWaveforms {
        channels: Vec<u8>,
    },
    SetMeasurementSlots(Vec<MeasurementSlotConfig>),
    Run,
    Stop,
    Single,
    ForceTrigger,
    Autoset,
    SetAcquireType(AcquireType),
    SetChannelEnabled {
        channel: u8,
        enabled: bool,
    },
    SetChannelCoupling {
        channel: u8,
        coupling: ChannelCoupling,
    },
    SetChannelScale {
        channel: u8,
        value: f64,
    },
    SetChannelOffset {
        channel: u8,
        value: f64,
    },
    SetTimebaseScale(f64),
    SetTimebaseOffset(f64),
    SetTriggerSource(TriggerSource),
    SetTriggerLevel(f64),
    SetTriggerSweep(TriggerSweep),
    SetTriggerSlope(TriggerSlope),
    SetChannelBandwidthLimit {
        channel: u8,
        limit: BandwidthLimit,
    },
    SetChannelInverted {
        channel: u8,
        inverted: bool,
    },
    SetMemoryDepth(MemoryDepth),
    SetAverages(u32),
    SendScpi(String),
    QueryScpi(String),
    FetchScreenshot,
    CaptureScreenshot {
        path: PathBuf,
    },
    ExportWaveform {
        channel: u8,
        path: PathBuf,
    },
    Shutdown,
}

/// Events emitted by the Rigol worker thread back to the UI.
#[derive(Debug, Clone)]
pub enum RigolEvent {
    ConnectionStateChanged(ConnectionState),
    SnapshotUpdated(Box<RigolSnapshot>),
    WaveformsUpdated(Vec<RigolWaveform>),
    WaveformError(String),
    ScreenshotFetched(Vec<u8>),
    ScreenshotError(String),
    ConsoleResult {
        command: String,
        response: Option<String>,
        error: Option<String>,
    },
    FileSaved {
        kind: String,
        path: PathBuf,
    },
    Notice(String),
}

pub struct RigolRuntimeHandle {
    sender: Sender<RigolCommand>,
    receiver: Receiver<RigolEvent>,
    join: Option<JoinHandle<()>>,
    idle: bool,
}

impl RigolRuntimeHandle {
    pub fn spawn(repaint_ctx: Context) -> Self {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();

        let join = thread::spawn(move || worker_loop(command_rx, event_tx, repaint_ctx));

        Self {
            sender: command_tx,
            receiver: event_rx,
            join: Some(join),
            idle: false,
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
            idle: true,
        }
    }

    /// No worker thread behind this handle: commands go nowhere and no answer comes.
    pub fn is_idle(&self) -> bool {
        self.idle
    }

    /// No worker either, but the commands can be read and events delivered
    /// the way a worker does. For tests.
    #[cfg(test)]
    pub fn probe() -> (Self, Receiver<RigolCommand>, Sender<RigolEvent>) {
        let (command_tx, command_rx) = unbounded();
        let (event_tx, event_rx) = unbounded();

        let handle = Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
            idle: false,
        };
        (handle, command_rx, event_tx)
    }

    pub fn send(&self, command: RigolCommand) {
        let _ = self.sender.send(command);
    }

    pub fn receiver(&self) -> &Receiver<RigolEvent> {
        &self.receiver
    }
}

impl Drop for RigolRuntimeHandle {
    fn drop(&mut self) {
        let _ = self.sender.send(RigolCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn worker_loop(receiver: Receiver<RigolCommand>, sender: Sender<RigolEvent>, repaint_ctx: Context) {
    let mut state = WorkerState::default();

    loop {
        // When connected, wake up periodically to publish fresh status snapshots.
        // When disconnected, block until the UI sends the next command.
        let command = if state.connected {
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
            Some(RigolCommand::Shutdown) => break,
            Some(command) => handle_command(command, &mut state, &sender, &repaint_ctx),
            None => {
                if let Err(error) = emit_snapshot(&state, &sender, &repaint_ctx) {
                    emit(
                        &sender,
                        &repaint_ctx,
                        RigolEvent::Notice(format!("Live refresh failed: {error}")),
                    );
                }
            }
        }
    }
}

#[derive(Default)]
struct WorkerState {
    config: Option<RigolConfig>,
    identity: Option<InstrumentIdentity>,
    connected: bool,
    measurement_slots: Vec<MeasurementSlotConfig>,
}

fn emit(sender: &Sender<RigolEvent>, repaint_ctx: &Context, event: RigolEvent) {
    let _ = sender.send(event);
    repaint_ctx.request_repaint();
}

fn handle_command(
    command: RigolCommand,
    state: &mut WorkerState,
    sender: &Sender<RigolEvent>,
    repaint_ctx: &Context,
) {
    if state.measurement_slots.is_empty() {
        state.measurement_slots = default_measurement_slots();
    }

    match command {
        RigolCommand::Connect(config) => {
            emit(
                sender,
                repaint_ctx,
                RigolEvent::ConnectionStateChanged(ConnectionState::Connecting),
            );

            tracing::info!("Connecting to {}:{}", config.host, config.port);
            match connect_scope(&config).and_then(|mut scope| scope.identify()) {
                Ok(identity) => {
                    tracing::info!(%identity, "Identified instrument");
                    state.config = Some(config);
                    state.identity = Some(identity.clone());
                    state.connected = true;
                    emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::ConnectionStateChanged(ConnectionState::Connected),
                    );
                    emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::Notice(format!("Connected to {identity}")),
                    );
                    tracing::info!("Starting initial snapshot read...");
                    if let Err(error) = emit_snapshot(state, sender, repaint_ctx) {
                        tracing::warn!(%error, "Initial snapshot failed");
                        emit(
                            sender,
                            repaint_ctx,
                            RigolEvent::Notice(format!(
                                "Initial Rigol status refresh failed: {error}"
                            )),
                        );
                    }
                }
                Err(error) => {
                    state.connected = false;
                    emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::ConnectionStateChanged(ConnectionState::Error(
                            error.to_string(),
                        )),
                    );
                }
            }
        }
        RigolCommand::Disconnect => {
            state.connected = false;
            state.identity = None;
            emit(
                sender,
                repaint_ctx,
                RigolEvent::ConnectionStateChanged(ConnectionState::Disconnected),
            );
            emit(
                sender,
                repaint_ctx,
                RigolEvent::Notice("Rigol disconnected".to_string()),
            );
        }
        RigolCommand::RefreshStatus => {
            if let Err(error) = emit_snapshot(state, sender, repaint_ctx) {
                emit(
                    sender,
                    repaint_ctx,
                    RigolEvent::Notice(format!("Refresh failed: {error}")),
                );
            }
        }
        RigolCommand::RefreshWaveforms { channels } => {
            if let Some(config) = state.config.clone() {
                match capture_waveforms(&config, &channels) {
                    Ok(waveforms) => {
                        emit(sender, repaint_ctx, RigolEvent::WaveformsUpdated(waveforms))
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::WaveformError(format!("Waveform refresh failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    repaint_ctx,
                    RigolEvent::WaveformError("Rigol is not connected".to_string()),
                );
            }
        }
        RigolCommand::SetMeasurementSlots(slots) => {
            state.measurement_slots = normalize_measurement_slots(&slots);
            if state.connected {
                let _ = emit_snapshot(state, sender, repaint_ctx);
            }
        }
        RigolCommand::Run => with_configured_scope(state, sender, repaint_ctx, |scope| {
            scope.run()?;
            Ok("Acquisition running".to_string())
        }),
        RigolCommand::Stop => with_configured_scope(state, sender, repaint_ctx, |scope| {
            scope.stop()?;
            Ok("Acquisition stopped".to_string())
        }),
        RigolCommand::Single => with_configured_scope(state, sender, repaint_ctx, |scope| {
            scope.single()?;
            Ok("Single acquisition armed".to_string())
        }),
        RigolCommand::ForceTrigger => with_configured_scope(state, sender, repaint_ctx, |scope| {
            scope.force_trigger()?;
            Ok("Force trigger sent".to_string())
        }),
        RigolCommand::Autoset => with_configured_scope(state, sender, repaint_ctx, |scope| {
            scope.autoset()?;
            Ok("Autoset started".to_string())
        }),
        RigolCommand::SetAcquireType(acquire_type) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                let label = acquire_type.to_string();
                scope.set_acquire_type(acquire_type)?;
                Ok(format!("Acquire type set to {label}"))
            })
        }
        RigolCommand::SetChannelEnabled { channel, enabled } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_enabled(channel, enabled)?;
                Ok(format!(
                    "CH{channel} {}",
                    if enabled { "enabled" } else { "disabled" }
                ))
            })
        }
        RigolCommand::SetChannelCoupling { channel, coupling } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_coupling(channel, coupling)?;
                Ok(format!("CH{channel} coupling set to {coupling}"))
            })
        }
        RigolCommand::SetChannelScale { channel, value } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_scale(channel, value)?;
                Ok(format!("CH{channel} scale set to {value:.6} V/div"))
            })
        }
        RigolCommand::SetChannelOffset { channel, value } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_offset(channel, value)?;
                Ok(format!("CH{channel} offset set to {value:.6} V"))
            })
        }
        RigolCommand::SetTimebaseScale(value) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_timebase_scale(value)?;
                Ok(format!("Timebase scale set to {value:.6} s/div"))
            })
        }
        RigolCommand::SetTimebaseOffset(value) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_timebase_offset(value)?;
                Ok(format!("Timebase offset set to {value:.6} s"))
            })
        }
        RigolCommand::SetTriggerSource(source) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_trigger_source(source.clone())?;
                Ok(format!("Trigger source set to {source}"))
            })
        }
        RigolCommand::SetTriggerLevel(value) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_trigger_level(value)?;
                Ok(format!("Trigger level set to {value:.6} V"))
            })
        }
        RigolCommand::SetTriggerSweep(sweep) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_trigger_sweep(sweep)?;
                Ok(format!("Trigger sweep set to {sweep}"))
            })
        }
        RigolCommand::SetTriggerSlope(slope) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_trigger_slope(slope)?;
                Ok(format!("Trigger slope set to {slope}"))
            })
        }
        RigolCommand::SetChannelBandwidthLimit { channel, limit } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_bandwidth_limit(channel, limit)?;
                Ok(format!("CH{channel} bandwidth limit set to {limit}"))
            })
        }
        RigolCommand::SetChannelInverted { channel, inverted } => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_channel_inverted(channel, inverted)?;
                Ok(format!(
                    "CH{channel} invert {}",
                    if inverted { "enabled" } else { "disabled" }
                ))
            })
        }
        RigolCommand::SetMemoryDepth(depth) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_memory_depth(depth)?;
                Ok(format!("Memory depth set to {depth}"))
            })
        }
        RigolCommand::SetAverages(count) => {
            with_configured_scope(state, sender, repaint_ctx, |scope| {
                scope.set_averages(count)?;
                Ok(format!("Averages set to {count}"))
            })
        }
        RigolCommand::SendScpi(command) => {
            let event = if let Some(config) = state.config.clone() {
                match connect_scope(&config)
                    .and_then(|mut scope| scope.scpi_mut().command(&command).map_err(Into::into))
                {
                    Ok(()) => RigolEvent::ConsoleResult {
                        command,
                        response: Some("OK".to_string()),
                        error: None,
                    },
                    Err(error) => RigolEvent::ConsoleResult {
                        command,
                        response: None,
                        error: Some(error.to_string()),
                    },
                }
            } else {
                RigolEvent::ConsoleResult {
                    command,
                    response: None,
                    error: Some("Rigol is not connected".to_string()),
                }
            };
            emit(sender, repaint_ctx, event);
            if state.connected {
                let _ = emit_snapshot(state, sender, repaint_ctx);
            }
        }
        RigolCommand::QueryScpi(command) => {
            let event = if let Some(config) = state.config.clone() {
                match connect_scope(&config)
                    .and_then(|mut scope| scope.scpi_mut().query_text(&command).map_err(Into::into))
                {
                    Ok(response) => RigolEvent::ConsoleResult {
                        command,
                        response: Some(response),
                        error: None,
                    },
                    Err(error) => RigolEvent::ConsoleResult {
                        command,
                        response: None,
                        error: Some(error.to_string()),
                    },
                }
            } else {
                RigolEvent::ConsoleResult {
                    command,
                    response: None,
                    error: Some("Rigol is not connected".to_string()),
                }
            };
            emit(sender, repaint_ctx, event);
        }
        RigolCommand::FetchScreenshot => {
            if let Some(config) = state.config.clone() {
                match connect_scope(&config).and_then(|mut scope| scope.capture_screenshot()) {
                    Ok(data) => emit(sender, repaint_ctx, RigolEvent::ScreenshotFetched(data)),
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::ScreenshotError(format!("Screenshot fetch failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    repaint_ctx,
                    RigolEvent::ScreenshotError("Rigol is not connected".to_string()),
                );
            }
        }
        RigolCommand::CaptureScreenshot { path } => {
            if let Some(config) = state.config.clone() {
                match connect_scope(&config).and_then(|mut scope| scope.capture_screenshot()) {
                    Ok(data) => match std::fs::write(&path, data) {
                        Ok(()) => emit(
                            sender,
                            repaint_ctx,
                            RigolEvent::FileSaved {
                                kind: "Rigol screenshot".to_string(),
                                path,
                            },
                        ),
                        Err(error) => emit(
                            sender,
                            repaint_ctx,
                            RigolEvent::Notice(format!("Failed to save screenshot: {error}")),
                        ),
                    },
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::Notice(format!("Screenshot failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    repaint_ctx,
                    RigolEvent::Notice("Rigol is not connected".to_string()),
                );
            }
        }
        RigolCommand::ExportWaveform { channel, path } => {
            if let Some(config) = state.config.clone() {
                match export_waveform_csv(&config, channel, &path) {
                    Ok(()) => {
                        emit(
                            sender,
                            repaint_ctx,
                            RigolEvent::FileSaved {
                                kind: format!("Rigol CH{channel} waveform CSV"),
                                path,
                            },
                        );
                        if state.connected {
                            let _ = emit_snapshot(state, sender, repaint_ctx);
                        }
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::Notice(format!("Waveform export failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    repaint_ctx,
                    RigolEvent::Notice("Rigol is not connected".to_string()),
                );
            }
        }
        RigolCommand::Shutdown => {}
    }
}

fn with_configured_scope<F>(
    state: &mut WorkerState,
    sender: &Sender<RigolEvent>,
    repaint_ctx: &Context,
    action: F,
) where
    F: FnOnce(&mut Dho900) -> Result<String, RigolError>,
{
    if let Some(config) = state.config.clone() {
        // Typed write operations reconnect for each action today. That keeps the
        // worker logic simple and ensures every readback starts from a known-good
        // client state, at the cost of extra round trips.
        match connect_scope(&config).and_then(|mut scope| action(&mut scope)) {
            Ok(message) => {
                emit(sender, repaint_ctx, RigolEvent::Notice(message));
                if state.connected
                    && let Err(error) = emit_snapshot(state, sender, repaint_ctx)
                {
                    emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::Notice(format!("Readback failed: {error}")),
                    );
                }
            }
            Err(error) => emit(sender, repaint_ctx, RigolEvent::Notice(error.to_string())),
        }
    } else {
        emit(
            sender,
            repaint_ctx,
            RigolEvent::Notice("Rigol is not connected".to_string()),
        );
    }
}

fn connect_scope(config: &RigolConfig) -> Result<Dho900, RigolError> {
    let conn = TcpConnection::connect(&config.host, config.port, config.timeout())?;
    Ok(Dho900::new(ScpiClient::new(conn)))
}

fn emit_snapshot(
    state: &WorkerState,
    sender: &Sender<RigolEvent>,
    repaint_ctx: &Context,
) -> Result<(), RigolError> {
    if let Some(config) = state.config.as_ref() {
        let snapshot =
            read_status_snapshot(config, state.identity.clone(), &state.measurement_slots)?;
        emit(
            sender,
            repaint_ctx,
            RigolEvent::SnapshotUpdated(Box::new(snapshot)),
        );
        Ok(())
    } else {
        Ok(())
    }
}

fn read_status_snapshot(
    config: &RigolConfig,
    identity: Option<InstrumentIdentity>,
    measurement_slots: &[MeasurementSlotConfig],
) -> Result<RigolSnapshot, RigolError> {
    // Each field is read on its own short-lived TCP connection.  The DHO900
    // firmware cannot handle back-to-back SCPI *queries* on a persistent
    // connection — the second query reliably times out.  (Write-only commands
    // interleaved with queries *do* work, which is why waveform capture can
    // reuse a connection.)
    //
    // A small delay between connections prevents the firmware from leaking
    // responses across rapidly-cycled sockets ("response scrambling").
    tracing::debug!("Starting status snapshot read");
    let started = std::time::Instant::now();

    let run_state = read_field(config, |scope| scope.query_run_state());
    let acquire_type = read_field(config, |scope| scope.query_acquire_type());
    let memory_depth = read_field(config, |scope| scope.query_memory_depth());
    let sample_rate = read_field(config, |scope| scope.query_sample_rate());
    let averages = read_field(config, |scope| scope.query_averages());
    let timebase = TimebaseSnapshot {
        scale_seconds: read_field(config, |scope| scope.query_timebase_scale()),
        offset_seconds: read_field(config, |scope| scope.query_timebase_offset()),
    };

    let channels = (1..=4)
        .map(|channel| {
            let enabled = read_field(config, |scope| scope.query_channel_enabled(channel));
            let is_enabled = enabled.value.unwrap_or(false);

            // Skip the remaining per-channel queries when the channel is off.
            // This saves ~6 connections (+ pacing delay each) per disabled
            // channel, cutting snapshot time roughly in half for typical
            // two-channel setups.
            if is_enabled {
                ChannelSnapshot {
                    channel,
                    enabled,
                    scale_volts: read_field(config, |scope| scope.query_channel_scale(channel)),
                    offset_volts: read_field(config, |scope| scope.query_channel_offset(channel)),
                    coupling: read_field(config, |scope| scope.query_channel_coupling(channel)),
                    probe_ratio: read_field(config, |scope| scope.query_channel_probe(channel)),
                    bandwidth_limit: read_field(config, |scope| {
                        scope.query_channel_bandwidth_limit(channel)
                    }),
                    inverted: read_field(config, |scope| scope.query_channel_inverted(channel)),
                }
            } else {
                ChannelSnapshot {
                    channel,
                    enabled,
                    scale_volts: Field::err("channel disabled"),
                    offset_volts: Field::err("channel disabled"),
                    coupling: Field::err("channel disabled"),
                    probe_ratio: Field::err("channel disabled"),
                    bandwidth_limit: Field::err("channel disabled"),
                    inverted: Field::err("channel disabled"),
                }
            }
        })
        .collect();

    let trigger = TriggerSnapshot {
        source: read_field(config, |scope| scope.query_trigger_source()),
        level_volts: read_field(config, |scope| scope.query_trigger_level()),
        sweep_mode: read_field(config, |scope| scope.query_trigger_sweep()),
        slope: read_field(config, |scope| scope.query_trigger_slope()),
    };

    let measurements = measurement_slots
        .iter()
        .map(|config_slot| MeasurementSlotResult {
            config: config_slot.clone(),
            result: read_field(config, |scope| {
                scope.query_measurement(config_slot.kind, config_slot.channel)
            }),
        })
        .collect();

    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Snapshot read complete"
    );

    Ok(RigolSnapshot {
        identity,
        run_state,
        acquire_type,
        memory_depth,
        sample_rate,
        averages,
        timebase,
        channels,
        trigger,
        measurements,
    })
}

/// Delay between per-field TCP connections.  The DHO900 firmware needs a brief
/// pause between rapidly-cycled connections to avoid leaking responses across
/// sockets ("response scrambling").
const INTER_QUERY_DELAY: Duration = Duration::from_millis(5);

fn read_field<T, F>(config: &RigolConfig, f: F) -> Field<T>
where
    F: FnOnce(&mut Dho900) -> Result<T, RigolError>,
{
    std::thread::sleep(INTER_QUERY_DELAY);
    match connect_scope(config).and_then(|mut scope| f(&mut scope)) {
        Ok(value) => Field::ok(value),
        Err(error) => Field::err(error.to_string()),
    }
}

fn export_waveform_csv(
    config: &RigolConfig,
    channel: u8,
    path: &PathBuf,
) -> Result<(), RigolError> {
    let mut scope = connect_scope(config)?;
    scope.stop()?;
    let export = (|| {
        let preamble = scope.query_waveform_preamble(channel)?;
        let raw = scope.capture_waveform_raw(channel)?;
        let csv = build_waveform_csv(&preamble, &raw);
        std::fs::write(path, csv).map_err(|error| RigolError::FileIo(error.to_string()))
    })();
    // Resume acquisition even when export fails so the instrument is not left in
    // an unexpected stopped state after a user action.
    let _ = scope.run();
    export
}

fn capture_waveforms(
    config: &RigolConfig,
    channels: &[u8],
) -> Result<Vec<RigolWaveform>, RigolError> {
    let mut scope = connect_scope(config)?;
    let mut waveforms = Vec::new();

    for channel in channels
        .iter()
        .copied()
        .filter(|channel| (1..=4).contains(channel))
    {
        waveforms.push(scope.capture_waveform(channel)?);
    }

    Ok(waveforms)
}

fn build_waveform_csv(preamble: &WaveformPreamble, raw: &[u8]) -> String {
    let mut csv = String::from("time_s,voltage_v\n");
    for (index, sample) in raw.iter().enumerate() {
        let time = preamble.x_origin + index as f64 * preamble.x_increment;
        let voltage =
            (*sample as f64 - preamble.y_origin - preamble.y_reference) * preamble.y_increment;
        csv.push_str(&format!("{time:.12e},{voltage:.6e}\n"));
    }
    csv
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{RigolCommand, RigolEvent, RigolRuntimeHandle, build_waveform_csv};
    use crate::devices::rigol::fake::{Answer, FakeScope, demo_answer};
    use crate::devices::rigol::model::{
        AcquireType, BandwidthLimit, ChannelCoupling, MemoryDepth, RigolConfig, RigolSnapshot,
        TriggerSlope, TriggerSource, TriggerSweep, default_measurement_slots,
    };
    use egui::Context;

    /// What the worker sends on the connection it identifies the scope on.
    const IDENTIFY: &[&str] = &["*IDN?"];

    /// A status read of the demo scope, one connection per query: CH3 and CH4 are off, so of
    /// them only the display is read.
    const SNAPSHOT_QUERIES: &[&str] = &[
        ":TRIGger:STATus?",
        ":ACQuire:TYPE?",
        ":ACQuire:MDEPth?",
        ":ACQuire:SRATe?",
        ":ACQuire:AVERages?",
        ":TIMebase:MAIN:SCALe?",
        ":TIMebase:MAIN:OFFSet?",
        ":CHANnel1:DISPlay?",
        ":CHANnel1:SCALe?",
        ":CHANnel1:OFFSet?",
        ":CHANnel1:COUPling?",
        ":CHANnel1:PROBe?",
        ":CHANnel1:BWLimit?",
        ":CHANnel1:INVert?",
        ":CHANnel2:DISPlay?",
        ":CHANnel2:SCALe?",
        ":CHANnel2:OFFSet?",
        ":CHANnel2:COUPling?",
        ":CHANnel2:PROBe?",
        ":CHANnel2:BWLimit?",
        ":CHANnel2:INVert?",
        ":CHANnel3:DISPlay?",
        ":CHANnel4:DISPlay?",
        ":TRIGger:EDGe:SOURce?",
        ":TRIGger:EDGe:LEVel?",
        ":TRIGger:SWEep?",
        ":TRIGger:EDGe:SLOPe?",
        ":MEASure:ITEM? FREQuency,CHANnel1",
        ":MEASure:ITEM? VPP,CHANnel1",
        ":MEASure:ITEM? VRMS,CHANnel1",
        ":MEASure:ITEM? PDUTy,CHANnel1",
    ];

    /// What each command of `the_scope_worker_sends_the_pinned_scpi` sends on a connection of
    /// its own, in the order the test sends them; nothing for a command that opens none. Its
    /// status reads come after it.
    const COMMAND_LINES: &[(&str, &[&str])] = &[
        ("SetMeasurementSlots", &[]),
        ("RefreshStatus", &[]),
        (
            "RefreshWaveforms",
            &[
                ":WAVeform:SOURce CHANnel1",
                ":WAVeform:PREamble?",
                ":WAVeform:SOURce CHANnel1",
                ":WAVeform:MODE NORMal",
                ":WAVeform:FORMat BYTE",
                ":WAVeform:STARt 1",
                ":WAVeform:STOP 1000",
                ":WAVeform:DATA?",
                ":WAVeform:SOURce CHANnel2",
                ":WAVeform:PREamble?",
                ":WAVeform:SOURce CHANnel2",
                ":WAVeform:MODE NORMal",
                ":WAVeform:FORMat BYTE",
                ":WAVeform:STARt 1",
                ":WAVeform:STOP 1000",
                ":WAVeform:DATA?",
            ],
        ),
        ("Run", &[":RUN"]),
        ("Stop", &[":STOP"]),
        ("Single", &[":SINGle"]),
        ("ForceTrigger", &[":TFORce"]),
        ("Autoset", &[":AUToset"]),
        ("SetAcquireType", &[":ACQuire:TYPE AVERages"]),
        ("SetChannelEnabled", &[":CHANnel3:DISPlay ON"]),
        ("SetChannelCoupling", &[":CHANnel1:COUPling AC"]),
        ("SetChannelScale", &[":CHANnel1:SCALe 5.000000000000e-1"]),
        ("SetChannelOffset", &[":CHANnel2:OFFSet -1.250000000000e0"]),
        (
            "SetTimebaseScale",
            &[":TIMebase:MAIN:SCALe 5.000000000000e-4"],
        ),
        (
            "SetTimebaseOffset",
            &[":TIMebase:MAIN:OFFSet 1.000000000000e-4"],
        ),
        ("SetTriggerSource", &[":TRIGger:EDGe:SOURce CHANnel2"]),
        ("SetTriggerLevel", &[":TRIGger:EDGe:LEVel 1.200000000000e0"]),
        ("SetTriggerSweep", &[":TRIGger:SWEep NORMal"]),
        ("SetTriggerSlope", &[":TRIGger:EDGe:SLOPe NEGative"]),
        ("SetChannelBandwidthLimit", &[":CHANnel1:BWLimit 20M"]),
        ("SetChannelInverted", &[":CHANnel2:INVert ON"]),
        ("SetMemoryDepth", &[":ACQuire:MDEPth 100000"]),
        ("SetAverages", &[":ACQuire:AVERages 16"]),
        ("SendScpi", &[":CHANnel1:DISPlay ON"]),
        ("QueryScpi", &["*IDN?"]),
        ("FetchScreenshot", &[":DISPlay:DATA? PNG"]),
        ("CaptureScreenshot", &[":DISPlay:DATA? PNG"]),
        (
            "ExportWaveform",
            &[
                ":STOP",
                ":WAVeform:SOURce CHANnel1",
                ":WAVeform:PREamble?",
                ":WAVeform:SOURce CHANnel1",
                ":WAVeform:MODE NORMal",
                ":WAVeform:FORMat BYTE",
                ":WAVeform:STARt 1",
                ":WAVeform:STOP 1000",
                ":WAVeform:DATA?",
                ":RUN",
            ],
        ),
        ("Disconnect", &[]),
        ("Run", &[":RUN"]),
    ];

    /// The notices and the console results (`command -> response`) of the same test, in order.
    const NOTICES: &[&str] = &[
        "Connected to RIGOL TECHNOLOGIES DHO924S (SN: DHO9S254400123, FW: 00.01.04)",
        "Acquisition running",
        "Acquisition stopped",
        "Single acquisition armed",
        "Force trigger sent",
        "Autoset started",
        "Acquire type set to Average",
        "CH3 enabled",
        "CH1 coupling set to AC",
        "CH1 scale set to 0.500000 V/div",
        "CH2 offset set to -1.250000 V",
        "Timebase scale set to 0.000500 s/div",
        "Timebase offset set to 0.000100 s",
        "Trigger source set to CH2",
        "Trigger level set to 1.200000 V",
        "Trigger sweep set to Normal",
        "Trigger slope set to Falling",
        "CH1 bandwidth limit set to 20 MHz",
        "CH2 invert enabled",
        "Memory depth set to 100k",
        "Averages set to 16",
        ":CHANnel1:DISPlay ON -> OK",
        "*IDN? -> RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04",
        "Rigol disconnected",
        "Acquisition running",
    ];

    /// The events of a Connect that finds the scope: the last is its status read.
    const CONNECT: &[&str] = &["state Connecting", "state Connected", "notice", "snapshot"];

    /// The events of a write while connected: its notice and the status read after it.
    const WRITE: &[&str] = &["notice", "snapshot"];

    /// How long a test waits for the next event of the worker.
    const EVENT_WAIT: Duration = Duration::from_secs(10);

    fn config(port: u16) -> RigolConfig {
        RigolConfig {
            host: "127.0.0.1".to_string(),
            port,
            timeout_ms: 2000,
        }
    }

    /// A folder `<system temp>/bcp-test-<process id>-<name>`, created empty, removed with its
    /// content on drop, also when the test fails.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("bcp-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The name of the command's variant, as `COMMAND_LINES` gives it.
    fn name(command: &RigolCommand) -> String {
        let text = format!("{command:?}");
        text.split([' ', '('])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The event as the tests expect it; the text of a notice is in `notice`.
    fn label(event: &RigolEvent) -> String {
        match event {
            RigolEvent::ConnectionStateChanged(state) => format!("state {state:?}"),
            RigolEvent::SnapshotUpdated(snapshot) => {
                assert_all_read(snapshot);
                "snapshot".to_string()
            }
            RigolEvent::WaveformsUpdated(waveforms) => waveforms
                .iter()
                .fold("waveforms".to_string(), |text, waveform| {
                    format!("{text} CH{}", waveform.channel)
                }),
            RigolEvent::WaveformError(error) => format!("waveform error {error}"),
            RigolEvent::ScreenshotFetched(_) => "screenshot".to_string(),
            RigolEvent::ScreenshotError(error) => format!("screenshot error {error}"),
            RigolEvent::ConsoleResult { .. } => "console".to_string(),
            RigolEvent::FileSaved { kind, .. } => format!("file {kind}"),
            RigolEvent::Notice(_) => "notice".to_string(),
        }
    }

    /// The text of a notice or a console result, as `NOTICES` holds it.
    fn notice(event: &RigolEvent) -> Option<String> {
        match event {
            RigolEvent::Notice(text) => Some(text.clone()),
            RigolEvent::ConsoleResult {
                command,
                response: Some(response),
                error: None,
            } => Some(format!("{command} -> {response}")),
            RigolEvent::ConsoleResult {
                command,
                response,
                error,
            } => Some(format!("{command} -> {response:?} {error:?}")),
            _ => None,
        }
    }

    /// Every field of a status read was read, but the six details of CH3 and CH4, which are off.
    fn assert_all_read(snapshot: &RigolSnapshot) {
        let text = format!("{snapshot:?}");
        assert_eq!(text.matches("error: Some(").count(), 12, "{text}");
        assert_eq!(
            text.matches("error: Some(\"channel disabled\")").count(),
            12,
            "{text}"
        );
    }

    /// Sends `command` and takes its events, which must be `events`; the next command can
    /// follow at once, before the worker's poll.
    fn exchange(
        runtime: &RigolRuntimeHandle,
        command: RigolCommand,
        events: &[&str],
    ) -> Vec<RigolEvent> {
        let name = name(&command);
        runtime.send(command);
        let mut got = Vec::new();
        while got.len() < events.len() {
            match runtime.receiver().recv_timeout(EVENT_WAIT) {
                Ok(event) => got.push(event),
                Err(_) => panic!(
                    "{name}: no event within {EVENT_WAIT:?} after {:?}",
                    got.iter().map(label).collect::<Vec<_>>()
                ),
            }
        }
        assert_eq!(got.iter().map(label).collect::<Vec<_>>(), events, "{name}");
        got
    }

    /// When the next event, a status read, arrived.
    fn next_snapshot(runtime: &RigolRuntimeHandle) -> Instant {
        match runtime.receiver().recv_timeout(EVENT_WAIT) {
            Ok(RigolEvent::SnapshotUpdated(snapshot)) => {
                assert_all_read(&snapshot);
                Instant::now()
            }
            other => panic!("expected a status read, got {other:?}"),
        }
    }

    /// The lines of each connection the fake took, by connection number. Called when no one
    /// else connects any more: a last connection of the test's own comes after all the others
    /// (the fake takes them in order), and once it is answered and closed, `lines` waits until
    /// every connection has ended.
    fn connections(fake: &FakeScope) -> Vec<Vec<String>> {
        let mut last = TcpStream::connect(("127.0.0.1", fake.port())).unwrap();
        last.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        last.write_all(b"*IDN?\n").unwrap();
        let mut answer = String::new();
        BufReader::new(&last).read_line(&mut answer).unwrap();
        drop(last);

        let lines = fake.lines();
        let mut connections = vec![Vec::new(); fake.accepted().len()];
        for (number, line) in lines {
            connections[number].push(line);
        }
        assert_eq!(
            connections.pop(),
            Some(vec!["*IDN?".to_string()]),
            "the test's own connection is not the last"
        );
        connections
    }

    /// One connection per query.
    fn one_per_connection(queries: &[&str]) -> Vec<Vec<String>> {
        queries
            .iter()
            .map(|query| vec![query.to_string()])
            .collect()
    }

    /// The status reads among `events`.
    fn reads(events: &[&str]) -> usize {
        events.iter().filter(|event| **event == "snapshot").count()
    }

    /// The connections of a command named `owner`, each with the name of whose it is: its
    /// own with `own` (none when `own` is empty), then `reads` status reads.
    fn connections_of(owner: &str, own: &[&str], reads: usize) -> Vec<(String, Vec<String>)> {
        let mut connections = Vec::new();
        if !own.is_empty() {
            connections.push((
                owner.to_string(),
                own.iter().map(ToString::to_string).collect(),
            ));
        }
        for _ in 0..reads {
            for query in one_per_connection(SNAPSHOT_QUERIES) {
                connections.push((format!("{owner} status read"), query));
            }
        }
        connections
    }

    #[test]
    fn the_scope_worker_sends_the_pinned_scpi() {
        let folder = TestDir::new("scope-worker");
        let screenshot = folder.0.join("screen.png");
        let csv = folder.0.join("ch1.csv");
        let steps: Vec<(RigolCommand, &[&str])> = vec![
            (
                RigolCommand::SetMeasurementSlots(default_measurement_slots()),
                &["snapshot"],
            ),
            (RigolCommand::RefreshStatus, &["snapshot"]),
            (
                RigolCommand::RefreshWaveforms {
                    channels: vec![1, 2],
                },
                &["waveforms CH1 CH2"],
            ),
            (RigolCommand::Run, WRITE),
            (RigolCommand::Stop, WRITE),
            (RigolCommand::Single, WRITE),
            (RigolCommand::ForceTrigger, WRITE),
            (RigolCommand::Autoset, WRITE),
            (RigolCommand::SetAcquireType(AcquireType::Average), WRITE),
            (
                RigolCommand::SetChannelEnabled {
                    channel: 3,
                    enabled: true,
                },
                WRITE,
            ),
            (
                RigolCommand::SetChannelCoupling {
                    channel: 1,
                    coupling: ChannelCoupling::Ac,
                },
                WRITE,
            ),
            (
                RigolCommand::SetChannelScale {
                    channel: 1,
                    value: 0.5,
                },
                WRITE,
            ),
            (
                RigolCommand::SetChannelOffset {
                    channel: 2,
                    value: -1.25,
                },
                WRITE,
            ),
            (RigolCommand::SetTimebaseScale(5e-4), WRITE),
            (RigolCommand::SetTimebaseOffset(1e-4), WRITE),
            (
                RigolCommand::SetTriggerSource(TriggerSource::Channel(2)),
                WRITE,
            ),
            (RigolCommand::SetTriggerLevel(1.2), WRITE),
            (RigolCommand::SetTriggerSweep(TriggerSweep::Normal), WRITE),
            (RigolCommand::SetTriggerSlope(TriggerSlope::Falling), WRITE),
            (
                RigolCommand::SetChannelBandwidthLimit {
                    channel: 1,
                    limit: BandwidthLimit::Mhz20,
                },
                WRITE,
            ),
            (
                RigolCommand::SetChannelInverted {
                    channel: 2,
                    inverted: true,
                },
                WRITE,
            ),
            (RigolCommand::SetMemoryDepth(MemoryDepth::K100), WRITE),
            (RigolCommand::SetAverages(16), WRITE),
            (
                RigolCommand::SendScpi(":CHANnel1:DISPlay ON".to_string()),
                &["console", "snapshot"],
            ),
            (RigolCommand::QueryScpi("*IDN?".to_string()), &["console"]),
            (RigolCommand::FetchScreenshot, &["screenshot"]),
            (
                RigolCommand::CaptureScreenshot {
                    path: screenshot.clone(),
                },
                &["file Rigol screenshot"],
            ),
            (
                RigolCommand::ExportWaveform {
                    channel: 1,
                    path: csv.clone(),
                },
                &["file Rigol CH1 waveform CSV", "snapshot"],
            ),
            (RigolCommand::Disconnect, &["state Disconnected", "notice"]),
            // The worker keeps the address after a disconnect, so a write still connects.
            (RigolCommand::Run, &["notice"]),
        ];
        let fake = FakeScope::start(demo_answer);
        let runtime = RigolRuntimeHandle::spawn(Context::default());
        let mut events = exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
        let mut sent = Vec::new();
        for (command, answer) in steps {
            sent.push((name(&command), reads(answer)));
            events.extend(exchange(&runtime, command, answer));
        }
        drop(runtime);
        let connections = connections(&fake);

        assert_eq!(
            sent.iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            COMMAND_LINES
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>(),
        );
        let mut expected = connections_of("Connect", IDENTIFY, reads(CONNECT));
        for ((name, reads), (_, own)) in sent.iter().zip(COMMAND_LINES) {
            expected.extend(connections_of(name, own, *reads));
        }
        for (number, (owner, lines)) in expected.iter().enumerate() {
            assert_eq!(
                connections.get(number),
                Some(lines),
                "connection {number}, of {owner}"
            );
        }
        assert_eq!(
            connections.len(),
            expected.len(),
            "more connections than pinned: {:?}",
            connections.get(expected.len()..)
        );

        assert_eq!(
            events.iter().filter_map(notice).collect::<Vec<_>>(),
            NOTICES
        );
        let Answer::Block(png) = demo_answer(":DISPlay:DATA? PNG") else {
            panic!("the fake has no screenshot");
        };
        let fetched: Vec<&Vec<u8>> = events
            .iter()
            .filter_map(|event| match event {
                RigolEvent::ScreenshotFetched(data) => Some(data),
                _ => None,
            })
            .collect();
        assert_eq!(fetched, [&png]);
        let saved: Vec<&PathBuf> = events
            .iter()
            .filter_map(|event| match event {
                RigolEvent::FileSaved { path, .. } => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(saved, [&screenshot, &csv]);
        assert_eq!(std::fs::read(&screenshot).unwrap(), png);
        let csv = std::fs::read_to_string(&csv).unwrap();
        let mut rows = csv.lines();
        assert_eq!(rows.next(), Some("time_s,voltage_v"));
        assert_eq!(rows.count(), 1000);
    }

    #[test]
    fn a_connected_scope_worker_reads_a_snapshot_every_second() {
        let fake = FakeScope::start(demo_answer);
        let runtime = RigolRuntimeHandle::spawn(Context::default());
        exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
        let first = next_snapshot(&runtime);
        let second = next_snapshot(&runtime);
        let accepted = fake.accepted();
        drop(runtime);

        let gap = second.duration_since(first);
        assert!(
            (Duration::from_millis(900)..=Duration::from_secs(5)).contains(&gap),
            "the polls came {gap:?} apart"
        );

        // The identity, then three status reads: the one of the Connect and the two polls.
        let per_read = SNAPSHOT_QUERIES.len();
        let connections = connections(&fake);
        assert!(connections.len() > 3 * per_read, "{connections:?}");
        assert!(accepted.len() > 3 * per_read, "{accepted:?}");
        assert_eq!(connections[0], IDENTIFY);
        for read in 0..3 {
            let first = 1 + read * per_read;
            assert_eq!(
                connections[first..first + per_read],
                one_per_connection(SNAPSHOT_QUERIES),
                "status read {read}"
            );
            for number in first + 1..first + per_read {
                let gap = accepted[number].duration_since(accepted[number - 1]);
                assert!(
                    gap >= Duration::from_millis(4),
                    "connection {number} came {gap:?} after the one before"
                );
            }
        }
    }

    #[test]
    fn worker_rejects_scpi_without_connection() {
        let runtime = RigolRuntimeHandle::spawn(Context::default());
        runtime.send(RigolCommand::QueryScpi("*IDN?".to_string()));
        let event = runtime.receiver().recv().unwrap();
        match event {
            RigolEvent::ConsoleResult { error, .. } => {
                assert!(error.unwrap().contains("not connected"));
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn worker_rejects_typed_write_without_connection() {
        let runtime = RigolRuntimeHandle::spawn(Context::default());
        runtime.send(RigolCommand::Run);
        let event = runtime.receiver().recv().unwrap();
        match event {
            RigolEvent::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn worker_rejects_waveform_batch_without_connection() {
        let runtime = RigolRuntimeHandle::spawn(Context::default());
        runtime.send(RigolCommand::RefreshWaveforms {
            channels: vec![1, 2],
        });
        let event = runtime.receiver().recv().unwrap();
        match event {
            RigolEvent::WaveformError(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn builds_waveform_csv_rows() {
        let preamble = crate::devices::rigol::model::WaveformPreamble {
            format: 0,
            wave_type: 0,
            points: 2,
            count: 1,
            x_increment: 0.5,
            x_origin: 0.0,
            x_reference: 0.0,
            y_increment: 0.1,
            y_origin: 0.0,
            y_reference: 127.0,
        };

        let csv = build_waveform_csv(&preamble, &[127, 128]);
        assert!(csv.contains("0.000000000000e0"));
        assert!(csv.contains("5.000000000000e-1"));
    }
}
