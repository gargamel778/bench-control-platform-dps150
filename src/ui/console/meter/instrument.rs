//! The FNB58 as the shell holds it: the handle of its worker, what the worker reported, the trend
//! of its readings, its recordings and the session state of its page. Only the instrument sends
//! to its worker: the handle is a private field, and the page calls the instrument. The log lines
//! it writes carry its device id as the source.

use std::collections::VecDeque;

use eframe::egui::Context;
use time::{OffsetDateTime, macros::format_description};

use super::MeterUi;
use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::{Instrument, SaveKey, Shell};
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::{ConnectionState, Wake};
use crate::devices::DeviceEntry;
use crate::devices::fnb58::demo;
use crate::devices::fnb58::model::{Fnb58Reading, FoundMeter, RecordingStatus};
use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event, Fnb58RuntimeHandle};
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// FNB58 trend history: 10 minutes of the 10 readings/s the worker emits.
const MAX_FNB58_HISTORY: usize = 6_000;

/// The save of the meter's page: Record, its own save dialog.
const RECORD_SAVE: &str = "record";

pub(crate) struct MeterInstrument {
    entry: &'static DeviceEntry,
    handle: Fnb58RuntimeHandle,
    pub(crate) connection: ConnectionState,
    /// The meters of the last scan.
    pub(crate) found: Vec<FoundMeter>,
    pub(crate) reading: Option<Fnb58Reading>,
    /// Readings since connect, oldest first, for the trend plot.
    pub(crate) history: VecDeque<Fnb58Reading>,
    pub(crate) trend_window_s: f64,
    pub(crate) recording: Option<RecordingStatus>,
    /// The last recording the worker ended, kept for the Recording section when `recording`
    /// becomes `None`; replaced when the next one ends.
    pub(crate) last_recording: Option<RecordingStatus>,
    /// The session state of its page. Not saved.
    pub(crate) ui: MeterUi,
}

impl MeterInstrument {
    /// The meter `entry` with a worker that calls `wake` with every event; `None`: an idle
    /// handle, no worker (demo mode).
    pub(crate) fn new(entry: &'static DeviceEntry, wake: Option<Wake>) -> Self {
        let handle = match wake {
            Some(wake) => Fnb58RuntimeHandle::spawn(wake),
            None => Fnb58RuntimeHandle::idle(),
        };
        Self {
            entry,
            handle,
            connection: ConnectionState::Disconnected,
            found: Vec::new(),
            reading: None,
            history: VecDeque::new(),
            trend_window_s: 60.0,
            recording: None,
            last_recording: None,
            ui: MeterUi::default(),
        }
    }

    /// Looks for meters on USB.
    pub(crate) fn scan(&mut self) {
        self.handle.send(Fnb58Command::RefreshDevices);
    }

    pub(crate) fn disconnect(&mut self) {
        self.handle.send(Fnb58Command::Disconnect);
    }

    pub(crate) fn reset_totals(&mut self) {
        self.handle.send(Fnb58Command::ResetTotals);
    }

    /// Records into the file the user picks in the shell's save dialog; nothing on Cancel.
    pub(crate) fn start_recording(&mut self, shell: &mut Shell<'_>) {
        let key = SaveKey::new(self.entry.id, RECORD_SAVE);
        let name = format!("fnb58-{}.csv", file_timestamp());
        let Some(path) = shell.pick_save_file(key, &name) else {
            return;
        };
        self.handle.send(Fnb58Command::StartRecording { path });
    }

    pub(crate) fn stop_recording(&mut self) {
        self.handle.send(Fnb58Command::StopRecording);
    }

    /// Replaces its handle: a test gives it a probe.
    #[cfg(test)]
    pub(crate) fn set_handle(&mut self, handle: Fnb58RuntimeHandle) {
        self.handle = handle;
    }

    /// Whether its handle reaches a worker or a probe: it is not idle.
    #[cfg(test)]
    pub(crate) fn has_worker(&self) -> bool {
        !self.handle.is_idle()
    }

    /// The meter's wide state (`devices::fnb58::demo::wide`).
    fn apply_wide(&mut self) {
        let wide = demo::wide();
        self.reading = Some(wide.reading);
        self.history = wide.history.into();
        self.recording = Some(wide.recording);
        self.found = wide.found;
    }
}

impl Instrument for MeterInstrument {
    fn entry(&self) -> &'static DeviceEntry {
        self.entry
    }

    /// Record starts once the user picked its file; the worker refuses it if the meter is gone.
    fn save_answered(&mut self, purpose: &'static str, shell: &mut Shell<'_>, _ctx: &Context) {
        if purpose == RECORD_SAVE {
            self.start_recording(shell);
        }
    }

    /// Looks for meters, so that the tab says whether one is there.
    fn start(&mut self) {
        self.scan();
    }

    fn drain(&mut self, shell: &mut Shell<'_>, _ctx: &Context) {
        let source = self.entry.id;
        while let Ok(event) = self.handle.receiver().try_recv() {
            match event {
                Fnb58Event::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            shell.record(source, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            // Reading times restart at zero for every session.
                            self.history.clear();
                            shell.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            shell.record(source, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            shell.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    self.connection = state;
                }
                Fnb58Event::DevicesUpdated(devices) => {
                    if self.found.is_empty() {
                        for device in &devices {
                            let message = format!("Detected FNB58 (serial {})", device.serial);
                            shell.record(source, LogLevel::Info, message);
                        }
                    }
                    self.found = devices;
                }
                Fnb58Event::Reading(reading) => {
                    if self.history.len() == MAX_FNB58_HISTORY {
                        self.history.pop_front();
                    }
                    self.history.push_back(reading);
                    self.reading = Some(reading);
                }
                Fnb58Event::Recording(status) => {
                    // The recording that just ended stays visible until the next one ends.
                    if status.is_none() && self.recording.is_some() {
                        self.last_recording = self.recording.take();
                    }
                    self.recording = status;
                }
                Fnb58Event::Notice(message) => {
                    shell.record(source, LogLevel::Info, message);
                }
            }
        }
    }

    /// Nothing waits for a frame.
    fn tick(&mut self, _shell: &mut Shell<'_>, _ctx: &Context) {}

    fn summary(&self) -> TabSummary {
        super::summary(
            self.entry,
            &self.connection,
            !self.found.is_empty(),
            self.reading.as_ref(),
            self.recording.as_ref(),
        )
    }

    /// Connects to the first meter on USB.
    fn connect(&mut self, _shell: &mut Shell<'_>) {
        self.handle.send(Fnb58Command::Connect);
    }

    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction) {
        match action {
            TabAction::Connect => self.connect(shell),
        }
    }

    /// The meter has no setting.
    fn load_settings(&mut self, _settings: &AppSettings) {}

    /// The meter has no setting.
    fn store_settings(&self, _settings: &mut AppSettings) {}

    /// Connected and recording; with `Mixed` not found.
    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        let source = self.entry.id;
        if variant != DemoVariant::Connected {
            shell.record(source, LogLevel::Warn, "No FNB58 found");
            return;
        }
        let readings = demo::readings();
        self.found = demo::found();
        self.reading = readings.last().copied();
        self.history = readings.into();
        self.recording = Some(demo::recording());
        self.connection = ConnectionState::Connected;
        let message = format!("Recording to {}", demo::RECORDING_FILE);
        shell.record(source, LogLevel::Info, message);
    }

    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) {
        let source = self.entry.id;
        match state {
            DemoState::MeterOff => {
                // What the worker reports after Disconnect: the state, then the end of the
                // recording and its notice.
                self.connection = ConnectionState::Disconnected;
                shell.record(source, LogLevel::Info, "Disconnected");
                if let Some(status) = self.recording.take() {
                    let message = format!(
                        "Recorded {} samples to {}",
                        status.rows,
                        status.path.display()
                    );
                    shell.record(source, LogLevel::Info, message);
                    self.last_recording = Some(status);
                }
            }
            DemoState::MeterIdle => {
                self.recording = None;
                self.last_recording = None;
            }
            DemoState::MeterWide => self.apply_wide(),
            DemoState::MeterCleared => self.history.clear(),
            DemoState::MeterArmed => self.ui.reset_armed = Some(0.0),
            _ => {}
        }
    }

    /// The meter page, drawn from this instrument.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        super::show(self, shell, ctx);
    }
}

/// Local date and time for default file names, e.g. `20261018-143005`.
fn file_timestamp() -> String {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .format(&format_description!(
            "[year][month][day]-[hour][minute][second]"
        ))
        .unwrap_or_else(|_| "recording".to_string())
}

#[cfg(test)]
mod tests {
    use crate::app::instrument::Instrument;
    use crate::devices::fnb58::runtime::Fnb58Command;
    use crate::ui::console::tab_bar::TabAction;
    use crate::ui::console::testing::{Bench, TempDir};

    #[test]
    fn the_meter_scans_at_start_and_connects_from_its_tab() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        assert!(bench.meter_inst().has_worker(), "the bench's probe");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());

        bench.meter_inst_mut().start();
        assert_eq!(bench.meter_sent(), [Fnb58Command::RefreshDevices]);
        bench.with_meter(|meter, shell| meter.tab_action(shell, TabAction::Connect));
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect]);
    }

    #[test]
    fn a_recording_asks_the_shell_for_its_file() {
        let dir = TempDir::new("meter-recording");
        let path = dir.path().join("bench.csv");
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let logged = bench.app.logs.entries().len();

        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.with_meter(|meter, shell| meter.start_recording(shell));
        assert_eq!(bench.meter_sent(), [Fnb58Command::StartRecording { path }]);
        assert_eq!(bench.app.settings.export_dir.as_deref(), Some(dir.path()));

        bench.app.save_file_answer = Some(None); // Cancel
        bench.with_meter(|meter, shell| meter.start_recording(shell));
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(bench.app.save_file_answer, None, "the answer is taken");
        assert_eq!(bench.app.logs.entries().len(), logged, "no demo line");
        assert!(dir.is_empty(), "the probe has no worker");
    }
}
