use std::path::PathBuf;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;

use crate::core::types::ConnectionState;
use crate::devices::rigol::driver::{Dho900, RigolError};
use crate::devices::rigol::model::{
    ChannelSnapshot, Field, InstrumentIdentity, RigolConfig, RigolMeasurements, RigolSnapshot,
    TimebaseSnapshot, TriggerSnapshot, WaveformPreamble,
};
use crate::protocol::scpi::ScpiClient;
use crate::transport::tcp::TcpConnection;

#[derive(Debug, Clone)]
pub enum RigolCommand {
    Connect(RigolConfig),
    Disconnect,
    RefreshStatus,
    SendScpi(String),
    QueryScpi(String),
    FetchScreenshot,
    CaptureScreenshot { path: PathBuf },
    ExportWaveform { channel: u8, path: PathBuf },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum RigolEvent {
    ConnectionStateChanged(ConnectionState),
    SnapshotUpdated(RigolSnapshot),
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
        }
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
    while let Ok(command) = receiver.recv() {
        if matches!(command, RigolCommand::Shutdown) {
            break;
        }
        handle_command(command, &mut state, &sender, &repaint_ctx);
    }
}

#[derive(Default)]
struct WorkerState {
    config: Option<RigolConfig>,
    identity: Option<InstrumentIdentity>,
    connected: bool,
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
    match command {
        RigolCommand::Connect(config) => {
            emit(
                sender,
                repaint_ctx,
                RigolEvent::ConnectionStateChanged(ConnectionState::Connecting),
            );

            match connect_scope(&config).and_then(|mut scope| scope.identify()) {
                Ok(identity) => {
                    state.config = Some(config.clone());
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
                    match read_status_snapshot(&config, Some(identity)) {
                        Ok(snapshot) => {
                            emit(sender, repaint_ctx, RigolEvent::SnapshotUpdated(snapshot))
                        }
                        Err(error) => emit(
                            sender,
                            repaint_ctx,
                            RigolEvent::Notice(format!(
                                "Initial Rigol status refresh failed: {error}"
                            )),
                        ),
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
            if let Some(config) = state.config.clone() {
                match read_status_snapshot(&config, state.identity.clone()) {
                    Ok(snapshot) => {
                        emit(sender, repaint_ctx, RigolEvent::SnapshotUpdated(snapshot))
                    }
                    Err(error) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::ConnectionStateChanged(ConnectionState::Error(
                            error.to_string(),
                        )),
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
                    Ok(()) => emit(
                        sender,
                        repaint_ctx,
                        RigolEvent::FileSaved {
                            kind: format!("Rigol CH{channel} waveform CSV"),
                            path,
                        },
                    ),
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

fn connect_scope(config: &RigolConfig) -> Result<Dho900, RigolError> {
    let conn = TcpConnection::connect(&config.host, config.port, config.timeout())?;
    Ok(Dho900::new(ScpiClient::new(conn)))
}

fn read_status_snapshot(
    config: &RigolConfig,
    identity: Option<InstrumentIdentity>,
) -> Result<RigolSnapshot, RigolError> {
    let run_state = read_field(config, "run-state", |scope| scope.query_run_state());
    let acquire_type = read_field(config, "acquire-type", |scope| scope.query_acquire_type());
    let timebase = TimebaseSnapshot {
        scale_seconds: read_field(config, "timebase-scale", |scope| {
            scope.query_timebase_scale()
        }),
        offset_seconds: read_field(config, "timebase-offset", |scope| {
            scope.query_timebase_offset()
        }),
    };

    let channels = (1..=4)
        .map(|channel| ChannelSnapshot {
            channel,
            enabled: read_field(config, &format!("ch{channel}-enabled"), |scope| {
                scope.query_channel_enabled(channel)
            }),
            scale_volts: read_field(config, &format!("ch{channel}-scale"), |scope| {
                scope.query_channel_scale(channel)
            }),
            offset_volts: read_field(config, &format!("ch{channel}-offset"), |scope| {
                scope.query_channel_offset(channel)
            }),
            coupling: read_field(config, &format!("ch{channel}-coupling"), |scope| {
                scope.query_channel_coupling(channel)
            }),
            probe_ratio: read_field(config, &format!("ch{channel}-probe"), |scope| {
                scope.query_channel_probe(channel)
            }),
        })
        .collect();

    let trigger = TriggerSnapshot {
        source: read_field(config, "trigger-source", |scope| {
            scope.query_trigger_source()
        }),
        level_volts: read_field(config, "trigger-level", |scope| scope.query_trigger_level()),
        mode: read_field(config, "trigger-mode", |scope| scope.query_trigger_mode()),
    };

    let measurements = RigolMeasurements {
        frequency_ch1: read_field(config, "measurement-frequency-ch1", |scope| {
            scope.query_measurement("FREQuency", 1)
        }),
        vpp_ch1: read_field(config, "measurement-vpp-ch1", |scope| {
            scope.query_measurement("VPP", 1)
        }),
        vrms_ch1: read_field(config, "measurement-vrms-ch1", |scope| {
            scope.query_measurement("VRMS", 1)
        }),
    };

    Ok(RigolSnapshot {
        identity,
        run_state,
        acquire_type,
        timebase,
        channels,
        trigger,
        measurements,
    })
}

fn read_field<T, F>(config: &RigolConfig, operation: &str, f: F) -> Field<T>
where
    F: FnOnce(&mut Dho900) -> Result<T, RigolError>,
{
    match connect_scope(config).and_then(|mut scope| f(&mut scope)) {
        Ok(value) => {
            tracing::debug!(operation, "Rigol fresh read complete");
            Field::ok(value)
        }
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
        std::fs::write(path, csv).map_err(|error| RigolError::MalformedResponse(error.to_string()))
    })();
    let _ = scope.run();
    export
}

fn build_waveform_csv(preamble: &WaveformPreamble, raw: &[u8]) -> String {
    let mut csv = String::from("time_s,voltage_v\n");
    for (index, sample) in raw.iter().enumerate() {
        let time = preamble.x_origin + index as f64 * preamble.x_increment;
        let voltage =
            (*sample as f64 - preamble.y_reference) * preamble.y_increment + preamble.y_origin;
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
