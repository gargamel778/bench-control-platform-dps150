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
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};

use crate::core::types::{ConnectionState, Wake};
use crate::core::worker::{Shutdown, WorkerHandle};
use crate::devices::rigol::driver::{Dho900, RigolError};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, ChannelSnapshot, Field, InstrumentIdentity,
    MeasurementSlotConfig, MeasurementSlotResult, MemoryDepth, RigolConfig, RigolSnapshot,
    RigolWaveform, TimebaseSnapshot, TriggerSlope, TriggerSnapshot, TriggerSource, TriggerSweep,
    WaveformPreamble, default_measurement_slots, normalize_measurement_slots,
};
use crate::protocol::scpi::{ScpiClient, ScpiError};
use crate::transport::tcp::{TcpConnection, TcpError};

/// How long the worker waits while connected without a command before it reads the status.
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// This many failed status polls in a row end the session.
const FAILED_POLLS: u32 = 3;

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

impl Shutdown for RigolCommand {
    const SHUTDOWN: Self = Self::Shutdown;
}

/// The app's end of the scope's worker.
pub type RigolRuntimeHandle = WorkerHandle<RigolCommand, RigolEvent>;

impl WorkerHandle<RigolCommand, RigolEvent> {
    /// Starts the scope's worker; it calls `wake` after every event.
    pub fn spawn(wake: Wake) -> Self {
        Self::start(move |command_rx, event_tx| {
            worker_loop(command_rx, event_tx, wake, POLL_INTERVAL)
        })
    }
}

fn worker_loop(
    receiver: Receiver<RigolCommand>,
    sender: Sender<RigolEvent>,
    wake: Wake,
    interval: Duration,
) {
    let mut state = WorkerState::default();

    loop {
        // When connected, a status read runs only after one interval without a command: a stream
        // of commands, such as live waveforms, puts it off, and the scope always gets that
        // interval of quiet before a status read. A change to this timing is tried on the scope
        // with its owner first (docs/devices/rigol-dho924s.md).
        // When disconnected, block until the UI sends the next command.
        let command = if state.connected {
            match receiver.recv_timeout(interval) {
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
            Some(command) => handle_command(command, &mut state, &sender, &wake),
            None => poll(&mut state, &sender, &wake),
        }
    }
}

/// A status read after an interval without a command. A read that reaches the scope sets the
/// count of failed polls to zero; a failed one is reported, and the `FAILED_POLLS`-th in a row
/// ends the session with its error instead.
fn poll(state: &mut WorkerState, sender: &Sender<RigolEvent>, wake: &Wake) {
    match emit_snapshot(state, sender, wake) {
        Ok(()) => state.failed_polls = 0,
        Err(error) => {
            state.failed_polls += 1;
            if state.failed_polls < FAILED_POLLS {
                emit(
                    sender,
                    wake,
                    RigolEvent::Notice(format!("Live refresh failed: {error}")),
                );
            } else {
                // The scope is most likely off or its cable out: the session ends, and only the
                // user's next Connect opens one again.
                state.end_session();
                emit(
                    sender,
                    wake,
                    RigolEvent::ConnectionStateChanged(ConnectionState::Error(error.to_string())),
                );
            }
        }
    }
}

#[derive(Default)]
struct WorkerState {
    /// The scope's address while connected; nothing is sent without it.
    config: Option<RigolConfig>,
    identity: Option<InstrumentIdentity>,
    connected: bool,
    measurement_slots: Vec<MeasurementSlotConfig>,
    /// The failed status polls in a row.
    failed_polls: u32,
}

impl WorkerState {
    /// Forgets the scope: no command reaches it until the next Connect.
    fn end_session(&mut self) {
        self.config = None;
        self.identity = None;
        self.connected = false;
        self.failed_polls = 0;
    }
}

fn emit(sender: &Sender<RigolEvent>, wake: &Wake, event: RigolEvent) {
    let _ = sender.send(event);
    wake();
}

fn handle_command(
    command: RigolCommand,
    state: &mut WorkerState,
    sender: &Sender<RigolEvent>,
    wake: &Wake,
) {
    if state.measurement_slots.is_empty() {
        state.measurement_slots = default_measurement_slots();
    }

    match command {
        RigolCommand::Connect(config) => {
            emit(
                sender,
                wake,
                RigolEvent::ConnectionStateChanged(ConnectionState::Connecting),
            );

            // The scope before is forgotten; a failed Connect leaves none.
            state.end_session();
            tracing::info!("Connecting to {}:{}", config.host, config.port);
            // `identify` checks the model before any other command is sent.
            match connect_scope(&config).and_then(|mut scope| scope.identify()) {
                Ok(identity) => {
                    tracing::info!(%identity, "Identified instrument");
                    state.config = Some(config);
                    state.identity = Some(identity.clone());
                    state.connected = true;
                    emit(
                        sender,
                        wake,
                        RigolEvent::ConnectionStateChanged(ConnectionState::Connected),
                    );
                    emit(
                        sender,
                        wake,
                        RigolEvent::Notice(format!("Connected to {identity}")),
                    );
                    tracing::info!("Starting initial snapshot read...");
                    if let Err(error) = emit_snapshot(state, sender, wake) {
                        tracing::warn!(%error, "Initial snapshot failed");
                        emit(
                            sender,
                            wake,
                            RigolEvent::Notice(format!(
                                "Initial Rigol status refresh failed: {error}"
                            )),
                        );
                    }
                }
                Err(error) => {
                    emit(
                        sender,
                        wake,
                        RigolEvent::ConnectionStateChanged(ConnectionState::Error(
                            error.to_string(),
                        )),
                    );
                }
            }
        }
        RigolCommand::Disconnect => {
            state.end_session();
            emit(
                sender,
                wake,
                RigolEvent::ConnectionStateChanged(ConnectionState::Disconnected),
            );
            emit(
                sender,
                wake,
                RigolEvent::Notice("Rigol disconnected".to_string()),
            );
        }
        RigolCommand::RefreshStatus => {
            if let Err(error) = emit_snapshot(state, sender, wake) {
                emit(
                    sender,
                    wake,
                    RigolEvent::Notice(format!("Refresh failed: {error}")),
                );
            }
        }
        RigolCommand::RefreshWaveforms { channels } => {
            if let Some(config) = state.config.clone() {
                match capture_waveforms(&config, &channels) {
                    Ok(waveforms) => emit(sender, wake, RigolEvent::WaveformsUpdated(waveforms)),
                    Err(error) => emit(
                        sender,
                        wake,
                        RigolEvent::WaveformError(format!("Waveform refresh failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    wake,
                    RigolEvent::WaveformError("Rigol is not connected".to_string()),
                );
            }
        }
        RigolCommand::SetMeasurementSlots(slots) => {
            state.measurement_slots = normalize_measurement_slots(&slots);
            if state.connected {
                let _ = emit_snapshot(state, sender, wake);
            }
        }
        RigolCommand::Run => with_configured_scope(state, sender, wake, |scope| {
            scope.run()?;
            Ok("Acquisition running".to_string())
        }),
        RigolCommand::Stop => with_configured_scope(state, sender, wake, |scope| {
            scope.stop()?;
            Ok("Acquisition stopped".to_string())
        }),
        RigolCommand::Single => with_configured_scope(state, sender, wake, |scope| {
            scope.single()?;
            Ok("Single acquisition armed".to_string())
        }),
        RigolCommand::ForceTrigger => with_configured_scope(state, sender, wake, |scope| {
            scope.force_trigger()?;
            Ok("Force trigger sent".to_string())
        }),
        RigolCommand::Autoset => with_configured_scope(state, sender, wake, |scope| {
            scope.autoset()?;
            Ok("Autoset started".to_string())
        }),
        RigolCommand::SetAcquireType(acquire_type) => {
            with_configured_scope(state, sender, wake, |scope| {
                let label = acquire_type.to_string();
                scope.set_acquire_type(acquire_type)?;
                Ok(format!("Acquire type set to {label}"))
            })
        }
        RigolCommand::SetChannelEnabled { channel, enabled } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_enabled(channel, enabled)?;
                Ok(format!(
                    "CH{channel} {}",
                    if enabled { "enabled" } else { "disabled" }
                ))
            })
        }
        RigolCommand::SetChannelCoupling { channel, coupling } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_coupling(channel, coupling)?;
                Ok(format!("CH{channel} coupling set to {coupling}"))
            })
        }
        RigolCommand::SetChannelScale { channel, value } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_scale(channel, value)?;
                Ok(format!("CH{channel} scale set to {value:.6} V/div"))
            })
        }
        RigolCommand::SetChannelOffset { channel, value } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_offset(channel, value)?;
                Ok(format!("CH{channel} offset set to {value:.6} V"))
            })
        }
        RigolCommand::SetTimebaseScale(value) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_timebase_scale(value)?;
                Ok(format!("Timebase scale set to {value:.6} s/div"))
            })
        }
        RigolCommand::SetTimebaseOffset(value) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_timebase_offset(value)?;
                Ok(format!("Timebase offset set to {value:.6} s"))
            })
        }
        RigolCommand::SetTriggerSource(source) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_trigger_source(source.clone())?;
                Ok(format!("Trigger source set to {source}"))
            })
        }
        RigolCommand::SetTriggerLevel(value) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_trigger_level(value)?;
                Ok(format!("Trigger level set to {value:.6} V"))
            })
        }
        RigolCommand::SetTriggerSweep(sweep) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_trigger_sweep(sweep)?;
                Ok(format!("Trigger sweep set to {sweep}"))
            })
        }
        RigolCommand::SetTriggerSlope(slope) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_trigger_slope(slope)?;
                Ok(format!("Trigger slope set to {slope}"))
            })
        }
        RigolCommand::SetChannelBandwidthLimit { channel, limit } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_bandwidth_limit(channel, limit)?;
                Ok(format!("CH{channel} bandwidth limit set to {limit}"))
            })
        }
        RigolCommand::SetChannelInverted { channel, inverted } => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_channel_inverted(channel, inverted)?;
                Ok(format!(
                    "CH{channel} invert {}",
                    if inverted { "enabled" } else { "disabled" }
                ))
            })
        }
        RigolCommand::SetMemoryDepth(depth) => {
            with_configured_scope(state, sender, wake, |scope| {
                scope.set_memory_depth(depth)?;
                Ok(format!("Memory depth set to {depth}"))
            })
        }
        RigolCommand::SetAverages(count) => with_configured_scope(state, sender, wake, |scope| {
            scope.set_averages(count)?;
            Ok(format!("Averages set to {count}"))
        }),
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
            emit(sender, wake, event);
            if state.connected {
                let _ = emit_snapshot(state, sender, wake);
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
            emit(sender, wake, event);
        }
        RigolCommand::FetchScreenshot => {
            if let Some(config) = state.config.clone() {
                match connect_scope(&config).and_then(|mut scope| scope.capture_screenshot()) {
                    Ok(data) => emit(sender, wake, RigolEvent::ScreenshotFetched(data)),
                    Err(error) => emit(
                        sender,
                        wake,
                        RigolEvent::ScreenshotError(format!("Screenshot fetch failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    wake,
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
                            wake,
                            RigolEvent::FileSaved {
                                kind: "Rigol screenshot".to_string(),
                                path,
                            },
                        ),
                        Err(error) => emit(
                            sender,
                            wake,
                            RigolEvent::Notice(format!("Failed to save screenshot: {error}")),
                        ),
                    },
                    Err(error) => emit(
                        sender,
                        wake,
                        RigolEvent::Notice(format!("Screenshot failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    wake,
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
                            wake,
                            RigolEvent::FileSaved {
                                kind: format!("Rigol CH{channel} waveform CSV"),
                                path,
                            },
                        );
                        if state.connected {
                            let _ = emit_snapshot(state, sender, wake);
                        }
                    }
                    Err(error) => emit(
                        sender,
                        wake,
                        RigolEvent::Notice(format!("Waveform export failed: {error}")),
                    ),
                }
            } else {
                emit(
                    sender,
                    wake,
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
    wake: &Wake,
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
                emit(sender, wake, RigolEvent::Notice(message));
                if state.connected
                    && let Err(error) = emit_snapshot(state, sender, wake)
                {
                    emit(
                        sender,
                        wake,
                        RigolEvent::Notice(format!("Readback failed: {error}")),
                    );
                }
            }
            Err(error) => emit(sender, wake, RigolEvent::Notice(error.to_string())),
        }
    } else {
        emit(
            sender,
            wake,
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
    wake: &Wake,
) -> Result<(), RigolError> {
    if let Some(config) = state.config.as_ref() {
        let mut read = StatusRead::new(config);
        let snapshot =
            read_status_snapshot(&mut read, state.identity.clone(), &state.measurement_slots);
        let snapshot = read.result(snapshot)?;
        emit(
            sender,
            wake,
            RigolEvent::SnapshotUpdated(Box::new(snapshot)),
        );
        Ok(())
    } else {
        Ok(())
    }
}

fn read_status_snapshot(
    read: &mut StatusRead<'_>,
    identity: Option<InstrumentIdentity>,
    measurement_slots: &[MeasurementSlotConfig],
) -> RigolSnapshot {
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

    let run_state = read.field(|scope| scope.query_run_state());
    let acquire_type = read.field(|scope| scope.query_acquire_type());
    let memory_depth = read.field(|scope| scope.query_memory_depth());
    let sample_rate = read.field(|scope| scope.query_sample_rate());
    let averages = read.field(|scope| scope.query_averages());
    let timebase = TimebaseSnapshot {
        scale_seconds: read.field(|scope| scope.query_timebase_scale()),
        offset_seconds: read.field(|scope| scope.query_timebase_offset()),
    };

    let channels = (1..=4)
        .map(|channel| {
            let enabled = read.field(|scope| scope.query_channel_enabled(channel));
            let is_enabled = enabled.value.unwrap_or(false);

            // Skip the remaining per-channel queries when the channel is off.
            // This saves ~6 connections (+ pacing delay each) per disabled
            // channel, cutting snapshot time roughly in half for typical
            // two-channel setups.
            if is_enabled {
                ChannelSnapshot {
                    channel,
                    enabled,
                    scale_volts: read.field(|scope| scope.query_channel_scale(channel)),
                    offset_volts: read.field(|scope| scope.query_channel_offset(channel)),
                    coupling: read.field(|scope| scope.query_channel_coupling(channel)),
                    probe_ratio: read.field(|scope| scope.query_channel_probe(channel)),
                    bandwidth_limit: read
                        .field(|scope| scope.query_channel_bandwidth_limit(channel)),
                    inverted: read.field(|scope| scope.query_channel_inverted(channel)),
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
        source: read.field(|scope| scope.query_trigger_source()),
        level_volts: read.field(|scope| scope.query_trigger_level()),
        sweep_mode: read.field(|scope| scope.query_trigger_sweep()),
        slope: read.field(|scope| scope.query_trigger_slope()),
    };

    let measurements = measurement_slots
        .iter()
        .map(|config_slot| MeasurementSlotResult {
            config: config_slot.clone(),
            result: read
                .field(|scope| scope.query_measurement(config_slot.kind, config_slot.channel)),
        })
        .collect();

    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Snapshot read complete"
    );

    RigolSnapshot {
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
    }
}

/// Delay between per-field TCP connections.  The DHO900 firmware needs a brief
/// pause between rapidly-cycled connections to avoid leaking responses across
/// sockets ("response scrambling").
const INTER_QUERY_DELAY: Duration = Duration::from_millis(5);

/// One status read, a field on a connection of its own. A field whose connection does not open
/// ends the read: no field after it is tried, and the read fails; so does a first field whose
/// reply does not come within the timeout. A later field that gets no reply, or whose connection
/// breaks, fails alone, unless no field of the read got a reply at all.
struct StatusRead<'a> {
    config: &'a RigolConfig,
    /// The connections it opened or tried to open.
    tried: usize,
    /// Why a connection did not open, or the first field got no reply in time; then the scope is
    /// out of reach.
    unreachable: Option<RigolError>,
    /// Whether a field got a reply, a value or one the driver refused.
    answered: bool,
    /// The error of the last field that got no reply.
    lost: Option<RigolError>,
}

impl<'a> StatusRead<'a> {
    fn new(config: &'a RigolConfig) -> Self {
        Self {
            config,
            tried: 0,
            unreachable: None,
            answered: false,
            lost: None,
        }
    }

    fn field<T, F>(&mut self, f: F) -> Field<T>
    where
        F: FnOnce(&mut Dho900) -> Result<T, RigolError>,
    {
        if let Some(error) = &self.unreachable {
            return Field::err(error.to_string());
        }
        std::thread::sleep(INTER_QUERY_DELAY);
        self.tried += 1;
        let mut scope = match connect_scope(self.config) {
            Ok(scope) => scope,
            Err(error) => {
                let text = error.to_string();
                self.unreachable = Some(error);
                return Field::err(text);
            }
        };
        match f(&mut scope) {
            Ok(value) => {
                self.answered = true;
                Field::ok(value)
            }
            Err(error) => {
                let text = error.to_string();
                let timed_out = matches!(
                    error,
                    RigolError::Transport(TcpError::Timeout(_))
                        | RigolError::Scpi(ScpiError::Transport(TcpError::Timeout(_)))
                );
                if timed_out && self.tried == 1 {
                    self.unreachable = Some(error);
                } else if matches!(
                    error,
                    RigolError::Transport(_) | RigolError::Scpi(ScpiError::Transport(_))
                ) {
                    self.lost = Some(error);
                } else {
                    self.answered = true;
                }
                Field::err(text)
            }
        }
    }

    /// `snapshot`, or why the read did not reach the scope.
    fn result(&mut self, snapshot: RigolSnapshot) -> Result<RigolSnapshot, RigolError> {
        if let Some(error) = self.unreachable.take() {
            return Err(error);
        }
        match self.lost.take() {
            Some(error) if !self.answered => Err(error),
            _ => Ok(snapshot),
        }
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use std::net::TcpListener;

    use super::{
        RigolCommand, RigolEvent, RigolRuntimeHandle, StatusRead, build_waveform_csv,
        read_status_snapshot, worker_loop,
    };
    use crate::core::types::{ConnectionState, Wake};
    use crate::devices::rigol::fake::{Answer, FakeScope, demo_answer};
    use crate::devices::rigol::model::{
        AcquireType, BandwidthLimit, ChannelCoupling, MemoryDepth, RigolConfig, RigolSnapshot,
        TriggerSlope, TriggerSource, TriggerSweep, default_measurement_slots,
    };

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
        ("Run", &[]),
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
        "Rigol is not connected",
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
            // The worker forgets the address at a disconnect: a write sends nothing.
            (RigolCommand::Run, &["notice"]),
        ];
        let fake = FakeScope::start(demo_answer);
        // No poll comes between the commands: the status reads are those the commands make.
        let runtime = polling(Duration::from_secs(3600));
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
        let runtime = RigolRuntimeHandle::spawn(Arc::new(|| {}));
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

    /// How long a test watches for an event that must not come.
    const QUIET: Duration = Duration::from_millis(300);

    /// A worker that reads the status after every `interval` without a command while connected.
    fn polling(interval: Duration) -> RigolRuntimeHandle {
        RigolRuntimeHandle::start(move |commands, events| {
            worker_loop(commands, events, Arc::new(|| {}), interval)
        })
    }

    /// The next event that is no status read; panics when none comes within `EVENT_WAIT`.
    fn next_other(runtime: &RigolRuntimeHandle) -> RigolEvent {
        let deadline = Instant::now() + EVENT_WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match runtime.receiver().recv_timeout(left) {
                Ok(RigolEvent::SnapshotUpdated(_)) => {}
                Ok(event) => return event,
                Err(_) => panic!("no event within {EVENT_WAIT:?}"),
            }
        }
    }

    /// Answers `*IDN?` as a DM858 multimeter does, and nothing else.
    fn multimeter_answer(line: &str) -> Answer {
        match line {
            "*IDN?" => Answer::Line("Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22".into()),
            _ => Answer::Silent,
        }
    }

    #[test]
    fn three_failed_polls_in_a_row_end_the_session_until_the_next_connect() {
        let fake = FakeScope::start(demo_answer);
        let runtime = polling(Duration::from_millis(20));
        exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
        // The scope goes away: every connection to it is refused from now on.
        drop(fake);
        for poll in 1..=2 {
            let event = next_other(&runtime);
            let text = notice(&event).unwrap_or_else(|| panic!("poll {poll}: {event:?}"));
            assert!(
                text.starts_with("Live refresh failed: connection failed"),
                "poll {poll}: {text}"
            );
        }
        match next_other(&runtime) {
            RigolEvent::ConnectionStateChanged(ConnectionState::Error(error)) => {
                assert!(error.starts_with("connection failed"), "{error}");
            }
            other => panic!("expected the end of the session, got {other:?}"),
        }
        // No poll after the end, and a write finds no scope.
        let quiet = runtime.receiver().recv_timeout(QUIET);
        assert!(quiet.is_err(), "{quiet:?}");
        let events = exchange(&runtime, RigolCommand::Run, &["notice"]);
        assert_eq!(notice(&events[0]).unwrap(), "Rigol is not connected");

        // The user's next Connect opens a session again.
        let fake = FakeScope::start(demo_answer);
        exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
    }

    #[test]
    fn a_status_read_tries_no_field_after_one_that_could_not_connect() {
        // A port that nothing listens on any more.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = config(port);
        let mut read = StatusRead::new(&config);
        let snapshot = read_status_snapshot(&mut read, None, &default_measurement_slots());
        let result = read.result(snapshot);
        assert!(result.is_err(), "{result:?}");
        assert_eq!(read.tried, 1);
    }

    /// Answers as `demo_answer`, each status query after 20 ms: a status read of the demo scope,
    /// 31 queries, takes more than 600 ms.
    fn slow_answer(line: &str) -> Answer {
        if line != "*IDN?" {
            std::thread::sleep(Duration::from_millis(20));
        }
        demo_answer(line)
    }

    /// Answers nothing, as a peer that takes the connection and stays silent.
    fn silent_answer(_line: &str) -> Answer {
        Answer::Silent
    }

    #[test]
    fn a_command_sent_during_a_slow_status_read_is_taken_before_the_next_read() {
        // A status read takes three times the interval. The worker is made before the fake, so
        // that on a failure the fake goes first: the worker's reads then fail, its session ends
        // and it takes its Shutdown, and the drop of the worker does not wait for ever.
        let runtime = polling(Duration::from_millis(200));
        let fake = FakeScope::start(slow_answer);
        exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
        // Wait until the first timed read has opened its first connection.
        let connect = 1 + SNAPSHOT_QUERIES.len();
        let deadline = Instant::now() + EVENT_WAIT;
        while fake.accepted().len() <= connect {
            assert!(Instant::now() < deadline, "no status read began");
            std::thread::sleep(Duration::from_millis(5));
        }
        exchange(
            &runtime,
            RigolCommand::Disconnect,
            &["snapshot", "state Disconnected", "notice"],
        );
        drop(runtime);
        // The read of the Connect and the one the Disconnect came during, no other.
        let connections = connections(&fake);
        assert_eq!(connections.len(), 1 + 2 * SNAPSHOT_QUERIES.len());
    }

    #[test]
    fn a_status_read_whose_first_field_gets_no_reply_tries_no_other() {
        let fake = FakeScope::start(silent_answer);
        let config = RigolConfig {
            timeout_ms: 200,
            ..config(fake.port())
        };
        let mut read = StatusRead::new(&config);
        let snapshot = read_status_snapshot(&mut read, None, &default_measurement_slots());
        let result = read.result(snapshot);
        assert!(result.is_err(), "{result:?}");
        assert_eq!(read.tried, 1);
    }

    #[test]
    fn a_status_read_without_any_reply_fails() {
        // The scope takes each connection and closes it without a reply. With every channel
        // read as off, a status read opens 19 connections.
        const FIELDS: usize = 19;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        // The scope takes connections until the test is done or `EVENT_WAIT` has passed.
        let done = Arc::new(AtomicBool::new(false));
        let scope = {
            let done = Arc::clone(&done);
            std::thread::spawn(move || {
                let deadline = Instant::now() + EVENT_WAIT;
                while !done.load(Ordering::SeqCst) && Instant::now() < deadline {
                    match listener.accept() {
                        Ok((stream, _)) => drop(stream),
                        Err(_) => std::thread::sleep(Duration::from_millis(1)),
                    }
                }
            })
        };
        // Each close comes at once; the long timeout keeps a slow accept on a loaded machine from
        // reading as a first field without a reply, which would end the read there.
        let config = RigolConfig {
            timeout_ms: 8000,
            ..config(port)
        };
        let mut read = StatusRead::new(&config);
        let snapshot = read_status_snapshot(&mut read, None, &default_measurement_slots());
        let result = read.result(snapshot);
        done.store(true, Ordering::SeqCst);
        scope.join().unwrap();
        assert!(result.is_err(), "{result:?}");
        assert_eq!(read.tried, FIELDS, "{result:?}");
    }

    #[test]
    fn no_status_is_read_while_commands_arrive_within_the_interval() {
        let interval = Duration::from_millis(500);
        let fake = FakeScope::start(demo_answer);
        let runtime = polling(interval);
        exchange(
            &runtime,
            RigolCommand::Connect(config(fake.port())),
            CONNECT,
        );
        // Each fetch is followed 20 ms later by the next one, as live waveforms at a high rate,
        // for three intervals. Not faster: thousands of short connections in a few seconds use up
        // the local ports of a machine that runs this test over and over.
        let fetch = || RigolCommand::RefreshWaveforms {
            channels: vec![1, 2],
        };
        let stream_ends = Instant::now() + 3 * interval;
        runtime.send(fetch());
        let deadline = Instant::now() + EVENT_WAIT;
        let mut fetches = 0;
        let last = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match runtime.receiver().recv_timeout(left) {
                Ok(RigolEvent::WaveformsUpdated(_)) => {
                    fetches += 1;
                    if Instant::now() >= stream_ends {
                        break Instant::now();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    runtime.send(fetch());
                }
                Ok(RigolEvent::SnapshotUpdated(_)) => {
                    panic!("a status read after {fetches} waveform fetches")
                }
                Ok(other) => panic!("unexpected event: {other:?}"),
                Err(_) => panic!("{fetches} waveform fetches within {EVENT_WAIT:?}"),
            }
        };
        assert!(fetches > 3, "{fetches} waveform fetches");
        // After an interval without a command, a status read runs.
        let left = deadline.saturating_duration_since(Instant::now());
        match runtime.receiver().recv_timeout(left) {
            Ok(RigolEvent::SnapshotUpdated(snapshot)) => {
                assert_all_read(&snapshot);
                let gap = last.elapsed();
                assert!(
                    gap >= interval,
                    "the status read came {gap:?} after the last fetch"
                );
            }
            other => panic!("expected a status read, got {other:?}"),
        }
    }

    #[test]
    fn a_connect_to_another_instrument_fails_and_forgets_the_scope_before_it() {
        let scope = FakeScope::start(demo_answer);
        let multimeter = FakeScope::start(multimeter_answer);
        let runtime = polling(Duration::from_secs(3600));
        exchange(
            &runtime,
            RigolCommand::Connect(config(scope.port())),
            CONNECT,
        );
        let events = exchange(
            &runtime,
            RigolCommand::Connect(config(multimeter.port())),
            &[
                "state Connecting",
                "state Error(\"the instrument names itself 'DM858', not a DHO900\")",
            ],
        );
        assert_eq!(events.len(), 2);
        // Neither the scope before nor the multimeter gets a command.
        exchange(&runtime, RigolCommand::Run, &["notice"]);
        exchange(
            &runtime,
            RigolCommand::SendScpi(":RUN".to_string()),
            &["console"],
        );
        drop(runtime);
        assert_eq!(connections(&multimeter), [IDENTIFY]);
        let mut expected = vec![IDENTIFY.iter().map(ToString::to_string).collect::<Vec<_>>()];
        expected.extend(one_per_connection(SNAPSHOT_QUERIES));
        assert_eq!(connections(&scope), expected);
    }

    #[test]
    fn worker_rejects_scpi_without_connection() {
        let runtime = RigolRuntimeHandle::spawn(Arc::new(|| {}));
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
        let runtime = RigolRuntimeHandle::spawn(Arc::new(|| {}));
        runtime.send(RigolCommand::Run);
        let event = runtime.receiver().recv().unwrap();
        match event {
            RigolEvent::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn worker_rejects_waveform_batch_without_connection() {
        let runtime = RigolRuntimeHandle::spawn(Arc::new(|| {}));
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
    fn every_scope_worker_event_wakes_the_ui() {
        let folder = TestDir::new("scope-wakes");
        let wakes = Arc::new(AtomicUsize::new(0));
        let wake: Wake = {
            let wakes = Arc::clone(&wakes);
            Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            })
        };
        let runtime = RigolRuntimeHandle::spawn(wake);
        let events = runtime.receiver().clone();
        // Without a connection no command opens one: each answers with its events, or none.
        for command in [
            RigolCommand::RefreshStatus,
            RigolCommand::SetMeasurementSlots(default_measurement_slots()),
            RigolCommand::Run,
            RigolCommand::RefreshWaveforms {
                channels: vec![1, 2],
            },
            RigolCommand::SendScpi(":RUN".to_string()),
            RigolCommand::QueryScpi("*IDN?".to_string()),
            RigolCommand::FetchScreenshot,
            RigolCommand::CaptureScreenshot {
                path: folder.0.join("screen.png"),
            },
            RigolCommand::ExportWaveform {
                channel: 1,
                path: folder.0.join("ch1.csv"),
            },
            RigolCommand::Disconnect,
        ] {
            runtime.send(command);
        }
        // The drop's Shutdown comes after the commands; after the join every wake has happened.
        drop(runtime);
        let events: Vec<RigolEvent> = events.try_iter().collect();
        assert_eq!(
            events.iter().map(label).collect::<Vec<_>>(),
            [
                "notice",
                "waveform error Rigol is not connected",
                "console",
                "console",
                "screenshot error Rigol is not connected",
                "notice",
                "notice",
                "state Disconnected",
                "notice",
            ]
        );
        assert_eq!(wakes.load(Ordering::SeqCst), events.len());
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0);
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
