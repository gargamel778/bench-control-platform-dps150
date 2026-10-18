//! FNIRSI FNB58 worker runtime.
//!
//! One worker thread owns the HID session. While connected it reads the
//! 100 samples/s stream continuously, integrates every sample into the
//! running totals, and emits one averaged reading per batch.

use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use egui::Context;

use crate::core::types::ConnectionState;
use crate::devices::fnb58::driver::{DeviceError, Fnb58, USB_PID, USB_VID};
use crate::devices::fnb58::model::{Fnb58Reading, Totals};
use crate::protocol::fnb58::{SAMPLE_INTERVAL_S, Sample};
use crate::transport::hid::{HidDeviceSummary, HidPort, find_devices};

/// One reading per batch, i.e. 10 readings/s for the UI.
const BATCH_WINDOW: Duration = Duration::from_millis(100);
const STALL_TIMEOUT: Duration = Duration::from_secs(2);

/// Commands sent from the UI thread to the FNB58 worker.
#[derive(Debug, Clone)]
pub enum Fnb58Command {
    RefreshDevices,
    Connect,
    Disconnect,
    ResetTotals,
    Shutdown,
}

/// Events emitted by the FNB58 worker back to the UI.
#[derive(Debug, Clone)]
pub enum Fnb58Event {
    ConnectionStateChanged(ConnectionState),
    DevicesUpdated(Vec<HidDeviceSummary>),
    Reading(Fnb58Reading),
    Notice(String),
}

pub struct Fnb58RuntimeHandle {
    sender: Sender<Fnb58Command>,
    receiver: Receiver<Fnb58Event>,
    join: Option<JoinHandle<()>>,
}

impl Fnb58RuntimeHandle {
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

    pub fn send(&self, command: Fnb58Command) {
        let _ = self.sender.send(command);
    }

    pub fn receiver(&self) -> &Receiver<Fnb58Event> {
        &self.receiver
    }
}

impl Drop for Fnb58RuntimeHandle {
    fn drop(&mut self) {
        let _ = self.sender.send(Fnb58Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Session {
    device: Fnb58<HidPort>,
    totals: Totals,
    /// Samples since connect; the reading time base.
    samples: u64,
}

impl Session {
    fn reading(&mut self, samples: &[Sample]) -> Option<Fnb58Reading> {
        for sample in samples {
            self.totals.add(sample);
        }
        self.samples += samples.len() as u64;
        Fnb58Reading::average(
            self.samples as f64 * SAMPLE_INTERVAL_S,
            samples,
            self.totals,
        )
    }
}

fn worker_loop(receiver: Receiver<Fnb58Command>, sender: Sender<Fnb58Event>, repaint_ctx: Context) {
    let mut session: Option<Session> = None;
    loop {
        // While connected, reading the stream paces the loop.
        let command = if session.is_some() {
            match receiver.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        } else {
            match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };

        match command {
            Some(Fnb58Command::Shutdown) => break,
            Some(command) => handle_command(command, &mut session, &sender, &repaint_ctx),
            None => {
                let Some(active) = session.as_mut() else {
                    continue;
                };
                match active.device.read_samples(BATCH_WINDOW) {
                    Ok(samples) => {
                        if let Some(reading) = active.reading(&samples) {
                            emit(&sender, &repaint_ctx, Fnb58Event::Reading(reading));
                        }
                    }
                    Err(error) => {
                        session = None;
                        emit(
                            &sender,
                            &repaint_ctx,
                            Fnb58Event::ConnectionStateChanged(ConnectionState::Error(
                                error.to_string(),
                            )),
                        );
                    }
                }
            }
        }
    }
}

fn emit(sender: &Sender<Fnb58Event>, repaint_ctx: &Context, event: Fnb58Event) {
    let _ = sender.send(event);
    repaint_ctx.request_repaint();
}

fn handle_command(
    command: Fnb58Command,
    session: &mut Option<Session>,
    sender: &Sender<Fnb58Event>,
    repaint_ctx: &Context,
) {
    match command {
        Fnb58Command::RefreshDevices => match find_devices(USB_VID, USB_PID) {
            Ok(devices) => emit(sender, repaint_ctx, Fnb58Event::DevicesUpdated(devices)),
            Err(error) => emit(
                sender,
                repaint_ctx,
                Fnb58Event::Notice(format!("USB HID scan failed: {error}")),
            ),
        },
        Fnb58Command::Connect => {
            // Release the previous session before opening the device again.
            *session = None;
            emit(
                sender,
                repaint_ctx,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Connecting),
            );
            match connect() {
                Ok((mut connected, samples)) => {
                    let reading = connected.reading(&samples);
                    *session = Some(connected);
                    emit(
                        sender,
                        repaint_ctx,
                        Fnb58Event::ConnectionStateChanged(ConnectionState::Connected),
                    );
                    if let Some(reading) = reading {
                        emit(sender, repaint_ctx, Fnb58Event::Reading(reading));
                    }
                }
                Err(error) => emit(
                    sender,
                    repaint_ctx,
                    Fnb58Event::ConnectionStateChanged(ConnectionState::Error(error.to_string())),
                ),
            }
        }
        Fnb58Command::Disconnect => {
            *session = None;
            emit(
                sender,
                repaint_ctx,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Disconnected),
            );
        }
        Fnb58Command::ResetTotals => match session.as_mut() {
            Some(active) => {
                active.totals = Totals::default();
                emit(
                    sender,
                    repaint_ctx,
                    Fnb58Event::Notice("Energy and capacity totals reset".to_string()),
                );
            }
            None => emit(
                sender,
                repaint_ctx,
                Fnb58Event::Notice("FNB58 is not connected".to_string()),
            ),
        },
        Fnb58Command::Shutdown => {}
    }
}

fn connect() -> Result<(Session, Vec<Sample>), DeviceError> {
    let mut device = Fnb58::connect(STALL_TIMEOUT)?;
    let samples = device.wait_for_stream(BATCH_WINDOW)?;
    let session = Session {
        device,
        totals: Totals::default(),
        samples: 0,
    };
    Ok((session, samples))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Fnb58Command, Fnb58Event, Fnb58RuntimeHandle};
    use crate::core::types::ConnectionState;
    use egui::Context;

    #[test]
    fn reset_without_connection_reports_it() {
        let runtime = Fnb58RuntimeHandle::spawn(Context::default());
        runtime.send(Fnb58Command::ResetTotals);
        match runtime.receiver().recv().unwrap() {
            Fnb58Event::Notice(message) => assert!(message.contains("not connected")),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    /// Readings and connection states over `duration`.
    fn collect(runtime: &Fnb58RuntimeHandle, duration: Duration) -> Vec<Fnb58Event> {
        let deadline = Instant::now() + duration;
        let mut events = Vec::new();
        while let Ok(event) = runtime
            .receiver()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            events.push(event);
        }
        events
    }

    /// Scans, streams for 2 s, resets the totals, disconnects and connects
    /// again on a real FNB58: `cargo test fnb58_runtime_session -- --ignored`.
    #[test]
    #[ignore = "needs an FNB58 on USB"]
    fn fnb58_runtime_session() {
        let runtime = Fnb58RuntimeHandle::spawn(Context::default());
        runtime.send(Fnb58Command::RefreshDevices);
        match runtime.receiver().recv().unwrap() {
            Fnb58Event::DevicesUpdated(devices) => assert_eq!(devices.len(), 1, "{devices:?}"),
            other => panic!("unexpected event: {other:?}"),
        }

        for round in 0..2 {
            runtime.send(Fnb58Command::Connect);
            let events = collect(&runtime, Duration::from_secs(2));
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    Fnb58Event::ConnectionStateChanged(ConnectionState::Connected)
                )),
                "round {round}: {events:?}"
            );
            let readings: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    Fnb58Event::Reading(reading) => Some(*reading),
                    _ => None,
                })
                .collect();
            // 10 readings/s; the first one waits for the stream.
            assert!(
                readings.len() >= 15,
                "round {round}: {} readings",
                readings.len()
            );
            assert!(readings.windows(2).all(|pair| pair[1].t > pair[0].t));
            let last = readings.last().unwrap();
            assert!((last.totals.elapsed_s - last.t).abs() < 1e-6);

            runtime.send(Fnb58Command::ResetTotals);
            let after_reset = collect(&runtime, Duration::from_millis(500));
            // Readings queued before the reset was handled precede its notice.
            let reading = after_reset
                .iter()
                .skip_while(|event| !matches!(event, Fnb58Event::Notice(_)))
                .find_map(|event| match event {
                    Fnb58Event::Reading(reading) => Some(*reading),
                    _ => None,
                })
                .unwrap();
            assert!(reading.totals.elapsed_s < 0.5, "{reading:?}");

            runtime.send(Fnb58Command::Disconnect);
            let events = collect(&runtime, Duration::from_millis(300));
            assert!(events.iter().any(|event| matches!(
                event,
                Fnb58Event::ConnectionStateChanged(ConnectionState::Disconnected)
            )));
        }
    }
}
