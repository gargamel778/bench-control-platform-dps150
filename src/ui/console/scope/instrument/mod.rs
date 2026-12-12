//! The oscilloscope as the shell holds it: the handle of its worker, what the worker reported
//! (the connection, the snapshot, the waveforms, the screenshot and the console's results), the
//! values stepped or typed that the scope has not reported back, its settings and the session
//! state of its page. Only the instrument sends to its worker: the handle is a private field, and
//! the page calls the instrument (`commands.rs`) and reads it (`view.rs`). The log lines it writes
//! carry its device id as the source.

mod commands;
mod view;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context};
use image::ImageReader;
use serde::de::DeserializeOwned;
use time::{OffsetDateTime, macros::format_description};

use super::{InspectorTab, ScopeUi, shortcuts};
use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::{Instrument, Shell};
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::{ConnectionState, Wake};
use crate::devices::DeviceEntry;
use crate::devices::rigol::demo;
use crate::devices::rigol::model::{
    Field, MeasurementSlotConfig, RigolConfig, RigolSnapshot, RigolWaveform,
    default_measurement_slots, normalize_measurement_slots,
};
use crate::devices::rigol::runtime::{RigolCommand, RigolEvent, RigolRuntimeHandle};
use crate::ui::console::tab_bar::{TabAction, TabSummary};

const MAX_CONSOLE_HISTORY: usize = 80;

/// A stepped setting is sent once stepping pauses this long. Every scope
/// write reconnects and reads the whole state back, so each wheel notch or
/// click can't be its own command.
const STEP_SEND_DELAY: Duration = Duration::from_millis(250);

/// How long a sent value is shown before the readback must have replaced it.
const STEP_READBACK_TIMEOUT: Duration = Duration::from_secs(3);

/// Scope settings stepped with buttons or the scroll wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SteppedSetting {
    ChannelScale(u8),
    ChannelOffset(u8),
    TimebaseScale,
    TimebaseOffset,
    TriggerLevel,
}

/// A stepped value that the snapshot does not show yet.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingStep {
    pub(crate) setting: SteppedSetting,
    pub(crate) value: f64,
    pub(crate) changed_at: Instant,
    pub(crate) sent: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ConsoleEntry {
    pub timestamp: String,
    pub command: String,
    pub response: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScreenshotStatus {
    Idle,
    Fetching,
    Ready,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaveformStatus {
    Idle,
    Fetching,
    Ready,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaveformCursorTarget {
    TimeA,
    TimeB,
    VoltageA,
    VoltageB,
}

impl WaveformCursorTarget {
    pub(crate) fn short_label(self) -> &'static str {
        match self {
            Self::TimeA => "T1",
            Self::TimeB => "T2",
            Self::VoltageA => "V1",
            Self::VoltageB => "V2",
        }
    }
}

// The keys of the scope's settings in its table `[devices.<id>]`; each is mirrored into the flat
// key its entry maps it to (`Legacy::keys`).
const HOST: &str = "host";
const PORT: &str = "port";
const TIMEOUT_MS: &str = "timeout_ms";
const MEASUREMENT_SLOTS: &str = "measurement_slots";
const WAVEFORM_RATE_HZ: &str = "waveform_rate_hz";

/// The range of the Connection section's Timeout field; a loaded value outside it goes in as the
/// nearer bound.
pub(crate) const TIMEOUT_MS_RANGE: std::ops::RangeInclusive<u64> = 100..=20_000;

/// The scope's settings, saved with the settings file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScopeSettings {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) timeout_ms: u64,
    /// The four measurements the worker reads with every status poll.
    pub(crate) measurement_slots: Vec<MeasurementSlotConfig>,
    /// Live waveform fetches per second as read; `waveform_rate_hz()` gives the one in use.
    pub(crate) waveform_rate_hz: u8,
}

impl Default for ScopeSettings {
    /// The defaults of its flat keys (`AppSettings::default`), and the default slots.
    fn default() -> Self {
        let flat = AppSettings::default();
        Self {
            host: flat.rigol_host,
            port: flat.rigol_port,
            timeout_ms: flat.rigol_timeout_ms,
            measurement_slots: default_measurement_slots(),
            waveform_rate_hz: flat.rigol_waveform_rate_hz,
        }
    }
}

impl ScopeSettings {
    /// Each value under its key for the settings file; none for a number TOML cannot hold.
    fn values(&self) -> Vec<(&'static str, toml::Value)> {
        let slots = toml::Value::try_from(&self.measurement_slots);
        let rate = toml::Value::try_from(self.waveform_rate_hz);
        let values = [
            (HOST, toml::Value::try_from(&self.host)),
            (PORT, toml::Value::try_from(self.port)),
            (TIMEOUT_MS, toml::Value::try_from(self.timeout_ms)),
            (MEASUREMENT_SLOTS, slots),
            (WAVEFORM_RATE_HZ, rate),
        ];
        let values = values.into_iter();
        let values = values.filter_map(|(key, value)| Some((key, value.ok()?)));
        values.collect()
    }
}

pub(crate) struct ScopeInstrument {
    entry: &'static DeviceEntry,
    handle: RigolRuntimeHandle,
    pub(crate) connection: ConnectionState,
    pub(crate) snapshot: Option<RigolSnapshot>,
    pub(crate) console_input: String,
    pub(crate) console_history: VecDeque<ConsoleEntry>,
    pub(crate) console_cmd_history: Vec<String>,
    pub(crate) console_cmd_index: Option<usize>,
    pub(crate) console_cmd_draft: String,
    pub(crate) waveform_channel: u8,
    pub(crate) waveform_visible_channels: [bool; 4],
    pub(crate) waveform_live: bool,
    pub(crate) waveforms: [Option<RigolWaveform>; 4],
    pub(crate) waveform_status: WaveformStatus,
    pub(crate) waveform_error: Option<String>,
    pub(crate) waveform_last_fetch: Option<Instant>,
    pub(crate) waveform_plot_hovered: bool,
    pub(crate) waveform_time_cursors: [Option<f64>; 2],
    pub(crate) waveform_voltage_cursors: [Option<f64>; 2],
    pub(crate) waveform_cursor_target: Option<WaveformCursorTarget>,
    /// At most one entry per setting.
    pending_steps: Vec<PendingStep>,
    /// Scroll over the plot not yet turned into steps (x: timebase, y: V/div).
    pub(crate) plot_scroll: egui::Vec2,
    /// Plot shows the scope screen (divisions of the focused channel and the
    /// timebase) instead of fitting the data.
    pub(crate) screen_view: bool,
    // Screenshot preview
    pub(crate) screenshot_texture: Option<egui::TextureHandle>,
    pub(crate) screenshot_status: ScreenshotStatus,
    pub(crate) screenshot_error: Option<String>,
    pub(crate) screenshot_last_fetch: Option<Instant>,
    pub(crate) screenshot_auto_refresh: bool,
    pub(crate) screenshot_png_cache: Option<Vec<u8>>,
    pub(crate) settings: ScopeSettings,
    /// The session state of its page. Not saved.
    pub(crate) ui: ScopeUi,
}

impl ScopeInstrument {
    /// The scope `entry` with a worker that calls `wake` with every event; `None`: an idle
    /// handle, no worker (demo mode). Its settings are the defaults until `load_settings`.
    pub(crate) fn new(entry: &'static DeviceEntry, wake: Option<Wake>) -> Self {
        let handle = match wake {
            Some(wake) => RigolRuntimeHandle::spawn(wake),
            None => RigolRuntimeHandle::idle(),
        };
        Self {
            entry,
            handle,
            connection: ConnectionState::Disconnected,
            snapshot: None,
            console_input: String::new(),
            console_history: VecDeque::new(),
            console_cmd_history: Vec::new(),
            console_cmd_index: None,
            console_cmd_draft: String::new(),
            waveform_channel: 1,
            waveform_visible_channels: [true, false, false, false],
            waveform_live: false,
            waveforms: std::array::from_fn(|_| None),
            waveform_status: WaveformStatus::Idle,
            waveform_error: None,
            waveform_last_fetch: None,
            waveform_plot_hovered: false,
            waveform_time_cursors: [None, None],
            waveform_voltage_cursors: [None, None],
            waveform_cursor_target: None,
            pending_steps: Vec::new(),
            plot_scroll: egui::Vec2::ZERO,
            screen_view: true,
            screenshot_texture: None,
            screenshot_status: ScreenshotStatus::Idle,
            screenshot_error: None,
            screenshot_last_fetch: None,
            screenshot_auto_refresh: false,
            screenshot_png_cache: None,
            settings: ScopeSettings::default(),
            ui: ScopeUi::default(),
        }
    }

    /// Replaces its handle: a test gives it a probe.
    #[cfg(test)]
    pub(crate) fn set_handle(&mut self, handle: RigolRuntimeHandle) {
        self.handle = handle;
    }

    /// Whether its handle reaches a worker or a probe: it is not idle.
    #[cfg(test)]
    pub(crate) fn has_worker(&self) -> bool {
        !self.handle.is_idle()
    }

    /// The stepped values the scope has not reported back.
    #[cfg(test)]
    pub(crate) fn pending_steps(&self) -> &[PendingStep] {
        &self.pending_steps
    }

    /// `pending_steps` to change: a test puts steps in as if they were stepped earlier.
    #[cfg(test)]
    pub(crate) fn pending_steps_mut(&mut self) -> &mut Vec<PendingStep> {
        &mut self.pending_steps
    }

    fn decode_screenshot_png(&mut self, shell: &mut Shell<'_>, ctx: &Context, data: Vec<u8>) {
        let cursor = std::io::Cursor::new(&data);
        match ImageReader::with_format(cursor, image::ImageFormat::Png).decode() {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.as_flat_samples();
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());

                // Reuse the existing texture when possible so repeated refreshes
                // do not churn GPU resources.
                if let Some(texture) = &mut self.screenshot_texture {
                    texture.set(color_image, egui::TextureOptions::LINEAR);
                } else {
                    self.screenshot_texture = Some(ctx.load_texture(
                        "rigol-screenshot",
                        color_image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                self.screenshot_status = ScreenshotStatus::Ready;
                self.screenshot_last_fetch = Some(Instant::now());
                self.screenshot_png_cache = Some(data);
                self.screenshot_error = None;
            }
            Err(error) => {
                self.screenshot_status = ScreenshotStatus::Error;
                self.screenshot_error = Some(format!("PNG decode failed: {error}"));
                shell.record(
                    self.entry.id,
                    LogLevel::Error,
                    format!("Screenshot decode failed: {error}"),
                );
            }
        }
    }

    fn push_console_entry(
        &mut self,
        command: String,
        response: Option<String>,
        error: Option<String>,
    ) {
        if self.console_history.len() >= MAX_CONSOLE_HISTORY {
            self.console_history.pop_front();
        }
        self.console_history.push_back(ConsoleEntry {
            timestamp: timestamp_string(),
            command,
            response,
            error,
        });
    }

    fn handle_auto_refresh(&mut self, ctx: &Context) {
        if !self.screenshot_auto_refresh || !self.connection.is_connected() {
            return;
        }
        if self.screenshot_status == ScreenshotStatus::Fetching {
            return;
        }
        let should_refresh = match self.screenshot_last_fetch {
            Some(last) => last.elapsed().as_secs() >= 2,
            None => true,
        };
        if should_refresh {
            // The UI schedules refresh cadence; the network fetch still happens
            // entirely inside the Rigol runtime thread.
            self.fetch_screenshot();
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    fn send_step(&mut self, setting: SteppedSetting, value: f64) {
        let command = match setting {
            SteppedSetting::ChannelScale(channel) => {
                RigolCommand::SetChannelScale { channel, value }
            }
            SteppedSetting::ChannelOffset(channel) => {
                RigolCommand::SetChannelOffset { channel, value }
            }
            SteppedSetting::TimebaseScale => RigolCommand::SetTimebaseScale(value),
            SteppedSetting::TimebaseOffset => RigolCommand::SetTimebaseOffset(value),
            SteppedSetting::TriggerLevel => RigolCommand::SetTriggerLevel(value),
        };
        self.handle.send(command);
    }

    /// Send stepped values once stepping has paused; forget sent ones that no
    /// readback replaced in time. While the scope is not connected, every one is dropped.
    fn handle_pending_steps(&mut self, ctx: &Context) {
        if !self.connection.is_connected() {
            self.pending_steps.clear();
            return;
        }
        let mut repaint_in: Option<Duration> = None;
        let mut wake = |after: Duration| {
            repaint_in = Some(repaint_in.map_or(after, |current| current.min(after)));
        };
        let mut to_send = Vec::new();
        self.pending_steps.retain_mut(|pending| {
            let elapsed = pending.changed_at.elapsed();
            if pending.sent {
                if elapsed >= STEP_READBACK_TIMEOUT {
                    return false;
                }
                wake(STEP_READBACK_TIMEOUT - elapsed);
            } else if elapsed >= STEP_SEND_DELAY {
                to_send.push((pending.setting, pending.value));
                pending.sent = true;
                pending.changed_at = Instant::now();
                wake(STEP_READBACK_TIMEOUT);
            } else {
                wake(STEP_SEND_DELAY - elapsed);
            }
            true
        });
        for (setting, value) in to_send {
            self.send_step(setting, value);
        }
        if let Some(after) = repaint_in {
            ctx.request_repaint_after(after);
        }
    }

    /// The live waveforms while the scope's page is shown.
    fn handle_waveform_auto_refresh(&mut self, shell: &Shell<'_>, ctx: &Context) {
        let interval = waveform_poll_interval(self.waveform_rate_hz());

        if !shell.shown(self.entry.id) || !self.waveform_live || !self.connection.is_connected() {
            return;
        }
        if self.waveform_status == WaveformStatus::Fetching {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if !self.is_channel_enabled(self.waveform_channel) {
            if let Some(index) = channel_index(self.waveform_channel) {
                self.waveforms[index] = None;
            }
            self.waveform_status = WaveformStatus::Idle;
            self.waveform_error = None;
            ctx.request_repaint_after(interval);
            return;
        }
        let should_refresh = match self.waveform_last_fetch {
            Some(last) => last.elapsed() >= interval,
            None => true,
        };
        if should_refresh {
            self.refresh_waveform();
        }
        ctx.request_repaint_after(interval);
    }

    /// What the scope's page shows after a disconnect that reported `state`.
    fn disconnect_demo(&mut self, state: ConnectionState) {
        self.connection = state;
        self.screenshot_status = ScreenshotStatus::Idle;
        self.waveform_status = WaveformStatus::Idle;
        self.waveforms.fill(None);
        self.waveform_error = None;
        self.waveform_last_fetch = None;
        self.waveform_time_cursors = [None, None];
        self.waveform_voltage_cursors = [None, None];
        self.waveform_cursor_target = None;
        self.snapshot = None;
        self.forget_moved_view();
    }

    /// The flat settings key its entry maps the settings key `key` to (`Legacy::keys`).
    fn flat_key(&self, key: &str) -> Option<&'static str> {
        let keys = self.entry.legacy.map_or(&[][..], |legacy| legacy.keys);
        let mapped = keys.iter().find(|(own, _)| *own == key);
        mapped.map(|(_, flat)| *flat)
    }

    /// The value of the settings key `key` in `settings`: its table's if it has the type `T`,
    /// else its flat key's if that one has it; `None` without either.
    fn setting<T: DeserializeOwned>(&self, settings: &AppSettings, key: &str) -> Option<T> {
        let table = settings.devices.get(self.entry.id);
        let in_table = table.and_then(|table| table.get(key)).cloned();
        let in_flat = self
            .flat_key(key)
            .and_then(|flat| settings.flat_value(flat));
        let mut values = [in_table, in_flat].into_iter().flatten();
        values.find_map(|value| value.try_into().ok())
    }

    /// The wide data of the scope, all four channels shown, focus on CH1.
    fn apply_wide(&mut self) {
        let scope = demo::snapshot_wide();
        self.settings.measurement_slots = demo::wide_measurement_slots();
        self.snapshot = Some(scope);
        for waveform in demo::waveforms_wide() {
            let index = usize::from(waveform.channel - 1);
            self.waveforms[index] = Some(waveform);
        }
        self.waveform_visible_channels = [true; 4];
        self.waveform_channel = 1;
        self.waveform_status = WaveformStatus::Ready;
        self.waveform_error = None;
        self.waveform_last_fetch = Some(Instant::now());
        self.reset_waveform_cursors();
    }
}

/// The saves of the scope's page, each its own save dialog: Save PNG (the fetched screenshot),
/// Save screenshot to file (the worker captures it) and the waveform CSV.
const SCREENSHOT_FILE_SAVE: &str = "screenshot-png";
const SCREENSHOT_SAVE: &str = "screenshot";
const WAVEFORM_SAVE: &str = "waveform";

impl Instrument for ScopeInstrument {
    fn entry(&self) -> &'static DeviceEntry {
        self.entry
    }

    /// Each save calls its action again once the user picked its file.
    fn save_answered(&mut self, purpose: &'static str, shell: &mut Shell<'_>, _ctx: &Context) {
        match purpose {
            SCREENSHOT_FILE_SAVE => self.save_screenshot_to_file(shell),
            SCREENSHOT_SAVE => self.save_screenshot(shell),
            WAVEFORM_SAVE => self.export_waveform(shell),
            _ => {}
        }
    }

    /// Gives the worker the measurement slots of its settings.
    fn start(&mut self) {
        self.handle.send(RigolCommand::SetMeasurementSlots(
            self.settings.measurement_slots.clone(),
        ));
    }

    fn drain(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        let source = self.entry.id;
        // Drain all pending worker events each frame so the UI can fold multiple
        // device updates into one paint without ever blocking on I/O.
        while let Ok(event) = self.handle.receiver().try_recv() {
            match event {
                RigolEvent::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            shell.record(source, LogLevel::Error, message);
                            self.forget_moved_view();
                        }
                        ConnectionState::Connected => {
                            shell.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            shell.record(source, LogLevel::Info, "Disconnected");
                            self.forget_moved_view();
                            self.screenshot_status = ScreenshotStatus::Idle;
                            self.waveform_status = WaveformStatus::Idle;
                            self.waveforms.fill(None);
                            self.waveform_error = None;
                            self.waveform_last_fetch = None;
                            self.waveform_time_cursors = [None, None];
                            self.waveform_voltage_cursors = [None, None];
                            self.waveform_cursor_target = None;
                            self.snapshot = None;
                        }
                        ConnectionState::Connecting => {
                            shell.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    self.connection = state;
                }
                RigolEvent::SnapshotUpdated(snapshot) => {
                    // The readback after a sent step replaces it.
                    self.pending_steps.retain(|pending| !pending.sent);
                    for channel in 1..=4 {
                        if !self.snapshot_channel_enabled(&snapshot, channel)
                            && let Some(index) = channel_index(channel)
                        {
                            self.waveforms[index] = None;
                        }
                    }
                    if self.visible_enabled_waveform_channels().is_empty() {
                        self.waveform_status = WaveformStatus::Idle;
                        self.waveform_error = None;
                        self.waveform_cursor_target = None;
                    }
                    self.snapshot = Some(*snapshot);
                }
                RigolEvent::WaveformsUpdated(waveforms) => {
                    for waveform in waveforms {
                        if let Some(index) = channel_index(waveform.channel) {
                            self.waveforms[index] = Some(waveform);
                        }
                    }
                    self.sync_waveform_cursors();
                    self.waveform_status = WaveformStatus::Ready;
                    self.waveform_error = None;
                    self.waveform_last_fetch = Some(Instant::now());
                }
                RigolEvent::WaveformError(message) => {
                    self.waveform_status = WaveformStatus::Error;
                    self.waveform_error = Some(message.clone());
                    shell.record(source, LogLevel::Error, message);
                }
                RigolEvent::ScreenshotFetched(data) => {
                    shell.record(
                        source,
                        LogLevel::Info,
                        format!("Screenshot fetched ({} bytes)", data.len()),
                    );
                    self.decode_screenshot_png(shell, ctx, data);
                }
                RigolEvent::ScreenshotError(message) => {
                    self.screenshot_status = ScreenshotStatus::Error;
                    self.screenshot_error = Some(message.clone());
                    shell.record(source, LogLevel::Error, message);
                }
                RigolEvent::ConsoleResult {
                    command,
                    response,
                    error,
                } => {
                    self.push_console_entry(command.clone(), response.clone(), error.clone());
                    if let Some(error) = error {
                        shell.record(source, LogLevel::Error, format!("{command}: {error}"));
                    } else if let Some(response) = response {
                        shell.record(source, LogLevel::Info, format!("{command} -> {response}"));
                    }
                }
                RigolEvent::FileSaved { kind, path } => {
                    shell.record(
                        source,
                        LogLevel::Info,
                        format!("{kind} saved to {}", path.display()),
                    );
                }
                RigolEvent::Notice(message) => {
                    shell.record(source, LogLevel::Info, message);
                }
            }
        }
    }

    /// Every frame, on any page: the screenshot's auto refresh, the live waveforms while its
    /// page is shown, and the stepped values once stepping pauses.
    fn tick(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        self.handle_auto_refresh(ctx);
        self.handle_waveform_auto_refresh(shell, ctx);
        self.handle_pending_steps(ctx);
        // The plot sets it again in this frame while the pointer is over it.
        self.waveform_plot_hovered = false;
    }

    fn summary(&self) -> TabSummary {
        super::summary(self.entry, &self.connection, self.snapshot.as_ref())
    }

    /// Connects to the host and port of its settings; without a host it says so.
    fn connect(&mut self, shell: &mut Shell<'_>) {
        let config = RigolConfig {
            host: self.settings.host.trim().to_string(),
            port: self.settings.port,
            timeout_ms: self.settings.timeout_ms,
        };
        if config.host.is_empty() {
            shell.record(
                self.entry.id,
                LogLevel::Warn,
                "Enter a Rigol host or IP address first.",
            );
            return;
        }
        self.handle.send(RigolCommand::Connect(config));
    }

    /// Connect; the scope's tab has no Scan.
    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction) {
        match action {
            TabAction::Connect => self.connect(shell),
        }
    }

    /// Each value from its table `[devices.<id>]`; one missing or of the wrong type there from the
    /// flat key its entry maps it to (`Legacy::keys`), else its default. The slots are filled up
    /// to four valid ones; a rate that is none of the five is kept as read.
    fn load_settings(&mut self, settings: &AppSettings) {
        let defaults = ScopeSettings::default();
        let slots = self.setting(settings, MEASUREMENT_SLOTS);
        let slots: Vec<MeasurementSlotConfig> = slots.unwrap_or(defaults.measurement_slots);
        let rate = self.setting(settings, WAVEFORM_RATE_HZ);
        // Port 0 loads as the default, a timeout outside the range of its field as the nearer
        // bound.
        let port = self.setting(settings, PORT).filter(|&port| port != 0);
        let timeout_ms = self.setting(settings, TIMEOUT_MS);
        let (least, most) = TIMEOUT_MS_RANGE.into_inner();
        let timeout_ms = timeout_ms.map(|ms: u64| ms.clamp(least, most));
        self.settings = ScopeSettings {
            host: self.setting(settings, HOST).unwrap_or(defaults.host),
            port: port.unwrap_or(defaults.port),
            timeout_ms: timeout_ms.unwrap_or(defaults.timeout_ms),
            measurement_slots: normalize_measurement_slots(&slots),
            waveform_rate_hz: rate.unwrap_or(defaults.waveform_rate_hz),
        };
    }

    /// Each value into its table `[devices.<id>]`, whose other keys stay, and into the flat key
    /// its entry maps it to, so that a build before the table reads the same values.
    fn store_settings(&self, settings: &mut AppSettings) {
        for (key, value) in self.settings.values() {
            if let Some(flat) = self.flat_key(key) {
                settings.set_flat_value(flat, &value);
            }
            let table = settings.devices.entry(self.entry.id.to_string());
            table.or_default().insert(key.to_string(), value);
        }
    }

    /// Connected in both variants; with `Mixed` one read failed. Its last line says which
    /// waveforms it shows.
    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        self.settings.host = demo::HOST.to_string();
        let mut scope = demo::snapshot();
        if variant != DemoVariant::Connected {
            scope.sample_rate = Field::err("timeout");
        }
        self.connection = ConnectionState::Connected;
        self.snapshot = Some(scope);
        for waveform in demo::waveforms() {
            let index = usize::from(waveform.channel - 1);
            self.waveforms[index] = Some(waveform);
        }
        self.waveform_visible_channels = [true, true, false, false];
        self.waveform_status = WaveformStatus::Ready;
        self.waveform_last_fetch = Some(Instant::now());
        self.waveform_time_cursors = [Some(-500e-6), Some(500e-6)];
        shell.record(self.entry.id, LogLevel::Info, "Waveform CH1, CH2 updated");
    }

    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) {
        let source = self.entry.id;
        match state {
            DemoState::ScopeOff => {
                self.disconnect_demo(ConnectionState::Disconnected);
                shell.record(source, LogLevel::Info, "Disconnected");
            }
            DemoState::ScopeFailed => {
                let error = ConnectionState::Error(demo::CONNECT_ERROR.to_string());
                self.disconnect_demo(error);
                shell.record(source, LogLevel::Error, demo::CONNECT_ERROR);
            }
            DemoState::NoChannel => {
                self.waveform_visible_channels = [false; 4];
                self.waveforms.fill(None);
                self.waveform_status = WaveformStatus::Idle;
            }
            DemoState::NoWaveform => {
                self.waveforms.fill(None);
                self.waveform_time_cursors = [None, None];
                self.waveform_voltage_cursors = [None, None];
                self.waveform_status = WaveformStatus::Idle;
                self.waveform_last_fetch = None;
            }
            DemoState::WaveError => {
                self.waveform_status = WaveformStatus::Error;
                self.waveform_error = Some(demo::WAVEFORM_ERROR.to_string());
                shell.record(source, LogLevel::Error, demo::WAVEFORM_ERROR);
            }
            DemoState::Wide => self.apply_wide(),
            DemoState::Drawer => {
                self.ui.drawer_open = true;
                for (command, response) in demo::CONSOLE {
                    self.push_console_entry(command.to_string(), Some(response.to_string()), None);
                }
            }
            DemoState::TabExport => self.ui.tab = InspectorTab::Export,
            DemoState::TabDevice => self.ui.tab = InspectorTab::Device,
            DemoState::Fit => self.screen_view = false,
            DemoState::Armed => {
                self.reset_waveform_cursors();
                self.waveform_cursor_target = Some(WaveformCursorTarget::TimeB);
            }
            _ => {}
        }
    }

    /// The scope page, drawn from this instrument after the focus rule.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        self.follow_focus();
        super::show(self, shell, ctx);
    }

    /// The page's shortcuts.
    fn keys(&mut self, _shell: &mut Shell<'_>, ctx: &Context) {
        shortcuts::handle_shortcuts(self, ctx);
    }

    fn hints(&self) -> &'static [(&'static str, &'static str)] {
        &shortcuts::SHORTCUTS
    }
}

fn timestamp_string() -> String {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .format(&format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_else(|_| "time".to_string())
}

fn channel_index(channel: u8) -> Option<usize> {
    channel
        .checked_sub(1)
        .map(usize::from)
        .filter(|index| *index < 4)
}

fn sanitize_waveform_rate_hz(rate_hz: u8) -> u8 {
    match rate_hz {
        2 | 4 | 8 | 12 | 20 => rate_hz,
        _ => 4,
    }
}

fn waveform_poll_interval(rate_hz: u8) -> Duration {
    Duration::from_secs_f64(1.0 / sanitize_waveform_rate_hz(rate_hz) as f64)
}

#[cfg(test)]
mod tests {
    use super::{ScopeInstrument, ScopeSettings};
    use crate::app::capture::DemoState;
    use crate::app::instrument::Instrument;
    use crate::core::logging::LogLevel;
    use crate::core::settings::{
        AppSettings, deserialize_settings, read_settings, serialize_settings,
    };
    use crate::core::types::AppTab;
    use crate::devices::rigol::model::{
        MeasurementKind, MeasurementSlotConfig, RigolConfig, default_measurement_slots,
    };
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::devices::rigol::{self, demo};
    use crate::frozen::{
        FILE_OF_0_8_0, SCOPE_TABLE_OF_0_8_0, changed_scope_settings, settings_of_0_8_0,
        slots_of_0_8_0,
    };
    use crate::ui::console::tab_bar::TabAction;
    use crate::ui::console::testing::{Bench, HM, IPS};

    const SIZE: [f32; 2] = [1440.0, 900.0];

    #[test]
    fn a_text_with_a_line_break_is_not_sent_and_stays_in_the_field() {
        let mut bench = Bench::scope(SIZE, &[]);
        let sends: [fn(&mut ScopeInstrument); 2] =
            [ScopeInstrument::send_command, ScopeInstrument::send_query];
        for text in [":RUN\n:STOP", "*IDN?\r\n*IDN?", ":RUN\r"] {
            for send in sends {
                let inst = bench.scope_inst_mut();
                inst.console_input = text.to_string();
                let logged = inst.console_history.len();
                send(inst);
                assert_eq!(bench.sent(), [], "{text:?}");
                let inst = bench.scope_inst();
                assert_eq!(inst.console_input, text);
                assert_eq!(inst.console_history.len(), logged + 1, "{text:?}");
                let said = inst.console_history.back().unwrap().error.clone();
                assert!(said.unwrap().contains("one command at a time"), "{text:?}");
            }
        }
        bench.scope_inst_mut().console_input = " :RUN ".to_string();
        bench.scope_inst_mut().send_command();
        assert_eq!(bench.sent(), [RigolCommand::SendScpi(":RUN".to_string())]);
    }

    /// The scope's id, which names its settings table.
    const ID: &str = rigol::ENTRY.id;

    /// The log lines of `bench` from the `logged`-th on: source, level and message.
    fn lines_since(bench: &Bench, logged: usize) -> Vec<(&str, LogLevel, &str)> {
        let entries = bench.app.logs.entries().iter().skip(logged);
        let lines =
            entries.map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()));
        lines.collect()
    }

    #[test]
    fn the_scope_starts_with_its_measurement_slots() {
        for states in [&[][..], &[DemoState::Wide][..]] {
            let mut bench = Bench::scope(SIZE, states);
            assert!(bench.scope_inst().has_worker(), "the bench's probe");
            assert_eq!(bench.sent(), Vec::<RigolCommand>::new(), "{states:?}");
            bench.scope_inst_mut().start();
            let slots = bench.scope_inst().settings.measurement_slots.clone();
            assert_eq!(bench.sent(), [RigolCommand::SetMeasurementSlots(slots)]);
        }
        let wide = Bench::scope(SIZE, &[DemoState::Wide]);
        let slots = &wide.scope_inst().settings.measurement_slots;
        assert_eq!(*slots, demo::wide_measurement_slots());
    }

    #[test]
    fn connect_needs_a_host_and_sends_the_settings() {
        let mut bench = Bench::scope(SIZE, &[]);
        bench.scope_inst_mut().settings.host.clear();
        let logged = bench.app.logs.entries().len();
        bench.with_scope(|scope, shell| scope.connect(shell));
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new());
        let warning = "Enter a Rigol host or IP address first.";
        assert_eq!(
            lines_since(&bench, logged),
            [("rigol-dho924s", LogLevel::Warn, warning)]
        );

        let settings = &mut bench.scope_inst_mut().settings;
        settings.host = " 10.0.0.5 ".to_string();
        settings.port = 5025;
        settings.timeout_ms = 2500;
        let connect = RigolCommand::Connect(RigolConfig {
            host: "10.0.0.5".to_string(),
            port: 5025,
            timeout_ms: 2500,
        });
        let logged = bench.app.logs.entries().len();
        bench.with_scope(|scope, shell| scope.connect(shell));
        assert_eq!(bench.sent(), std::slice::from_ref(&connect));
        // The tab's Connect does the same.
        bench.with_scope(|scope, shell| scope.tab_action(shell, TabAction::Connect));
        assert_eq!(bench.sent(), [connect]);
        assert_eq!(lines_since(&bench, logged), []);
    }

    #[test]
    fn the_scope_takes_and_gives_back_its_flat_settings() {
        let flat = AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: Some(slots_value(&demo::wide_measurement_slots())),
            rigol_waveform_rate_hz: 5,
            ..AppSettings::default()
        };
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        assert!(!scope.has_worker());
        scope.load_settings(&flat);
        let expected = ScopeSettings {
            host: "192.0.2.10".to_string(),
            port: 5025,
            timeout_ms: 2800,
            measurement_slots: demo::wide_measurement_slots(),
            waveform_rate_hz: 5,
        };
        assert_eq!(scope.settings, expected);
        // A rate that is none of the five shows as 4 per second and is kept as it was read.
        assert_eq!(scope.waveform_rate_hz(), 4);
        let mut written = AppSettings::default();
        scope.store_settings(&mut written);
        // Besides its table it gives back the flat keys it took.
        assert!(written.devices.remove(ID).is_some(), "{written:?}");
        assert_eq!(written, flat);
    }

    /// Port 0 loads as the default, as the multimeter's does; a timeout outside the range of its
    /// field as the nearer bound, 100 or 20000 ms.
    #[test]
    fn connection_numbers_out_of_range_load_as_defaults_or_bounds() {
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        let mut load = |table: &str| {
            let mut settings = AppSettings::default();
            settings
                .devices
                .insert(ID.to_string(), table.parse().unwrap());
            scope.load_settings(&settings);
            (scope.settings.port, scope.settings.timeout_ms)
        };
        let defaults = ScopeSettings::default();
        assert_eq!(load("port = 0\ntimeout_ms = 0"), (defaults.port, 100));
        assert_eq!(load("port = 5555\ntimeout_ms = 60000"), (5555, 20_000));
        assert_eq!(load("port = 1\ntimeout_ms = 2800"), (1, 2800));
    }

    /// The slot list `slots` as the settings keep it.
    fn slots_value(slots: &[MeasurementSlotConfig]) -> toml::Value {
        toml::Value::try_from(slots).unwrap()
    }

    /// The scope with its settings loaded from the settings file `text`.
    fn loaded(text: &str) -> ScopeInstrument {
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        scope.load_settings(&deserialize_settings(text).unwrap());
        scope
    }

    #[test]
    fn a_settings_file_of_today_gives_the_scope_every_value() {
        // The text a build of 0.8.0 writes: the scope's values only in the flat keys.
        let (settings, warnings) = read_settings(FILE_OF_0_8_0).unwrap();
        assert_eq!(warnings, Vec::<String>::new());
        assert!(!settings.devices.contains_key(ID), "{settings:?}");
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        scope.load_settings(&settings);
        let expected = ScopeSettings {
            host: "192.0.2.10".to_string(),
            port: 5025,
            timeout_ms: 2800,
            measurement_slots: slots_of_0_8_0(),
            waveform_rate_hz: 8,
        };
        assert_eq!(scope.settings, expected);
        // Each the value a build of 0.8.0 has from the same file.
        let old = settings_of_0_8_0();
        let in_old = (
            old.rigol_host,
            old.rigol_port,
            old.rigol_timeout_ms,
            old.rigol_measurement_slots,
            old.rigol_waveform_rate_hz,
        );
        let taken = (
            expected.host,
            expected.port,
            expected.timeout_ms,
            expected.measurement_slots,
            expected.waveform_rate_hz,
        );
        assert_eq!(taken, in_old);
    }

    #[test]
    fn settings_upgrade_missing_measurement_slots() {
        let scope = loaded(
            r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#,
        );
        let slots = &scope.settings.measurement_slots;
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[0].kind, MeasurementKind::Frequency);
    }

    #[test]
    fn settings_normalize_partial_measurement_slots() {
        let scope = loaded(
            r#"
rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
rigol_measurement_slots = [
  { channel = 2, kind = "Vmax" },
  { channel = 7, kind = "Period" },
]
hanmatek_port = "/dev/cu.usbserial-XXXX"
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#,
        );
        let slots = &scope.settings.measurement_slots;
        assert_eq!(slots.len(), 4);
        assert_eq!(slots[0].channel, 2);
        assert_eq!(slots[0].kind, MeasurementKind::Vmax);
        assert_eq!(slots[1].channel, 1);
        assert_eq!(slots[1].kind, MeasurementKind::Period);
    }

    #[test]
    fn the_scope_writes_its_table_and_keeps_the_flat_keys_in_step() {
        let (mut settings, _) = read_settings(FILE_OF_0_8_0).unwrap();
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        scope.load_settings(&settings);
        scope.settings = changed_scope_settings();
        scope.store_settings(&mut settings);
        let table = &settings.devices[ID];
        let expected: toml::Table = r#"host = "192.0.2.20"
port = 5026
timeout_ms = 2900
waveform_rate_hz = 12
measurement_slots = [
  { channel = 4, kind = "PositiveSlewRate" },
  { channel = 3, kind = "PeriodArea" },
  { channel = 2, kind = "Frequency" },
  { channel = 1, kind = "PeriodicVrms" },
]
"#
        .parse()
        .unwrap();
        assert_eq!(*table, expected);
        // Every key its entry maps holds the value of its table.
        let keys = rigol::ENTRY.legacy.unwrap().keys;
        assert_eq!(keys.len(), table.len());
        for (key, flat) in keys {
            assert_eq!(
                settings.flat_value(flat).as_ref(),
                table.get(*key),
                "{flat}"
            );
        }
        // The supplies' tables stay as they were, and the scope loads its values back.
        let old = settings_of_0_8_0();
        assert_eq!(settings.devices.len(), 3);
        assert_eq!(settings.devices[HM], old.devices[HM]);
        assert_eq!(settings.devices[IPS], old.devices[IPS]);
        let mut again = ScopeInstrument::new(&rigol::ENTRY, None);
        again.load_settings(&settings);
        assert_eq!(again.settings, changed_scope_settings());
    }

    #[test]
    fn a_table_value_wins_and_a_missing_or_mistyped_one_falls_back() {
        // A file of today: the scope's values in the flat keys only.
        let slots = r#"rigol_measurement_slots = [
  { channel = 2, kind = "Vmax" },
  { channel = 3, kind = "Vpp" },
  { channel = 4, kind = "Period" },
  { channel = 1, kind = "Area" },
]
"#;
        let without = r#"rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
rigol_waveform_rate_hz = 8
hanmatek_port = ""
hanmatek_baud = 9600
hanmatek_slave = 1
hanmatek_timeout_ms = 400
"#;
        let flat = &format!("{without}{slots}");
        let with = |table: &str| format!("{flat}\n[devices.rigol-dho924s]\n{table}");
        let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
        let of_flat = ScopeSettings {
            host: "192.0.2.10".to_string(),
            port: 5555,
            timeout_ms: 2800,
            measurement_slots: vec![
                slot(2, MeasurementKind::Vmax),
                slot(3, MeasurementKind::Vpp),
                slot(4, MeasurementKind::Period),
                slot(1, MeasurementKind::Area),
            ],
            waveform_rate_hz: 8,
        };
        assert_eq!(loaded(flat).settings, of_flat);

        // The table's value wins, each key on its own.
        let port = ScopeSettings {
            port: 5025,
            ..of_flat.clone()
        };
        assert_eq!(loaded(&with("port = 5025\n")).settings, port);
        let table = r#"host = "192.0.2.30"
port = 5025
timeout_ms = 900
waveform_rate_hz = 12
measurement_slots = [
  { channel = 1, kind = "Vrms" },
  { channel = 1, kind = "Vamp" },
  { channel = 2, kind = "Vrms" },
  { channel = 2, kind = "Vamp" },
]
"#;
        let of_table = ScopeSettings {
            host: "192.0.2.30".to_string(),
            port: 5025,
            timeout_ms: 900,
            measurement_slots: vec![
                slot(1, MeasurementKind::Vrms),
                slot(1, MeasurementKind::Vamp),
                slot(2, MeasurementKind::Vrms),
                slot(2, MeasurementKind::Vamp),
            ],
            waveform_rate_hz: 12,
        };
        assert_eq!(loaded(&with(table)).settings, of_table);

        // One missing, mistyped or out of its range there comes from the flat key.
        for (key, value) in [
            ("port", "\"x\""),
            ("port", "70000"),
            ("port", "-1"),
            ("port", "5025.0"),
            ("host", "5"),
            ("timeout_ms", "-1"),
            ("timeout_ms", "\"slow\""),
            ("waveform_rate_hz", "300"),
            ("measurement_slots", "5"),
            ("measurement_slots", "[{ channel = 300, kind = \"Vpp\" }]"),
            ("measurement_slots", "[{ channel = 1, kind = \"Nope\" }]"),
            ("unknown", "1"),
        ] {
            let text = with(&format!("{key} = {value}\n"));
            assert_eq!(loaded(&text).settings, of_flat, "{key} = {value}");
        }

        // A rate that is none of the five is kept as read and runs at 4 per second, as from the
        // flat key; a short slot list is filled up with the default slots.
        let scope = loaded(&with("waveform_rate_hz = 7\n"));
        assert_eq!(scope.settings.waveform_rate_hz, 7);
        assert_eq!(scope.waveform_rate_hz(), 4);
        let scope = loaded(&with(
            "measurement_slots = [{ channel = 9, kind = \"Area\" }]\n",
        ));
        let mut slots = default_measurement_slots();
        slots[0] = slot(1, MeasurementKind::Area);
        assert_eq!(scope.settings.measurement_slots, slots);

        // Neither a value of the table nor of the flat key: the default.
        let default = ScopeSettings {
            measurement_slots: default_measurement_slots(),
            ..of_flat.clone()
        };
        assert_eq!(loaded(without).settings, default);
        let mistyped = format!("{without}rigol_measurement_slots = \"Vpp\"\n");
        assert_eq!(loaded(&mistyped).settings, default);
        let table = format!("{mistyped}\n[devices.rigol-dho924s]\nmeasurement_slots = 5\n");
        assert_eq!(loaded(&table).settings, default);
        let fresh = ScopeSettings {
            host: String::new(),
            port: 5555,
            timeout_ms: 3000,
            measurement_slots: default_measurement_slots(),
            waveform_rate_hz: 4,
        };
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        assert_eq!(scope.settings, fresh);
        scope.load_settings(&AppSettings::default());
        assert_eq!(scope.settings, fresh);
    }

    #[test]
    fn a_save_of_a_file_of_today_adds_the_table_and_changes_nothing_else() {
        // The exact text a build of 0.8.0 writes, with values of the scope other than its
        // defaults; the scope stores what it loaded, as a save of this build does.
        assert_eq!(
            toml::to_string_pretty(&settings_of_0_8_0()).unwrap(),
            FILE_OF_0_8_0
        );
        let (mut settings, _) = read_settings(FILE_OF_0_8_0).unwrap();
        let mut scope = ScopeInstrument::new(&rigol::ENTRY, None);
        scope.load_settings(&settings);
        scope.store_settings(&mut settings);
        let written = serialize_settings(&settings).unwrap();
        // The old text, then the scope's table: its last table, as `rigol-dho924s` comes after
        // the supplies' ids.
        assert_eq!(written, format!("{FILE_OF_0_8_0}{SCOPE_TABLE_OF_0_8_0}"));
    }

    #[test]
    fn the_demo_log_is_each_devices_lines_in_tab_order() {
        let demo_line = ("app", "Demo mode: sample data, no instruments");
        let scope = ("rigol-dho924s", "Waveform CH1, CH2 updated");
        let meter = ("fnirsi-fnb58", "Recording to fnb58-20261111-193855.csv");
        let lines = |bench: &Bench| -> Vec<(String, String)> {
            let entries = bench.app.logs.entries().iter();
            let lines = entries.map(|entry| (entry.source.clone(), entry.message.clone()));
            lines.collect()
        };
        let owned = |lines: &[(&str, &str)]| -> Vec<(String, String)> {
            let lines = lines.iter();
            let owned = lines.map(|(source, message)| (source.to_string(), message.to_string()));
            owned.collect()
        };

        // The starter devices.
        let starter = Bench::scope(SIZE, &[]);
        let expected = [
            demo_line,
            scope,
            (HM, "Connected"),
            (IPS, "Connected"),
            meter,
        ];
        assert_eq!(lines(&starter), owned(&expected));

        // `BCP_DEVICES=fnirsi-fnb58,rigol-dho924s`.
        let ids = ["fnirsi-fnb58", "rigol-dho924s"];
        let bench = Bench::with_devices(&ids, AppTab::Device(ids[0]), SIZE, &[]);
        assert_eq!(lines(&bench), owned(&[demo_line, meter, scope]));
    }
}
