use std::collections::VecDeque;
use std::path::PathBuf;

use eframe::egui::{self, CentralPanel, Context, Layout, RichText, TopBottomPanel};
use rfd::FileDialog;
use time::{OffsetDateTime, macros::format_description};

use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::{AppSettings, load_settings, save_settings};
use crate::core::types::{AppTab, ConnectionState};
use crate::devices::hanmatek::model::{HanmatekConfig, HanmatekSnapshot};
use crate::devices::hanmatek::runtime::{HanmatekCommand, HanmatekEvent, HanmatekRuntimeHandle};
use crate::devices::rigol::model::{RigolConfig, RigolSnapshot};
use crate::devices::rigol::runtime::{RigolCommand, RigolEvent, RigolRuntimeHandle};
use crate::ui;

const MAX_CONSOLE_HISTORY: usize = 80;

#[derive(Debug, Clone)]
pub(crate) struct ConsoleEntry {
    pub timestamp: String,
    pub command: String,
    pub response: Option<String>,
    pub error: Option<String>,
}

pub struct HomeControlApp {
    pub(crate) settings: AppSettings,
    pub(crate) settings_dirty: bool,
    pub(crate) status: String,
    pub(crate) logs: LogStore,
    pub(crate) rigol_runtime: RigolRuntimeHandle,
    pub(crate) rigol_connection: ConnectionState,
    pub(crate) rigol_snapshot: Option<RigolSnapshot>,
    pub(crate) rigol_console_input: String,
    pub(crate) rigol_console_history: VecDeque<ConsoleEntry>,
    pub(crate) rigol_waveform_channel: u8,
    pub(crate) hanmatek_runtime: HanmatekRuntimeHandle,
    pub(crate) hanmatek_connection: ConnectionState,
    pub(crate) hanmatek_ports: Vec<String>,
    pub(crate) hanmatek_snapshot: Option<HanmatekSnapshot>,
    pub(crate) hanmatek_voltage_input: String,
    pub(crate) hanmatek_current_input: String,
    pub(crate) hanmatek_ovp_input: String,
    pub(crate) hanmatek_ocp_input: String,
}

impl HomeControlApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::theme::apply_theme(&cc.egui_ctx);

        let (settings, startup_log) = match load_settings() {
            Ok(settings) => (settings, None),
            Err(error) => (AppSettings::default(), Some(error)),
        };

        let mut app = Self {
            settings,
            settings_dirty: false,
            status: "Ready".to_string(),
            logs: LogStore::default(),
            rigol_runtime: RigolRuntimeHandle::spawn(cc.egui_ctx.clone()),
            rigol_connection: ConnectionState::Disconnected,
            rigol_snapshot: None,
            rigol_console_input: String::new(),
            rigol_console_history: VecDeque::new(),
            rigol_waveform_channel: 1,
            hanmatek_runtime: HanmatekRuntimeHandle::spawn(cc.egui_ctx.clone()),
            hanmatek_connection: ConnectionState::Disconnected,
            hanmatek_ports: Vec::new(),
            hanmatek_snapshot: None,
            hanmatek_voltage_input: String::new(),
            hanmatek_current_input: String::new(),
            hanmatek_ovp_input: String::new(),
            hanmatek_ocp_input: String::new(),
        };

        if let Some(message) = startup_log {
            app.record(
                "app",
                LogLevel::Warn,
                format!("Using default settings: {message}"),
            );
        }

        app.hanmatek_runtime.send(HanmatekCommand::RefreshPorts);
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

    pub(crate) fn send_rigol_query(&mut self) {
        let command = self.rigol_console_input.trim().to_string();
        if command.is_empty() {
            return;
        }
        self.rigol_runtime
            .send(RigolCommand::QueryScpi(command.clone()));
        self.rigol_console_input.clear();
    }

    pub(crate) fn send_rigol_command(&mut self) {
        let command = self.rigol_console_input.trim().to_string();
        if command.is_empty() {
            return;
        }
        self.rigol_runtime
            .send(RigolCommand::SendScpi(command.clone()));
        self.rigol_console_input.clear();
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

    pub(crate) fn set_hanmatek_output(&mut self, enabled: bool) {
        self.hanmatek_runtime
            .send(HanmatekCommand::SetOutput(enabled));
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
    }

    fn pick_save_file(&mut self, suggested_name: &str) -> Option<PathBuf> {
        let mut dialog = FileDialog::new().set_file_name(suggested_name);
        if let Some(dir) = &self.settings.export_dir {
            dialog = dialog.set_directory(dir);
        }
        let path = dialog.save_file()?;
        if let Some(parent) = path.parent() {
            self.settings.export_dir = Some(parent.to_path_buf());
            self.mark_settings_dirty();
        }
        Some(path)
    }

    fn drain_runtime_events(&mut self) {
        while let Ok(event) = self.rigol_runtime.receiver().try_recv() {
            match event {
                RigolEvent::ConnectionStateChanged(state) => {
                    self.status = format!("Rigol {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("rigol", LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.record("rigol", LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            self.record("rigol", LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            self.record("rigol", LogLevel::Info, "Connecting");
                        }
                    }
                    self.rigol_connection = state;
                }
                RigolEvent::SnapshotUpdated(snapshot) => {
                    self.status = "Rigol status refreshed.".to_string();
                    self.rigol_snapshot = Some(snapshot);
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

        while let Ok(event) = self.hanmatek_runtime.receiver().try_recv() {
            match event {
                HanmatekEvent::ConnectionStateChanged(state) => {
                    self.status = format!("Hanmatek {}", state.label().to_lowercase());
                    match &state {
                        ConnectionState::Error(message) => {
                            self.record("hanmatek", LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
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
                    self.status = "Hanmatek status updated.".to_string();
                }
                HanmatekEvent::Notice(message) => {
                    self.status = message.clone();
                    self.record("hanmatek", LogLevel::Info, message);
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
}

impl eframe::App for HomeControlApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.drain_runtime_events();

        TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for tab in AppTab::ALL {
                    if ui
                        .selectable_label(self.settings.selected_tab == tab, tab.label())
                        .clicked()
                    {
                        self.settings.selected_tab = tab;
                        self.mark_settings_dirty();
                    }
                }

                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("homeControlPlatform").strong());
                });
            });
        });

        CentralPanel::default().show(ctx, |ui| match self.settings.selected_tab {
            AppTab::Overview => ui::overview::show(self, ui),
            AppTab::Rigol => ui::rigol::show(self, ui),
            AppTab::Hanmatek => ui::hanmatek::show(self, ui),
            AppTab::Logs => ui::logs::show(self, ui),
        });

        TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&self.status);
                ui.separator();
                ui.label(format!("Rigol: {}", self.rigol_connection.label()));
                ui.separator();
                ui.label(format!("Hanmatek: {}", self.hanmatek_connection.label()));
            });
        });

        self.persist_settings_if_needed();
    }
}

fn timestamp_string() -> String {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .format(&format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_else(|_| "time".to_string())
}
