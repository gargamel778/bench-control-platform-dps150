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

    /// No worker either, but the commands can be read back. For tests.
    #[cfg(test)]
    pub fn probe() -> (Self, Receiver<RigolCommand>) {
        let (command_tx, command_rx) = unbounded();
        let (_, event_rx) = unbounded();

        let handle = Self {
            sender: command_tx,
            receiver: event_rx,
            join: None,
            idle: false,
        };
        (handle, command_rx)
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
    use super::{RigolCommand, RigolEvent, RigolRuntimeHandle, build_waveform_csv};
    use egui::Context;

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
