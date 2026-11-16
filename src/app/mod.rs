//! Application orchestration layer.
//!
//! `BenchControlApp` owns the egui-facing state, persists user settings, forwards
//! commands to device worker threads, and translates runtime events back into
//! UI-ready state.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context};
use image::ImageReader;
use rfd::FileDialog;
use time::{OffsetDateTime, macros::format_description};

use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::{
    AppSettings, copy_settings_once, load_settings, old_settings_path, save_settings, settings_path,
};
use crate::core::types::{AppTab, ConnectionState};
use crate::devices::fnb58::model::Fnb58Reading;
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event, Fnb58RuntimeHandle};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, MAX_SECONDS_PER_DIV, MAX_VOLTS_PER_DIV,
    MIN_SECONDS_PER_DIV, MIN_VOLTS_PER_DIV, MeasurementSlotConfig, MemoryDepth, RigolConfig,
    RigolSnapshot, RigolWaveform, TriggerSlope, TriggerSource, TriggerSweep, step_scale_125,
    step_trigger_level,
};
use crate::devices::rigol::runtime::{RigolCommand, RigolEvent, RigolRuntimeHandle};
use crate::devices::{self, DeviceEntry, fnb58, rigol};
use crate::kinds::supply::worker::Wake;
use crate::transport::hid::HidDeviceSummary;
use crate::ui;
use crate::ui::console::tab_bar::{MAX_ACTIVE_DEVICES, TabAction};
use instrument::{Instrument, Shell};
use supply::SupplyInstrument;

pub(crate) mod capture;
pub(crate) mod consoles;
pub(crate) mod demo;
pub(crate) mod instrument;
pub(crate) mod supply;

pub use capture::DevOptions;

const MAX_CONSOLE_HISTORY: usize = 80;

/// The value of `selected_tab` in the settings for the Logs page.
const LOGS_TAB: &str = "Logs";

/// The Logs page in `BCP_TAB` and in the settings key `tab`.
pub(crate) const LOGS_ID: &str = "logs";

/// FNB58 trend history: 10 minutes of the 10 readings/s the worker emits.
const MAX_FNB58_HISTORY: usize = 6_000;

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
struct PendingStep {
    setting: SteppedSetting,
    value: f64,
    changed_at: Instant,
    sent: bool,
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

/// Central application state for the desktop UI.
///
/// The struct intentionally keeps transport and protocol logic out of the UI
/// layer. Blocking device work is delegated to runtime handles, while this type
/// focuses on presentation state, cached snapshots, and user input buffers.
pub struct BenchControlApp {
    pub(crate) settings: AppSettings,
    pub(crate) settings_dirty: bool,
    /// The page shown: a device of `active`, or the Logs page.
    pub(crate) selected: AppTab,
    /// The devices that have a tab, in tab order.
    pub(crate) active: Vec<&'static DeviceEntry>,
    /// Demo mode (`BCP_DEMO`): sample data, settings neither read nor saved.
    demo: Option<capture::DemoVariant>,
    /// Pending one-shot capture of the window (`BCP_CAPTURE`).
    capture: Option<capture::Capture>,
    /// Test builds only: what the next `pick_save_file` returns instead of asking; `Some(None)` is
    /// Cancel. Taken by that call.
    #[cfg(test)]
    pub(crate) save_file_answer: Option<Option<PathBuf>>,
    /// Smallest window size last sent to the window, in egui points, with
    /// the zoom it was sent at (the window turns it into pixels with that zoom).
    pub(crate) min_size_sent: Option<(egui::Vec2, f32)>,
    pub(crate) logs: LogStore,
    // Rigol
    pub(crate) rigol_runtime: RigolRuntimeHandle,
    pub(crate) rigol_connection: ConnectionState,
    pub(crate) rigol_snapshot: Option<RigolSnapshot>,
    pub(crate) rigol_console_input: String,
    pub(crate) rigol_console_history: VecDeque<ConsoleEntry>,
    pub(crate) rigol_console_cmd_history: Vec<String>,
    pub(crate) rigol_console_cmd_index: Option<usize>,
    pub(crate) rigol_console_cmd_draft: String,
    pub(crate) rigol_waveform_channel: u8,
    pub(crate) rigol_waveform_visible_channels: [bool; 4],
    pub(crate) rigol_waveform_live: bool,
    pub(crate) rigol_waveforms: [Option<RigolWaveform>; 4],
    pub(crate) rigol_waveform_status: WaveformStatus,
    pub(crate) rigol_waveform_error: Option<String>,
    pub(crate) rigol_waveform_last_fetch: Option<Instant>,
    pub(crate) rigol_waveform_plot_hovered: bool,
    pub(crate) rigol_waveform_time_cursors: [Option<f64>; 2],
    pub(crate) rigol_waveform_voltage_cursors: [Option<f64>; 2],
    pub(crate) rigol_waveform_cursor_target: Option<WaveformCursorTarget>,
    /// At most one entry per setting.
    rigol_pending_steps: Vec<PendingStep>,
    /// Scroll over the plot not yet turned into steps (x: timebase, y: V/div).
    pub(crate) rigol_plot_scroll: egui::Vec2,
    /// Plot shows the scope screen (divisions of the focused channel and the
    /// timebase) instead of fitting the data.
    pub(crate) rigol_waveform_screen_view: bool,
    // Screenshot preview
    pub(crate) screenshot_texture: Option<egui::TextureHandle>,
    pub(crate) screenshot_status: ScreenshotStatus,
    pub(crate) screenshot_error: Option<String>,
    pub(crate) screenshot_last_fetch: Option<Instant>,
    pub(crate) screenshot_auto_refresh: bool,
    pub(crate) screenshot_png_cache: Option<Vec<u8>>,
    /// The instrument of every active supply, in tab order.
    pub(crate) instruments: Vec<Box<dyn Instrument>>,
    // USB meter
    pub(crate) fnb58_runtime: Fnb58RuntimeHandle,
    pub(crate) fnb58_connection: ConnectionState,
    pub(crate) fnb58_devices: Vec<HidDeviceSummary>,
    pub(crate) fnb58_reading: Option<Fnb58Reading>,
    /// Readings since connect, oldest first, for the trend plot.
    pub(crate) fnb58_history: VecDeque<Fnb58Reading>,
    pub(crate) fnb58_trend_window_s: f64,
    pub(crate) fnb58_recording: Option<RecordingStatus>,
    /// The last recording the worker ended, kept for the Recording section when `fnb58_recording`
    /// becomes `None`; replaced when the next one ends.
    pub(crate) fnb58_last_recording: Option<RecordingStatus>,
    // New interface
    pub(crate) console: ui::console::ConsoleState,
}

impl BenchControlApp {
    pub fn new(cc: &eframe::CreationContext<'_>, dev: DevOptions) -> Self {
        // Demo mode never reads or writes the settings file, nor copies the old one.
        let mut startup_log = Vec::new();
        let loaded = if dev.demo.is_some() {
            Ok((AppSettings::default(), Vec::new()))
        } else {
            if let (Ok(old), Ok(new)) = (old_settings_path(), settings_path()) {
                match copy_settings_once(&old, &new) {
                    Ok(true) => startup_log.push((
                        LogLevel::Info,
                        format!("Copied settings.toml from {}", old.display()),
                    )),
                    Ok(false) => {}
                    Err(error) => startup_log.push((
                        LogLevel::Warn,
                        format!(
                            "Could not copy the settings from {}: {error}",
                            old.display()
                        ),
                    )),
                }
            }
            load_settings()
        };
        Self::with_settings(cc, dev, loaded, startup_log)
    }

    /// The app on the settings `loaded` (with a warning line for each value left out), else on
    /// the defaults with a warning; `startup_log` holds the lines for the Logs page so far.
    fn with_settings(
        cc: &eframe::CreationContext<'_>,
        dev: DevOptions,
        loaded: Result<(AppSettings, Vec<String>), String>,
        mut startup_log: Vec<(LogLevel, String)>,
    ) -> Self {
        // The style of the interface in both theme slots, so the look
        // survives a light/dark switch of the system.
        let style = Arc::new(ui::console::theme::console_style(&egui::Style::default()));
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style.clone());
        cc.egui_ctx.set_style_of(egui::Theme::Light, style);

        let mut settings = match loaded {
            Ok((settings, warnings)) => {
                for warning in warnings {
                    startup_log.push((LogLevel::Warn, warning));
                }
                settings
            }
            Err(error) => {
                startup_log.push((LogLevel::Warn, format!("Using default settings: {error}")));
                AppSettings::default()
            }
        };
        // `BCP_DEVICES`, else the settings' `active_devices`, else the starter list.
        let (active, warnings) = active_devices(dev.devices.as_deref(), &settings);
        for warning in warnings {
            startup_log.push((LogLevel::Warn, warning));
        }
        let selected = dev
            .tab
            .unwrap_or_else(|| tab_from_settings(&settings, &active));
        // The next save writes the page that opens; `selected_tab` only an old name, never an
        // unknown value: a build before the device list would drop the whole file.
        remember_tab(&mut settings, selected);

        // Demo mode gets runtimes without a worker thread, so that nothing in
        // it (Connect, Scan, an output control) can reach an instrument; so
        // does a scope or meter that is not active.
        let ctx = &cc.egui_ctx;
        let demo = dev.demo.is_some();
        let scope_active = active.iter().any(|entry| entry.kind.is_scope());
        let meter_active = active.iter().any(|entry| entry.kind.is_meter());
        let rigol_runtime = if demo || !scope_active {
            RigolRuntimeHandle::idle()
        } else {
            RigolRuntimeHandle::spawn(ctx.clone())
        };
        let fnb58_runtime = if demo || !meter_active {
            Fnb58RuntimeHandle::idle()
        } else {
            Fnb58RuntimeHandle::spawn(ctx.clone())
        };
        // Every active supply gets its instrument, with its values from the settings; in demo
        // mode without a worker. A worker wakes the UI with each of its events.
        let wake = (!demo).then(|| {
            let ctx = ctx.clone();
            let wake: Wake = Arc::new(move || ctx.request_repaint());
            wake
        });
        let mut instruments: Vec<Box<dyn Instrument>> = Vec::new();
        for entry in active.iter().filter(|entry| entry.kind.supply().is_some()) {
            let mut supply = SupplyInstrument::new(entry, wake.clone());
            supply.load_settings(&settings);
            instruments.push(Box::new(supply));
        }

        let mut app = Self {
            settings,
            settings_dirty: false,
            selected,
            active,
            demo: dev.demo,
            capture: dev.capture.map(capture::Capture::new),
            #[cfg(test)]
            save_file_answer: None,
            min_size_sent: None,
            logs: LogStore::default(),
            rigol_runtime,
            rigol_connection: ConnectionState::Disconnected,
            rigol_snapshot: None,
            rigol_console_input: String::new(),
            rigol_console_history: VecDeque::new(),
            rigol_console_cmd_history: Vec::new(),
            rigol_console_cmd_index: None,
            rigol_console_cmd_draft: String::new(),
            rigol_waveform_channel: 1,
            rigol_waveform_visible_channels: [true, false, false, false],
            rigol_waveform_live: false,
            rigol_waveforms: std::array::from_fn(|_| None),
            rigol_waveform_status: WaveformStatus::Idle,
            rigol_waveform_error: None,
            rigol_waveform_last_fetch: None,
            rigol_waveform_plot_hovered: false,
            rigol_waveform_time_cursors: [None, None],
            rigol_waveform_voltage_cursors: [None, None],
            rigol_waveform_cursor_target: None,
            rigol_pending_steps: Vec::new(),
            rigol_plot_scroll: egui::Vec2::ZERO,
            rigol_waveform_screen_view: true,
            screenshot_texture: None,
            screenshot_status: ScreenshotStatus::Idle,
            screenshot_error: None,
            screenshot_last_fetch: None,
            screenshot_auto_refresh: false,
            screenshot_png_cache: None,
            instruments,
            fnb58_runtime,
            fnb58_connection: ConnectionState::Disconnected,
            fnb58_devices: Vec::new(),
            fnb58_reading: None,
            fnb58_history: VecDeque::new(),
            fnb58_trend_window_s: 60.0,
            fnb58_recording: None,
            fnb58_last_recording: None,
            console: Default::default(),
        };

        for (level, message) in startup_log {
            app.record("app", level, message);
        }

        match app.demo {
            // Demo mode shows sample data; it has no workers to start.
            Some(variant) => {
                demo::apply(&mut app, variant);
                demo::apply_states(&mut app, &dev.states);
            }
            // The first commands of the active devices.
            None => {
                if scope_active {
                    app.rigol_runtime.send(RigolCommand::SetMeasurementSlots(
                        app.settings.rigol_measurement_slots.clone(),
                    ));
                }
                for instrument in &mut app.instruments {
                    instrument.start();
                }
                if meter_active {
                    app.fnb58_runtime.send(Fnb58Command::RefreshDevices);
                }
            }
        }
        app
    }

    pub(crate) fn record(
        &mut self,
        source: impl Into<String>,
        level: LogLevel,
        message: impl Into<String>,
    ) {
        self.logs.push(LogEntry::new(source, level, message));
    }

    pub(crate) fn mark_settings_dirty(&mut self) {
        self.settings_dirty = true;
    }

    pub(crate) fn is_demo(&self) -> bool {
        self.demo.is_some()
    }

    /// Show the page `tab`; a change of page is a changed setting.
    pub(crate) fn select(&mut self, tab: AppTab) {
        if self.selected == tab {
            return;
        }
        self.selected = tab;
        remember_tab(&mut self.settings, tab);
        self.mark_settings_dirty();
    }

    /// The device whose page is shown; `None` on the Logs page.
    pub(crate) fn selected_entry(&self) -> Option<&'static DeviceEntry> {
        match self.selected {
            AppTab::Device(id) => self.active.iter().copied().find(|entry| entry.id == id),
            AppTab::Logs => None,
        }
    }

    /// Advance a pending window capture; called at the end of every frame.
    fn step_capture(&mut self, ctx: &Context) {
        if let Some(capture) = &mut self.capture {
            capture.step(ctx);
        }
    }

    /// Keep the window's minimum size right at the current zoom; sent again
    /// when the zoom changes.
    fn sync_min_size(&mut self, ctx: &Context) {
        let zoom = ctx.zoom_factor();
        let size = consoles::min_window_size();
        if self.min_size_sent != Some((size, zoom)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
            self.min_size_sent = Some((size, zoom));
        }
    }

    // --- Instruments ---

    /// The instruments and a shell, borrowed apart, so that an instrument and the shell can be
    /// handed to one call.
    fn split(&mut self) -> (&mut [Box<dyn Instrument>], Shell<'_>) {
        let shell = Shell {
            logs: &mut self.logs,
            settings_changed: &mut self.settings_dirty,
            keys_paused: self.console.keys_paused,
            demo: self.demo.is_some(),
        };
        (&mut self.instruments, shell)
    }

    /// Calls `f` with the instrument of the device `id` and the shell; `None` if no instrument
    /// has that id.
    pub(crate) fn with_instrument<R>(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut dyn Instrument, &mut Shell<'_>) -> R,
    ) -> Option<R> {
        let (instruments, mut shell) = self.split();
        let instrument = instruments
            .iter_mut()
            .find(|instrument| instrument.entry().id == id)?;
        Some(f(instrument.as_mut(), &mut shell))
    }

    // The lookups by id below are for tests: a page gets its instrument from `with_instrument`.

    /// The instrument of the device `id` as a `T`; `None` if it has none or another type.
    #[cfg(test)]
    pub(crate) fn instrument<T: Instrument>(&mut self, id: &str) -> Option<&mut T> {
        let instrument = self
            .instruments
            .iter_mut()
            .find(|instrument| instrument.entry().id == id)?;
        let any: &mut dyn std::any::Any = instrument.as_mut();
        any.downcast_mut()
    }

    /// The active supply `id`; `None` for any other id.
    #[cfg(test)]
    pub(crate) fn supply(&self, id: &str) -> Option<&SupplyInstrument> {
        let instrument = self
            .instruments
            .iter()
            .find(|instrument| instrument.entry().id == id)?;
        let any: &dyn std::any::Any = instrument.as_ref();
        any.downcast_ref()
    }

    #[cfg(test)]
    pub(crate) fn supply_mut(&mut self, id: &str) -> Option<&mut SupplyInstrument> {
        self.instrument(id)
    }

    /// Calls `f` with the active supply `id` and the shell; `None` for any other id.
    #[cfg(test)]
    pub(crate) fn with_supply<R>(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut SupplyInstrument, &mut Shell<'_>) -> R,
    ) -> Option<R> {
        self.with_instrument(id, |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            any.downcast_mut().map(|supply| f(supply, shell))
        })
        .flatten()
    }

    /// A click on the button of the tab of the instrument `id`.
    pub(crate) fn tab_action(&mut self, id: &str, action: TabAction) {
        self.with_instrument(id, |instrument, shell| {
            instrument.tab_action(shell, action);
        });
    }

    /// Whether "All outputs off" has anything to switch off.
    pub(crate) fn any_output_live(&self) -> bool {
        self.instruments
            .iter()
            .any(|instrument| instrument.output_live())
    }

    /// The names of the instruments "All outputs off" would skip now: those in readings only
    /// whose output is live.
    pub(crate) fn outputs_off_skips(&self) -> Vec<&'static str> {
        let skipped = self
            .instruments
            .iter()
            .filter(|instrument| instrument.output_live() && instrument.readings_only());
        skipped.map(|instrument| instrument.entry().name).collect()
    }

    /// Switch off the output of every connected supply that has it on; one that refuses is
    /// skipped and named in the log line, never silently.
    pub(crate) fn all_outputs_off(&mut self) {
        let mut switched = false;
        let mut skipped = Vec::new();
        for instrument in &mut self.instruments {
            if !instrument.output_live() {
                continue;
            }
            match instrument.switch_output_off() {
                Ok(()) => switched = true,
                Err(reason) => skipped.push((instrument.entry().name, reason)),
            }
        }
        let (level, message) = match (switched, skipped.is_empty()) {
            (false, true) => return,
            (true, true) => (LogLevel::Info, "All outputs off".to_string()),
            (true, false) => (
                LogLevel::Warn,
                format!("All outputs off; skipped {}", skipped_text(&skipped)),
            ),
            (false, false) => (
                LogLevel::Warn,
                format!(
                    "All outputs off switched nothing; skipped {}",
                    skipped_text(&skipped)
                ),
            ),
        };
        self.record("app", level, message);
    }

    pub(crate) fn rigol_waveform_rate_hz(&self) -> u8 {
        sanitize_rigol_waveform_rate_hz(self.settings.rigol_waveform_rate_hz)
    }

    pub(crate) fn set_rigol_waveform_rate_hz(&mut self, rate_hz: u8) {
        let sanitized = sanitize_rigol_waveform_rate_hz(rate_hz);
        if self.settings.rigol_waveform_rate_hz != sanitized {
            self.settings.rigol_waveform_rate_hz = sanitized;
            self.mark_settings_dirty();
        }
    }

    // --- Rigol ---

    pub(crate) fn connect_rigol(&mut self) {
        let config = RigolConfig {
            host: self.settings.rigol_host.trim().to_string(),
            port: self.settings.rigol_port,
            timeout_ms: self.settings.rigol_timeout_ms,
        };
        if config.host.is_empty() {
            self.record(
                rigol::ENTRY.id,
                LogLevel::Warn,
                "Enter a Rigol host or IP address first.",
            );
            return;
        }
        self.rigol_runtime.send(RigolCommand::Connect(config));
    }

    pub(crate) fn disconnect_rigol(&mut self) {
        self.rigol_runtime.send(RigolCommand::Disconnect);
    }

    pub(crate) fn refresh_rigol(&mut self) {
        self.rigol_runtime.send(RigolCommand::RefreshStatus);
    }

    pub(crate) fn refresh_rigol_waveform(&mut self) {
        // No worker would ever answer: the status would stay "Fetching".
        if self.rigol_runtime.is_idle() {
            return;
        }
        if self.rigol_waveform_status == WaveformStatus::Fetching {
            return;
        }
        let channels = self.visible_enabled_rigol_waveform_channels();
        if channels.is_empty() {
            self.rigol_waveform_status = WaveformStatus::Idle;
            self.rigol_waveform_error = None;
            return;
        }
        self.rigol_waveform_status = WaveformStatus::Fetching;
        self.rigol_waveform_error = None;
        self.rigol_runtime
            .send(RigolCommand::RefreshWaveforms { channels });
    }

    pub(crate) fn set_rigol_waveform_channel(&mut self, channel: u8) {
        self.rigol_waveform_channel = channel;
        if let Some(index) = rigol_channel_index(channel) {
            self.rigol_waveform_visible_channels[index] = true;
        }
        if self.rigol_connection.is_connected() {
            self.refresh_rigol_waveform();
        }
    }

    pub(crate) fn set_rigol_waveform_channel_visible(&mut self, channel: u8, visible: bool) {
        let Some(index) = rigol_channel_index(channel) else {
            return;
        };
        self.rigol_waveform_visible_channels[index] = visible;
        if !visible {
            self.rigol_waveforms[index] = None;
        } else if self.rigol_connection.is_connected() && self.is_rigol_channel_enabled(channel) {
            self.refresh_rigol_waveform();
        }
    }

    pub(crate) fn set_rigol_waveform_cursor_target(
        &mut self,
        target: Option<WaveformCursorTarget>,
    ) {
        self.rigol_waveform_cursor_target = match (self.rigol_waveform_cursor_target, target) {
            (Some(current), Some(next)) if current == next => None,
            (_, next) => next,
        };
    }

    pub(crate) fn reset_rigol_waveform_cursors(&mut self) {
        if let Some((time_cursors, voltage_cursors)) =
            default_rigol_waveform_cursor_values(self.primary_rigol_waveform())
        {
            self.rigol_waveform_time_cursors = time_cursors.map(Some);
            self.rigol_waveform_voltage_cursors = voltage_cursors.map(Some);
        } else {
            self.rigol_waveform_time_cursors = [None, None];
            self.rigol_waveform_voltage_cursors = [None, None];
        }
    }

    pub(crate) fn place_rigol_waveform_cursor(
        &mut self,
        target: WaveformCursorTarget,
        x: f64,
        y: f64,
    ) {
        match target {
            WaveformCursorTarget::TimeA => self.rigol_waveform_time_cursors[0] = Some(x),
            WaveformCursorTarget::TimeB => self.rigol_waveform_time_cursors[1] = Some(x),
            WaveformCursorTarget::VoltageA => self.rigol_waveform_voltage_cursors[0] = Some(y),
            WaveformCursorTarget::VoltageB => self.rigol_waveform_voltage_cursors[1] = Some(y),
        }
    }

    pub(crate) fn rigol_run(&mut self) {
        self.rigol_runtime.send(RigolCommand::Run);
    }

    pub(crate) fn rigol_stop(&mut self) {
        self.rigol_runtime.send(RigolCommand::Stop);
    }

    pub(crate) fn rigol_single(&mut self) {
        self.rigol_runtime.send(RigolCommand::Single);
    }

    pub(crate) fn rigol_force_trigger(&mut self) {
        self.rigol_runtime.send(RigolCommand::ForceTrigger);
    }

    pub(crate) fn rigol_autoset(&mut self) {
        self.rigol_runtime.send(RigolCommand::Autoset);
    }

    pub(crate) fn set_rigol_acquire_type(&mut self, acquire_type: AcquireType) {
        self.rigol_runtime
            .send(RigolCommand::SetAcquireType(acquire_type));
    }

    pub(crate) fn set_rigol_channel_enabled(&mut self, channel: u8, enabled: bool) {
        self.rigol_runtime
            .send(RigolCommand::SetChannelEnabled { channel, enabled });
    }

    pub(crate) fn set_rigol_channel_coupling(&mut self, channel: u8, coupling: ChannelCoupling) {
        self.rigol_runtime
            .send(RigolCommand::SetChannelCoupling { channel, coupling });
    }

    pub(crate) fn set_rigol_trigger_source(&mut self, source: TriggerSource) {
        self.rigol_runtime
            .send(RigolCommand::SetTriggerSource(source));
    }

    pub(crate) fn set_rigol_trigger_sweep(&mut self, sweep: TriggerSweep) {
        self.rigol_runtime
            .send(RigolCommand::SetTriggerSweep(sweep));
    }

    pub(crate) fn set_rigol_trigger_slope(&mut self, slope: TriggerSlope) {
        self.rigol_runtime
            .send(RigolCommand::SetTriggerSlope(slope));
    }

    pub(crate) fn set_rigol_channel_bandwidth_limit(&mut self, channel: u8, limit: BandwidthLimit) {
        self.rigol_runtime
            .send(RigolCommand::SetChannelBandwidthLimit { channel, limit });
    }

    pub(crate) fn set_rigol_channel_inverted(&mut self, channel: u8, inverted: bool) {
        self.rigol_runtime
            .send(RigolCommand::SetChannelInverted { channel, inverted });
    }

    pub(crate) fn set_rigol_memory_depth(&mut self, depth: MemoryDepth) {
        self.rigol_runtime.send(RigolCommand::SetMemoryDepth(depth));
    }

    pub(crate) fn set_rigol_averages(&mut self, count: u32) {
        self.rigol_runtime.send(RigolCommand::SetAverages(count));
    }

    pub(crate) fn update_rigol_measurement_slot(
        &mut self,
        slot_index: usize,
        config: MeasurementSlotConfig,
    ) {
        if let Some(slot) = self.settings.rigol_measurement_slots.get_mut(slot_index) {
            *slot = config;
            self.mark_settings_dirty();
            self.rigol_runtime.send(RigolCommand::SetMeasurementSlots(
                self.settings.rigol_measurement_slots.clone(),
            ));
        }
    }

    pub(crate) fn send_rigol_query(&mut self) {
        let command = self.rigol_console_input.trim().to_string();
        if command.is_empty() {
            return;
        }
        self.push_console_cmd(&command);
        self.rigol_runtime
            .send(RigolCommand::QueryScpi(command.clone()));
        self.rigol_console_input.clear();
    }

    pub(crate) fn send_rigol_command(&mut self) {
        let command = self.rigol_console_input.trim().to_string();
        if command.is_empty() {
            return;
        }
        self.push_console_cmd(&command);
        self.rigol_runtime
            .send(RigolCommand::SendScpi(command.clone()));
        self.rigol_console_input.clear();
    }

    fn push_console_cmd(&mut self, cmd: &str) {
        if self
            .rigol_console_cmd_history
            .last()
            .is_none_or(|last| last != cmd)
        {
            self.rigol_console_cmd_history.push(cmd.to_string());
        }
        self.rigol_console_cmd_index = None;
        self.rigol_console_cmd_draft.clear();
    }

    pub(crate) fn console_history_up(&mut self) {
        let len = self.rigol_console_cmd_history.len();
        if len == 0 {
            return;
        }
        let new_index = match self.rigol_console_cmd_index {
            None => {
                self.rigol_console_cmd_draft = self.rigol_console_input.clone();
                len - 1
            }
            Some(i) if i > 0 => i - 1,
            Some(i) => i,
        };
        self.rigol_console_cmd_index = Some(new_index);
        self.rigol_console_input = self.rigol_console_cmd_history[new_index].clone();
    }

    pub(crate) fn console_history_down(&mut self) {
        let len = self.rigol_console_cmd_history.len();
        match self.rigol_console_cmd_index {
            None => {}
            Some(i) if i + 1 < len => {
                let new_index = i + 1;
                self.rigol_console_cmd_index = Some(new_index);
                self.rigol_console_input = self.rigol_console_cmd_history[new_index].clone();
            }
            Some(_) => {
                self.rigol_console_cmd_index = None;
                self.rigol_console_input = self.rigol_console_cmd_draft.clone();
            }
        }
    }

    pub(crate) fn fetch_screenshot(&mut self) {
        // No worker would ever answer: the status would stay "Fetching".
        if self.rigol_runtime.is_idle() {
            return;
        }
        if self.screenshot_status == ScreenshotStatus::Fetching {
            return;
        }
        self.screenshot_status = ScreenshotStatus::Fetching;
        self.screenshot_error = None;
        self.rigol_runtime.send(RigolCommand::FetchScreenshot);
    }

    pub(crate) fn save_screenshot_to_file(&mut self) {
        let Some(png_data) = self.screenshot_png_cache.clone() else {
            return;
        };
        let Some(path) = self.pick_save_file("rigol-screenshot.png") else {
            return;
        };
        match std::fs::write(&path, &png_data) {
            Ok(()) => {
                self.record(
                    rigol::ENTRY.id,
                    LogLevel::Info,
                    format!("Screenshot saved to {}", path.display()),
                );
            }
            Err(error) => {
                self.record(
                    rigol::ENTRY.id,
                    LogLevel::Error,
                    format!("Failed to save screenshot: {error}"),
                );
            }
        }
    }

    pub(crate) fn save_rigol_screenshot(&mut self) {
        let Some(path) = self.pick_save_file("rigol-screenshot.png") else {
            return;
        };
        self.rigol_runtime
            .send(RigolCommand::CaptureScreenshot { path });
    }

    pub(crate) fn export_rigol_waveform(&mut self) {
        let Some(path) = self.pick_save_file("rigol-waveform.csv") else {
            return;
        };
        self.rigol_runtime.send(RigolCommand::ExportWaveform {
            channel: self.rigol_waveform_channel,
            path,
        });
    }

    pub(crate) fn is_rigol_channel_enabled(&self, channel: u8) -> bool {
        self.rigol_snapshot
            .as_ref()
            .map(|snapshot| self.snapshot_channel_enabled(snapshot, channel))
            .unwrap_or(false)
    }

    fn snapshot_channel_enabled(&self, snapshot: &RigolSnapshot, channel: u8) -> bool {
        snapshot
            .channels
            .iter()
            .find(|entry| entry.channel == channel)
            .and_then(|entry| entry.enabled.value)
            .unwrap_or(false)
    }

    pub(crate) fn is_rigol_waveform_channel_visible(&self, channel: u8) -> bool {
        rigol_channel_index(channel)
            .map(|index| self.rigol_waveform_visible_channels[index])
            .unwrap_or(false)
    }

    pub(crate) fn visible_enabled_rigol_waveform_channels(&self) -> Vec<u8> {
        (1..=4)
            .filter(|channel| {
                self.is_rigol_waveform_channel_visible(*channel)
                    && self.is_rigol_channel_enabled(*channel)
            })
            .collect()
    }

    pub(crate) fn cached_rigol_waveform(&self, channel: u8) -> Option<&RigolWaveform> {
        let index = rigol_channel_index(channel)?;
        self.rigol_waveforms[index].as_ref()
    }

    pub(crate) fn primary_rigol_waveform(&self) -> Option<&RigolWaveform> {
        self.cached_rigol_waveform(self.rigol_waveform_channel)
            .or_else(|| {
                self.visible_enabled_rigol_waveform_channels()
                    .into_iter()
                    .find_map(|channel| self.cached_rigol_waveform(channel))
            })
    }

    pub(crate) fn visible_rigol_waveforms(&self) -> Vec<&RigolWaveform> {
        (1..=4)
            .filter(|channel| self.is_rigol_waveform_channel_visible(*channel))
            .filter_map(|channel| self.cached_rigol_waveform(channel))
            .collect()
    }

    fn sync_rigol_waveform_cursors(&mut self) {
        let Some((default_time, default_voltage)) =
            default_rigol_waveform_cursor_values(self.primary_rigol_waveform())
        else {
            return;
        };

        let Some((time_range, voltage_range)) = self
            .primary_rigol_waveform()
            .map(|waveform| (waveform.time_range(), waveform.voltage_range()))
        else {
            return;
        };

        if let Some((start, end)) = time_range {
            for (cursor, fallback) in self
                .rigol_waveform_time_cursors
                .iter_mut()
                .zip(default_time.into_iter())
            {
                // Preserve an existing cursor when it still fits inside the
                // latest waveform bounds, otherwise snap it back into range.
                if cursor
                    .map(|value| value < start || value > end)
                    .unwrap_or(true)
                {
                    *cursor = Some(fallback);
                }
            }
        }

        if let Some((min, max)) = voltage_range {
            for (cursor, fallback) in self
                .rigol_waveform_voltage_cursors
                .iter_mut()
                .zip(default_voltage.into_iter())
            {
                if cursor
                    .map(|value| value < min || value > max)
                    .unwrap_or(true)
                {
                    *cursor = Some(fallback);
                }
            }
        }
    }

    fn decode_screenshot_png(&mut self, ctx: &Context, data: Vec<u8>) {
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
                self.record(
                    rigol::ENTRY.id,
                    LogLevel::Error,
                    format!("Screenshot decode failed: {error}"),
                );
            }
        }
    }

    // --- USB meter ---

    pub(crate) fn refresh_fnb58_devices(&mut self) {
        self.fnb58_runtime.send(Fnb58Command::RefreshDevices);
    }

    pub(crate) fn connect_fnb58(&mut self) {
        self.fnb58_runtime.send(Fnb58Command::Connect);
    }

    pub(crate) fn disconnect_fnb58(&mut self) {
        self.fnb58_runtime.send(Fnb58Command::Disconnect);
    }

    pub(crate) fn reset_fnb58_totals(&mut self) {
        self.fnb58_runtime.send(Fnb58Command::ResetTotals);
    }

    pub(crate) fn start_fnb58_recording(&mut self) {
        let Some(path) = self.pick_save_file(&format!("fnb58-{}.csv", file_timestamp())) else {
            return;
        };
        self.fnb58_runtime
            .send(Fnb58Command::StartRecording { path });
    }

    pub(crate) fn stop_fnb58_recording(&mut self) {
        self.fnb58_runtime.send(Fnb58Command::StopRecording);
    }

    fn pick_save_file(&mut self, suggested_name: &str) -> Option<PathBuf> {
        // A test answers for the dialog; `Some(None)` is Cancel.
        #[cfg(test)]
        if let Some(answer) = self.save_file_answer.take() {
            return answer.map(|path| self.remember_export_dir(path));
        }
        // Demo mode has no worker that would write the file.
        if self.is_demo() {
            self.record(
                "app",
                LogLevel::Info,
                format!("Demo mode: {suggested_name} is not saved"),
            );
            return None;
        }
        // A test build never opens the dialog, also when a test left demo mode.
        if cfg!(test) {
            panic!("a test reached the native file dialog");
        }
        let mut dialog = FileDialog::new().set_file_name(suggested_name);
        if let Some(dir) = &self.settings.export_dir {
            dialog = dialog.set_directory(dir);
        }
        let path = dialog.save_file()?;
        Some(self.remember_export_dir(path))
    }

    /// The folder of `path` is where the next save dialog opens; saved with the settings.
    fn remember_export_dir(&mut self, path: PathBuf) -> PathBuf {
        if let Some(parent) = path.parent() {
            self.settings.export_dir = Some(parent.to_path_buf());
            self.mark_settings_dirty();
        }
        path
    }

    fn drain_runtime_events(&mut self, ctx: &Context) {
        // Drain all pending worker events each frame so the UI can fold multiple
        // device updates into one paint without ever blocking on I/O.
        while let Ok(event) = self.rigol_runtime.receiver().try_recv() {
            match event {
                RigolEvent::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record(rigol::ENTRY.id, LogLevel::Error, message);
                            self.forget_moved_scope_view();
                        }
                        ConnectionState::Connected => {
                            self.record(rigol::ENTRY.id, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record(rigol::ENTRY.id, LogLevel::Info, "Disconnected");
                            self.forget_moved_scope_view();
                            self.screenshot_status = ScreenshotStatus::Idle;
                            self.rigol_waveform_status = WaveformStatus::Idle;
                            self.rigol_waveforms.fill(None);
                            self.rigol_waveform_error = None;
                            self.rigol_waveform_last_fetch = None;
                            self.rigol_waveform_time_cursors = [None, None];
                            self.rigol_waveform_voltage_cursors = [None, None];
                            self.rigol_waveform_cursor_target = None;
                            self.rigol_snapshot = None;
                        }
                        ConnectionState::Connecting => {
                            self.record(rigol::ENTRY.id, LogLevel::Info, "Connecting");
                        }
                    }
                    self.rigol_connection = state;
                }
                RigolEvent::SnapshotUpdated(snapshot) => {
                    // The readback after a sent step replaces it.
                    self.rigol_pending_steps.retain(|pending| !pending.sent);
                    for channel in 1..=4 {
                        if !self.snapshot_channel_enabled(&snapshot, channel)
                            && let Some(index) = rigol_channel_index(channel)
                        {
                            self.rigol_waveforms[index] = None;
                        }
                    }
                    if self.visible_enabled_rigol_waveform_channels().is_empty() {
                        self.rigol_waveform_status = WaveformStatus::Idle;
                        self.rigol_waveform_error = None;
                        self.rigol_waveform_cursor_target = None;
                    }
                    self.rigol_snapshot = Some(*snapshot);
                }
                RigolEvent::WaveformsUpdated(waveforms) => {
                    for waveform in waveforms {
                        if let Some(index) = rigol_channel_index(waveform.channel) {
                            self.rigol_waveforms[index] = Some(waveform);
                        }
                    }
                    self.sync_rigol_waveform_cursors();
                    self.rigol_waveform_status = WaveformStatus::Ready;
                    self.rigol_waveform_error = None;
                    self.rigol_waveform_last_fetch = Some(Instant::now());
                }
                RigolEvent::WaveformError(message) => {
                    self.rigol_waveform_status = WaveformStatus::Error;
                    self.rigol_waveform_error = Some(message.clone());
                    self.record(rigol::ENTRY.id, LogLevel::Error, message);
                }
                RigolEvent::ScreenshotFetched(data) => {
                    self.record(
                        rigol::ENTRY.id,
                        LogLevel::Info,
                        format!("Screenshot fetched ({} bytes)", data.len()),
                    );
                    self.decode_screenshot_png(ctx, data);
                }
                RigolEvent::ScreenshotError(message) => {
                    self.screenshot_status = ScreenshotStatus::Error;
                    self.screenshot_error = Some(message.clone());
                    self.record(rigol::ENTRY.id, LogLevel::Error, message);
                }
                RigolEvent::ConsoleResult {
                    command,
                    response,
                    error,
                } => {
                    self.push_console_entry(command.clone(), response.clone(), error.clone());
                    if let Some(error) = error {
                        self.record(
                            rigol::ENTRY.id,
                            LogLevel::Error,
                            format!("{command}: {error}"),
                        );
                    } else if let Some(response) = response {
                        self.record(
                            rigol::ENTRY.id,
                            LogLevel::Info,
                            format!("{command} -> {response}"),
                        );
                    }
                }
                RigolEvent::FileSaved { kind, path } => {
                    self.record(
                        rigol::ENTRY.id,
                        LogLevel::Info,
                        format!("{kind} saved to {}", path.display()),
                    );
                }
                RigolEvent::Notice(message) => {
                    self.record(rigol::ENTRY.id, LogLevel::Info, message);
                }
            }
        }

        let (instruments, mut shell) = self.split();
        for instrument in instruments {
            instrument.drain(&mut shell, ctx);
        }

        while let Ok(event) = self.fnb58_runtime.receiver().try_recv() {
            match event {
                Fnb58Event::ConnectionStateChanged(state) => {
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record(fnb58::ENTRY.id, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            // Reading times restart at zero for every session.
                            self.fnb58_history.clear();
                            self.record(fnb58::ENTRY.id, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record(fnb58::ENTRY.id, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record(fnb58::ENTRY.id, LogLevel::Info, "Connecting");
                        }
                    }
                    self.fnb58_connection = state;
                }
                Fnb58Event::DevicesUpdated(devices) => {
                    if self.fnb58_devices.is_empty() {
                        for device in &devices {
                            let message = format!("Detected FNB58 (serial {})", device.serial);
                            self.record(fnb58::ENTRY.id, LogLevel::Info, message);
                        }
                    }
                    self.fnb58_devices = devices;
                }
                Fnb58Event::Reading(reading) => {
                    if self.fnb58_history.len() == MAX_FNB58_HISTORY {
                        self.fnb58_history.pop_front();
                    }
                    self.fnb58_history.push_back(reading);
                    self.fnb58_reading = Some(reading);
                }
                Fnb58Event::Recording(status) => {
                    // The recording that just ended stays visible until the next one ends.
                    if status.is_none() && self.fnb58_recording.is_some() {
                        self.fnb58_last_recording = self.fnb58_recording.take();
                    }
                    self.fnb58_recording = status;
                }
                Fnb58Event::Notice(message) => {
                    self.record(fnb58::ENTRY.id, LogLevel::Info, message);
                }
            }
        }
    }

    fn push_console_entry(
        &mut self,
        command: String,
        response: Option<String>,
        error: Option<String>,
    ) {
        if self.rigol_console_history.len() >= MAX_CONSOLE_HISTORY {
            self.rigol_console_history.pop_front();
        }
        self.rigol_console_history.push_back(ConsoleEntry {
            timestamp: timestamp_string(),
            command,
            response,
            error,
        });
    }

    /// Every active instrument writes its values into the settings (a supply its table and its
    /// flat keys): the step of a save before the file is written. The rest stays as it is, the
    /// tables of other devices included.
    fn sync_settings(&mut self) {
        for instrument in &self.instruments {
            instrument.store_settings(&mut self.settings);
        }
    }

    fn persist_settings_if_needed(&mut self) {
        if !self.settings_dirty {
            return;
        }
        if self.is_demo() {
            self.settings_dirty = false;
            return;
        }
        self.sync_settings();
        match save_settings(&self.settings) {
            Ok(()) => self.settings_dirty = false,
            Err(error) => {
                self.settings_dirty = false;
                self.record(
                    "app",
                    LogLevel::Warn,
                    format!("Failed to save settings: {error}"),
                );
            }
        }
    }

    fn handle_auto_refresh(&mut self, ctx: &Context) {
        if !self.screenshot_auto_refresh || !self.rigol_connection.is_connected() {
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

    /// Current value of a stepped setting, including a step that the scope
    /// does not report yet.
    pub(crate) fn rigol_stepped_value(&self, setting: SteppedSetting) -> Option<f64> {
        if let Some(pending) = self
            .rigol_pending_steps
            .iter()
            .find(|pending| pending.setting == setting)
        {
            return Some(pending.value);
        }
        let snapshot = self.rigol_snapshot.as_ref()?;
        match setting {
            SteppedSetting::ChannelScale(channel) => {
                snapshot
                    .channels
                    .iter()
                    .find(|snapshot| snapshot.channel == channel)?
                    .scale_volts
                    .value
            }
            SteppedSetting::ChannelOffset(channel) => {
                snapshot
                    .channels
                    .iter()
                    .find(|snapshot| snapshot.channel == channel)?
                    .offset_volts
                    .value
            }
            SteppedSetting::TimebaseScale => snapshot.timebase.scale_seconds.value,
            SteppedSetting::TimebaseOffset => snapshot.timebase.offset_seconds.value,
            SteppedSetting::TriggerLevel => snapshot.trigger.level_volts.value,
        }
    }

    pub(crate) fn rigol_channel_scale(&self, channel: u8) -> Option<f64> {
        self.rigol_stepped_value(SteppedSetting::ChannelScale(channel))
    }

    /// Channel the edge trigger watches, if it is an analog channel.
    pub(crate) fn rigol_trigger_channel(&self) -> Option<u8> {
        match self.rigol_snapshot.as_ref()?.trigger.source.value {
            Some(TriggerSource::Channel(channel)) => Some(channel),
            _ => None,
        }
    }

    fn rigol_channel_offset(&self, channel: u8) -> Option<f64> {
        self.rigol_snapshot
            .as_ref()?
            .channels
            .iter()
            .find(|snapshot| snapshot.channel == channel)?
            .offset_volts
            .value
    }

    /// Step the V/div of `channel` through the 1-2-5 sequence.
    pub(crate) fn step_rigol_channel_scale(&mut self, channel: u8, steps: i32) {
        let setting = SteppedSetting::ChannelScale(channel);
        let Some(current) = self.rigol_stepped_value(setting) else {
            return;
        };
        let probe = self
            .rigol_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.channels.iter().find(|c| c.channel == channel))
            .and_then(|snapshot| snapshot.probe_ratio.value)
            .filter(|ratio| *ratio > 0.0)
            .unwrap_or(1.0);
        let next = step_scale_125(
            current,
            steps,
            MIN_VOLTS_PER_DIV * probe,
            MAX_VOLTS_PER_DIV * probe,
        );
        self.set_rigol_stepped_value(setting, current, next);
    }

    /// Step the timebase (s/div) through the 1-2-5 sequence.
    pub(crate) fn step_rigol_timebase_scale(&mut self, steps: i32) {
        let setting = SteppedSetting::TimebaseScale;
        let Some(current) = self.rigol_stepped_value(setting) else {
            return;
        };
        let next = step_scale_125(current, steps, MIN_SECONDS_PER_DIV, MAX_SECONDS_PER_DIV);
        self.set_rigol_stepped_value(setting, current, next);
    }

    /// Step the trigger level in tenths of a division of the trigger channel.
    pub(crate) fn step_rigol_trigger_level(&mut self, steps: i32) {
        let setting = SteppedSetting::TriggerLevel;
        let Some(channel) = self.rigol_trigger_channel() else {
            return;
        };
        let (Some(current), Some(volts_per_div)) = (
            self.rigol_stepped_value(setting),
            self.rigol_channel_scale(channel),
        ) else {
            return;
        };
        let offset = self.rigol_channel_offset(channel).unwrap_or(0.0);
        let next = step_trigger_level(current, steps, volts_per_div, offset);
        self.set_rigol_stepped_value(setting, current, next);
    }

    /// Record a stepped value; it is sent once stepping pauses
    /// (see `STEP_SEND_DELAY`).
    fn set_rigol_stepped_value(&mut self, setting: SteppedSetting, current: f64, next: f64) {
        if !self.rigol_connection.is_connected()
            || (next - current).abs() <= current.abs().max(1e-12) * 1e-9
        {
            return;
        }
        let pending = PendingStep {
            setting,
            value: next,
            changed_at: Instant::now(),
            sent: false,
        };
        match self
            .rigol_pending_steps
            .iter_mut()
            .find(|pending| pending.setting == setting)
        {
            Some(existing) => *existing = pending,
            None => self.rigol_pending_steps.push(pending),
        }
    }

    fn send_rigol_step(&mut self, setting: SteppedSetting, value: f64) {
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
        self.rigol_runtime.send(command);
    }

    /// Send stepped values once stepping has paused; forget sent ones that no
    /// readback replaced in time.
    fn handle_pending_rigol_steps(&mut self, ctx: &Context) {
        let mut repaint_in: Option<Duration> = None;
        let mut wake = |after: Duration| {
            repaint_in = Some(repaint_in.map_or(after, |current| current.min(after)));
        };
        let mut to_send = Vec::new();
        self.rigol_pending_steps.retain_mut(|pending| {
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
            self.send_rigol_step(setting, value);
        }
        if let Some(after) = repaint_in {
            ctx.request_repaint_after(after);
        }
    }

    fn handle_waveform_auto_refresh(&mut self, ctx: &Context) {
        let interval = rigol_waveform_poll_interval(self.rigol_waveform_rate_hz());

        if !self
            .selected_entry()
            .is_some_and(|entry| entry.kind.is_scope())
            || !self.rigol_waveform_live
            || !self.rigol_connection.is_connected()
        {
            return;
        }
        if self.rigol_waveform_status == WaveformStatus::Fetching {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if !self.is_rigol_channel_enabled(self.rigol_waveform_channel) {
            if let Some(index) = rigol_channel_index(self.rigol_waveform_channel) {
                self.rigol_waveforms[index] = None;
            }
            self.rigol_waveform_status = WaveformStatus::Idle;
            self.rigol_waveform_error = None;
            ctx.request_repaint_after(interval);
            return;
        }
        let should_refresh = match self.rigol_waveform_last_fetch {
            Some(last) => last.elapsed() >= interval,
            None => true,
        };
        if should_refresh {
            self.refresh_rigol_waveform();
        }
        ctx.request_repaint_after(interval);
    }
}

impl eframe::App for BenchControlApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.drain_runtime_events(ctx);
        self.handle_auto_refresh(ctx);
        self.handle_waveform_auto_refresh(ctx);
        self.handle_pending_rigol_steps(ctx);
        let (instruments, mut shell) = self.split();
        for instrument in instruments {
            instrument.tick(&mut shell, ctx);
        }
        self.rigol_waveform_plot_hovered = false;

        self.sync_min_size(ctx);
        ui::console::show(self, ctx);
        self.persist_settings_if_needed();
        self.step_capture(ctx);
    }
}

/// The name `selected_tab` gets for `tab`: the first of the device's old names,
/// `Logs` for the Logs page; `None` for a device without an old name.
fn legacy_tab(tab: AppTab) -> Option<&'static str> {
    match tab {
        AppTab::Device(id) => devices::find(id)?.legacy?.tabs.first().copied(),
        AppTab::Logs => Some(LOGS_TAB),
    }
}

/// Writes the page `tab` into the settings: its id or `logs` into `tab`, and into `selected_tab`
/// its old name if it has one.
fn remember_tab(settings: &mut AppSettings, tab: AppTab) {
    settings.tab = Some(
        match tab {
            AppTab::Device(id) => id,
            AppTab::Logs => LOGS_ID,
        }
        .to_string(),
    );
    if let Some(name) = legacy_tab(tab) {
        settings.selected_tab = name.to_string();
    }
}

/// The page the settings open: the one `tab` names if it is `logs` or an active device; else the
/// one `selected_tab` names by an old name (`Overview` included), the last page a run knew by
/// such a name, if that device is active or it is `Logs`; else the first active device.
fn tab_from_settings(settings: &AppSettings, active: &[&'static DeviceEntry]) -> AppTab {
    if let Some(stored) = settings.tab.as_deref() {
        if stored == LOGS_ID {
            return AppTab::Logs;
        }
        if let Some(entry) = active.iter().find(|entry| entry.id == stored) {
            return AppTab::Device(entry.id);
        }
    }
    let first = || {
        active
            .first()
            .map_or(AppTab::Logs, |entry| AppTab::Device(entry.id))
    };
    let stored = settings.selected_tab.as_str();
    if stored == LOGS_TAB {
        return AppTab::Logs;
    }
    let named = active.iter().find(|entry| {
        entry
            .legacy
            .is_some_and(|legacy| legacy.tabs.contains(&stored))
    });
    named.map_or_else(first, |entry| AppTab::Device(entry.id))
}

/// The devices of `STARTER`, in its order.
pub(crate) fn starter_devices() -> Vec<&'static DeviceEntry> {
    devices::STARTER
        .iter()
        .filter_map(|id| devices::find(id))
        .collect()
}

/// The devices that get a tab, with the warnings for the Logs page: those of `BCP_DEVICES`
/// (`variable`), else those of the settings' `active_devices`, else the starter list.
fn active_devices(
    variable: Option<&[&'static DeviceEntry]>,
    settings: &AppSettings,
) -> (Vec<&'static DeviceEntry>, Vec<String>) {
    match (variable, &settings.active_devices) {
        (Some(devices), _) => (devices.to_vec(), Vec::new()),
        (None, Some(names)) => active_from_settings(names),
        (None, None) => (starter_devices(), Vec::new()),
    }
}

/// The devices the settings' `active_devices` names, in its order, and the warnings for what it
/// leaves out.
fn active_from_settings(names: &[String]) -> (Vec<&'static DeviceEntry>, Vec<String>) {
    active_from_settings_in(names, devices::devices())
}

/// `active_from_settings` with the devices of `list`. A settings file has no exit code: an
/// unknown or repeated id is left out with one warning, more than `MAX_ACTIVE_DEVICES` keep the
/// first ones with another; nothing left gives the starter list.
fn active_from_settings_in(
    names: &[String],
    list: &'static [DeviceEntry],
) -> (Vec<&'static DeviceEntry>, Vec<String>) {
    const KEY: &str = "active_devices in settings.toml";
    let quoted = |names: &[&str]| -> String {
        let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
        quoted.join(", ")
    };
    let mut active: Vec<&'static DeviceEntry> = Vec::new();
    let (mut unknown, mut twice) = (Vec::new(), Vec::new());
    for name in names.iter().map(String::as_str) {
        match list.iter().find(|entry| entry.id == name) {
            None => unknown.push(name),
            Some(_) if active.iter().any(|entry| entry.id == name) => twice.push(name),
            Some(entry) => active.push(entry),
        }
    }
    let mut warnings = Vec::new();
    let mut left_out = Vec::new();
    if !unknown.is_empty() {
        left_out.push(format!("unknown {}", quoted(&unknown)));
    }
    if !twice.is_empty() {
        left_out.push(format!("named twice {}", quoted(&twice)));
    }
    if !left_out.is_empty() {
        warnings.push(format!("{KEY}: left out {}", left_out.join("; ")));
    }
    if active.len() > MAX_ACTIVE_DEVICES {
        let rest: Vec<&str> = active
            .split_off(MAX_ACTIVE_DEVICES)
            .iter()
            .map(|entry| entry.id)
            .collect();
        warnings.push(format!(
            "{KEY}: at most {MAX_ACTIVE_DEVICES} devices fit the tab bar; left out {}",
            quoted(&rest)
        ));
    }
    if active.is_empty() {
        active = starter_devices();
    }
    (active, warnings)
}

/// A supply's output counts as live only while the supply is connected: a
/// snapshot left over from before a disconnect says nothing about it.
pub(crate) fn output_is_live(connection: &ConnectionState, output_enabled: Option<bool>) -> bool {
    connection.is_connected() && output_enabled == Some(true)
}

/// The instruments "All outputs off" skipped, as `A, B: readings only`: their names in tab
/// order, grouped by the reason each gave, the groups apart by "; ".
fn skipped_text(skipped: &[(&str, &str)]) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for &(name, reason) in skipped {
        match groups.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, names)) => names.push(name),
            None => groups.push((reason, vec![name])),
        }
    }
    let texts: Vec<String> = groups
        .iter()
        .map(|(reason, names)| format!("{}: {reason}", names.join(", ")))
        .collect();
    texts.join("; ")
}

fn timestamp_string() -> String {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .format(&format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_else(|_| "time".to_string())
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

fn rigol_channel_index(channel: u8) -> Option<usize> {
    channel
        .checked_sub(1)
        .map(usize::from)
        .filter(|index| *index < 4)
}

fn sanitize_rigol_waveform_rate_hz(rate_hz: u8) -> u8 {
    match rate_hz {
        2 | 4 | 8 | 12 | 20 => rate_hz,
        _ => 4,
    }
}

fn rigol_waveform_poll_interval(rate_hz: u8) -> Duration {
    Duration::from_secs_f64(1.0 / sanitize_rigol_waveform_rate_hz(rate_hz) as f64)
}

/// Picks default cursor positions well inside the current waveform bounds.
///
/// The defaults intentionally avoid the exact plot edges so the initial deltas
/// are immediately useful when the user enables cursor mode.
fn default_rigol_waveform_cursor_values(
    waveform: Option<&RigolWaveform>,
) -> Option<([f64; 2], [f64; 2])> {
    let waveform = waveform?;
    let (time_start, time_end) = waveform.time_range()?;
    let (voltage_min, voltage_max) = waveform.voltage_range()?;

    let time_span = time_end - time_start;
    let voltage_span = voltage_max - voltage_min;

    Some((
        [time_start + time_span * 0.30, time_start + time_span * 0.70],
        [
            voltage_min + voltage_span * 0.35,
            voltage_min + voltage_span * 0.65,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::default_rigol_waveform_cursor_values;
    use crate::devices::rigol::model::RigolWaveform;

    #[test]
    fn only_a_connected_supply_with_output_on_counts_as_live() {
        use super::output_is_live;
        use crate::core::types::ConnectionState;
        assert!(output_is_live(&ConnectionState::Connected, Some(true)));
        assert!(!output_is_live(&ConnectionState::Connected, Some(false)));
        assert!(!output_is_live(&ConnectionState::Connected, None));
        assert!(!output_is_live(&ConnectionState::Disconnected, Some(true)));
        assert!(!output_is_live(&ConnectionState::Connecting, Some(true)));
        assert!(!output_is_live(
            &ConnectionState::Error("x".into()),
            Some(true)
        ));
    }

    #[test]
    fn demo_mode_runs_no_instrument_workers() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crossbeam_channel::TryRecvError;

        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Mixed),
            ..Default::default()
        };
        let app = BenchControlApp::new(&cc, dev);

        // A worker holds the sending end of its event channel for as long as
        // it lives. A closed channel means there is no worker that a Connect,
        // a Scan or any other control could reach.
        let closed = Some(TryRecvError::Disconnected);
        assert_eq!(app.rigol_runtime.receiver().try_recv().err(), closed);
        assert_eq!(app.fnb58_runtime.receiver().try_recv().err(), closed);
        assert_eq!(app.instruments.len(), 2);
        for instrument in &app.instruments {
            let id = instrument.entry().id;
            let supply = app
                .supply(id)
                .unwrap_or_else(|| panic!("{id} is no supply"));
            assert_eq!(supply.handle.receiver().try_recv().err(), closed, "{id}");
        }
    }

    #[test]
    fn the_app_holds_one_supply_instrument_per_active_supply_in_tab_order() {
        use super::supply::SupplyInstrument;
        use crate::ui::console::testing::{Bench, HM, IPS};

        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let ids: Vec<&str> = bench
            .app
            .instruments
            .iter()
            .map(|instrument| instrument.entry().id)
            .collect();
        assert_eq!(ids, [HM, IPS]);
        for id in ids {
            assert_eq!(bench.app.supply(id).map(|supply| supply.entry.id), Some(id));
            let found = bench.app.instrument::<SupplyInstrument>(id);
            assert_eq!(found.map(|supply| supply.entry.id), Some(id));
            assert_eq!(
                bench.app.supply_mut(id).map(|supply| supply.entry.id),
                Some(id)
            );
        }
        for id in ["rigol-dho924s", "fnirsi-fnb58", "nope"] {
            assert!(bench.app.supply(id).is_none(), "{id}");
            assert!(bench.app.supply_mut(id).is_none(), "{id}");
        }
    }

    #[test]
    fn all_outputs_off_switches_every_live_supply_and_logs_once() {
        use crate::ui::console::testing::{Bench, REAL_SUPPLIES};

        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        for id in REAL_SUPPLIES {
            let supply = bench.app.supply(id).unwrap();
            assert!(
                supply.live() && supply.data.as_ref().unwrap().output_on,
                "{id}"
            );
        }
        assert!(bench.app.any_output_live());
        let logged = bench.app.logs.entries().len();
        bench.app.all_outputs_off();
        for id in REAL_SUPPLIES {
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");
        }
        let lines: Vec<(&str, &str)> = bench
            .app
            .logs
            .entries()
            .iter()
            .skip(logged)
            .map(|entry| (entry.source.as_str(), entry.message.as_str()))
            .collect();
        assert_eq!(lines, [("app", "All outputs off")]);
    }

    #[test]
    fn all_outputs_off_leaves_a_supply_that_is_off_or_not_connected() {
        use crate::core::types::ConnectionState;
        use crate::ui::console::testing::{Bench, Driver, HM, IPS, REAL_SUPPLIES};

        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        bench.report_output(HM, false);
        bench.deliver_connection(IPS, ConnectionState::Disconnected);
        bench.frame();
        // The IPS3608 still has the data of before, with the output on.
        let ips = bench.app.supply(IPS).unwrap();
        assert!(ips.data.as_ref().unwrap().output_on && !ips.connection.is_connected());
        assert!(!bench.app.any_output_live());

        let logged = bench.app.logs.entries().len();
        bench.app.all_outputs_off();
        for id in REAL_SUPPLIES {
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
        assert_eq!(bench.app.logs.entries().len(), logged);
    }

    /// The log lines of `bench` from the `logged`-th on: source and message.
    fn lines_since(bench: &crate::ui::console::testing::Bench, logged: usize) -> Vec<(&str, &str)> {
        let entries = bench.app.logs.entries().iter().skip(logged);
        entries
            .map(|entry| (entry.source.as_str(), entry.message.as_str()))
            .collect()
    }

    #[test]
    fn all_outputs_off_skips_a_locked_supply_and_names_it() {
        use crate::ui::console::testing::{Bench, Driver, REAL_SUPPLIES, TEST_PROFILE};

        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        for supply in REAL_SUPPLIES.into_iter().chain([id]) {
            let inst = bench.inst(supply);
            assert!(
                inst.live() && inst.data.as_ref().unwrap().output_on,
                "{supply}"
            );
        }
        assert!(bench.app.any_output_live());
        let logged = bench.app.logs.entries().len();
        bench.app.all_outputs_off();
        for supply in REAL_SUPPLIES {
            assert_eq!(bench.sent_to(supply), ["SetOutput(false)"], "{supply}");
        }
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
        let line = "All outputs off; skipped PS3005: readings only";
        assert_eq!(lines_since(&bench, logged), [("app", line)]);
        // The status bar shows it right after the click.
        bench.frame();
        let painted = bench.painted_texts();
        assert!(painted.iter().any(|text| text == line), "{painted:?}");
    }

    #[test]
    fn all_outputs_off_with_only_locked_supplies_switches_nothing_and_says_so() {
        use crate::ui::console::testing::{Bench, Driver, REAL_SUPPLIES, TEST_PROFILE};

        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        for supply in REAL_SUPPLIES {
            bench.report_output(supply, false);
        }
        // The locked supply's output keeps the button enabled.
        assert!(bench.app.any_output_live());
        let logged = bench.app.logs.entries().len();
        bench.app.all_outputs_off();
        for supply in REAL_SUPPLIES.into_iter().chain([id]) {
            assert_eq!(bench.sent_to(supply), Vec::<String>::new(), "{supply}");
        }
        let line = "All outputs off switched nothing; skipped PS3005: readings only";
        assert_eq!(lines_since(&bench, logged), [("app", line)]);
        bench.frame();
        let painted = bench.painted_texts();
        assert!(painted.iter().any(|text| text == line), "{painted:?}");
    }

    #[test]
    fn the_button_names_whom_it_would_skip() {
        use crate::ui::console::testing::{Bench, TEST_PROFILE};

        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert_eq!(bench.app.outputs_off_skips(), ["PS3005"]);
        // With its output off it would not act on it: it skips nobody.
        bench.report_output(id, false);
        assert_eq!(bench.app.outputs_off_skips(), Vec::<&str>::new());
        bench.report_output(id, true);
        assert_eq!(bench.app.outputs_off_skips(), ["PS3005"]);
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert_eq!(bench.app.outputs_off_skips(), Vec::<&str>::new());
        // The supplies of the list are never skipped.
        let bench = Bench::scope([1440.0, 900.0], &[]);
        assert!(bench.app.any_output_live());
        assert_eq!(bench.app.outputs_off_skips(), Vec::<&str>::new());
    }

    #[test]
    fn the_settings_sync_writes_every_active_supply_and_nothing_else() {
        use crate::ui::console::testing::{Bench, HM, IPS};

        // The step of a save before the file is written, here in demo mode, which saves nothing.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let app = &mut bench.app;
        let unknown: toml::Table = "port = \"/dev/cu.x\"\nunit = 3\n".parse().unwrap();
        app.settings.devices.insert("some-psu".to_string(), unknown);
        let before = app.settings.clone();

        // Every active supply writes its table and its flat keys: the values of its demo.
        app.sync_settings();
        let mut expected = before.clone();
        let table = |port: &str, numbers: &str| -> toml::Table {
            format!("port = \"{port}\"\n{numbers}").parse().unwrap()
        };
        let hm = table(
            "/dev/cu.usbserial-1420",
            "baud = 9600\nslave = 1\ntimeout_ms = 400\n",
        );
        expected.devices.insert(HM.to_string(), hm);
        let ips = table("/dev/cu.usbmodem14201", "timeout_ms = 1000\n");
        expected.devices.insert(IPS.to_string(), ips);
        expected.hanmatek_port = "/dev/cu.usbserial-1420".to_string();
        expected.fnirsi_port = "/dev/cu.usbmodem14201".to_string();
        assert_eq!(app.settings, expected);

        // A change of one supply's values reaches its table and flat keys, nothing else.
        let hm = app.supply_mut(HM).unwrap();
        hm.values.port = "/dev/cu.usbserial-77".to_string();
        hm.values.numbers.insert("timeout_ms", 650);
        let before = app.settings.clone();
        app.sync_settings();
        let mut expected = before;
        expected.hanmatek_port = "/dev/cu.usbserial-77".to_string();
        expected.hanmatek_timeout_ms = 650;
        let hm = expected.devices.get_mut(HM).unwrap();
        let port = toml::Value::String("/dev/cu.usbserial-77".to_string());
        hm.insert("port".to_string(), port);
        hm.insert("timeout_ms".to_string(), toml::Value::Integer(650));
        assert_eq!(app.settings, expected);
    }

    #[test]
    fn a_stored_tab_of_today_opens_its_page() {
        use super::tab_from_settings;
        use crate::core::settings::AppSettings;
        use crate::core::types::AppTab;
        use crate::devices::{STARTER, find};

        let active: Vec<_> = STARTER.iter().filter_map(|id| find(id)).collect();
        let scope = AppTab::Device("rigol-dho924s");
        for (stored, tab) in [
            ("Rigol", scope),
            ("Overview", scope),
            ("Hanmatek", AppTab::Device("hanmatek-hm310t")),
            ("Fnirsi", AppTab::Device("fnirsi-ips3608")),
            ("Fnb58", AppTab::Device("fnirsi-fnb58")),
            ("Logs", AppTab::Logs),
            // Unknown values: the first active device.
            ("Settings", scope),
            ("fnirsi", scope),
            ("fnirsi-ips3608", scope),
            ("", scope),
        ] {
            let settings = AppSettings {
                selected_tab: stored.to_string(),
                ..AppSettings::default()
            };
            assert_eq!(tab_from_settings(&settings, &active), tab, "{stored:?}");
        }

        // The first active device, whichever it is.
        let settings = AppSettings {
            selected_tab: "Settings".to_string(),
            ..AppSettings::default()
        };
        let active = [
            find("hanmatek-hm310t").unwrap(),
            find("rigol-dho924s").unwrap(),
        ];
        assert_eq!(
            tab_from_settings(&settings, &active),
            AppTab::Device("hanmatek-hm310t")
        );
    }

    #[test]
    fn the_new_build_writes_only_old_names_into_selected_tab() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::core::types::AppTab;

        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            tab: Some(AppTab::Logs),
            ..Default::default()
        };
        let mut app = BenchControlApp::new(&cc, dev);
        assert_eq!(
            (app.selected, app.settings.selected_tab.as_str()),
            (AppTab::Logs, "Logs")
        );
        for (tab, name) in [
            (AppTab::Device("rigol-dho924s"), "Rigol"),
            (AppTab::Device("hanmatek-hm310t"), "Hanmatek"),
            (AppTab::Device("fnirsi-ips3608"), "Fnirsi"),
            (AppTab::Device("fnirsi-fnb58"), "Fnb58"),
            (AppTab::Logs, "Logs"),
        ] {
            app.settings_dirty = false;
            app.select(tab);
            assert_eq!(
                (app.selected, app.settings.selected_tab.as_str()),
                (tab, name)
            );
            assert!(app.settings_dirty, "{tab:?}");
            app.settings_dirty = false;
            app.select(tab);
            assert!(!app.settings_dirty, "{tab:?} again");
        }
    }

    /// The ids of `entries`.
    fn ids(entries: &[&'static crate::devices::DeviceEntry]) -> Vec<&'static str> {
        entries.iter().map(|entry| entry.id).collect()
    }

    /// The options of `BCP_DEMO=1` and `BCP_DEVICES=devices`, through the parser.
    fn demo_with(devices: &str) -> super::DevOptions {
        let get = |key: &str| match key {
            "BCP_DEMO" => Some("1".to_string()),
            "BCP_DEVICES" => Some(devices.to_string()),
            _ => None,
        };
        super::DevOptions::parse(get).unwrap()
    }

    #[test]
    fn the_active_devices_come_from_the_variable_then_the_settings_then_the_starter_list() {
        use super::{BenchControlApp, active_devices};
        use crate::core::settings::AppSettings;
        use crate::core::types::AppTab;
        use crate::devices::{STARTER, find};

        let variable = vec![
            find("fnirsi-ips3608").unwrap(),
            find("rigol-dho924s").unwrap(),
        ];
        let stored = AppSettings {
            active_devices: Some(vec![
                "fnirsi-fnb58".to_string(),
                "hanmatek-hm310t".to_string(),
            ]),
            ..AppSettings::default()
        };
        let (active, warnings) = active_devices(Some(variable.as_slice()), &stored);
        assert_eq!(ids(&active), ["fnirsi-ips3608", "rigol-dho924s"]);
        assert!(warnings.is_empty());
        let (active, warnings) = active_devices(None, &stored);
        assert_eq!(ids(&active), ["fnirsi-fnb58", "hanmatek-hm310t"]);
        assert!(warnings.is_empty());
        let (active, warnings) = active_devices(None, &AppSettings::default());
        assert_eq!(ids(&active), STARTER);
        assert!(warnings.is_empty());

        // The app: a tab per device in that order, an instrument per supply, the first page.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = demo_with("fnirsi-ips3608,fnirsi-fnb58,hanmatek-hm310t");
        let app = BenchControlApp::new(&cc, dev);
        let expected = ["fnirsi-ips3608", "fnirsi-fnb58", "hanmatek-hm310t"];
        assert_eq!(ids(&app.active), expected);
        let instruments: Vec<&str> = app
            .instruments
            .iter()
            .map(|instrument| instrument.entry().id)
            .collect();
        assert_eq!(instruments, ["fnirsi-ips3608", "hanmatek-hm310t"]);
        assert_eq!(app.selected, AppTab::Device("fnirsi-ips3608"));
    }

    #[test]
    fn unknown_or_repeated_ids_in_the_settings_are_dropped_with_a_warning() {
        use super::{active_from_settings, active_from_settings_in};
        use crate::devices::STARTER;
        use crate::ui::console::testing::SIX_DEVICES;

        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
        let stored = names(&[
            "fnirsi-fnb58",
            "nope",
            "fnirsi-fnb58",
            "rigol-dho924s",
            "all",
            "rigol-dho924s",
        ]);
        let (active, warnings) = active_from_settings(&stored);
        assert_eq!(ids(&active), ["fnirsi-fnb58", "rigol-dho924s"]);
        assert_eq!(
            warnings,
            [
                "active_devices in settings.toml: left out unknown \"nope\", \"all\"; \
                 named twice \"fnirsi-fnb58\", \"rigol-dho924s\""
            ]
        );
        let (active, warnings) = active_from_settings(&names(&["rigol-dho924s", "rigol-dho924s"]));
        assert_eq!(ids(&active), ["rigol-dho924s"]);
        assert_eq!(
            warnings,
            ["active_devices in settings.toml: left out named twice \"rigol-dho924s\""]
        );

        // An empty result gives the starter list.
        let (active, warnings) = active_from_settings(&names(&["nope"]));
        assert_eq!(ids(&active), STARTER);
        assert_eq!(
            warnings,
            ["active_devices in settings.toml: left out unknown \"nope\""]
        );
        let (active, warnings) = active_from_settings(&[]);
        assert_eq!(ids(&active), STARTER);
        assert!(warnings.is_empty());

        // More than five keep the first five; the list has fewer, six made-up ones stand in.
        let six: Vec<String> = SIX_DEVICES
            .iter()
            .map(|entry| entry.id.to_string())
            .collect();
        let (active, warnings) = active_from_settings_in(&six, &SIX_DEVICES);
        assert_eq!(
            ids(&active),
            &[
                "made-up-1",
                "made-up-2",
                "made-up-3",
                "made-up-4",
                "made-up-5"
            ]
        );
        assert_eq!(
            warnings,
            [
                "active_devices in settings.toml: at most 5 devices fit the tab bar; left out \"made-up-6\""
            ]
        );
    }

    #[test]
    fn a_mistyped_active_devices_or_device_table_costs_only_itself() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::core::logging::LogLevel;
        use crate::core::settings::{load_settings_from_path, serialize_settings};
        use crate::devices::STARTER;
        use crate::ui::console::testing::TempDir;

        const FILE: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
selected_tab = "Hanmatek"
active_devices = "fnirsi-ips3608"
devices.fnirsi-ips3608 = 5

[devices.hanmatek-hm310t]
port = "/dev/cu.usbserial-88"
"#;
        // A file of its own, neither the settings of a test build nor the owner's.
        let dir = TempDir::new("mistyped-settings");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, FILE).unwrap();
        // The app as a start outside demo mode builds it from the file, but in demo mode: no
        // worker.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            ..Default::default()
        };
        let loaded = load_settings_from_path(&path);
        let mut app = BenchControlApp::with_settings(&cc, dev, loaded, Vec::new());

        let lines: Vec<(&str, LogLevel, &str)> = app
            .logs
            .entries()
            .iter()
            .map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()))
            .collect();
        assert_eq!(
            lines[..2],
            [
                (
                    "app",
                    LogLevel::Warn,
                    "active_devices in settings.toml: left out, not a list of device ids"
                ),
                (
                    "app",
                    LogLevel::Warn,
                    "devices.fnirsi-ips3608 in settings.toml: left out, not a table"
                ),
            ],
            "{lines:?}"
        );
        let defaults = |(_, _, message): &(&str, LogLevel, &str)| {
            message.starts_with("Using default settings")
        };
        assert!(!lines.iter().any(defaults), "{lines:?}");
        // The rest of the file loaded (the demo data set the scope's host); without
        // `active_devices` the starter list has the tabs.
        assert_eq!(app.settings.rigol_timeout_ms, 2800);
        assert_eq!(app.settings.hanmatek_slave, 7);
        let hm = &app.settings.devices["hanmatek-hm310t"];
        assert_eq!(hm["port"].as_str(), Some("/dev/cu.usbserial-88"));
        assert_eq!(app.settings.active_devices, None);
        assert_eq!(ids(&app.active), STARTER);

        // A save writes no `active_devices`, and the active IPS3608 its own table in place of
        // the `5`.
        app.sync_settings();
        let written: toml::Table = serialize_settings(&app.settings).unwrap().parse().unwrap();
        assert!(!written.contains_key("active_devices"), "{written}");
        let ips = written["devices"]["fnirsi-ips3608"].as_table().unwrap();
        assert!(
            ips.contains_key("port") && ips.contains_key("timeout_ms"),
            "{ips}"
        );
    }

    #[test]
    fn an_inactive_scope_and_meter_have_no_tab_no_demo_data_and_idle_handles() {
        use super::BenchControlApp;
        use crate::core::types::AppTab;
        use crate::devices::devices;
        use crate::ui::console::tab_bar::TAB_BAR_HEIGHT;
        use crate::ui::console::testing::{Bench, HM};
        use crossbeam_channel::TryRecvError;

        // As `BCP_DEMO=1 BCP_DEVICES=hanmatek-hm310t` starts it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let app = BenchControlApp::new(&cc, demo_with(HM));
        assert_eq!(ids(&app.active), [HM]);
        assert_eq!(app.selected, AppTab::Device(HM));
        assert!(app.rigol_runtime.is_idle());
        let closed = Some(TryRecvError::Disconnected);
        assert_eq!(app.fnb58_runtime.receiver().try_recv().err(), closed);
        assert!(app.rigol_snapshot.is_none() && app.fnb58_reading.is_none());
        assert!(app.rigol_waveforms.iter().all(Option::is_none));
        assert!(app.fnb58_devices.is_empty() && app.fnb58_history.is_empty());
        assert!(app.fnb58_recording.is_none());
        let sources: Vec<&str> = app
            .logs
            .entries()
            .iter()
            .map(|entry| entry.source.as_str())
            .collect();
        assert_eq!(sources, ["app", HM], "no line of the scope or the meter");

        // One tab, the HM310T's.
        let bench = Bench::with_devices(&[HM], AppTab::Device(HM), [1440.0, 900.0], &[]);
        let names: Vec<&str> = devices().iter().map(|entry| entry.name).collect();
        let tabs: Vec<String> = bench
            .painted_rects()
            .into_iter()
            .filter(|(text, rect)| rect.max.y <= TAB_BAR_HEIGHT && names.contains(&text.as_str()))
            .map(|(text, _)| text)
            .collect();
        assert_eq!(tabs, ["HM310T"]);
        assert!(bench.app.rigol_runtime.is_idle());
    }

    #[test]
    fn an_inactive_supply_is_not_part_of_all_outputs_off() {
        use crate::core::types::AppTab;
        use crate::ui::console::testing::{Bench, HM, IPS};

        let ids = ["rigol-dho924s", IPS, "fnirsi-fnb58"];
        let mut bench = Bench::with_devices(&ids, AppTab::Device(IPS), [1440.0, 900.0], &[]);
        assert!(bench.app.supply(HM).is_none());
        assert!(bench.app.any_output_live());
        let logged = bench.app.logs.entries().len();
        bench.app.all_outputs_off();
        assert_eq!(bench.sent_to(IPS), ["SetOutput(false)"]);
        assert_eq!(bench.sent_to(HM), Vec::<String>::new());
        let lines: Vec<(&str, &str)> = bench
            .app
            .logs
            .entries()
            .iter()
            .skip(logged)
            .map(|entry| (entry.source.as_str(), entry.message.as_str()))
            .collect();
        assert_eq!(lines, [("app", "All outputs off")]);

        // With the IPS3608's output off nothing is live: the HM310T counts for nothing.
        bench.report_output(IPS, false);
        assert!(!bench.app.any_output_live());
    }

    /// What every supply was sent since the last call, as `sent_to` writes it, each with its
    /// supply's id: the supplies of `supply_ids()` and an active one outside them.
    fn sent_to_all(bench: &mut crate::ui::console::testing::Bench) -> Vec<(&'static str, String)> {
        use crate::ui::console::testing::supply_ids;
        let mut ids = supply_ids();
        for instrument in &bench.app.instruments {
            let id = instrument.entry().id;
            if !ids.contains(&id) && bench.app.supply(id).is_some() {
                ids.push(id);
            }
        }
        let mut sent = Vec::new();
        for id in ids {
            sent.extend(bench.sent_to(id).into_iter().map(|text| (id, text)));
        }
        sent
    }

    /// `sent_to_all`; panics, with `what`, if one of them is an output write.
    fn sent_without_output(
        bench: &mut crate::ui::console::testing::Bench,
        what: &str,
    ) -> Vec<(&'static str, String)> {
        let sent = sent_to_all(bench);
        let writes: Vec<_> = sent
            .iter()
            .filter(|(_, text)| text.starts_with("SetOutput("))
            .collect();
        assert!(writes.is_empty(), "{what}: {writes:?}");
        sent
    }

    /// The rect of the text `text` painted in the tab bar, the only one there.
    fn in_the_tab_bar(
        bench: &crate::ui::console::testing::Bench,
        text: impl Fn(&str) -> bool,
    ) -> eframe::egui::Rect {
        use crate::ui::console::tab_bar::TAB_BAR_HEIGHT;
        let painted = bench.painted_rects().into_iter();
        let found: Vec<_> = painted
            .filter(|(painted, rect)| rect.max.y <= TAB_BAR_HEIGHT && text(painted))
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].1
    }

    #[test]
    fn only_the_switch_and_all_outputs_off_send_an_output_write() {
        use super::capture::{DemoState, DemoVariant};
        use super::{demo, starter_devices};
        use crate::app::supply::Control;
        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::Status;
        use crate::kinds::supply::worker::SupplyEvent;
        use crate::kinds::supply::{SupplyAction, SupplyField};
        use crate::ui::console::testing::{Bench, Driver, bench_device, supply_ids};

        let size = [1440.0, 900.0];
        // The bench of the supply `id` with its control as the app made it: the starter devices
        // and a supply of the list or a test profile (`with_devices`), which an experimental one
        // starts locked in.
        let open = |id: &'static str| -> Bench {
            let mut ids: Vec<&str> = starter_devices().iter().map(|entry| entry.id).collect();
            if !ids.contains(&id) {
                ids.push(id);
            }
            Bench::with_devices(&ids, AppTab::Device(id), size, &[])
        };
        // `bench` after the user unlocked the supply `id`, if `unlock`; a free one stays free.
        let unlocked = |mut bench: Bench, id: &str, unlock: bool| -> Bench {
            if unlock {
                bench.with_supply(id, |inst, shell| inst.unlock(shell));
            }
            bench
        };
        // `bench` with the output of the supply `id` on, as its worker would report it: a profile's
        // demo may have it off.
        let output_on = |mut bench: Bench, id: &str| -> Bench {
            bench.report_output(id, true);
            bench
        };
        for id in supply_ids() {
            let made = open(id).inst(id).control;
            // An experimental supply starts locked, the bare test profile among them.
            let experimental =
                bench_device(id).is_some_and(|entry| entry.status == Status::Experimental);
            assert_eq!(made == Control::Locked, experimental, "{id}");

            // Every demo variant and state, put in after the bench's probes, so that whatever
            // they sent would show.
            for variant in [DemoVariant::Connected, DemoVariant::Mixed] {
                let mut bench = open(id);
                demo::apply(&mut bench.app, variant);
                bench.frames(2);
                sent_without_output(&mut bench, &format!("{id}: {variant:?}"));
            }
            for (token, state) in DemoState::ALL {
                let mut bench = open(id);
                demo::apply_states(&mut bench.app, &[state]);
                bench.frames(2);
                sent_without_output(&mut bench, &format!("{id}: {token}"));
            }

            for unlock in [false, true] {
                let as_made = if unlock { "unlocked" } else { "as made" };
                // Every event its worker sends, every connection state among them, drained by
                // the app's frames as a real worker's are, so that a write sent in reaction to
                // one would show.
                let mut bench = unlocked(open(id), id, unlock);
                let control = bench.inst(id).control;
                let data = bench.inst(id).data.clone().unwrap();
                bench.inst_mut(id).values.port.clear();
                let states = [
                    ConnectionState::Connected,
                    ConnectionState::Disconnected,
                    ConnectionState::Error("Device stopped answering".to_string()),
                    ConnectionState::Connecting,
                    ConnectionState::Connected,
                ];
                let mut events: Vec<SupplyEvent> = states
                    .into_iter()
                    .map(SupplyEvent::ConnectionStateChanged)
                    .collect();
                events.extend([
                    SupplyEvent::DataUpdated(Box::new(data)),
                    SupplyEvent::PortsUpdated {
                        ports: vec!["/dev/cu.usbmodem7".to_string()],
                        detected: Some("/dev/cu.usbmodem7".to_string()),
                    },
                    SupplyEvent::Notice("Output set ON".to_string()),
                ]);
                for event in events {
                    // An event or a state this test does not know fails to compile here.
                    let kind = match &event {
                        SupplyEvent::ConnectionStateChanged(state) => match state {
                            ConnectionState::Connected => "Connected",
                            ConnectionState::Disconnected => "Disconnected",
                            ConnectionState::Error(_) => "Error",
                            ConnectionState::Connecting => "Connecting",
                        },
                        SupplyEvent::DataUpdated(_) => "DataUpdated",
                        SupplyEvent::PortsUpdated { .. } => "PortsUpdated",
                        SupplyEvent::Notice(_) => "Notice",
                    };
                    bench.deliver(id, event);
                    bench.frames(2);
                    sent_without_output(&mut bench, &format!("{id} {as_made}: {kind}"));
                }
                assert!(bench.inst(id).live(), "{id} {as_made}");
                assert_eq!(bench.inst(id).control, control, "{id} {as_made}");

                // Every action but `Output` through the instrument, with the output on.
                let mut bench = output_on(unlocked(open(id), id, unlock), id);
                let inst = bench.inst(id);
                let (slots, data) = (inst.info().slots as u8, inst.data.clone().unwrap());
                let mut actions = vec![
                    SupplyAction::ScanPorts,
                    SupplyAction::Connect,
                    SupplyAction::Disconnect,
                    SupplyAction::Refresh,
                    SupplyAction::Buzzer(true),
                    SupplyAction::Buzzer(false),
                ];
                for field in SupplyField::ALL {
                    actions.push(SupplyAction::Set(field, data.value(field)));
                }
                for slot in 0..slots {
                    actions.extend([SupplyAction::Recall(slot), SupplyAction::Store(slot)]);
                }
                let mut acted = Vec::new();
                for action in actions {
                    // An action this test does not know fails to compile here.
                    match action {
                        SupplyAction::ScanPorts
                        | SupplyAction::Connect
                        | SupplyAction::Disconnect
                        | SupplyAction::Refresh
                        | SupplyAction::Output(_)
                        | SupplyAction::Set(..)
                        | SupplyAction::Recall(_)
                        | SupplyAction::Store(_)
                        | SupplyAction::Buzzer(_) => {}
                    }
                    bench.with_supply(id, |inst, shell| inst.act(shell, action));
                    bench.frames(2);
                    let what = format!("{id} {as_made}: {action:?}");
                    acted.extend(sent_without_output(&mut bench, &what));
                }
                let reached = |sent: &[(&str, String)]| sent.iter().any(|(to, _)| *to == id);
                assert!(reached(&acted), "{id} {as_made}: the actions sent nothing");

                // Clicks: every tile (armed, then recalled) and its store, Refresh, Disconnect in
                // the header and in the column, then Connect there and in the tab. Locked, also
                // the switch, the buzzer and Unlock, once (it only arms).
                let mut bench = output_on(unlocked(open(id), id, unlock), id);
                let locked = bench.inst(id).control == Control::Locked;
                for n in 1..=slots {
                    let tile = format!("supply.memory.{n}");
                    bench.click(&tile);
                    bench.wait(0.6);
                    bench.click(&tile);
                    bench.wait(0.6);
                    bench.click(&format!("{tile}.store"));
                    bench.wait(0.6);
                }
                let sent = sent_without_output(&mut bench, &format!("{id} {as_made}: the tiles"));
                assert_eq!(
                    reached(&sent),
                    slots > 0 && !locked,
                    "{id} {as_made}: the tiles"
                );
                if locked {
                    let mut names = vec!["supply.output"];
                    if bench.shown("supply.buzzer") {
                        names.push("supply.buzzer");
                    }
                    for name in names {
                        bench.click(name);
                        bench.wait(0.6);
                        bench.click(name);
                        bench.wait(0.6);
                    }
                    bench.click("supply.unlock");
                    let what = format!("{id} {as_made}: the switch, the buzzer and Unlock");
                    let sent = sent_without_output(&mut bench, &what);
                    assert_eq!(sent, Vec::<(&str, String)>::new(), "{what}");
                    assert_eq!(bench.inst(id).control, Control::Locked, "{what}");
                }
                for name in ["supply.refresh", "supply.connect", "supply.side.connect"] {
                    bench.click(name);
                    let what = format!("{id} {as_made}: {name}");
                    let sent = sent_without_output(&mut bench, &what);
                    assert!(reached(&sent), "{what} sent nothing");
                }
                bench.deliver_connection(id, ConnectionState::Disconnected);
                bench.frames(2);
                for name in ["supply.connect", "supply.side.connect"] {
                    bench.click(name);
                    let what = format!("{id} {as_made}: {name} off");
                    let sent = sent_without_output(&mut bench, &what);
                    assert!(reached(&sent), "{what} sent nothing");
                }
                // The tab bar acts on the devices of the list; the test profiles are none.
                let connect = in_the_tab_bar(&bench, |text| text == "Connect");
                bench.click_at(connect.center());
                let what = format!("{id} {as_made}: the tab's Connect");
                let sent = sent_without_output(&mut bench, &what);
                let listed = crate::devices::find(id).is_some();
                assert_eq!(reached(&sent), listed, "{what}");

                // The switch: one write, to this supply, unless it is locked.
                let mut bench = output_on(unlocked(open(id), id, unlock), id);
                bench.click("supply.output");
                let expected = if locked {
                    Vec::new()
                } else {
                    vec![(id, "SetOutput(false)".to_string())]
                };
                assert_eq!(sent_to_all(&mut bench), expected, "{id} {as_made}");

                // "All outputs off": one write to each supply whose output is live and that is
                // not locked.
                let mut bench = output_on(unlocked(open(id), id, unlock), id);
                let mut live: Vec<(&str, String)> = bench
                    .app
                    .instruments
                    .iter()
                    .filter(|instrument| instrument.output_live() && !instrument.readings_only())
                    .map(|instrument| (instrument.entry().id, "SetOutput(false)".to_string()))
                    .collect();
                let switched = live.iter().any(|(to, _)| *to == id);
                assert_eq!(switched, !locked, "{id} {as_made}");
                let own = bench.app.instruments.iter();
                let mut own = own.filter(|instrument| instrument.entry().id == id);
                assert!(own.all(|own| own.output_live()), "{id} {as_made}: not live");
                let all_off = in_the_tab_bar(&bench, |text| text.ends_with("All outputs off"));
                bench.click_at(all_off.center());
                let mut sent = sent_to_all(&mut bench);
                live.sort();
                sent.sort();
                assert_eq!(sent, live, "{id} {as_made}: All outputs off");
            }
        }
    }

    #[test]
    fn a_locked_supply_disables_every_control_that_writes() {
        use super::capture::DemoState;
        use crate::app::supply::Control;
        use crate::kinds::supply::SupplyField;
        use crate::ui::console::testing::{Bench, Driver, REAL_SUPPLIES, TEST_PROFILE, TEST_PSU};
        use eframe::egui::{Key, Pos2};

        const LOCKED: &str = "Readings only: unlock control in the Connection section";
        let size = [1440.0, 900.0];
        // The experimental test profile as the app makes it, and the free made-up supply with
        // every part, locked by the demo state; both with values stepped and not sent, the
        // voltage the field Enter acts on.
        type Open = fn([f32; 2]) -> Bench;
        let cases: [(&str, Open); 2] = [
            (TEST_PROFILE.id, |size| {
                Bench::with_extra(&TEST_PROFILE, size, &[DemoState::SupplyPending])
            }),
            (TEST_PSU.id, |size| {
                let states = [DemoState::SupplyLocked, DemoState::SupplyPending];
                Bench::with_extra(&TEST_PSU, size, &states)
            }),
        ];
        for (id, open) in cases {
            let mut bench = open(size);
            let inst = bench.inst(id);
            assert_eq!(inst.control, Control::Locked, "{id}");
            assert!(inst.live() && inst.data.as_ref().unwrap().output_on, "{id}");
            assert_eq!(inst.ui.active, Some(SupplyField::Voltage), "{id}");
            let info = inst.info();

            // Enter, the key that applies: nothing.
            bench.key(Key::Enter);
            bench.frames(2);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}: Enter");

            // Every control that writes, by where a click lands on it.
            let mut targets: Vec<(String, Pos2)> = Vec::new();
            let mut add = |bench: &Bench, what: String, rect: eframe::egui::Rect| {
                assert!(bench.shown(what.split(' ').next().unwrap()), "{id}: {what}");
                targets.push((what, rect.center()));
            };
            add(&bench, "supply.output".into(), bench.rect("supply.output"));
            let steppers: Vec<String> = SupplyField::ALL
                .into_iter()
                .filter(|field| info.has(*field))
                .map(|field| format!("supply.set.{}", field.key()))
                .collect();
            for name in &steppers {
                for part in ["minus", "plus", "value"] {
                    add(&bench, format!("{name} {part}"), bench.part(name, part));
                }
                for button in ["apply", "discard"] {
                    let button = format!("{name}.{button}");
                    if bench.shown(&button) {
                        add(&bench, button.clone(), bench.rect(&button));
                    }
                }
            }
            for n in 1..=info.slots {
                for name in [
                    format!("supply.memory.{n}"),
                    format!("supply.memory.{n}.store"),
                ] {
                    add(&bench, name.clone(), bench.rect(&name));
                }
            }
            if info.has_buzzer {
                add(&bench, "supply.buzzer".into(), bench.rect("supply.buzzer"));
            }
            let buttons = targets.iter().filter(|(what, _)| what.ends_with(".apply"));
            assert!(buttons.count() >= 2, "{id}: no apply button drawn");

            // Two clicks on each, 1 s apart, and its hover text. The first arms no tile: within
            // its 3 s the second would recall.
            for (what, pos) in &targets {
                bench.click_at(*pos);
                assert_eq!(bench.inst(id).ui.armed, None, "{id}: {what}");
                bench.wait(1.0);
                bench.click_at(*pos);
                bench.wait(1.0);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}: {what}");
                let texts = bench.hover_texts(*pos);
                assert!(
                    texts.iter().any(|text| text == LOCKED),
                    "{id}: {what}: {texts:?}"
                );
            }
            // A value typed into each stepper and Enter, then Esc.
            for name in &steppers {
                bench.type_into(name, "1");
                bench.frames(2);
                assert_eq!(bench.inst(id).ui.edit, None, "{id}: {name}");
                assert_eq!(
                    bench.sent_to(id),
                    Vec::<String>::new(),
                    "{id}: {name} typed"
                );
            }
            bench.key(Key::Escape);
            bench.frames(2);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}: Esc");
            for other in REAL_SUPPLIES {
                assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{id}: {other}");
            }
        }
    }

    #[test]
    fn an_inactive_device_starts_no_worker() {
        use super::{BenchControlApp, DevOptions};
        use crate::core::settings::{old_settings_path, settings_path};
        use crate::devices::Status;
        use crate::kinds::supply::worker::{SupplyCommand, SupplyEvent, next_event};
        use crate::ui::console::testing::{settings_files, supply_ids};
        use crossbeam_channel::TryRecvError;
        const SIM: &str = "sim-psu";

        // The one test that starts the app outside demo mode. First the list it starts, through
        // the parser of `BCP_DEVICES`: the simulated supply alone, which reaches no instrument.
        let get = |key: &str| (key == "BCP_DEVICES").then(|| SIM.to_string());
        let dev = DevOptions::parse(get).unwrap();
        assert!(dev.demo.is_none());
        let parsed = dev.devices.as_deref().unwrap_or_default();
        assert_eq!(ids(parsed), [SIM]);
        assert_eq!(parsed[0].status, Status::Simulated);

        // Test builds keep both settings files under the temporary directory. A start outside
        // demo mode copies the old one to the new one; the lock keeps it from the one test that
        // writes an old one.
        let temp = std::env::temp_dir();
        assert!(settings_path().unwrap().starts_with(&temp));
        assert!(old_settings_path().unwrap().starts_with(&temp));
        let _files = settings_files();
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let app = BenchControlApp::new(&cc, dev);
        assert!(!app.is_demo());
        assert_eq!(ids(&app.active), [SIM]);

        // The scope and the meter: idle handles, whose event channels nobody holds.
        let closed = Some(TryRecvError::Disconnected);
        assert!(app.rigol_runtime.is_idle());
        assert_eq!(app.rigol_runtime.receiver().try_recv().err(), closed);
        assert_eq!(app.fnb58_runtime.receiver().try_recv().err(), closed);
        // Every other supply: no instrument, so no handle.
        for id in supply_ids().into_iter().filter(|id| *id != SIM) {
            assert!(app.supply(id).is_none(), "{id}");
        }
        let instruments: Vec<&str> = app
            .instruments
            .iter()
            .map(|instrument| instrument.entry().id)
            .collect();
        assert_eq!(instruments, [SIM]);

        // The Sim PSU's worker answers.
        let sim = app.supply(SIM).unwrap();
        sim.handle.send(SupplyCommand::Refresh);
        let answer = next_event(&sim.handle);
        let expected = SupplyEvent::Notice("Sim PSU is not connected".to_string());
        assert_eq!(answer, expected);
        // Dropping the app sends `Shutdown` and joins the worker.
        drop(app);
    }

    #[test]
    fn the_settings_of_an_inactive_supply_are_kept() {
        use super::BenchControlApp;
        use crate::core::settings::{deserialize_settings, serialize_settings};
        use crate::ui::console::testing::{HM, IPS};

        const FILE: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
fnirsi_port = "/dev/cu.usbmodem99"
fnirsi_timeout_ms = 1500
selected_tab = "Hanmatek"

[devices.hanmatek-hm310t]
port = "/dev/cu.usbserial-88"
baud = 38400
parity = "none"
"#;
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let mut app = BenchControlApp::new(&cc, demo_with(IPS));
        app.settings = deserialize_settings(FILE).unwrap();
        // A save: every active supply writes its values, then the file is written.
        app.sync_settings();
        let written: toml::Table = serialize_settings(&app.settings).unwrap().parse().unwrap();
        let read: toml::Table = FILE.parse().unwrap();
        assert_eq!(written["devices"][HM], read["devices"][HM]);
        for key in [
            "hanmatek_port",
            "hanmatek_baud",
            "hanmatek_slave",
            "hanmatek_timeout_ms",
        ] {
            assert_eq!(written[key], read[key], "{key}");
        }
        // The active IPS3608 wrote its table and its flat keys: the values of its demo.
        let ips = &written["devices"][IPS];
        assert_eq!(ips["port"].as_str(), Some("/dev/cu.usbmodem14201"));
        assert_eq!(written["fnirsi_port"], ips["port"]);
        assert_eq!(written["fnirsi_timeout_ms"], ips["timeout_ms"]);
    }

    #[test]
    fn a_save_writes_the_values_the_instruments_hold() {
        use super::BenchControlApp;
        use crate::core::settings::{deserialize_settings, settings_path};
        use crate::ui::console::testing::{IPS, settings_files};

        // Test builds keep `settings.toml` under the temporary directory; the lock keeps the file
        // from the tests that read or stamp it.
        let path = settings_path().unwrap();
        assert!(path.starts_with(std::env::temp_dir()), "{path:?}");
        let _files = settings_files();
        // A demo app has no worker; the save returns early in demo mode, so the mode is taken
        // away for the save alone.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let mut app = BenchControlApp::new(&cc, demo_with(IPS));
        let port = "/dev/cu.usbmodem55";
        app.supply_mut(IPS).unwrap().values.port = port.to_string();
        assert_ne!(app.settings.fnirsi_port, port);
        app.demo = None;
        app.settings_dirty = true;
        app.persist_settings_if_needed();
        // Read and removed before any assert, so that no other test finds the file.
        let text = std::fs::read_to_string(&path);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(path.parent().unwrap());

        assert!(!app.settings_dirty);
        assert_eq!(app.settings.fnirsi_port, port);
        let written = deserialize_settings(&text.unwrap()).unwrap();
        assert_eq!(written.fnirsi_port, port);
        let table = written.devices.get(IPS).unwrap();
        assert_eq!(table["port"].as_str(), Some(port));
    }

    #[test]
    fn the_tab_key_wins_and_selected_tab_keeps_an_old_name() {
        use super::tab_from_settings;
        use crate::core::settings::frozen::{SettingsAt20a0397, TabAt20a0397};
        use crate::core::settings::{AppSettings, serialize_settings};
        use crate::core::types::AppTab;
        use crate::devices::{STARTER, find};
        use crate::ui::console::testing::{Bench, TEST_PSU};

        let active: Vec<_> = STARTER.iter().filter_map(|id| find(id)).collect();
        for (stored, tab) in [
            ("fnirsi-ips3608", AppTab::Device("fnirsi-ips3608")),
            ("fnirsi-fnb58", AppTab::Device("fnirsi-fnb58")),
            ("logs", AppTab::Logs),
        ] {
            let settings = AppSettings {
                tab: Some(stored.to_string()),
                selected_tab: "Rigol".to_string(),
                ..AppSettings::default()
            };
            assert_eq!(tab_from_settings(&settings, &active), tab, "{stored}");
        }

        // `select` writes the id into `tab` and an old name, if the device has one, into
        // `selected_tab`.
        let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[]);
        let app = &mut bench.app;
        for (tab, stored, name) in [
            (AppTab::Device("fnirsi-ips3608"), "fnirsi-ips3608", "Fnirsi"),
            (AppTab::Device("test-psu"), "test-psu", "Fnirsi"),
            (AppTab::Logs, "logs", "Logs"),
            (AppTab::Device("test-psu"), "test-psu", "Logs"),
            (AppTab::Device("rigol-dho924s"), "rigol-dho924s", "Rigol"),
        ] {
            app.settings_dirty = false;
            app.select(tab);
            let written = (
                app.settings.tab.as_deref(),
                app.settings.selected_tab.as_str(),
            );
            assert_eq!(written, (Some(stored), name), "{tab:?}");
            assert!(app.settings_dirty, "{tab:?}");
        }
        app.select(AppTab::Device("test-psu"));
        app.settings.active_devices = Some(vec!["fnirsi-ips3608".to_string()]);
        // The file has `tab` and `active_devices`; a build of `20a0397` ignores both and reads
        // `selected_tab`.
        let text = serialize_settings(&app.settings).unwrap();
        assert!(text.contains("\ntab = \"test-psu\"\n"), "{text}");
        assert!(
            text.contains("\nactive_devices = [\"fnirsi-ips3608\"]\n"),
            "{text}"
        );
        let old: SettingsAt20a0397 = toml::from_str(&text).unwrap();
        assert_eq!(old.selected_tab, TabAt20a0397::Rigol);
    }

    #[test]
    fn a_tab_of_an_inactive_device_opens_the_first_page() {
        use super::tab_from_settings;
        use crate::core::settings::AppSettings;
        use crate::core::types::AppTab;
        use crate::devices::find;

        let active = [
            find("rigol-dho924s").unwrap(),
            find("fnirsi-ips3608").unwrap(),
        ];
        // Neither `tab` nor `selected_tab` names an active page.
        for stored in [
            "hanmatek-hm310t",
            "fnirsi-fnb58",
            "sim-psu",
            "nope",
            "Fnirsi",
            "",
        ] {
            for old in ["Hanmatek", "Fnb58", "Settings", ""] {
                let settings = AppSettings {
                    tab: Some(stored.to_string()),
                    selected_tab: old.to_string(),
                    ..AppSettings::default()
                };
                let tab = tab_from_settings(&settings, &active);
                assert_eq!(tab, AppTab::Device("rigol-dho924s"), "{stored:?} {old:?}");
            }
        }
        // The first active device, whichever it is.
        let settings = AppSettings {
            tab: Some("rigol-dho924s".to_string()),
            selected_tab: "Rigol".to_string(),
            ..AppSettings::default()
        };
        let active = [find("fnirsi-fnb58").unwrap()];
        let tab = tab_from_settings(&settings, &active);
        assert_eq!(tab, AppTab::Device("fnirsi-fnb58"));
    }

    #[test]
    fn a_tab_of_an_inactive_device_falls_back_to_selected_tab() {
        use super::tab_from_settings;
        use crate::core::settings::AppSettings;
        use crate::core::types::AppTab;
        use crate::devices::find;

        let active = [
            find("rigol-dho924s").unwrap(),
            find("fnirsi-ips3608").unwrap(),
        ];
        // `selected_tab` holds the last page a run knew by an old name.
        for stored in ["hanmatek-hm310t", "fnirsi-fnb58", "sim-psu", "nope", ""] {
            for (old, tab) in [
                ("Fnirsi", AppTab::Device("fnirsi-ips3608")),
                ("Rigol", AppTab::Device("rigol-dho924s")),
                ("Overview", AppTab::Device("rigol-dho924s")),
                ("Logs", AppTab::Logs),
            ] {
                let settings = AppSettings {
                    tab: Some(stored.to_string()),
                    selected_tab: old.to_string(),
                    ..AppSettings::default()
                };
                assert_eq!(
                    tab_from_settings(&settings, &active),
                    tab,
                    "{stored:?} {old:?}"
                );
            }
        }
        // Without `tab`, `selected_tab` as before.
        let settings = AppSettings {
            selected_tab: "Fnirsi".to_string(),
            ..AppSettings::default()
        };
        let tab = tab_from_settings(&settings, &active);
        assert_eq!(tab, AppTab::Device("fnirsi-ips3608"));
    }

    #[test]
    fn the_page_that_opens_is_remembered_without_a_change_of_settings() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::core::types::AppTab;

        // `new` writes the page that opens into `tab` and `selected_tab` but marks nothing as
        // changed: an unchanged file is not saved at the start.
        for (tab, stored, old) in [
            (AppTab::Device("fnirsi-ips3608"), "fnirsi-ips3608", "Fnirsi"),
            (AppTab::Logs, "logs", "Logs"),
        ] {
            let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
            let dev = DevOptions {
                demo: Some(DemoVariant::Connected),
                tab: Some(tab),
                ..Default::default()
            };
            let app = BenchControlApp::new(&cc, dev);
            let written = (
                app.settings.tab.as_deref(),
                app.settings.selected_tab.as_str(),
            );
            assert_eq!(written, (Some(stored), old), "{tab:?}");
            assert!(!app.settings_dirty, "{tab:?}");
        }
    }

    #[test]
    fn demo_mode_starts_nothing_that_waits_for_an_answer() {
        use super::{
            BenchControlApp, DevOptions, ScreenshotStatus, WaveformStatus, capture::DemoVariant,
        };

        // As under BCP_DEMO: handles without a worker.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            ..Default::default()
        };
        let mut app = BenchControlApp::new(&cc, dev);
        assert!(app.rigol_runtime.is_idle());

        app.refresh_rigol_waveform();
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Ready);
        app.fetch_screenshot();
        assert_eq!(app.screenshot_status, ScreenshotStatus::Idle);

        // No file dialog either; one log line per attempt instead.
        let logged = app.logs.entries().len();
        app.export_rigol_waveform();
        app.save_rigol_screenshot();
        app.start_fnb58_recording();
        assert_eq!(app.logs.entries().len(), logged + 3);
        assert!(
            app.logs
                .entries()
                .back()
                .unwrap()
                .message
                .starts_with("Demo mode: fnb58-")
        );
    }

    #[test]
    fn a_save_answer_stands_in_for_the_dialog_in_tests() {
        use crate::devices::fnb58::runtime::Fnb58Command;
        use crate::ui::console::testing::{Bench, TempDir};
        let dir = TempDir::new("save-answer");
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let logged = bench.app.logs.entries().len();

        bench.app.save_file_answer = Some(None); // Cancel
        bench.app.start_fnb58_recording();
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(bench.app.save_file_answer, None, "the answer is taken once");

        let path = dir.path().join("bench.csv");
        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.app.start_fnb58_recording();
        assert_eq!(bench.meter_sent(), [Fnb58Command::StartRecording { path }]);
        assert_eq!(bench.app.settings.export_dir.as_deref(), Some(dir.path()));
        assert_eq!(
            bench.app.logs.entries().len(),
            logged,
            "no demo line: the answer came first"
        );
        assert!(
            dir.is_empty(),
            "the probe has no worker; nothing wrote a file"
        );

        // Without an answer, demo mode answers as before.
        bench.app.start_fnb58_recording();
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        let last = &bench.app.logs.entries().back().unwrap().message;
        assert!(
            last.starts_with("Demo mode: fnb58-") && last.ends_with(".csv is not saved"),
            "{last}"
        );
    }

    #[test]
    #[should_panic(expected = "a test reached the native file dialog")]
    fn a_test_build_never_opens_the_file_dialog() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        // Built in demo mode (handles without a worker), then taken out of it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Mixed),
            ..Default::default()
        };
        let mut app = BenchControlApp::new(&cc, dev);
        app.demo = None;
        app.start_fnb58_recording();
    }

    #[test]
    fn the_last_recording_is_kept_when_it_ends() {
        use crate::devices::fnb58::runtime::Fnb58Event;
        use crate::ui::console::testing::{Bench, Driver};
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let running = bench.app.fnb58_recording.clone().unwrap();
        assert_eq!(bench.app.fnb58_last_recording, None);
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.fnb58_recording, None);
        assert_eq!(bench.app.fnb58_last_recording, Some(running.clone()));
        // A new recording leaves the last one alone until it ends itself.
        let mut next = running.clone();
        next.rows = 5;
        bench
            .meter_events
            .send(Fnb58Event::Recording(Some(next.clone())))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.fnb58_last_recording, Some(running));
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.fnb58_last_recording, Some(next));
        // A `Recording(None)` while nothing records leaves the last recording alone.
        let last = bench.app.fnb58_last_recording.clone();
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.fnb58_recording, None);
        assert_eq!(bench.app.fnb58_last_recording, last);
    }

    /// The source of the oscilloscope's log lines.
    const SCOPE_LOG: &str = "rigol-dho924s";
    /// The source of the FNB58's log lines.
    const METER_LOG: &str = "fnirsi-fnb58";

    /// The log lines of `bench` from the `logged`-th on: level and message. Panics if one of
    /// them has another source than `source`.
    fn logged_since<'a>(
        bench: &'a crate::ui::console::testing::Bench,
        logged: usize,
        source: &str,
    ) -> Vec<(crate::core::logging::LogLevel, &'a str)> {
        let entries = bench.app.logs.entries().iter().skip(logged);
        entries
            .map(|entry| {
                assert_eq!(entry.source, source, "{}", entry.message);
                (entry.level, entry.message.as_str())
            })
            .collect()
    }

    /// `event` as the scope's worker sends it, then one frame; returns the number of log lines
    /// before.
    fn from_scope(
        bench: &mut crate::ui::console::testing::Bench,
        event: crate::devices::rigol::runtime::RigolEvent,
    ) -> usize {
        use crate::ui::console::testing::Driver;
        let logged = bench.app.logs.entries().len();
        bench.scope_events.send(event).expect("the scope is active");
        bench.frame();
        logged
    }

    /// `event` as the meter's worker sends it, then one frame; returns the number of log lines
    /// before.
    fn from_meter(
        bench: &mut crate::ui::console::testing::Bench,
        event: crate::devices::fnb58::runtime::Fnb58Event,
    ) -> usize {
        use crate::ui::console::testing::Driver;
        let logged = bench.app.logs.entries().len();
        bench.meter_events.send(event).expect("the meter is active");
        bench.frame();
        logged
    }

    /// A PNG of 2 x 2 pixels.
    fn png_2x2() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        let written = image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
        written.expect("the PNG is written");
        png
    }

    #[test]
    fn every_scope_event_reaches_the_state_and_the_log_as_before() {
        use std::path::PathBuf;
        use std::time::Instant;

        use super::{
            PendingStep, ScreenshotStatus, SteppedSetting, WaveformCursorTarget, WaveformStatus,
            demo,
        };
        use crate::core::logging::LogLevel::{self, Error, Info};
        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::rigol::model::Field;
        use crate::devices::rigol::runtime::RigolEvent;
        use crate::ui::console::scope::{Moved, screen::View};
        use crate::ui::console::testing::{Bench, Driver};

        let size = [1440.0, 900.0];
        let no_line = Vec::<(LogLevel, &str)>::new();
        let state = |state: ConnectionState| RigolEvent::ConnectionStateChanged(state);

        // The connection. The plot forgets a moved view itself while it draws no traces: what the
        // shell forgets shows while another page is shown.
        let moved = Moved {
            screen: true,
            base_x: [-1e-3, 1e-3],
            view: View {
                x: [-0.8e-3, 1.2e-3],
                y: [-4.0, 4.0],
            },
        };
        let dragged = Some((moved.view, moved.base_x));
        let away = || {
            let mut bench = Bench::scope(size, &[]);
            bench.app.select(AppTab::Logs);
            bench.app.console.scope.moved = Some(moved);
            bench.app.console.scope.drag_from = dragged;
            bench.frame();
            bench
        };
        for (reported, line) in [
            (ConnectionState::Connecting, (Info, "Connecting")),
            (ConnectionState::Connected, (Info, "Connected")),
        ] {
            let mut bench = away();
            let logged = from_scope(&mut bench, state(reported.clone()));
            assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [line]);
            let app = &bench.app;
            assert_eq!(app.rigol_connection, reported);
            let scope = &app.console.scope;
            assert_eq!((scope.moved, scope.drag_from), (Some(moved), dragged));
            assert!(app.rigol_snapshot.is_some(), "{reported:?}");
            assert!(app.rigol_waveforms[..2].iter().all(Option::is_some));
        }

        // An error forgets the moved view and leaves the rest as it was.
        let error = "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)";
        let mut bench = away();
        let time_cursors = bench.app.rigol_waveform_time_cursors;
        let logged = from_scope(&mut bench, state(ConnectionState::Error(error.into())));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, error)]);
        let app = &bench.app;
        assert_eq!(app.rigol_connection, ConnectionState::Error(error.into()));
        let scope = &app.console.scope;
        assert_eq!((scope.moved, scope.drag_from), (None, None));
        assert!(app.rigol_snapshot.is_some());
        assert!(app.rigol_waveforms[..2].iter().all(Option::is_some));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Ready);
        assert!(app.rigol_waveform_last_fetch.is_some());
        assert_eq!(app.rigol_waveform_time_cursors, time_cursors);

        // A disconnect forgets the moved view and clears waveforms, statuses, cursors and the
        // snapshot; the screenshot, its PNG and its error text stay.
        let mut bench = away();
        let png = png_2x2();
        from_scope(&mut bench, RigolEvent::ScreenshotFetched(png.clone()));
        let app = &mut bench.app;
        app.screenshot_status = ScreenshotStatus::Error;
        app.screenshot_error = Some("Screenshot failed".to_string());
        app.rigol_waveform_status = WaveformStatus::Error;
        app.rigol_waveform_error = Some("Waveform refresh failed".to_string());
        app.rigol_waveform_voltage_cursors = [Some(1.0), Some(2.0)];
        app.set_rigol_waveform_cursor_target(Some(WaveformCursorTarget::TimeA));
        assert!(app.rigol_waveform_last_fetch.is_some());
        assert!(app.rigol_waveform_time_cursors.iter().all(Option::is_some));
        let logged = from_scope(&mut bench, state(ConnectionState::Disconnected));
        assert_eq!(
            logged_since(&bench, logged, SCOPE_LOG),
            [(Info, "Disconnected")]
        );
        let app = &bench.app;
        assert_eq!(app.rigol_connection, ConnectionState::Disconnected);
        let scope = &app.console.scope;
        assert_eq!((scope.moved, scope.drag_from), (None, None));
        assert_eq!(app.screenshot_status, ScreenshotStatus::Idle);
        assert_eq!(app.screenshot_error.as_deref(), Some("Screenshot failed"));
        let texture = app.screenshot_texture.as_ref();
        assert_eq!(texture.map(|texture| texture.size()), Some([2, 2]));
        assert_eq!(app.screenshot_png_cache.as_ref(), Some(&png));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Idle);
        assert!(app.rigol_waveforms.iter().all(Option::is_none));
        assert_eq!(app.rigol_waveform_error, None);
        assert_eq!(app.rigol_waveform_last_fetch, None);
        assert_eq!(app.rigol_waveform_time_cursors, [None, None]);
        assert_eq!(app.rigol_waveform_voltage_cursors, [None, None]);
        assert_eq!(app.rigol_waveform_cursor_target, None);
        assert!(app.rigol_snapshot.is_none());

        // A snapshot drops the sent steps, keeps the unsent ones and the waveform of every
        // channel it reports on.
        let mut bench = Bench::scope(size, &[]);
        let step = |setting, sent| PendingStep {
            setting,
            value: 1e-3,
            changed_at: Instant::now(),
            sent,
        };
        bench.app.rigol_pending_steps = vec![
            step(SteppedSetting::TimebaseScale, true),
            step(SteppedSetting::TimebaseOffset, false),
        ];
        let mut snapshot = demo::rigol_snapshot();
        snapshot.channels[1].enabled = Field::ok(false);
        let event = RigolEvent::SnapshotUpdated(Box::new(snapshot.clone()));
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let app = &bench.app;
        let pending: Vec<SteppedSetting> = app
            .rigol_pending_steps
            .iter()
            .map(|pending| pending.setting)
            .collect();
        assert_eq!(pending, [SteppedSetting::TimebaseOffset]);
        assert!(app.rigol_waveforms[0].is_some() && app.rigol_waveforms[1].is_none());
        let stored = format!("{:?}", app.rigol_snapshot);
        assert_eq!(stored, format!("{:?}", Some(&snapshot)));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Ready);
        // Every channel off: no waveform. The status, its error and the armed cursor go only
        // with a snapshot after one without a shown channel that is on: the check reads the
        // snapshot before the new one is stored.
        let app = &mut bench.app;
        app.rigol_waveform_status = WaveformStatus::Error;
        app.rigol_waveform_error = Some("Waveform refresh failed".to_string());
        app.set_rigol_waveform_cursor_target(Some(WaveformCursorTarget::VoltageB));
        for channel in &mut snapshot.channels {
            channel.enabled = Field::ok(false);
        }
        let event = RigolEvent::SnapshotUpdated(Box::new(snapshot.clone()));
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let app = &bench.app;
        assert!(app.rigol_waveforms.iter().all(Option::is_none));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Error);
        let waveform_error = app.rigol_waveform_error.as_deref();
        assert_eq!(waveform_error, Some("Waveform refresh failed"));
        let armed = Some(WaveformCursorTarget::VoltageB);
        assert_eq!(app.rigol_waveform_cursor_target, armed);
        let logged = from_scope(&mut bench, RigolEvent::SnapshotUpdated(Box::new(snapshot)));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let app = &bench.app;
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Idle);
        assert_eq!(app.rigol_waveform_error, None);
        assert_eq!(app.rigol_waveform_cursor_target, None);

        // Waveforms: stored by channel (one of no channel 1 to 4 is dropped); a cursor inside
        // the focus channel's new waveform stays, the others go to 30 and 70 % of its time span
        // and 35 and 65 % of its volts.
        let mut bench = Bench::scope(size, &[]);
        let wave = |channel: u8, points: Vec<[f64; 2]>| RigolWaveform {
            channel,
            sample_count: points.len(),
            points,
            x_increment: 5.0,
            y_increment: 1.0,
            x_origin: 0.0,
            y_origin: 0.0,
            fetched_at: SystemTime::now(),
        };
        let ch1 = wave(1, vec![[0.0, 0.0], [5.0, 10.0], [10.0, 5.0]]);
        let ch2 = wave(2, vec![[0.0, -1.0], [10.0, 1.0]]);
        let ch5 = wave(5, vec![[0.0, 0.0]]);
        let app = &mut bench.app;
        app.rigol_waveform_status = WaveformStatus::Error;
        app.rigol_waveform_error = Some("Waveform refresh failed".to_string());
        app.rigol_waveform_last_fetch = None;
        app.rigol_waveform_time_cursors = [Some(4.0), Some(12.0)];
        app.rigol_waveform_voltage_cursors = [Some(2.0), None];
        let event = RigolEvent::WaveformsUpdated(vec![ch1.clone(), ch2.clone(), ch5]);
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let app = &bench.app;
        let stored = |index: usize| {
            let waveform = app.rigol_waveforms[index].as_ref();
            waveform.map(|waveform| (waveform.channel, waveform.points.clone()))
        };
        assert_eq!(stored(0), Some((1, ch1.points)));
        assert_eq!(stored(1), Some((2, ch2.points)));
        assert_eq!((stored(2), stored(3)), (None, None));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Ready);
        assert_eq!(app.rigol_waveform_error, None);
        assert!(app.rigol_waveform_last_fetch.is_some());
        assert_eq!(app.rigol_waveform_time_cursors, [Some(4.0), Some(7.0)]);
        assert_eq!(app.rigol_waveform_voltage_cursors, [Some(2.0), Some(6.5)]);

        // A failed waveform fetch; the waveforms of before stay.
        let message =
            "Waveform refresh failed: timed out waiting for a response from 192.168.1.50:5555";
        let mut bench = Bench::scope(size, &[]);
        let logged = from_scope(&mut bench, RigolEvent::WaveformError(message.into()));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, message)]);
        let app = &bench.app;
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Error);
        assert_eq!(app.rigol_waveform_error.as_deref(), Some(message));
        assert!(app.rigol_waveforms[..2].iter().all(Option::is_some));

        // A screenshot: decoded into a texture and kept as PNG.
        let png = png_2x2();
        let mut bench = Bench::scope(size, &[]);
        assert_eq!(bench.app.screenshot_status, ScreenshotStatus::Idle);
        assert!(bench.app.screenshot_texture.is_none());
        let logged = from_scope(&mut bench, RigolEvent::ScreenshotFetched(png.clone()));
        let fetched = format!("Screenshot fetched ({} bytes)", png.len());
        assert_eq!(
            logged_since(&bench, logged, SCOPE_LOG),
            [(Info, fetched.as_str())]
        );
        let app = &bench.app;
        let texture_size = |app: &super::BenchControlApp| {
            let texture = app.screenshot_texture.as_ref();
            texture.map(|texture| texture.size())
        };
        assert_eq!(app.screenshot_status, ScreenshotStatus::Ready);
        assert_eq!(texture_size(app), Some([2, 2]));
        assert_eq!(app.screenshot_png_cache.as_ref(), Some(&png));
        assert_eq!(app.screenshot_error, None);
        assert!(app.screenshot_last_fetch.is_some());
        // Bytes that are no PNG: an error; the screenshot of before stays.
        let logged = from_scope(
            &mut bench,
            RigolEvent::ScreenshotFetched(b"no png".to_vec()),
        );
        let lines = logged_since(&bench, logged, SCOPE_LOG);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0], (Info, "Screenshot fetched (6 bytes)"));
        let (level, message) = lines[1];
        assert_eq!(level, Error);
        assert!(
            message.starts_with("Screenshot decode failed: "),
            "{message}"
        );
        let app = &bench.app;
        assert_eq!(app.screenshot_status, ScreenshotStatus::Error);
        let error = app.screenshot_error.as_deref().unwrap_or_default();
        assert!(error.starts_with("PNG decode failed: "), "{error}");
        assert_eq!(texture_size(app), Some([2, 2]));
        assert_eq!(app.screenshot_png_cache.as_ref(), Some(&png));

        // A failed screenshot.
        let message = "Screenshot failed: timed out";
        let mut bench = Bench::scope(size, &[]);
        let logged = from_scope(&mut bench, RigolEvent::ScreenshotError(message.into()));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, message)]);
        assert_eq!(bench.app.screenshot_status, ScreenshotStatus::Error);
        assert_eq!(bench.app.screenshot_error.as_deref(), Some(message));

        // The console: an entry for each result; a log line with the error if there is one, else
        // with the response if there is one.
        let mut bench = Bench::scope(size, &[]);
        let entries = bench.app.rigol_console_history.len();
        let idn = "RIGOL TECHNOLOGIES,DHO924S,DHO9S254400123,00.01.04";
        for (added, (command, response, error, line)) in [
            (
                "*IDN?",
                Some(idn),
                None,
                Some((Info, format!("*IDN? -> {idn}"))),
            ),
            (
                ":TIM:SCAL 1",
                None,
                Some("Rigol is not connected"),
                Some((Error, ":TIM:SCAL 1: Rigol is not connected".to_string())),
            ),
            (
                ":RUN",
                Some("OK"),
                Some("timed out"),
                Some((Error, ":RUN: timed out".to_string())),
            ),
            (":STOP", None, None, None),
        ]
        .into_iter()
        .enumerate()
        {
            let event = RigolEvent::ConsoleResult {
                command: command.to_string(),
                response: response.map(str::to_string),
                error: error.map(str::to_string),
            };
            let logged = from_scope(&mut bench, event);
            let line: Vec<(LogLevel, &str)> = line
                .iter()
                .map(|(level, message)| (*level, message.as_str()))
                .collect();
            assert_eq!(logged_since(&bench, logged, SCOPE_LOG), line, "{command}");
            let history = &bench.app.rigol_console_history;
            assert_eq!(history.len(), entries + added + 1, "{command}");
            let entry = history.back().unwrap();
            let got = (
                entry.command.as_str(),
                entry.response.as_deref(),
                entry.error.as_deref(),
            );
            assert_eq!(got, (command, response, error));
        }
        // At most 80 entries; the oldest goes first.
        let command =
            |entry: Option<&super::ConsoleEntry>| entry.map(|entry| entry.command.clone());
        let history = &bench.app.rigol_console_history;
        let (first, second) = (command(history.front()), command(history.get(1)));
        let result = |n: usize| RigolEvent::ConsoleResult {
            command: format!(":MEAS {n}"),
            response: Some("1.0".to_string()),
            error: None,
        };
        for n in history.len()..80 {
            bench
                .scope_events
                .send(result(n))
                .expect("the scope is active");
        }
        bench.frame();
        let history = &bench.app.rigol_console_history;
        assert_eq!(history.len(), 80);
        assert_eq!(command(history.front()), first);
        from_scope(&mut bench, result(80));
        let history = &bench.app.rigol_console_history;
        assert_eq!(history.len(), 80);
        assert_eq!(command(history.front()), second);
        assert_eq!(command(history.back()), Some(":MEAS 80".to_string()));

        // A saved file and a notice: a line each.
        let mut bench = Bench::scope(size, &[]);
        for (kind, path) in [
            ("Rigol screenshot", "/Users/bench/rigol-screenshot.png"),
            ("Rigol CH1 waveform CSV", "/Users/bench/rigol-waveform.csv"),
        ] {
            let event = RigolEvent::FileSaved {
                kind: kind.to_string(),
                path: PathBuf::from(path),
            };
            let logged = from_scope(&mut bench, event);
            let line = format!("{kind} saved to {path}");
            assert_eq!(
                logged_since(&bench, logged, SCOPE_LOG),
                [(Info, line.as_str())]
            );
        }
        let notice = "Live refresh failed: timed out";
        let logged = from_scope(&mut bench, RigolEvent::Notice(notice.into()));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Info, notice)]);
    }

    #[test]
    fn every_meter_event_reaches_the_state_and_the_log_as_before() {
        use std::path::PathBuf;

        use crate::core::logging::LogLevel::{self, Error, Info};
        use crate::core::types::ConnectionState;
        use crate::devices::fnb58::model::Fnb58Reading;
        use crate::devices::fnb58::recorder::RecordingStatus;
        use crate::devices::fnb58::runtime::Fnb58Event;
        use crate::transport::hid::HidDeviceSummary;
        use crate::ui::console::testing::{Bench, Driver};

        let size = [1440.0, 900.0];
        let no_line = Vec::<(LogLevel, &str)>::new();

        // The meters found: a line for each the first time, none while a list was there.
        let mut bench = Bench::meter_mixed(size);
        assert!(bench.app.fnb58_devices.is_empty());
        let meter = |serial: &str| HidDeviceSummary {
            product: "FNB58".to_string(),
            serial: serial.to_string(),
        };
        let two = vec![meter("FN58A2301147"), meter("FN58A2301148")];
        let logged = from_meter(&mut bench, Fnb58Event::DevicesUpdated(two.clone()));
        assert_eq!(
            logged_since(&bench, logged, METER_LOG),
            [
                (Info, "Detected FNB58 (serial FN58A2301147)"),
                (Info, "Detected FNB58 (serial FN58A2301148)"),
            ]
        );
        assert_eq!(bench.app.fnb58_devices, two);
        for list in [vec![meter("FN58A2301148")], two.clone(), Vec::new()] {
            let logged = from_meter(&mut bench, Fnb58Event::DevicesUpdated(list.clone()));
            assert_eq!(logged_since(&bench, logged, METER_LOG), no_line, "{list:?}");
            assert_eq!(bench.app.fnb58_devices, list);
        }
        // After an empty list a meter is detected again.
        let one = vec![meter("FN58A2309999")];
        let logged = from_meter(&mut bench, Fnb58Event::DevicesUpdated(one.clone()));
        assert_eq!(
            logged_since(&bench, logged, METER_LOG),
            [(Info, "Detected FNB58 (serial FN58A2309999)")]
        );
        assert_eq!(bench.app.fnb58_devices, one);

        // Readings: the newest is the reading, the history keeps the last 6000.
        let mut bench = Bench::meter(size, &[]);
        let demo: Vec<Fnb58Reading> = bench.app.fnb58_history.iter().copied().collect();
        assert_eq!(demo.len(), 600);
        let reading = |n: usize| Fnb58Reading {
            t: 1_000.0 + n as f64 / 10.0,
            ..demo[599]
        };
        let logged = bench.app.logs.entries().len();
        for n in 0..5_400 {
            let event = Fnb58Event::Reading(reading(n));
            bench.meter_events.send(event).expect("the meter is active");
        }
        bench.frame();
        let history = &bench.app.fnb58_history;
        assert_eq!(history.len(), 6_000);
        let ends = (history.front().copied(), history.back().copied());
        assert_eq!(ends, (Some(demo[0]), Some(reading(5_399))));
        assert_eq!(bench.app.fnb58_reading, Some(reading(5_399)));
        from_meter(&mut bench, Fnb58Event::Reading(reading(5_400)));
        let history = &bench.app.fnb58_history;
        assert_eq!(history.len(), 6_000);
        let ends = (history.front().copied(), history.back().copied());
        assert_eq!(ends, (Some(demo[1]), Some(reading(5_400))));
        assert_eq!(bench.app.fnb58_reading, Some(reading(5_400)));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);

        // The connection: a line each; a new connection clears the history.
        let error = "FNB58 stopped answering";
        let reading = bench.app.fnb58_reading;
        for (reported, line, history) in [
            (ConnectionState::Connecting, (Info, "Connecting"), 6_000),
            (ConnectionState::Disconnected, (Info, "Disconnected"), 6_000),
            (ConnectionState::Error(error.into()), (Error, error), 6_000),
            (ConnectionState::Connected, (Info, "Connected"), 0),
        ] {
            let event = Fnb58Event::ConnectionStateChanged(reported.clone());
            let logged = from_meter(&mut bench, event);
            assert_eq!(logged_since(&bench, logged, METER_LOG), [line]);
            let app = &bench.app;
            assert_eq!(app.fnb58_connection, reported);
            assert_eq!(app.fnb58_history.len(), history, "{reported:?}");
            assert_eq!(app.fnb58_reading, reading, "{reported:?}");
        }

        // A recording runs, then ends: it stays as the last recording.
        assert!(bench.app.fnb58_recording.is_some());
        assert_eq!(bench.app.fnb58_last_recording, None);
        let next = RecordingStatus {
            path: PathBuf::from("/Users/bench/fnb58-next.csv"),
            rows: 5,
        };
        let logged = from_meter(&mut bench, Fnb58Event::Recording(Some(next.clone())));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);
        assert_eq!(bench.app.fnb58_recording, Some(next.clone()));
        assert_eq!(bench.app.fnb58_last_recording, None);
        let logged = from_meter(&mut bench, Fnb58Event::Recording(None));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);
        assert_eq!(bench.app.fnb58_recording, None);
        assert_eq!(bench.app.fnb58_last_recording, Some(next));

        // A notice: a line.
        let notice = "Recording stopped: disk full";
        let logged = from_meter(&mut bench, Fnb58Event::Notice(notice.into()));
        assert_eq!(logged_since(&bench, logged, METER_LOG), [(Info, notice)]);
    }

    #[test]
    fn the_scope_and_the_meter_log_under_their_device_ids() {
        use super::capture::DemoState;
        use crate::core::logging::LogLevel::{Error, Info, Warn};
        use crate::ui::console::testing::{Bench, TempDir};

        // The demo's lines and those of every demo state, with the starter devices.
        let states = DemoState::ALL.map(|(_, state)| state);
        let mut bench = Bench::scope([1440.0, 900.0], &states);
        let entries = bench.app.logs.entries().iter();
        let sources: Vec<&str> = entries.map(|entry| entry.source.as_str()).collect();
        for id in ["rigol-dho924s", "fnirsi-fnb58"] {
            assert!(sources.contains(&id), "{id}: {sources:?}");
        }
        for old in ["rigol", "fnb58"] {
            assert!(!sources.contains(&old), "{old}: {sources:?}");
        }

        // The scope's lines that come from no event of its worker.
        let logged = bench.app.logs.entries().len();
        bench.app.settings.rigol_host.clear();
        bench.app.connect_rigol();
        let warning = "Enter a Rigol host or IP address first.";
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Warn, warning)]);

        let dir = TempDir::new("scope-log");
        bench.app.screenshot_png_cache = Some(png_2x2());
        let saved = dir.path().join("scope.png");
        let logged = bench.app.logs.entries().len();
        bench.app.save_file_answer = Some(Some(saved.clone()));
        bench.app.save_screenshot_to_file();
        let message = format!("Screenshot saved to {}", saved.display());
        let lines = logged_since(&bench, logged, SCOPE_LOG);
        assert_eq!(lines, [(Info, message.as_str())]);

        let unwritable = dir.path().join("missing").join("scope.png");
        let logged = bench.app.logs.entries().len();
        bench.app.save_file_answer = Some(Some(unwritable));
        bench.app.save_screenshot_to_file();
        let lines = logged_since(&bench, logged, SCOPE_LOG);
        let failed = |message: &str| message.starts_with("Failed to save screenshot: ");
        assert!(
            matches!(lines[..], [(Error, message)] if failed(message)),
            "{lines:?}"
        );
    }

    #[test]
    fn the_scope_frame_work_is_as_before() {
        use std::time::{Duration, Instant};

        use eframe::egui::Event;

        use super::{ScreenshotStatus, WaveformStatus, demo};
        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::rigol::model::Field;
        use crate::devices::rigol::runtime::{RigolCommand, RigolEvent};
        use crate::ui::console::testing::{Bench, Driver, FRAME_DT, HM};

        const SCOPE: &str = "rigol-dho924s";
        const METER: &str = "fnirsi-fnb58";
        let size = [1440.0, 900.0];
        let nothing = Vec::<RigolCommand>::new();
        // An instant `seconds` before now: the bench's clock does not drive `Instant`.
        let ago = |seconds: f64| Some(Instant::now() - Duration::from_secs_f64(seconds));

        // The screenshot with auto refresh: one fetch at once, the next once the last one lies
        // 2 s back; none without a connection.
        let mut bench = Bench::scope(size, &[]);
        assert_eq!(bench.sent(), nothing);
        bench.app.screenshot_auto_refresh = true;
        bench.frame();
        assert_eq!(bench.sent(), [RigolCommand::FetchScreenshot]);
        assert_eq!(bench.app.screenshot_status, ScreenshotStatus::Fetching);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "while it fetches");
        from_scope(&mut bench, RigolEvent::ScreenshotFetched(png_2x2()));
        assert_eq!(bench.app.screenshot_status, ScreenshotStatus::Ready);
        assert_eq!(bench.sent(), nothing, "just fetched");
        bench.app.screenshot_last_fetch = ago(1.0);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "1 s after the fetch");
        bench.app.screenshot_last_fetch = ago(2.0);
        bench.frame();
        assert_eq!(bench.sent(), [RigolCommand::FetchScreenshot]);
        let disconnected = ConnectionState::Disconnected;
        from_scope(&mut bench, RigolEvent::ConnectionStateChanged(disconnected));
        bench.app.screenshot_last_fetch = ago(10.0);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "not connected");

        // Live waveforms on the scope's page: one refresh per interval of the rate.
        let mut bench = Bench::scope(size, &[]);
        let refresh = RigolCommand::RefreshWaveforms {
            channels: vec![1, 2],
        };
        bench.app.rigol_waveform_live = true;
        bench.app.rigol_waveform_last_fetch = Some(Instant::now());
        bench.frame();
        assert_eq!(bench.sent(), nothing, "just fetched");
        // The default rate, 4 per second.
        assert_eq!(bench.app.rigol_waveform_rate_hz(), 4);
        bench.app.rigol_waveform_last_fetch = ago(0.25);
        bench.frame();
        assert_eq!(bench.sent(), std::slice::from_ref(&refresh));
        assert_eq!(bench.app.rigol_waveform_status, WaveformStatus::Fetching);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "while it fetches");
        from_scope(
            &mut bench,
            RigolEvent::WaveformsUpdated(demo::rigol_waveforms()),
        );
        assert_eq!(bench.sent(), nothing, "just fetched");
        // 2 per second: none 0.25 s after the last fetch, one 0.5 s after it.
        bench.app.set_rigol_waveform_rate_hz(2);
        bench.app.rigol_waveform_last_fetch = ago(0.25);
        bench.frame();
        assert_eq!(bench.sent(), nothing, "0.25 s at 2 per second");
        bench.app.rigol_waveform_last_fetch = ago(0.5);
        bench.frame();
        assert_eq!(bench.sent(), std::slice::from_ref(&refresh));
        from_scope(
            &mut bench,
            RigolEvent::WaveformsUpdated(demo::rigol_waveforms()),
        );
        // None while another page is shown, one once the scope's page is back.
        for tab in [AppTab::Device(HM), AppTab::Device(METER), AppTab::Logs] {
            bench.app.select(tab);
            bench.app.rigol_waveform_last_fetch = ago(10.0);
            bench.frames(3);
            assert_eq!(bench.sent(), nothing, "{tab:?}");
        }
        bench.app.select(AppTab::Device(SCOPE));
        bench.frame();
        assert_eq!(bench.sent(), [refresh]);

        // None while the scope is connecting or failed, though its snapshot reports the shown
        // channels on.
        let error = "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)";
        for reported in [
            ConnectionState::Error(error.into()),
            ConnectionState::Connecting,
        ] {
            let mut bench = Bench::scope(size, &[]);
            bench.app.rigol_waveform_live = true;
            let event = RigolEvent::ConnectionStateChanged(reported.clone());
            from_scope(&mut bench, event);
            assert!(bench.app.rigol_snapshot.is_some(), "{reported:?}");
            bench.app.rigol_waveform_last_fetch = ago(10.0);
            bench.frames(3);
            assert_eq!(bench.sent(), nothing, "{reported:?}");
        }

        // The focus channel reported off on the scope's page: its waveform goes, the status is
        // idle without error, nothing is sent. Changed in the snapshot by hand, so that only the
        // frame acts.
        let focus_off = |page: AppTab| {
            let mut bench = Bench::scope(size, &[]);
            bench.app.select(page);
            bench.frame();
            let app = &mut bench.app;
            app.rigol_waveform_live = true;
            app.rigol_snapshot.as_mut().unwrap().channels[0].enabled = Field::ok(false);
            app.rigol_waveform_status = WaveformStatus::Error;
            app.rigol_waveform_error = Some("Waveform refresh failed".to_string());
            app.rigol_waveform_last_fetch = ago(10.0);
            assert_eq!(app.rigol_waveform_channel, 1);
            bench.frame();
            bench
        };
        let mut bench = focus_off(AppTab::Device(SCOPE));
        assert_eq!(bench.sent(), nothing, "the focus channel off");
        let app = &bench.app;
        assert!(app.rigol_waveforms[0].is_none() && app.rigol_waveforms[1].is_some());
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Idle);
        assert_eq!(app.rigol_waveform_error, None);
        // Another page: untouched.
        let mut bench = focus_off(AppTab::Device(METER));
        assert_eq!(
            bench.sent(),
            nothing,
            "the focus channel off, the meter's page"
        );
        let app = &bench.app;
        assert!(app.rigol_waveforms[..2].iter().all(Option::is_some));
        assert_eq!(app.rigol_waveform_status, WaveformStatus::Error);
        let waveform_error = app.rigol_waveform_error.as_deref();
        assert_eq!(waveform_error, Some("Waveform refresh failed"));

        // The plot's hover: true while the pointer is over the plot, false after any other frame.
        let mut bench = Bench::scope(size, &[]);
        let plot = bench.rect("scope.plot").center();
        let toolbar = bench.rect("scope.region.toolbar").center();
        bench.step(vec![Event::PointerMoved(plot)], FRAME_DT);
        assert!(bench.app.rigol_waveform_plot_hovered);
        bench.step(vec![Event::PointerMoved(toolbar)], FRAME_DT);
        assert!(!bench.app.rigol_waveform_plot_hovered);
        bench.app.rigol_waveform_plot_hovered = true;
        bench.frame();
        assert!(
            !bench.app.rigol_waveform_plot_hovered,
            "the pointer on the toolbar"
        );
        // Another page draws no plot: the frame alone puts it back.
        bench.app.select(AppTab::Device(METER));
        bench.frame();
        bench.app.rigol_waveform_plot_hovered = true;
        bench.frame();
        assert!(!bench.app.rigol_waveform_plot_hovered, "the meter's page");
        assert_eq!(bench.sent(), nothing);
    }

    #[test]
    fn default_waveform_cursor_values_land_inside_ranges() {
        let waveform = RigolWaveform {
            channel: 1,
            points: vec![[-0.5, -2.0], [0.0, 0.0], [0.5, 4.0]],
            sample_count: 3,
            x_increment: 0.5,
            y_increment: 2.0,
            x_origin: -0.5,
            y_origin: -2.0,
            fetched_at: SystemTime::UNIX_EPOCH,
        };

        let Some((time_cursors, voltage_cursors)) =
            default_rigol_waveform_cursor_values(Some(&waveform))
        else {
            panic!("expected default cursor values");
        };

        assert!(time_cursors[0] > -0.5 && time_cursors[0] < 0.5);
        assert!(time_cursors[1] > time_cursors[0] && time_cursors[1] < 0.5);
        assert!(voltage_cursors[0] > -2.0 && voltage_cursors[0] < 4.0);
        assert!(voltage_cursors[1] > voltage_cursors[0] && voltage_cursors[1] < 4.0);
    }
}
