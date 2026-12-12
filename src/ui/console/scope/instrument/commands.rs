//! What the oscilloscope page sends through its instrument: the run controls, the settings of
//! the channels, the trigger and the acquisition, the measurement slots, the console's commands
//! and its history, the waveform and screenshot requests and the files the save dialog names.
//! Connect is the trait's `connect`; the stepped and typed values go out in `tick`.

use super::{ScopeInstrument, ScreenshotStatus, WaveformStatus, channel_index};
use crate::app::instrument::{SaveKey, Shell};
use crate::core::logging::LogLevel;
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, MeasurementSlotConfig, MemoryDepth, TriggerSlope,
    TriggerSource, TriggerSweep,
};
use crate::devices::rigol::runtime::RigolCommand;

impl ScopeInstrument {
    pub(crate) fn set_waveform_rate_hz(&mut self, shell: &mut Shell<'_>, rate_hz: u8) {
        let sanitized = super::sanitize_waveform_rate_hz(rate_hz);
        if self.settings.waveform_rate_hz != sanitized {
            self.settings.waveform_rate_hz = sanitized;
            shell.mark_settings_changed();
        }
    }

    /// Disconnects; a stepped value not sent yet is dropped.
    pub(crate) fn disconnect(&mut self) {
        self.pending_steps.clear();
        self.handle.send(RigolCommand::Disconnect);
    }

    pub(crate) fn refresh(&mut self) {
        self.handle.send(RigolCommand::RefreshStatus);
    }

    pub(crate) fn refresh_waveform(&mut self) {
        // No worker would ever answer: the status would stay "Fetching".
        if self.handle.is_idle() {
            return;
        }
        if self.waveform_status == WaveformStatus::Fetching {
            return;
        }
        let channels = self.visible_enabled_waveform_channels();
        if channels.is_empty() {
            self.waveform_status = WaveformStatus::Idle;
            self.waveform_error = None;
            return;
        }
        self.waveform_status = WaveformStatus::Fetching;
        self.waveform_error = None;
        self.handle
            .send(RigolCommand::RefreshWaveforms { channels });
    }

    pub(crate) fn set_waveform_channel(&mut self, channel: u8) {
        self.waveform_channel = channel;
        if let Some(index) = channel_index(channel) {
            self.waveform_visible_channels[index] = true;
        }
        if self.connection.is_connected() {
            self.refresh_waveform();
        }
    }

    pub(crate) fn set_waveform_channel_visible(&mut self, channel: u8, visible: bool) {
        let Some(index) = channel_index(channel) else {
            return;
        };
        self.waveform_visible_channels[index] = visible;
        if !visible {
            self.waveforms[index] = None;
        } else if self.connection.is_connected() && self.is_channel_enabled(channel) {
            self.refresh_waveform();
        }
    }

    pub(crate) fn run(&mut self) {
        self.handle.send(RigolCommand::Run);
    }

    pub(crate) fn stop(&mut self) {
        self.handle.send(RigolCommand::Stop);
    }

    pub(crate) fn single(&mut self) {
        self.handle.send(RigolCommand::Single);
    }

    pub(crate) fn force_trigger(&mut self) {
        self.handle.send(RigolCommand::ForceTrigger);
    }

    pub(crate) fn autoset(&mut self) {
        self.handle.send(RigolCommand::Autoset);
    }

    pub(crate) fn set_acquire_type(&mut self, acquire_type: AcquireType) {
        self.handle.send(RigolCommand::SetAcquireType(acquire_type));
    }

    pub(crate) fn set_channel_enabled(&mut self, channel: u8, enabled: bool) {
        self.handle
            .send(RigolCommand::SetChannelEnabled { channel, enabled });
    }

    pub(crate) fn set_channel_coupling(&mut self, channel: u8, coupling: ChannelCoupling) {
        self.handle
            .send(RigolCommand::SetChannelCoupling { channel, coupling });
    }

    pub(crate) fn set_trigger_source(&mut self, source: TriggerSource) {
        self.handle.send(RigolCommand::SetTriggerSource(source));
    }

    pub(crate) fn set_trigger_sweep(&mut self, sweep: TriggerSweep) {
        self.handle.send(RigolCommand::SetTriggerSweep(sweep));
    }

    pub(crate) fn set_trigger_slope(&mut self, slope: TriggerSlope) {
        self.handle.send(RigolCommand::SetTriggerSlope(slope));
    }

    pub(crate) fn set_channel_bandwidth_limit(&mut self, channel: u8, limit: BandwidthLimit) {
        self.handle
            .send(RigolCommand::SetChannelBandwidthLimit { channel, limit });
    }

    pub(crate) fn set_channel_inverted(&mut self, channel: u8, inverted: bool) {
        self.handle
            .send(RigolCommand::SetChannelInverted { channel, inverted });
    }

    pub(crate) fn set_memory_depth(&mut self, depth: MemoryDepth) {
        self.handle.send(RigolCommand::SetMemoryDepth(depth));
    }

    pub(crate) fn set_averages(&mut self, count: u32) {
        self.handle.send(RigolCommand::SetAverages(count));
    }

    /// Puts `config` into the slot `slot_index` of the settings and sends all four slots.
    pub(crate) fn update_measurement_slot(
        &mut self,
        shell: &mut Shell<'_>,
        slot_index: usize,
        config: MeasurementSlotConfig,
    ) {
        if let Some(slot) = self.settings.measurement_slots.get_mut(slot_index) {
            *slot = config;
            shell.mark_settings_changed();
            self.handle.send(RigolCommand::SetMeasurementSlots(
                self.settings.measurement_slots.clone(),
            ));
        }
    }

    pub(crate) fn send_query(&mut self) {
        let Some(command) = self.console_command() else {
            return;
        };
        self.push_console_cmd(&command);
        self.handle.send(RigolCommand::QueryScpi(command.clone()));
        self.console_input.clear();
    }

    pub(crate) fn send_command(&mut self) {
        let Some(command) = self.console_command() else {
            return;
        };
        self.push_console_cmd(&command);
        self.handle.send(RigolCommand::SendScpi(command.clone()));
        self.console_input.clear();
    }

    /// The text of the console's field, trimmed, if it may go out: the scope is connected and the
    /// text is one line. A text with a line break, as a paste of several commands, stays in the
    /// field, and the console's log says why.
    fn console_command(&mut self) -> Option<String> {
        if !self.connection.is_connected() {
            return None;
        }
        let command = self.console_input.trim().to_string();
        if command.is_empty() {
            return None;
        }
        if self.console_input.contains(['\r', '\n']) {
            let why = "Not sent: the console sends one command at a time; remove the line breaks";
            self.push_console_entry(command, None, Some(why.to_string()));
            return None;
        }
        Some(command)
    }

    fn push_console_cmd(&mut self, cmd: &str) {
        if self
            .console_cmd_history
            .last()
            .is_none_or(|last| last != cmd)
        {
            self.console_cmd_history.push(cmd.to_string());
        }
        self.console_cmd_index = None;
        self.console_cmd_draft.clear();
    }

    pub(crate) fn console_history_up(&mut self) {
        let len = self.console_cmd_history.len();
        if len == 0 {
            return;
        }
        let new_index = match self.console_cmd_index {
            None => {
                self.console_cmd_draft = self.console_input.clone();
                len - 1
            }
            Some(i) if i > 0 => i - 1,
            Some(i) => i,
        };
        self.console_cmd_index = Some(new_index);
        self.console_input = self.console_cmd_history[new_index].clone();
    }

    pub(crate) fn console_history_down(&mut self) {
        let len = self.console_cmd_history.len();
        match self.console_cmd_index {
            None => {}
            Some(i) if i + 1 < len => {
                let new_index = i + 1;
                self.console_cmd_index = Some(new_index);
                self.console_input = self.console_cmd_history[new_index].clone();
            }
            Some(_) => {
                self.console_cmd_index = None;
                self.console_input = self.console_cmd_draft.clone();
            }
        }
    }

    pub(crate) fn fetch_screenshot(&mut self) {
        // No worker would ever answer: the status would stay "Fetching".
        if self.handle.is_idle() {
            return;
        }
        if self.screenshot_status == ScreenshotStatus::Fetching {
            return;
        }
        self.screenshot_status = ScreenshotStatus::Fetching;
        self.screenshot_error = None;
        self.handle.send(RigolCommand::FetchScreenshot);
    }

    /// Writes the fetched screenshot into the file the user picks in the shell's save dialog.
    pub(crate) fn save_screenshot_to_file(&mut self, shell: &mut Shell<'_>) {
        let Some(png_data) = self.screenshot_png_cache.clone() else {
            return;
        };
        let key = SaveKey::new(self.entry.id, super::SCREENSHOT_FILE_SAVE);
        let Some(path) = shell.pick_save_file(key, "rigol-screenshot.png") else {
            return;
        };
        match std::fs::write(&path, &png_data) {
            Ok(()) => {
                shell.record(
                    self.entry.id,
                    LogLevel::Info,
                    format!("Screenshot saved to {}", path.display()),
                );
            }
            Err(error) => {
                shell.record(
                    self.entry.id,
                    LogLevel::Error,
                    format!("Failed to save screenshot: {error}"),
                );
            }
        }
    }

    /// The worker captures the screen into the file the user picks in the shell's save dialog.
    pub(crate) fn save_screenshot(&mut self, shell: &mut Shell<'_>) {
        let key = SaveKey::new(self.entry.id, super::SCREENSHOT_SAVE);
        let Some(path) = shell.pick_save_file(key, "rigol-screenshot.png") else {
            return;
        };
        self.handle.send(RigolCommand::CaptureScreenshot { path });
    }

    /// The worker exports the focus channel into the file the user picks in the shell's save
    /// dialog.
    pub(crate) fn export_waveform(&mut self, shell: &mut Shell<'_>) {
        let key = SaveKey::new(self.entry.id, super::WAVEFORM_SAVE);
        let Some(path) = shell.pick_save_file(key, "rigol-waveform.csv") else {
            return;
        };
        self.handle.send(RigolCommand::ExportWaveform {
            channel: self.waveform_channel,
            path,
        });
    }
}
