//! Application orchestration layer.
//!
//! `BenchControlApp` owns the egui-facing state, persists user settings, forwards
//! commands to device worker threads, and translates runtime events back into
//! UI-ready state.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, CentralPanel, ComboBox, Context, Layout, RichText, SidePanel, TopBottomPanel,
};
use image::ImageReader;
use rfd::FileDialog;
use time::{OffsetDateTime, macros::format_description};

use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::{
    AppSettings, copy_settings_once, load_settings, old_settings_path, save_settings, settings_path,
};
use crate::core::types::{AppTab, ConnectionState, UiMode};
use crate::devices::fnb58::model::Fnb58Reading;
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event, Fnb58RuntimeHandle};
use crate::devices::fnirsi::model::{FnirsiConfig, FnirsiSnapshot};
use crate::devices::fnirsi::runtime::{FnirsiCommand, FnirsiEvent, FnirsiRuntimeHandle};
use crate::devices::hanmatek::model::{HanmatekConfig, HanmatekSnapshot};
use crate::devices::hanmatek::runtime::{HanmatekCommand, HanmatekEvent, HanmatekRuntimeHandle};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, MAX_SECONDS_PER_DIV, MAX_VOLTS_PER_DIV,
    MIN_SECONDS_PER_DIV, MIN_VOLTS_PER_DIV, MeasurementSlotConfig, MemoryDepth, RigolConfig,
    RigolSnapshot, RigolWaveform, TriggerSlope, TriggerSource, TriggerSweep, format_compact_number,
    step_scale_125, step_trigger_level,
};
use crate::devices::rigol::runtime::{RigolCommand, RigolEvent, RigolRuntimeHandle};
use crate::transport::hid::HidDeviceSummary;
use crate::ui;
use crate::ui::card_layout::{CardLayouts, LayoutPreset};
use crate::ui::fnb58::TrendQuantity;
use crate::ui::theme;

pub(crate) mod capture;
pub(crate) mod consoles;
pub(crate) mod demo;
pub(crate) mod supplies;

pub use capture::DevOptions;

const MAX_CONSOLE_HISTORY: usize = 80;

/// FNB58 trend history: 10 minutes of the 10 readings/s the worker emits.
const MAX_FNB58_HISTORY: usize = 6_000;

/// How long the startup preset keeps following window size changes (the OS
/// may shrink the initial viewport to fit the display after the first frame).
const STARTUP_LAYOUT_SETTLE_SECS: f64 = 1.0;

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
    /// When `true`, the next frame will use `current_pos()` and disable
    /// egui's window constraint to force cards to their stored positions.
    /// Set on startup, Apply Preset, and Load Profile.
    pub(crate) card_layout_force_reposition: bool,
    /// Preset picked in the sidebar; built next frame for the real window size.
    pub(crate) layout_preset_request: Option<LayoutPreset>,
    /// Startup preset and the card area it was last built for.
    startup_layout: Option<(LayoutPreset, egui::Rect)>,
    /// `egui` time of the first frame that showed the Classic UI in this
    /// session; the startup preset settles relative to it.
    classic_since: Option<f64>,
    /// Demo mode (`BCP_DEMO`): sample data, settings neither read nor saved.
    demo: Option<capture::DemoVariant>,
    /// Pending one-shot capture of the window (`BCP_CAPTURE`).
    capture: Option<capture::Capture>,
    /// Test builds only: what the next `pick_save_file` returns instead of asking; `Some(None)` is
    /// Cancel. Taken by that call.
    #[cfg(test)]
    pub(crate) save_file_answer: Option<Option<PathBuf>>,
    /// Style of the Classic interface, as `ui::theme::apply_theme` set it.
    classic_style: Arc<egui::Style>,
    /// Style of the new interface.
    console_style: Arc<egui::Style>,
    /// Interface whose style egui has at the moment.
    styled_for: Option<UiMode>,
    /// Smallest window size last sent to the window, in egui points, with
    /// the zoom it was sent at (the window turns it into pixels with that zoom).
    pub(crate) min_size_sent: Option<(egui::Vec2, f32)>,
    pub(crate) status: String,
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
    pub(crate) rigol_waveform_auto_fit: bool,
    pub(crate) rigol_waveform_user_panned: bool,
    pub(crate) rigol_channel_scale_inputs: [String; 4],
    pub(crate) rigol_channel_offset_inputs: [String; 4],
    pub(crate) rigol_timebase_scale_input: String,
    pub(crate) rigol_timebase_offset_input: String,
    pub(crate) rigol_trigger_source_channel: u8,
    pub(crate) rigol_trigger_level_input: String,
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
    // Hanmatek
    pub(crate) hanmatek_runtime: HanmatekRuntimeHandle,
    pub(crate) hanmatek_connection: ConnectionState,
    pub(crate) hanmatek_ports: Vec<String>,
    pub(crate) hanmatek_snapshot: Option<HanmatekSnapshot>,
    pub(crate) hanmatek_voltage_input: String,
    pub(crate) hanmatek_current_input: String,
    pub(crate) hanmatek_ovp_input: String,
    pub(crate) hanmatek_ocp_input: String,
    pub(crate) hanmatek_opp_input: String,
    // FNIRSI IPS3608
    pub(crate) fnirsi_runtime: FnirsiRuntimeHandle,
    pub(crate) fnirsi_connection: ConnectionState,
    pub(crate) fnirsi_ports: Vec<String>,
    pub(crate) fnirsi_snapshot: Option<FnirsiSnapshot>,
    pub(crate) fnirsi_voltage_input: String,
    pub(crate) fnirsi_current_input: String,
    pub(crate) fnirsi_ovp_input: String,
    pub(crate) fnirsi_ocp_input: String,
    pub(crate) fnirsi_opp_input: String,
    /// By `SupplyKind::index`: a snapshot arrived since this supply last connected.
    pub(crate) supply_fresh: [bool; 2],
    /// By `SupplyKind::index`: the last 15 minutes of readings, oldest first, for the trend.
    pub(crate) supply_history: [VecDeque<supplies::SupplySample>; 2],
    // FNIRSI FNB58
    pub(crate) fnb58_runtime: Fnb58RuntimeHandle,
    pub(crate) fnb58_connection: ConnectionState,
    pub(crate) fnb58_devices: Vec<HidDeviceSummary>,
    pub(crate) fnb58_reading: Option<Fnb58Reading>,
    /// Readings since connect, oldest first, for the trend plot.
    pub(crate) fnb58_history: VecDeque<Fnb58Reading>,
    pub(crate) fnb58_trend_quantity: TrendQuantity,
    pub(crate) fnb58_trend_window_s: f64,
    pub(crate) fnb58_recording: Option<RecordingStatus>,
    /// The last recording the worker ended, kept for the Recording section when `fnb58_recording`
    /// becomes `None`; replaced when the next one ends. Classic does not read it.
    pub(crate) fnb58_last_recording: Option<RecordingStatus>,
    // New interface
    pub(crate) console: ui::console::ConsoleState,
}

impl BenchControlApp {
    pub fn new(cc: &eframe::CreationContext<'_>, dev: DevOptions) -> Self {
        ui::theme::apply_theme(&cc.egui_ctx);
        let classic_style = cc.egui_ctx.style();

        // Demo mode never reads or writes the settings file, nor copies the old one.
        let mut startup_log = Vec::new();
        let mut settings = if dev.demo.is_some() {
            AppSettings::default()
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
            match load_settings() {
                Ok(settings) => settings,
                Err(error) => {
                    startup_log.push((LogLevel::Warn, format!("Using default settings: {error}")));
                    AppSettings::default()
                }
            }
        };
        if let Some(ui_mode) = dev.ui {
            settings.ui_mode = ui_mode;
        }
        if let Some(tab) = dev.tab {
            settings.selected_tab = tab;
        }

        // Demo mode gets runtimes without a worker thread, so that nothing in
        // it (Connect, Scan, an output control) can reach an instrument.
        let ctx = &cc.egui_ctx;
        let demo = dev.demo.is_some();
        let (rigol_runtime, hanmatek_runtime, fnirsi_runtime, fnb58_runtime) = if demo {
            (
                RigolRuntimeHandle::idle(),
                HanmatekRuntimeHandle::idle(),
                FnirsiRuntimeHandle::idle(),
                Fnb58RuntimeHandle::idle(),
            )
        } else {
            (
                RigolRuntimeHandle::spawn(ctx.clone()),
                HanmatekRuntimeHandle::spawn(ctx.clone()),
                FnirsiRuntimeHandle::spawn(ctx.clone()),
                Fnb58RuntimeHandle::spawn(ctx.clone()),
            )
        };

        let mut app = Self {
            settings,
            settings_dirty: false,
            card_layout_force_reposition: true,
            layout_preset_request: None,
            startup_layout: None,
            classic_since: None,
            demo: dev.demo,
            capture: dev.capture.map(capture::Capture::new),
            #[cfg(test)]
            save_file_answer: None,
            classic_style,
            console_style: Arc::new(ui::console::theme::console_style(&egui::Style::default())),
            styled_for: None,
            min_size_sent: None,
            status: "Ready".to_string(),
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
            rigol_waveform_auto_fit: true,
            rigol_waveform_user_panned: false,
            rigol_channel_scale_inputs: std::array::from_fn(|_| String::new()),
            rigol_channel_offset_inputs: std::array::from_fn(|_| String::new()),
            rigol_timebase_scale_input: String::new(),
            rigol_timebase_offset_input: String::new(),
            rigol_trigger_source_channel: 1,
            rigol_trigger_level_input: String::new(),
            rigol_pending_steps: Vec::new(),
            rigol_plot_scroll: egui::Vec2::ZERO,
            rigol_waveform_screen_view: true,
            screenshot_texture: None,
            screenshot_status: ScreenshotStatus::Idle,
            screenshot_error: None,
            screenshot_last_fetch: None,
            screenshot_auto_refresh: false,
            screenshot_png_cache: None,
            hanmatek_runtime,
            hanmatek_connection: ConnectionState::Disconnected,
            hanmatek_ports: Vec::new(),
            hanmatek_snapshot: None,
            hanmatek_voltage_input: String::new(),
            hanmatek_current_input: String::new(),
            hanmatek_ovp_input: String::new(),
            hanmatek_ocp_input: String::new(),
            hanmatek_opp_input: String::new(),
            fnirsi_runtime,
            fnirsi_connection: ConnectionState::Disconnected,
            fnirsi_ports: Vec::new(),
            fnirsi_snapshot: None,
            fnirsi_voltage_input: String::new(),
            fnirsi_current_input: String::new(),
            fnirsi_ovp_input: String::new(),
            fnirsi_ocp_input: String::new(),
            fnirsi_opp_input: String::new(),
            supply_fresh: [false; 2],
            supply_history: [VecDeque::new(), VecDeque::new()],
            fnb58_runtime,
            fnb58_connection: ConnectionState::Disconnected,
            fnb58_devices: Vec::new(),
            fnb58_reading: None,
            fnb58_history: VecDeque::new(),
            fnb58_trend_quantity: TrendQuantity::Current,
            fnb58_trend_window_s: 60.0,
            fnb58_recording: None,
            fnb58_last_recording: None,
            console: Default::default(),
        };

        // Always start with the standard preset, built for the real window
        // size on the first frames. A startup profile overrides this if
        // configured. The user's TOML positions are intentionally NOT reused
        // for initial placement — they are only updated as the user
        // drags/resizes during the session. This avoids stale positions from
        // old app versions.
        app.settings.card_layouts =
            if let Some(layouts) = app.settings.layout_profiles.startup_layouts() {
                layouts
            } else {
                app.startup_layout = Some((LayoutPreset::Standard, egui::Rect::NOTHING));
                CardLayouts::factory_default()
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
            None => {
                app.rigol_runtime.send(RigolCommand::SetMeasurementSlots(
                    app.settings.rigol_measurement_slots.clone(),
                ));
                app.hanmatek_runtime.send(HanmatekCommand::RefreshPorts);
                app.fnirsi_runtime.send(FnirsiCommand::RefreshPorts);
                app.fnb58_runtime.send(Fnb58Command::RefreshDevices);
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

    /// Advance a pending window capture; called at the end of every frame.
    fn step_capture(&mut self, ctx: &Context) {
        if let Some(capture) = &mut self.capture {
            capture.step(ctx);
        }
    }

    /// Give egui the style of the interface that is shown. Both theme slots
    /// get it, so the look survives a light/dark switch of the system.
    fn sync_style(&mut self, ctx: &Context) {
        let mode = self.settings.ui_mode;
        if self.styled_for == Some(mode) {
            return;
        }
        let style = match mode {
            UiMode::Classic => self.classic_style.clone(),
            UiMode::New => self.console_style.clone(),
        };
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);
        self.styled_for = Some(mode);
    }

    /// Keep the window's minimum size right for the interface that is shown
    /// at the current zoom; sent again when the size or the zoom changes.
    fn sync_min_size(&mut self, ctx: &Context) {
        let zoom = ctx.zoom_factor();
        let size = consoles::min_window_size(self.settings.ui_mode, zoom);
        if self.min_size_sent != Some((size, zoom)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
            self.min_size_sent = Some((size, zoom));
        }
    }

    fn hanmatek_output_live(&self) -> bool {
        let output = self.hanmatek_snapshot.as_ref().map(|s| s.output_enabled);
        output_is_live(&self.hanmatek_connection, output)
    }

    fn fnirsi_output_live(&self) -> bool {
        let output = self.fnirsi_snapshot.as_ref().map(|s| s.output_enabled);
        output_is_live(&self.fnirsi_connection, output)
    }

    /// Whether "All outputs off" has anything to switch off.
    pub(crate) fn any_output_live(&self) -> bool {
        self.hanmatek_output_live() || self.fnirsi_output_live()
    }

    /// Switch off the output of every connected supply that has it on.
    pub(crate) fn all_outputs_off(&mut self) {
        let (hanmatek, fnirsi) = (self.hanmatek_output_live(), self.fnirsi_output_live());
        if hanmatek {
            self.set_hanmatek_output(false);
        }
        if fnirsi {
            self.set_fnirsi_output(false);
        }
        if hanmatek || fnirsi {
            self.record("app", LogLevel::Info, "All outputs off");
        }
    }

    /// Switch between the Classic and the new interface.
    pub(crate) fn set_ui_mode(&mut self, mode: UiMode) {
        if self.settings.ui_mode != mode {
            self.settings.ui_mode = mode;
            self.mark_settings_dirty();
        }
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
            self.status = "Enter a Rigol host or IP address first.".to_string();
            let message = self.status.clone();
            self.record("rigol", LogLevel::Warn, message);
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
            self.status = "No visible enabled waveform channels.".to_string();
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

    pub(crate) fn apply_rigol_channel_scale(&mut self, channel: u8) {
        let Some(index) = rigol_channel_index(channel) else {
            return;
        };
        match self.rigol_channel_scale_inputs[index].trim().parse::<f64>() {
            Ok(value) => self
                .rigol_runtime
                .send(RigolCommand::SetChannelScale { channel, value }),
            Err(error) => self.report_parse_error(&format!("CH{channel} scale"), error),
        }
    }

    pub(crate) fn apply_rigol_channel_offset(&mut self, channel: u8) {
        let Some(index) = rigol_channel_index(channel) else {
            return;
        };
        match self.rigol_channel_offset_inputs[index]
            .trim()
            .parse::<f64>()
        {
            Ok(value) => self
                .rigol_runtime
                .send(RigolCommand::SetChannelOffset { channel, value }),
            Err(error) => self.report_parse_error(&format!("CH{channel} offset"), error),
        }
    }

    pub(crate) fn apply_rigol_timebase_scale(&mut self) {
        match self.rigol_timebase_scale_input.trim().parse::<f64>() {
            Ok(value) => self
                .rigol_runtime
                .send(RigolCommand::SetTimebaseScale(value)),
            Err(error) => self.report_parse_error("timebase scale", error),
        }
    }

    pub(crate) fn apply_rigol_timebase_offset(&mut self) {
        match self.rigol_timebase_offset_input.trim().parse::<f64>() {
            Ok(value) => self
                .rigol_runtime
                .send(RigolCommand::SetTimebaseOffset(value)),
            Err(error) => self.report_parse_error("timebase offset", error),
        }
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

    pub(crate) fn apply_rigol_trigger_level(&mut self) {
        match self.rigol_trigger_level_input.trim().parse::<f64>() {
            Ok(value) => self
                .rigol_runtime
                .send(RigolCommand::SetTriggerLevel(value)),
            Err(error) => self.report_parse_error("trigger level", error),
        }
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
            .map_or(true, |last| last != cmd)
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
            self.status = "No screenshot to save. Fetch one first.".to_string();
            return;
        };
        let Some(path) = self.pick_save_file("rigol-screenshot.png") else {
            return;
        };
        match std::fs::write(&path, &png_data) {
            Ok(()) => {
                self.status = format!("Screenshot saved to {}", path.display());
                self.record(
                    "rigol",
                    LogLevel::Info,
                    format!("Screenshot saved to {}", path.display()),
                );
            }
            Err(error) => {
                self.status = format!("Failed to save screenshot: {error}");
                self.record("rigol", LogLevel::Error, self.status.clone());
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

    fn seed_rigol_inputs(&mut self, snapshot: &RigolSnapshot) {
        for channel in &snapshot.channels {
            if let Some(index) = rigol_channel_index(channel.channel) {
                if self.rigol_channel_scale_inputs[index].is_empty() {
                    if let Some(value) = channel.scale_volts.value {
                        self.rigol_channel_scale_inputs[index] = format_compact_number(value);
                    }
                }
                if self.rigol_channel_offset_inputs[index].is_empty() {
                    if let Some(value) = channel.offset_volts.value {
                        self.rigol_channel_offset_inputs[index] = format_compact_number(value);
                    }
                }
            }
        }

        if self.rigol_timebase_scale_input.is_empty() {
            if let Some(value) = snapshot.timebase.scale_seconds.value {
                self.rigol_timebase_scale_input = format_compact_number(value);
            }
        }
        if self.rigol_timebase_offset_input.is_empty() {
            if let Some(value) = snapshot.timebase.offset_seconds.value {
                self.rigol_timebase_offset_input = format_compact_number(value);
            }
        }
        if self.rigol_trigger_level_input.is_empty() {
            if let Some(value) = snapshot.trigger.level_volts.value {
                self.rigol_trigger_level_input = format_compact_number(value);
            }
        }
        if let Some(source) = snapshot.trigger.source.value.as_ref() {
            if let Some(channel) = parse_channel_token(&source.to_string()) {
                self.rigol_trigger_source_channel = channel;
            }
        }
    }

    fn clear_rigol_inputs(&mut self) {
        self.rigol_channel_scale_inputs.fill(String::new());
        self.rigol_channel_offset_inputs.fill(String::new());
        self.rigol_timebase_scale_input.clear();
        self.rigol_timebase_offset_input.clear();
        self.rigol_trigger_level_input.clear();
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
                    "rigol",
                    LogLevel::Error,
                    format!("Screenshot decode failed: {error}"),
                );
            }
        }
    }

    // --- Hanmatek ---

    pub(crate) fn refresh_hanmatek_ports(&mut self) {
        self.hanmatek_runtime.send(HanmatekCommand::RefreshPorts);
    }

    pub(crate) fn connect_hanmatek(&mut self) {
        let config = HanmatekConfig {
            port: self.settings.hanmatek_port.trim().to_string(),
            baud: self.settings.hanmatek_baud,
            slave: self.settings.hanmatek_slave,
            timeout_ms: self.settings.hanmatek_timeout_ms,
        };
        if config.port.is_empty() {
            self.status = "Choose a Hanmatek serial port first.".to_string();
            let message = self.status.clone();
            self.record("hanmatek", LogLevel::Warn, message);
            return;
        }
        self.hanmatek_runtime.send(HanmatekCommand::Connect(config));
    }

    pub(crate) fn disconnect_hanmatek(&mut self) {
        self.hanmatek_runtime.send(HanmatekCommand::Disconnect);
    }

    pub(crate) fn refresh_hanmatek(&mut self) {
        self.hanmatek_runtime.send(HanmatekCommand::RefreshNow);
    }

    pub(crate) fn apply_hanmatek_voltage(&mut self) {
        match self.hanmatek_voltage_input.trim().parse::<f32>() {
            Ok(value) => self
                .hanmatek_runtime
                .send(HanmatekCommand::SetVoltage(value)),
            Err(error) => self.report_parse_error("voltage setpoint", error),
        }
    }

    pub(crate) fn apply_hanmatek_current(&mut self) {
        match self.hanmatek_current_input.trim().parse::<f32>() {
            Ok(value) => self
                .hanmatek_runtime
                .send(HanmatekCommand::SetCurrent(value)),
            Err(error) => self.report_parse_error("current setpoint", error),
        }
    }

    pub(crate) fn apply_hanmatek_ovp(&mut self) {
        match self.hanmatek_ovp_input.trim().parse::<f32>() {
            Ok(value) => self.hanmatek_runtime.send(HanmatekCommand::SetOvp(value)),
            Err(error) => self.report_parse_error("OVP", error),
        }
    }

    pub(crate) fn apply_hanmatek_ocp(&mut self) {
        match self.hanmatek_ocp_input.trim().parse::<f32>() {
            Ok(value) => self.hanmatek_runtime.send(HanmatekCommand::SetOcp(value)),
            Err(error) => self.report_parse_error("OCP", error),
        }
    }

    pub(crate) fn apply_hanmatek_opp(&mut self) {
        match self.hanmatek_opp_input.trim().parse::<f32>() {
            Ok(value) => self.hanmatek_runtime.send(HanmatekCommand::SetOpp(value)),
            Err(error) => self.report_parse_error("OPP", error),
        }
    }

    pub(crate) fn set_hanmatek_output(&mut self, enabled: bool) {
        self.hanmatek_runtime
            .send(HanmatekCommand::SetOutput(enabled));
    }

    pub(crate) fn set_hanmatek_buzzer(&mut self, enabled: bool) {
        self.hanmatek_runtime
            .send(HanmatekCommand::SetBuzzer(enabled));
    }

    pub(crate) fn save_hanmatek_preset(&mut self, slot: u8) {
        if let Some(snapshot) = &self.hanmatek_snapshot {
            let preset = crate::devices::hanmatek::model::MemoryPreset {
                voltage: snapshot.voltage_setpoint,
                current: snapshot.current_setpoint,
            };
            self.hanmatek_runtime
                .send(HanmatekCommand::SavePreset(slot, preset));
        }
    }

    pub(crate) fn recall_hanmatek_preset(&mut self, slot: u8) {
        self.hanmatek_runtime
            .send(HanmatekCommand::RecallPreset(slot));
    }

    // --- FNIRSI IPS3608 ---

    pub(crate) fn refresh_fnirsi_ports(&mut self) {
        self.fnirsi_runtime.send(FnirsiCommand::RefreshPorts);
    }

    pub(crate) fn connect_fnirsi(&mut self) {
        let config = FnirsiConfig {
            port: self.settings.fnirsi_port.trim().to_string(),
            timeout_ms: self.settings.fnirsi_timeout_ms,
        };
        if config.port.is_empty() {
            self.status = "Choose an IPS3608 serial port first.".to_string();
            let message = self.status.clone();
            self.record("fnirsi", LogLevel::Warn, message);
            return;
        }
        self.fnirsi_runtime.send(FnirsiCommand::Connect(config));
    }

    pub(crate) fn disconnect_fnirsi(&mut self) {
        self.fnirsi_runtime.send(FnirsiCommand::Disconnect);
    }

    pub(crate) fn refresh_fnirsi(&mut self) {
        self.fnirsi_runtime.send(FnirsiCommand::RefreshNow);
    }

    pub(crate) fn apply_fnirsi_voltage(&mut self) {
        match self.fnirsi_voltage_input.trim().parse::<f32>() {
            Ok(value) => self.fnirsi_runtime.send(FnirsiCommand::SetVoltage(value)),
            Err(error) => self.report_parse_error("voltage setpoint", error),
        }
    }

    pub(crate) fn apply_fnirsi_current(&mut self) {
        match self.fnirsi_current_input.trim().parse::<f32>() {
            Ok(value) => self.fnirsi_runtime.send(FnirsiCommand::SetCurrent(value)),
            Err(error) => self.report_parse_error("current setpoint", error),
        }
    }

    pub(crate) fn apply_fnirsi_ovp(&mut self) {
        match self.fnirsi_ovp_input.trim().parse::<f32>() {
            Ok(value) => self.fnirsi_runtime.send(FnirsiCommand::SetOvp(value)),
            Err(error) => self.report_parse_error("OVP", error),
        }
    }

    pub(crate) fn apply_fnirsi_ocp(&mut self) {
        match self.fnirsi_ocp_input.trim().parse::<f32>() {
            Ok(value) => self.fnirsi_runtime.send(FnirsiCommand::SetOcp(value)),
            Err(error) => self.report_parse_error("OCP", error),
        }
    }

    pub(crate) fn apply_fnirsi_opp(&mut self) {
        match self.fnirsi_opp_input.trim().parse::<f32>() {
            Ok(value) => self.fnirsi_runtime.send(FnirsiCommand::SetOpp(value)),
            Err(error) => self.report_parse_error("OPP", error),
        }
    }

    pub(crate) fn set_fnirsi_output(&mut self, enabled: bool) {
        self.fnirsi_runtime.send(FnirsiCommand::SetOutput(enabled));
    }

    pub(crate) fn save_fnirsi_preset(&mut self, slot: u8) {
        if let Some(snapshot) = &self.fnirsi_snapshot {
            let preset = crate::devices::fnirsi::model::MemoryPreset {
                voltage: snapshot.voltage_setpoint,
                current: snapshot.current_setpoint,
            };
            self.fnirsi_runtime
                .send(FnirsiCommand::SavePreset(slot, preset));
        }
    }

    pub(crate) fn recall_fnirsi_preset(&mut self, slot: u8) {
        self.fnirsi_runtime.send(FnirsiCommand::RecallPreset(slot));
    }

    fn seed_fnirsi_inputs(&mut self, snapshot: &FnirsiSnapshot) {
        if self.fnirsi_voltage_input.is_empty() {
            self.fnirsi_voltage_input = format!("{:.2}", snapshot.voltage_setpoint);
        }
        if self.fnirsi_current_input.is_empty() {
            self.fnirsi_current_input = format!("{:.3}", snapshot.current_setpoint);
        }
        if self.fnirsi_ovp_input.is_empty() {
            self.fnirsi_ovp_input = format!("{:.2}", snapshot.ovp);
        }
        if self.fnirsi_ocp_input.is_empty() {
            self.fnirsi_ocp_input = format!("{:.3}", snapshot.ocp);
        }
        if self.fnirsi_opp_input.is_empty() {
            self.fnirsi_opp_input = format!("{:.1}", snapshot.opp);
        }
    }

    // --- FNIRSI FNB58 ---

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

    fn report_parse_error(&mut self, label: &str, error: impl std::fmt::Display) {
        self.status = format!("Invalid {label}: {error}");
        let message = self.status.clone();
        self.record("app", LogLevel::Warn, message);
    }

    fn seed_hanmatek_inputs(&mut self, snapshot: &HanmatekSnapshot) {
        if self.hanmatek_voltage_input.is_empty() {
            self.hanmatek_voltage_input = format!("{:.2}", snapshot.voltage_setpoint);
        }
        if self.hanmatek_current_input.is_empty() {
            self.hanmatek_current_input = format!("{:.3}", snapshot.current_setpoint);
        }
        if self.hanmatek_ovp_input.is_empty() {
            self.hanmatek_ovp_input = format!("{:.2}", snapshot.ovp);
        }
        if self.hanmatek_ocp_input.is_empty() {
            self.hanmatek_ocp_input = format!("{:.2}", snapshot.ocp);
        }
        if self.hanmatek_opp_input.is_empty() {
            self.hanmatek_opp_input = format!("{:.2}", snapshot.opp);
        }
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
                    self.status = format!("Rigol {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("rigol", LogLevel::Error, message);
                            self.forget_moved_scope_view();
                        }
                        ConnectionState::Connected => {
                            self.record("rigol", LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record("rigol", LogLevel::Info, "Disconnected");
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
                            self.clear_rigol_inputs();
                        }
                        ConnectionState::Connecting => {
                            self.record("rigol", LogLevel::Info, "Connecting");
                        }
                    }
                    self.rigol_connection = state;
                }
                RigolEvent::SnapshotUpdated(snapshot) => {
                    // The readback after a sent step replaces it.
                    self.rigol_pending_steps.retain(|pending| !pending.sent);
                    self.seed_rigol_inputs(&snapshot);
                    self.status = "Rigol status refreshed.".to_string();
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
                    self.rigol_snapshot = Some(snapshot);
                }
                RigolEvent::WaveformsUpdated(waveforms) => {
                    for waveform in waveforms {
                        self.status = format!("Rigol waveform updated for CH{}", waveform.channel);
                        if let Some(index) = rigol_channel_index(waveform.channel) {
                            self.rigol_waveforms[index] = Some(waveform);
                        }
                    }
                    self.sync_rigol_waveform_cursors();
                    if !self.rigol_waveform_user_panned {
                        self.rigol_waveform_auto_fit = true;
                    }
                    self.rigol_waveform_status = WaveformStatus::Ready;
                    self.rigol_waveform_error = None;
                    self.rigol_waveform_last_fetch = Some(Instant::now());
                }
                RigolEvent::WaveformError(message) => {
                    self.rigol_waveform_status = WaveformStatus::Error;
                    self.rigol_waveform_error = Some(message.clone());
                    self.status = message.clone();
                    self.record("rigol", LogLevel::Error, message);
                }
                RigolEvent::ScreenshotFetched(data) => {
                    self.status = "Screenshot fetched.".to_string();
                    self.record(
                        "rigol",
                        LogLevel::Info,
                        format!("Screenshot fetched ({} bytes)", data.len()),
                    );
                    self.decode_screenshot_png(ctx, data);
                }
                RigolEvent::ScreenshotError(message) => {
                    self.screenshot_status = ScreenshotStatus::Error;
                    self.screenshot_error = Some(message.clone());
                    self.status = message.clone();
                    self.record("rigol", LogLevel::Error, message);
                }
                RigolEvent::ConsoleResult {
                    command,
                    response,
                    error,
                } => {
                    self.push_console_entry(command.clone(), response.clone(), error.clone());
                    if let Some(error) = error {
                        self.status = format!("Rigol command failed: {error}");
                        self.record("rigol", LogLevel::Error, format!("{command}: {error}"));
                    } else if let Some(response) = response {
                        self.status = "Rigol command completed.".to_string();
                        self.record("rigol", LogLevel::Info, format!("{command} -> {response}"));
                    }
                }
                RigolEvent::FileSaved { kind, path } => {
                    self.status = format!("{kind} saved.");
                    self.record(
                        "rigol",
                        LogLevel::Info,
                        format!("{kind} saved to {}", path.display()),
                    );
                }
                RigolEvent::Notice(message) => {
                    self.status = message.clone();
                    self.record("rigol", LogLevel::Info, message);
                }
            }
        }

        // Several snapshots of one supply in one frame give one history entry, the newest.
        let mut hanmatek_sampled = false;
        while let Ok(event) = self.hanmatek_runtime.receiver().try_recv() {
            match event {
                HanmatekEvent::ConnectionStateChanged(state) => {
                    self.status = format!("Hanmatek {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("hanmatek", LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.supply_fresh[supplies::SupplyKind::Hanmatek.index()] = false;
                            self.supply_history[supplies::SupplyKind::Hanmatek.index()].clear();
                            hanmatek_sampled = false;
                            self.record("hanmatek", LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record("hanmatek", LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record("hanmatek", LogLevel::Info, "Connecting");
                        }
                    }
                    self.hanmatek_connection = state;
                }
                HanmatekEvent::PortsUpdated(ports) => {
                    self.hanmatek_ports = ports;
                    self.status = "Serial port list refreshed.".to_string();
                }
                HanmatekEvent::SnapshotUpdated(snapshot) => {
                    if self.hanmatek_snapshot.is_none() {
                        self.seed_hanmatek_inputs(&snapshot);
                    }
                    self.hanmatek_snapshot = Some(snapshot);
                    self.supply_fresh[supplies::SupplyKind::Hanmatek.index()] = true;
                    hanmatek_sampled = true;
                    self.status = "Hanmatek status updated.".to_string();
                }
                HanmatekEvent::Notice(message) => {
                    self.status = message.clone();
                    self.record("hanmatek", LogLevel::Info, message);
                }
            }
        }
        if hanmatek_sampled {
            let now = ctx.input(|input| input.time);
            self.record_supply_sample(supplies::SupplyKind::Hanmatek, now);
        }

        let mut fnirsi_sampled = false;
        while let Ok(event) = self.fnirsi_runtime.receiver().try_recv() {
            match event {
                FnirsiEvent::ConnectionStateChanged(state) => {
                    self.status = format!("IPS3608 {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("fnirsi", LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.supply_fresh[supplies::SupplyKind::Fnirsi.index()] = false;
                            self.supply_history[supplies::SupplyKind::Fnirsi.index()].clear();
                            fnirsi_sampled = false;
                            self.record("fnirsi", LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record("fnirsi", LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record("fnirsi", LogLevel::Info, "Connecting");
                        }
                    }
                    self.fnirsi_connection = state;
                }
                FnirsiEvent::PortsUpdated { ports, detected } => {
                    self.fnirsi_ports = ports;
                    self.status = "Serial port list refreshed.".to_string();
                    if let Some(port) = detected
                        && self.settings.fnirsi_port.trim().is_empty()
                    {
                        self.record(
                            "fnirsi",
                            LogLevel::Info,
                            format!("Detected IPS3608 on {port}"),
                        );
                        self.settings.fnirsi_port = port;
                        self.mark_settings_dirty();
                    }
                }
                FnirsiEvent::SnapshotUpdated(snapshot) => {
                    if self.fnirsi_snapshot.is_none() {
                        self.seed_fnirsi_inputs(&snapshot);
                    }
                    self.fnirsi_snapshot = Some(snapshot);
                    self.supply_fresh[supplies::SupplyKind::Fnirsi.index()] = true;
                    fnirsi_sampled = true;
                    self.status = "IPS3608 status updated.".to_string();
                }
                FnirsiEvent::Notice(message) => {
                    self.status = message.clone();
                    self.record("fnirsi", LogLevel::Info, message);
                }
            }
        }
        if fnirsi_sampled {
            let now = ctx.input(|input| input.time);
            self.record_supply_sample(supplies::SupplyKind::Fnirsi, now);
        }

        while let Ok(event) = self.fnb58_runtime.receiver().try_recv() {
            match event {
                Fnb58Event::ConnectionStateChanged(state) => {
                    self.status = format!("FNB58 {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("fnb58", LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            // Reading times restart at zero for every session.
                            self.fnb58_history.clear();
                            self.record("fnb58", LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record("fnb58", LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record("fnb58", LogLevel::Info, "Connecting");
                        }
                    }
                    self.fnb58_connection = state;
                }
                Fnb58Event::DevicesUpdated(devices) => {
                    if self.fnb58_devices.is_empty() {
                        for device in &devices {
                            let message = format!("Detected FNB58 (serial {})", device.serial);
                            self.record("fnb58", LogLevel::Info, message);
                        }
                    }
                    self.status = format!("Found {} FNB58 meter(s).", devices.len());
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
                    self.status = message.clone();
                    self.record("fnb58", LogLevel::Info, message);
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

    fn persist_settings_if_needed(&mut self) {
        if !self.settings_dirty {
            return;
        }
        if self.is_demo() {
            self.settings_dirty = false;
            return;
        }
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

    /// Build a pending layout preset for `card_area`, the window region left
    /// free by the sidebar and status bar. `classic_since` is the time of the
    /// first Classic frame; the app may have started in the new UI.
    fn apply_layout_preset(&mut self, ctx: &Context, card_area: egui::Rect, classic_since: f64) {
        let preset = if let Some(preset) = self.layout_preset_request.take() {
            self.startup_layout = None;
            preset
        } else if let Some((preset, built_for)) = self.startup_layout {
            if startup_layout_settled(ctx.input(|i| i.time), classic_since) {
                self.startup_layout = None;
                return;
            }
            if built_for == card_area {
                return;
            }
            self.startup_layout = Some((preset, card_area));
            preset
        } else {
            return;
        };
        self.settings.card_layouts = CardLayouts::preset(preset, card_area);
        self.card_layout_force_reposition = true;
        ui::card_layout::reset_card_windows(ctx);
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

        let input = format_compact_number(next);
        match setting {
            SteppedSetting::ChannelScale(channel) => {
                if let Some(index) = rigol_channel_index(channel) {
                    self.rigol_channel_scale_inputs[index] = input;
                }
            }
            SteppedSetting::ChannelOffset(channel) => {
                if let Some(index) = rigol_channel_index(channel) {
                    self.rigol_channel_offset_inputs[index] = input;
                }
            }
            SteppedSetting::TimebaseScale => self.rigol_timebase_scale_input = input,
            SteppedSetting::TimebaseOffset => self.rigol_timebase_offset_input = input,
            SteppedSetting::TriggerLevel => self.rigol_trigger_level_input = input,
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

        if self.settings.selected_tab != AppTab::Rigol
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
        self.settle_supply_values(ctx);
        self.rigol_waveform_plot_hovered = false;

        self.sync_style(ctx);
        self.sync_min_size(ctx);
        if self.settings.ui_mode == UiMode::New {
            ui::console::show(self, ctx);
            self.persist_settings_if_needed();
            self.step_capture(ctx);
            return;
        }
        let now = ctx.input(|i| i.time);
        let classic_since = *self.classic_since.get_or_insert(now);

        // ── Sidebar navigation ──
        SidePanel::left("nav_panel")
            .exact_width(180.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("benchControlPlatform")
                            .strong()
                            .size(13.0)
                            .color(theme::ACCENT),
                    );
                });
                ui.add_space(4.0);
                ui.vertical_centered(|ui| {
                    theme::muted(ui, "Bench Control v0.5");
                });
                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);

                for tab in AppTab::ALL {
                    let is_selected = self.settings.selected_tab == tab;
                    let label =
                        RichText::new(format!("  {}  {}", tab.icon(), tab.label())).size(13.0);
                    let label = if is_selected {
                        label.color(theme::ACCENT).strong()
                    } else {
                        label.color(theme::MUTED)
                    };

                    let response = ui.add(
                        egui::Button::new(label)
                            .fill(if is_selected {
                                egui::Color32::from_rgb(40, 30, 24)
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(160.0, 32.0)),
                    );
                    if response.clicked() {
                        self.settings.selected_tab = tab;
                        self.mark_settings_dirty();
                    }
                }

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);

                // Connection indicators in sidebar
                theme::connection_indicator(ui, "Rigol", &self.rigol_connection);
                ui.add_space(4.0);
                theme::connection_indicator(ui, "Hanmatek", &self.hanmatek_connection);
                ui.add_space(4.0);
                theme::connection_indicator(ui, "IPS3608", &self.fnirsi_connection);
                ui.add_space(4.0);
                theme::connection_indicator(ui, "FNB58", &self.fnb58_connection);

                // ── Layout profiles ──
                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Layout Profiles")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                ui.add_space(4.0);

                ComboBox::from_id_salt("layout_preset")
                    .selected_text(RichText::new("Apply preset").size(11.0).color(theme::WARN))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for preset in LayoutPreset::ALL {
                            if ui
                                .selectable_label(false, preset.label())
                                .on_hover_text(preset.description())
                                .clicked()
                            {
                                self.layout_preset_request = Some(preset);
                                self.mark_settings_dirty();
                                ui.close_menu();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Rearrange all cards for the current window size");

                ui.add_space(6.0);

                let profile_count = self.settings.layout_profiles.slots.len();
                for slot in 0..profile_count {
                    let has_data = self.settings.layout_profiles.slots[slot].layouts.is_some();
                    let is_startup = self.settings.layout_profiles.startup_profile == Some(slot);
                    let name = self.settings.layout_profiles.slots[slot].name.clone();
                    ui.horizontal(|ui| {
                        ui.set_min_width(150.0);

                        // Star icon: toggle startup default
                        let star_color = if is_startup {
                            theme::ACCENT
                        } else {
                            theme::MUTED
                        };
                        let star_text = if is_startup { "\u{2605}" } else { "\u{2606}" };
                        let star_tip = if is_startup {
                            "This profile loads on startup. Click to unset."
                        } else if has_data {
                            "Set as startup default"
                        } else {
                            "Save a layout first to set as default"
                        };
                        if ui
                            .add_enabled(
                                has_data || is_startup,
                                egui::Button::new(
                                    RichText::new(star_text).size(12.0).color(star_color),
                                )
                                .frame(false),
                            )
                            .on_hover_text(star_tip)
                            .clicked()
                        {
                            self.settings.layout_profiles.toggle_startup(slot);
                            self.mark_settings_dirty();
                        }

                        ui.label(RichText::new(&name).size(11.0).color(if has_data {
                            theme::TEXT_SECONDARY
                        } else {
                            theme::MUTED
                        }));

                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            // Delete
                            if ui
                                .add_enabled(
                                    has_data,
                                    egui::Button::new(
                                        RichText::new("\u{00D7}").size(12.0).color(theme::ERROR),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Delete this profile")
                                .clicked()
                            {
                                self.settings.layout_profiles.delete_slot(slot);
                                self.mark_settings_dirty();
                            }
                            // Save
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Save").size(10.0).color(theme::ACCENT),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Save current layout to this slot")
                                .clicked()
                            {
                                self.settings
                                    .layout_profiles
                                    .save_to_slot(slot, &self.settings.card_layouts);
                                self.mark_settings_dirty();
                            }
                            // Load
                            if ui
                                .add_enabled(
                                    has_data,
                                    egui::Button::new(
                                        RichText::new("Load").size(10.0).color(theme::OK),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Restore layout from this profile")
                                .clicked()
                            {
                                if let Some(layouts) =
                                    self.settings.layout_profiles.load_from_slot(slot).cloned()
                                {
                                    self.settings.card_layouts = layouts;
                                    self.card_layout_force_reposition = true;
                                    self.startup_layout = None;
                                    ui::card_layout::reset_card_windows(ui.ctx());
                                    self.mark_settings_dirty();
                                }
                            }
                        });
                    });
                }

                // Bottom spacer
                ui.with_layout(Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if ui
                        .button(RichText::new("New UI").size(11.0))
                        .on_hover_text("Switch to the interface with fixed pages")
                        .clicked()
                    {
                        self.set_ui_mode(UiMode::New);
                    }
                });
            });

        // ── Bottom status bar ──
        // Added before the central panel so cards are laid out above it.
        TopBottomPanel::bottom("status_bar")
            .exact_height(28.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&self.status).small().color(theme::MUTED));
                });
            });

        self.apply_layout_preset(ctx, ctx.available_rect(), classic_since);

        // Added after the preset is built for the full card area; presets
        // reserve the bar height on the oscilloscope page themselves.
        if self.settings.selected_tab == AppTab::Rigol {
            ui::rigol::handle_shortcuts(self, ctx);
            ui::rigol::show_control_bar(self, ctx);
        }

        // ── Central content ──
        CentralPanel::default().show(ctx, |ui| {
            // Logs is the only tab that renders inline; others use floating card windows.
            if self.settings.selected_tab == AppTab::Logs {
                ui::logs::show(self, ui);
            }
        });

        match self.settings.selected_tab {
            AppTab::Overview => ui::overview::show(self, ctx),
            AppTab::Rigol => ui::rigol::show(self, ctx),
            AppTab::Hanmatek => ui::hanmatek::show(self, ctx),
            AppTab::Fnirsi => ui::fnirsi::show(self, ctx),
            AppTab::Fnb58 => ui::fnb58::show(self, ctx),
            AppTab::Logs => {} // rendered inline above
        };

        // Clear after one frame — positions have been applied.
        self.card_layout_force_reposition = false;

        self.persist_settings_if_needed();
        self.step_capture(ctx);
    }
}

/// A supply's output counts as live only while the supply is connected: a
/// snapshot left over from before a disconnect says nothing about it.
pub(crate) fn output_is_live(connection: &ConnectionState, output_enabled: Option<bool>) -> bool {
    connection.is_connected() && output_enabled == Some(true)
}

/// The startup preset follows window size changes during the first
/// `STARTUP_LAYOUT_SETTLE_SECS` seconds in which the Classic UI is shown.
fn startup_layout_settled(now: f64, classic_since: f64) -> bool {
    now - classic_since > STARTUP_LAYOUT_SETTLE_SECS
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

fn parse_channel_token(raw: &str) -> Option<u8> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    digits
        .parse::<u8>()
        .ok()
        .filter(|channel| (1..=4).contains(channel))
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
        assert_eq!(app.hanmatek_runtime.receiver().try_recv().err(), closed);
        assert_eq!(app.fnirsi_runtime.receiver().try_recv().err(), closed);
        assert_eq!(app.fnb58_runtime.receiver().try_recv().err(), closed);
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

    #[test]
    fn startup_preset_follows_the_window_for_one_second_of_classic_time() {
        use super::startup_layout_settled;
        assert!(!startup_layout_settled(0.5, 0.0));
        assert!(startup_layout_settled(1.5, 0.0));
        // Started in the new UI; Classic first shown after 20 s.
        assert!(!startup_layout_settled(20.4, 20.0));
        assert!(startup_layout_settled(21.1, 20.0));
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
