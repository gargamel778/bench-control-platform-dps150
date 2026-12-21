//! A supply of the device list as the shell holds it: the handle of its worker, what the worker
//! reported, the 15 minutes of its trend, its recording, the session state of its page, its
//! connection settings and whether the app writes to it. The log lines it writes carry its device
//! id as the source.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::Context;
use time::OffsetDateTime;

use super::SupplyUi;
use super::csv::{self, Recording, readings};
use super::pending::{self, CONFIRM_TIMEOUT, Outcome, Pending};
use super::trend::{TrendMode, TrendWindow};
use super::values::{self, StepSize, stepped};
use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::{Instrument, READINGS_ONLY, SaveKey, Shell};
use crate::app::output_is_live;
use crate::core::logging::LogLevel;
use crate::core::settings::AppSettings;
use crate::core::types::{ConnectionState, Wake};
use crate::devices::{DeviceEntry, Status, SupplyEntry};
use crate::kinds::supply::demo::SupplyDemo;
use crate::kinds::supply::sequence::{Progress, RunAction, RunCommand, RunEnd, RunState};
use crate::kinds::supply::worker::{SupplyCommand, SupplyEvent, SupplyHandle};
use crate::kinds::supply::{
    ConnectionValues, FieldSpec, Limits, Param, ParamKind, SupplyAction, SupplyData, SupplyField,
    SupplyInfo, SupplySample, Write, push_sample,
};
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// Whether the app writes to a supply. A supply whose device nobody confirmed on the instrument
/// starts locked: readings only, no write leaves the app for it until the user unlocks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    /// Verified, or running in memory: the app writes to it.
    Free,
    /// Experimental: readings only.
    Locked,
    /// Experimental, and the user unlocked it for the mark it runs on.
    Unlocked,
}

/// The key of a supply's settings table that keeps the user's unlock: the mark it vouched for.
pub(crate) const UNLOCK_KEY: &str = "unlocked";

/// The saves of a supply's page, each its own save dialog: Export CSV and Record.
pub(crate) const EXPORT_SAVE: &str = "trend";
pub(crate) const RECORD_SAVE: &str = "record";

/// What the worker reported last of a sequence, and when it arrived.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reported {
    pub(crate) progress: Progress,
    /// The egui time it arrived: what is left of the step's dwell counts down from it.
    pub(crate) at: f64,
}

impl Reported {
    /// What is left of the step's dwell at `now`, for a running step; what was left at Pause for
    /// a paused one; none while it waits for Next and after the end.
    pub(crate) fn left_s(&self, now: f64) -> Option<f64> {
        let left = self.progress.left?.as_secs_f64();
        match self.progress.state {
            RunState::Running => Some((left - (now - self.at)).max(0.0)),
            RunState::Paused => Some(left),
            RunState::Waiting | RunState::Ended(_) => None,
        }
    }
}

pub(crate) struct SupplyInstrument {
    pub(crate) entry: &'static DeviceEntry,
    pub(crate) handle: SupplyHandle,
    pub(crate) connection: ConnectionState,
    /// The ports of the last scan.
    pub(crate) ports: Vec<String>,
    /// What the supply reported last, also in an earlier connection.
    pub(crate) data: Option<SupplyData>,
    /// Data arrived since the supply last connected; until then `data` is the previous
    /// connection's.
    pub(crate) fresh: bool,
    /// The last poll failed and the connection stays: `data` is the last good poll's.
    pub(crate) stale: bool,
    /// The last 15 minutes of readings, oldest first, for the trend.
    pub(crate) history: VecDeque<SupplySample>,
    /// The recording that runs: Record writes a row per reading into its file until Stop
    /// recording or the end of the connection.
    pub(crate) recording: Option<Recording>,
    /// The session state of its page. Not saved.
    pub(crate) ui: SupplyUi,
    /// Its settings: the port and the numbers of `SupplyInfo::connection`.
    pub(crate) values: ConnectionValues,
    /// Whether the app writes to it; `act` and `switch_output_off` send no write while it is
    /// locked.
    pub(crate) control: Control,
    /// What its worker reported last of a sequence, also of one that ended.
    pub(crate) sequence: Option<Reported>,
    /// The egui time of the last `drain` and the instant it was taken, for an answer of the save
    /// dialog, which comes outside the page's frame (`egui_time`).
    clock: Option<(Instant, f64)>,
}

impl SupplyInstrument {
    /// The supply `entry` with a worker that calls `wake` with every event; `None`: an idle
    /// handle, no worker (demo mode). Its values are the defaults and an experimental one is
    /// locked until `load_settings`.
    pub(crate) fn new(entry: &'static DeviceEntry, wake: Option<Wake>) -> Self {
        let supply = supply_of(entry);
        let handle = match wake {
            Some(wake) => SupplyHandle::spawn(entry.name, supply.info, supply.connector(), wake),
            None => SupplyHandle::idle(),
        };
        let control = if entry.status == Status::Experimental {
            Control::Locked
        } else {
            Control::Free
        };
        Self {
            entry,
            handle,
            connection: ConnectionState::Disconnected,
            ports: Vec::new(),
            data: None,
            fresh: false,
            stale: false,
            history: VecDeque::new(),
            recording: None,
            ui: SupplyUi::default(),
            values: supply.info.defaults(),
            control,
            sequence: None,
            clock: None,
        }
    }

    /// The egui time now: that of the last `drain` and the time since; 0 before the first.
    fn egui_time(&self) -> f64 {
        self.clock
            .map_or(0.0, |(at, time)| time + at.elapsed().as_secs_f64())
    }

    /// A sequence runs, pauses or waits for Next, as its worker reported last: it holds the
    /// voltage and current setpoints.
    pub(crate) fn sequence_active(&self) -> bool {
        let reported = self.sequence.as_ref();
        reported.is_some_and(|reported| reported.progress.state.is_active())
    }

    /// The limits the supply reports, or the driver's before it did.
    pub(crate) fn limits(&self) -> Limits {
        self.data
            .as_ref()
            .map_or(self.info().limits, |data| data.limits)
    }

    /// What the supply is: limits, fields, rows and connection.
    pub(crate) fn info(&self) -> &'static SupplyInfo {
        supply_of(self.entry).info
    }

    /// Connected, and data arrived since the supply last connected, so that no step and no switch
    /// starts from the previous connection's values.
    pub(crate) fn live(&self) -> bool {
        self.connection == ConnectionState::Connected && self.fresh
    }

    /// Live and not locked: a write would reach it. The page's controls that write work only
    /// while it holds.
    pub(crate) fn writable(&self) -> bool {
        self.live() && self.control != Control::Locked
    }

    /// The user unlocks a locked supply: the app writes to it from now on, and the next save keeps
    /// the unlock with the mark of what it runs on. Nothing for a supply that is not locked.
    pub(crate) fn unlock(&mut self, shell: &mut Shell<'_>) {
        if self.control != Control::Locked {
            return;
        }
        self.control = Control::Unlocked;
        shell.record(self.entry.id, LogLevel::Info, "Control unlocked");
        shell.mark_settings_changed();
    }

    /// The spec of `field` with the limits the supply reports, or the driver's before it did.
    pub(crate) fn spec(&self, field: SupplyField) -> FieldSpec {
        self.info().field_spec(field, self.limits())
    }

    /// The spec of the setting `index` with the maximum the supply reports for it
    /// (`SettingSpec::field_spec`); `None` for a toggle and for an index the supply lacks.
    pub(crate) fn setting_spec(&self, index: usize) -> Option<FieldSpec> {
        let setting = self.info().settings.get(index)?;
        setting.field_spec(self.setting_max(index))
    }

    /// The value of the setting `index` the supply reported last; `None` without data, and where
    /// its data has no finite value for it.
    pub(crate) fn setting_value(&self, index: usize) -> Option<f64> {
        let reported = self.data.as_ref()?.settings.get(index)?;
        Some(reported.value).filter(|value| value.is_finite())
    }

    /// The maximum the supply reported for the setting `index`, if any.
    fn setting_max(&self, index: usize) -> Option<f64> {
        let data = self.data.as_ref()?;
        data.settings.get(index).and_then(|reported| reported.max)
    }

    /// Sends what `action` asks of the supply to its worker; nothing for a field, a slot or a
    /// setting the supply lacks, no voltage, current or recall while a sequence holds the
    /// setpoints, and no write while it is locked: neither a sequence's Start, Resume and Next,
    /// which write the setpoints; its Pause and Stop go out.
    pub(crate) fn act(&mut self, shell: &mut Shell<'_>, action: SupplyAction) {
        let info = self.info();
        let lacks_slot = |slot: u8| usize::from(slot) >= info.slots;
        let holds = self.sequence_active();
        let command = match action {
            SupplyAction::Set(SupplyField::Voltage | SupplyField::Current, _)
            | SupplyAction::Recall(_)
                if holds =>
            {
                return;
            }
            SupplyAction::Run(action) => match self.sequence_command(shell, action) {
                Some(command) => command,
                None => return,
            },
            SupplyAction::ScanPorts => SupplyCommand::RefreshPorts,
            SupplyAction::Connect => {
                self.connect(shell);
                return;
            }
            SupplyAction::Disconnect => SupplyCommand::Disconnect,
            SupplyAction::Refresh => SupplyCommand::Refresh,
            SupplyAction::Output(on) => SupplyCommand::Write(Write::Output(on)),
            // Nothing for a field the supply lacks, and never a value the drivers would reject:
            // not finite or sign-negative (`-0.0` included) as the `f32` they write.
            SupplyAction::Set(field, value) => {
                let written = value as f32;
                if !info.has(field) || !written.is_finite() || written.is_sign_negative() {
                    return;
                }
                SupplyCommand::Write(Write::Set(field, value))
            }
            SupplyAction::Recall(slot) | SupplyAction::Store(slot) if lacks_slot(slot) => return,
            SupplyAction::Recall(slot) => SupplyCommand::Write(Write::Recall(slot)),
            // The set values of the data become the preset; nothing without data.
            SupplyAction::Store(slot) => {
                let Some(data) = &self.data else {
                    return;
                };
                SupplyCommand::Write(Write::Store {
                    slot,
                    voltage: data.value(SupplyField::Voltage),
                    current: data.value(SupplyField::Current),
                })
            }
            // A supply without a buzzer the driver can switch gets nothing.
            SupplyAction::Buzzer(on) if info.has_buzzer => SupplyCommand::Write(Write::Buzzer(on)),
            SupplyAction::Buzzer(_) => return,
            // Nothing for a setting the supply lacks, and never a value outside its bounds with
            // the maximum the supply reports: a toggle takes 1.0 and 0.0.
            SupplyAction::Setting { index, value } => {
                let Some(setting) = info.settings.get(index) else {
                    return;
                };
                if !setting.takes(value, self.setting_max(index)) {
                    return;
                }
                SupplyCommand::Write(Write::Setting { index, value })
            }
        };
        // A supply in readings only gets no write, whoever asks for it.
        let writes = matches!(
            command,
            SupplyCommand::Write(_)
                | SupplyCommand::Run(RunCommand::Start(_) | RunCommand::Resume | RunCommand::Next)
        );
        if self.control == Control::Locked && writes {
            return;
        }
        self.handle.send(command);
    }

    /// The command of a sequence's `action`. Start takes the program of the page, kept to the
    /// limits the supply reports; a program that cannot run is refused with a warning, and
    /// nothing goes out while a sequence is on its way. Start ends the pending Set and Limit, as a
    /// recall does: the sequence is a newer decision about both.
    fn sequence_command(
        &mut self,
        shell: &mut Shell<'_>,
        action: RunAction,
    ) -> Option<SupplyCommand> {
        let command = match action {
            RunAction::Start => {
                if self.sequence_active() {
                    return None;
                }
                let program = self.ui.sequence.program().clamped(self.limits());
                if let Some(problem) = program.problem() {
                    let message = format!("Sequence not started: {problem}");
                    shell.record(self.entry.id, LogLevel::Warn, message);
                    return None;
                }
                if self.control != Control::Locked {
                    self.ui.end_setpoints();
                }
                RunCommand::Start(program)
            }
            RunAction::Pause => RunCommand::Pause,
            RunAction::Resume => RunCommand::Resume,
            RunAction::Stop => RunCommand::Stop,
            RunAction::Next => RunCommand::Next,
        };
        Some(SupplyCommand::Run(command))
    }

    /// Ends a sequence that its worker reported on its way, with `end` and its log line.
    fn end_sequence(&mut self, shell: &mut Shell<'_>, end: RunEnd, ctx: &Context) {
        if !self.sequence_active() {
            return;
        }
        let Some(mut reported) = self.sequence.take() else {
            return;
        };
        shell.record(self.entry.id, end_level(&end), end.text());
        reported.progress.state = RunState::Ended(end);
        reported.progress.left = None;
        reported.at = ctx.input(|input| input.time);
        self.sequence = Some(reported);
    }

    /// Its demo data, from its driver or its profile.
    fn demo(&self) -> SupplyDemo {
        supply_of(self.entry).demo()
    }

    /// The flat settings key its entry maps the parameter `key` to (`Legacy::keys`).
    fn flat_key(&self, key: &str) -> Option<&'static str> {
        let keys = self.entry.legacy.map_or(&[][..], |legacy| legacy.keys);
        let mapped = keys.iter().find(|(param, _)| *param == key);
        mapped.map(|(_, flat)| *flat)
    }

    /// The value of `param` for the settings; `None` for a number TOML cannot hold.
    fn stored_value(&self, param: &Param) -> Option<toml::Value> {
        match param.kind {
            ParamKind::Port => Some(toml::Value::String(self.values.port.clone())),
            ParamKind::Number { .. } => {
                let number = self.values.number(param.key)?;
                i64::try_from(number).ok().map(toml::Value::Integer)
            }
        }
    }

    /// The readings of its data as one history entry at `now` (egui time).
    fn record_sample(&mut self, now: f64) {
        let Some(data) = &self.data else {
            return;
        };
        push_sample(&mut self.history, SupplySample::of(now, data));
    }

    /// Writes the trend's readings into the file the user picks in the shell's save dialog, and
    /// logs the rows and the file or the error; nothing on Cancel. `now` is the local time at
    /// the egui time `now_t`: the history keeps egui times. Sends nothing to the supply.
    pub(crate) fn export_csv(&mut self, shell: &mut Shell<'_>, now: OffsetDateTime, now_t: f64) {
        let name = csv::file_name(self.entry.id, "trend", now);
        let key = SaveKey::new(self.entry.id, EXPORT_SAVE);
        let Some(path) = shell.pick_save_file(key, &name) else {
            return;
        };
        let source = self.entry.id;
        match csv::export(&path, self.info(), &self.history, now, now_t) {
            Ok(rows) => {
                let message = format!("Exported {} to {}", readings(rows), path.display());
                shell.record(source, LogLevel::Info, message);
            }
            Err(error) => {
                let message = format!("Export to {} failed: {error}", path.display());
                shell.record(source, LogLevel::Error, message);
            }
        }
    }

    /// Records each reading from now on into the file the user picks in the shell's save
    /// dialog, until `stop_recording`; nothing on Cancel. A recording that runs ends first.
    /// Sends nothing to the supply.
    pub(crate) fn start_recording(&mut self, shell: &mut Shell<'_>) {
        let name = csv::file_name(self.entry.id, "record", csv::now());
        let key = SaveKey::new(self.entry.id, RECORD_SAVE);
        let Some(path) = shell.pick_save_file(key, &name) else {
            return;
        };
        self.stop_recording(shell);
        let source = self.entry.id;
        let shown = path.display().to_string();
        match Recording::create(path) {
            Ok(recording) => {
                shell.record(source, LogLevel::Info, format!("Recording to {shown}"));
                self.recording = Some(recording);
            }
            Err(error) => {
                let message = format!("Recording to {shown} failed: {error}");
                shell.record(source, LogLevel::Error, message);
            }
        }
    }

    /// Ends the recording that runs, if any, and logs its rows and file.
    pub(crate) fn stop_recording(&mut self, shell: &mut Shell<'_>) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        let (path, rows) = (recording.path().display().to_string(), recording.rows());
        let (level, message) = match recording.finish() {
            Ok(()) => (
                LogLevel::Info,
                format!("Recorded {} to {path}", readings(rows)),
            ),
            Err(error) => (LogLevel::Error, ended_by(&path, rows, &error)),
        };
        shell.record(self.entry.id, level, message);
    }

    /// Appends its data, read at the egui time `now_t`, to the recording that runs; a failed
    /// write ends the recording with an error line.
    fn record_row(&mut self, shell: &mut Shell<'_>, now_t: f64) {
        let info = self.info();
        let (Some(recording), Some(data)) = (self.recording.as_mut(), &self.data) else {
            return;
        };
        let sample = SupplySample::of(now_t, data);
        let Err(error) = recording.write(info, &sample, csv::now()) else {
            return;
        };
        let (path, rows) = (recording.path().display().to_string(), recording.rows());
        self.recording = None;
        shell.record(
            self.entry.id,
            LogLevel::Error,
            ended_by(&path, rows, &error),
        );
    }

    /// Four values stepped one step below what it reports and not sent, the voltage the active
    /// field; the OCP sent and not confirmed yet. Each setting that is a number or a level one step
    /// below what it reports and not sent. Nothing for a field the supply lacks, nothing for a
    /// setting it does not report, nothing without data.
    fn apply_pending(&mut self) {
        let Some(data) = &self.data else {
            return;
        };
        let settings: Vec<Option<Pending>> = (0..self.info().settings.len())
            .map(|index| {
                let (spec, reported) = (self.setting_spec(index)?, self.setting_value(index)?);
                let below = stepped(reported, -1, StepSize::Normal, &spec);
                Some(Pending::Edited(below))
            })
            .collect();
        let below = |field: SupplyField| {
            stepped(data.value(field), -1, StepSize::Normal, &self.spec(field))
        };
        let mut pending = [None; 5];
        for field in SupplyField::ALL {
            pending[field.index()] = match field {
                _ if !self.info().has(field) => None,
                SupplyField::Ocp => Some(Pending::Sent {
                    value: below(field),
                    at: 0.0,
                }),
                _ => Some(Pending::Edited(below(field))),
            };
        }
        self.ui.pending = pending;
        self.ui.setting_pending = settings;
        self.ui.active = Some(SupplyField::Voltage);
        self.ui.active_setting = None;
    }
}

/// What a frame at `now` does to the pending `value` of a field or a setting that the supply
/// reports as `reported` (`pending::check`). A sent value it keeps puts the seconds to its
/// timeout into `repaint_in`, if they come before what is there.
fn outcome(
    value: Pending,
    reported: f64,
    now: f64,
    spec: &FieldSpec,
    repaint_in: &mut Option<f64>,
) -> Outcome {
    let outcome = pending::check(value, reported, now, spec);
    if let (Outcome::Keep, Pending::Sent { at, .. }) = (outcome, value) {
        let left = (at + CONFIRM_TIMEOUT - now).max(0.0);
        *repaint_in = Some(repaint_in.map_or(left, |current| current.min(left)));
    }
    outcome
}

/// The level of the log line of a sequence's `end`: `Info` for what the user asked for or what
/// ended it as planned, `Warn` for what the user has to look at, `Error` for a failed write.
fn end_level(end: &RunEnd) -> LogLevel {
    match end {
        RunEnd::Finished | RunEnd::Stopped | RunEnd::Disconnected | RunEnd::OutputSwitchedOff => {
            LogLevel::Info
        }
        RunEnd::ConnectionLost | RunEnd::Tripped(_) | RunEnd::OutputWentOff => LogLevel::Warn,
        RunEnd::Failed(_) => LogLevel::Error,
    }
}

/// The error line of a recording into `path` that `error` ended after `rows` rows.
fn ended_by(path: &str, rows: u64, error: &std::io::Error) -> String {
    format!(
        "Recording to {path} failed after {}: {error}",
        readings(rows)
    )
}

/// What the list holds for the supply `entry`.
fn supply_of(entry: &'static DeviceEntry) -> &'static SupplyEntry {
    let supply = entry.kind.supply();
    supply.unwrap_or_else(|| panic!("{} is no supply", entry.id))
}

/// Puts `value` into `values` as the value of `param` if it has the param's type: a text for the
/// port, a whole number from 0 for a number, which goes in as the nearer bound of the param's
/// range if it lies outside. Returns whether it did.
fn take(values: &mut ConnectionValues, param: &Param, value: &toml::Value) -> bool {
    match param.kind {
        ParamKind::Port => {
            let Some(port) = value.as_str() else {
                return false;
            };
            values.port = port.to_string();
        }
        ParamKind::Number { min, max, .. } => {
            let number = value.as_integer().and_then(|n| u64::try_from(n).ok());
            let Some(number) = number else {
                return false;
            };
            values.numbers.insert(param.key, number.clamp(min, max));
        }
    }
    true
}

/// A line for each protection the supply reports tripped that its report before did not: a
/// warning that names it and says whether the output is on. A trip that stays gets no second line.
fn log_trips(shell: &mut Shell<'_>, source: &str, before: Option<&SupplyData>, after: &SupplyData) {
    let tripped: &[String] = before.map_or(&[], |before| &before.trips);
    let output = if after.output_on { "on" } else { "off" };
    for trip in after.trips.iter().filter(|trip| !tripped.contains(trip)) {
        let message = format!("{trip} tripped; the output is {output}");
        shell.record(source, LogLevel::Warn, message);
    }
}

impl Instrument for SupplyInstrument {
    fn entry(&self) -> &'static DeviceEntry {
        self.entry
    }

    /// Export CSV writes the trend as it is when the user answered; Record starts if the supply
    /// is still connected, as its button asks.
    fn save_answered(&mut self, purpose: &'static str, shell: &mut Shell<'_>) {
        match purpose {
            EXPORT_SAVE => self.export_csv(shell, csv::now(), self.egui_time()),
            RECORD_SAVE if self.live() => self.start_recording(shell),
            RECORD_SAVE => {
                let key = SaveKey::new(self.entry.id, RECORD_SAVE);
                if shell.pick_save_file(key, "").is_some() {
                    let message = "Recording not started: the supply is not connected";
                    shell.record(self.entry.id, LogLevel::Warn, message);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        if self.info().has_port() {
            self.handle.send(SupplyCommand::RefreshPorts);
        }
    }

    /// Several reports of data in one frame give one history entry, the newest, and a row each
    /// in a recording that runs. The end of the connection ends the recording.
    fn drain(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        let source = self.entry.id;
        let now = ctx.input(|input| input.time);
        self.clock = Some((Instant::now(), now));
        let mut sampled = false;
        while let Ok(event) = self.handle.receiver().try_recv() {
            match event {
                SupplyEvent::ConnectionStateChanged(state) => {
                    // The worker ends a sequence before the connection; one it could not end, as
                    // a probe's in the tests, ends here.
                    if state != ConnectionState::Connected {
                        let end = match &state {
                            ConnectionState::Error(_) => RunEnd::ConnectionLost,
                            _ => RunEnd::Disconnected,
                        };
                        self.end_sequence(shell, end, ctx);
                    }
                    match &state {
                        ConnectionState::Error(message) => {
                            shell.record(source, LogLevel::Error, message);
                        }
                        ConnectionState::Connected => {
                            self.fresh = false;
                            self.history.clear();
                            sampled = false;
                            shell.record(source, LogLevel::Info, "Connected");
                        }
                        ConnectionState::Disconnected => {
                            shell.record(source, LogLevel::Info, "Disconnected");
                        }
                        ConnectionState::Connecting => {
                            shell.record(source, LogLevel::Info, "Connecting");
                        }
                    }
                    if state != ConnectionState::Connected {
                        self.stop_recording(shell);
                    }
                    self.connection = state;
                    self.stale = false;
                }
                SupplyEvent::PortsUpdated { ports, detected } => {
                    self.ports = ports;
                    if let Some(port) = detected
                        && self.values.port.trim().is_empty()
                    {
                        let message = format!("Detected {} on {port}", self.entry.name);
                        shell.record(source, LogLevel::Info, message);
                        self.values.port = port;
                        shell.mark_settings_changed();
                    }
                }
                SupplyEvent::DataUpdated(data) => {
                    log_trips(shell, source, self.data.as_ref(), &data);
                    self.data = Some(*data);
                    self.fresh = true;
                    self.stale = false;
                    sampled = true;
                    self.record_row(shell, now);
                }
                SupplyEvent::PollFailed(error) => {
                    self.stale = true;
                    let message = format!("Poll failed: {error}");
                    shell.record(source, LogLevel::Error, message);
                }
                SupplyEvent::Notice(message) => {
                    shell.record(source, LogLevel::Info, message);
                }
                SupplyEvent::Run(progress) => {
                    if let RunState::Ended(end) = &progress.state {
                        shell.record(source, end_level(end), end.text());
                    }
                    let at = ctx.input(|input| input.time);
                    self.sequence = Some(Reported { progress, at });
                }
            }
        }
        if sampled {
            self.record_sample(now);
        }
    }

    /// Ends the pending values that are confirmed or timed out, and all of them while the supply
    /// is not live: a value meant for a connection that ended does not wait for the next one.
    fn tick(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        let data = match &self.data {
            Some(data) if self.live() => data.clone(),
            _ => {
                self.ui.reset();
                return;
            }
        };
        let now = ctx.input(|input| input.time);
        let mut repaint_in: Option<f64> = None;
        for field in SupplyField::ALL {
            let Some(value) = self.ui.pending[field.index()] else {
                continue;
            };
            let spec = self.info().field_spec(field, data.limits);
            match outcome(value, data.value(field), now, &spec, &mut repaint_in) {
                Outcome::Keep => continue,
                Outcome::Confirmed => {}
                Outcome::TimedOut => {
                    let message = format!(
                        "{} did not confirm the {} {} within 3 s",
                        self.entry.name,
                        field.label(),
                        values::text(value.value(), &spec)
                    );
                    shell.record(self.entry.id, LogLevel::Warn, message);
                }
            }
            self.ui.pending[field.index()] = None;
        }
        // A setting's pending value ends as a field's does; one of a setting the supply lacks, or
        // of a toggle, ends at once.
        for index in 0..self.ui.setting_pending.len() {
            let Some(value) = self.ui.setting(index) else {
                continue;
            };
            let setting = self.info().settings.get(index);
            if let (Some(setting), Some(spec)) = (setting, self.setting_spec(index)) {
                let reported = self.setting_value(index).unwrap_or(f64::NAN);
                match outcome(value, reported, now, &spec, &mut repaint_in) {
                    Outcome::Keep => continue,
                    Outcome::Confirmed => {}
                    Outcome::TimedOut => {
                        let message = format!(
                            "{} did not confirm the {} {} within 3 s",
                            self.entry.name,
                            setting.label,
                            values::text(value.value(), &spec)
                        );
                        shell.record(self.entry.id, LogLevel::Warn, message);
                    }
                }
            }
            self.ui.set_setting(index, None);
        }
        if let Some(seconds) = repaint_in {
            ctx.request_repaint_after(Duration::from_secs_f64(seconds));
        }
    }

    fn summary(&self) -> TabSummary {
        super::summary(
            self.entry,
            self.info(),
            &self.connection,
            self.data.as_ref(),
            self.control == Control::Locked,
        )
    }

    /// Connects with its values; a supply with a port warns instead while none is set.
    fn connect(&mut self, shell: &mut Shell<'_>) {
        let values = ConnectionValues {
            port: self.values.port.trim().to_string(),
            numbers: self.values.numbers.clone(),
        };
        if self.info().has_port() && values.port.is_empty() {
            let message = format!("Choose a serial port for the {} first.", self.entry.name);
            shell.record(self.entry.id, LogLevel::Warn, message);
            return;
        }
        self.handle.send(SupplyCommand::Connect(values));
    }

    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction) {
        match action {
            TabAction::Connect => self.connect(shell),
        }
    }

    /// Each parameter from its table `[devices.<id>]`; one missing or mistyped there from the
    /// flat key its entry maps it to (`Legacy::keys`), else its default. An experimental supply
    /// is unlocked if its table's `unlocked` is the mark it runs on now, else locked.
    fn load_settings(&mut self, settings: &AppSettings) {
        let info = self.info();
        let table = settings.devices.get(self.entry.id);
        let mut values = info.defaults();
        for param in info.connection {
            let in_table = table.and_then(|table| table.get(param.key)).cloned();
            let flat = self.flat_key(param.key);
            let in_flat = flat.and_then(|flat| settings.flat_value(flat));
            for value in [in_table, in_flat].into_iter().flatten() {
                if take(&mut values, param, &value) {
                    break;
                }
            }
        }
        self.values = values;
        if self.control != Control::Free {
            let stored = table.and_then(|table| table.get(UNLOCK_KEY));
            let stored = stored.and_then(toml::Value::as_str);
            let mark = supply_of(self.entry).mark();
            self.control = if stored == Some(mark.as_str()) {
                Control::Unlocked
            } else {
                Control::Locked
            };
        }
    }

    /// Each parameter into its table `[devices.<id>]`, whose other keys stay, and into the flat
    /// key its entry maps it to; a value the flat key cannot hold leaves that key as it is. An
    /// unlocked supply also writes its mark as `unlocked`; a locked one leaves what is there.
    fn store_settings(&self, settings: &mut AppSettings) {
        for param in self.info().connection {
            let Some(value) = self.stored_value(param) else {
                continue;
            };
            if let Some(flat) = self.flat_key(param.key) {
                settings.set_flat_value(flat, &value);
            }
            let table = settings.devices.entry(self.entry.id.to_string());
            table.or_default().insert(param.key.to_string(), value);
        }
        if self.control == Control::Unlocked {
            let mark = toml::Value::String(supply_of(self.entry).mark());
            let table = settings.devices.entry(self.entry.id.to_string());
            table.or_default().insert(UNLOCK_KEY.to_string(), mark);
        }
    }

    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant) {
        let demo = self.demo();
        let source = self.entry.id;
        self.values.port = demo.port.to_string();
        self.ports = vec![demo.port.to_string()];
        match variant {
            DemoVariant::Connected => {
                self.data = Some(demo.data);
                self.connection = ConnectionState::Connected;
                self.fresh = true;
                self.history = demo.history.into();
                shell.record(source, LogLevel::Info, "Connected");
            }
            DemoVariant::Mixed => match demo.mixed {
                None => shell.record(source, LogLevel::Info, "Disconnected"),
                Some(error) => {
                    shell.record(source, LogLevel::Error, error.as_str());
                    self.connection = ConnectionState::Error(error);
                }
            },
        }
    }

    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) {
        match state {
            // Everything at its limit; a trip stays.
            DemoState::SupplyWide => {
                let demo = self.demo();
                if let Some(data) = self.data.as_mut() {
                    let trips = std::mem::take(&mut data.trips);
                    *data = SupplyData { trips, ..demo.wide };
                }
                self.values.port = demo.wide_port.to_string();
                self.ports = vec![demo.wide_port.to_string()];
            }
            DemoState::SupplyOff => {
                self.connection = ConnectionState::Disconnected;
                shell.record(self.entry.id, LogLevel::Info, "Disconnected");
            }
            // The trips of its demo, the output off and nothing measured.
            DemoState::SupplyTrip => {
                let trips = self.demo().trip;
                if let Some(data) = self.data.as_mut() {
                    data.trips = trips;
                    data.output_on = false;
                    data.voltage = 0.0;
                    data.current = 0.0;
                    data.power = 0.0;
                }
            }
            DemoState::SupplyPending => self.apply_pending(),
            DemoState::SupplyArmed => self.ui.armed = Some((2, 0.0)),
            DemoState::SupplyPower => {
                self.ui.trend = TrendMode::Power;
                self.ui.window = TrendWindow::Min15;
            }
            // Readings only, whatever its status.
            DemoState::SupplyLocked => self.control = Control::Locked,
            // The drawer open with the demo list, running at its second step.
            DemoState::SupplySequence => {
                self.ui.sequence_open = true;
                self.ui.sequence = super::sequence::Editor::demo(self.limits());
                let progress = self.ui.sequence.demo_progress();
                self.sequence = Some(Reported { progress, at: 0.0 });
            }
            _ => {}
        }
    }

    /// The supply page, drawn from this instrument and its contract.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context) {
        super::show(self, shell, ctx);
    }

    fn output_live(&self) -> bool {
        let output = self.data.as_ref().map(|data| data.output_on);
        output_is_live(&self.connection, output)
    }

    fn output_left_on(&self) -> bool {
        let output = self.data.as_ref().map(|data| data.output_on);
        !self.connection.is_connected() && output == Some(true)
    }

    fn readings_only(&self) -> bool {
        self.control == Control::Locked
    }

    fn switch_output_off(&mut self) -> Result<(), &'static str> {
        if self.readings_only() {
            return Err(READINGS_ONLY);
        }
        self.handle.send(SupplyCommand::Write(Write::Output(false)));
        Ok(())
    }

    /// Stop, which the worker takes in readings only too: it writes nothing.
    fn stop_sequence(&mut self) {
        if self.sequence_active() {
            self.handle.send(SupplyCommand::Run(RunCommand::Stop));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::settings::{deserialize_settings, serialize_settings};
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::rigol::model::{MeasurementKind, MeasurementSlotConfig};
    use crate::devices::{find, fnirsi};
    use crate::frozen::{SettingsAt20a0397, TabAt20a0397};
    use crate::kinds::supply::Regulation;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_BARE, TEST_PROFILE, TEST_PSU, TempDir,
        bench_device, hm_read_with_trips, others, supply_entry, supply_ids,
    };

    /// Hands `action` to the supply `id` of `bench`, as the page does.
    fn act(bench: &mut Bench, id: &str, action: SupplyAction) {
        let done = bench
            .app
            .with_supply(id, |inst, shell| inst.act(shell, action));
        assert!(done.is_some(), "{id} is no active supply");
    }

    #[test]
    fn the_spec_takes_the_limits_of_the_data_else_those_of_the_info() {
        for id in supply_ids() {
            let mut inst = SupplyInstrument::new(bench_device(id).unwrap(), None);
            let info = inst.info();
            for field in SupplyField::ALL {
                assert_eq!(
                    inst.spec(field),
                    info.field_spec(field, info.limits),
                    "{id}"
                );
            }
            let mut data = Bench::supply(id, [1440.0, 900.0], &[])
                .inst(id)
                .data
                .clone()
                .unwrap();
            data.limits.voltage = 7.5;
            data.limits.ovp = None;
            inst.data = Some(data.clone());
            assert_eq!(inst.spec(SupplyField::Ovp).max, 7.5, "{id}");
            // A supply that takes more OVP than it gives voltage reports its own OVP maximum.
            data.limits.ovp = Some(25.0);
            inst.data = Some(data);
            assert_eq!(inst.spec(SupplyField::Ovp).max, 25.0, "{id}");
            assert_eq!(inst.spec(SupplyField::Voltage).max, 7.5, "{id}");
        }
        // The IPS3608's demo reports 8 A: the limit of its current is that, not the driver's 8.2 A.
        let bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(IPS).spec(SupplyField::Current).max, 8.0);
    }

    #[test]
    fn both_supplies_read_as_one_shape() {
        let bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm = bench.inst(HM).data.clone().unwrap();
        assert!(hm.output_on && hm.trips.is_empty() && hm.regulation.is_none());
        // The HM310T has no OPP: it reads 0.
        assert_eq!(hm.values.map(|v| v as f32), [12.0, 2.0, 13.0, 2.5, 0.0]);
        assert_eq!(
            (hm.voltage as f32, hm.current as f32, hm.power as f32),
            (12.0, 0.482, 5.784)
        );
        assert_eq!(hm.presets[3], (12.0, 2.0));
        assert_eq!(hm.limits, supply_entry(HM).info.limits);

        let ips = bench.inst(IPS).data.clone().unwrap();
        assert_eq!(ips.values.map(|v| v as f32), [5.0, 1.2, 6.0, 1.5, 50.0]);
        assert_eq!(ips.regulation, Some(Regulation::Cc));
        assert_eq!((ips.limits.voltage, ips.limits.current), (36.0, 8.0)); // the demo reports 8 A
        assert_eq!(ips.value(SupplyField::Ocp) as f32, 1.5);
    }

    #[test]
    fn trips_and_missing_data() {
        assert_eq!(hm_read_with_trips(0b101).trips, ["OVP", "OPP"]);
        let mut ips = fnirsi::demo::snapshot();
        ips.protection = ProtectionState::new(2);
        assert_eq!(fnirsi::supply::supply_data(&ips).trips, ["OCP"]);

        for id in supply_ids() {
            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
            assert_eq!(mixed.inst(id).data, None, "{id}");
            assert!(!mixed.inst(id).live(), "{id}");
        }
        // Data alone is not live.
        let mut stale = Bench::supply(IPS, [1440.0, 900.0], &[]);
        stale.inst_mut(IPS).connection = ConnectionState::Disconnected;
        assert!(stale.inst(IPS).data.is_some());
        assert!(!stale.inst(IPS).live());
    }

    #[test]
    fn a_supply_is_live_only_with_data_of_this_connection() {
        // The worker reports "Connected" and then the first data; a frame can fall between them.
        for id in supply_ids() {
            let live = |bench: &Bench, id: &str| bench.inst(id).live();
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert!(live(&bench, id), "{id}");
            let still_live = |bench: &Bench| others(id).into_iter().all(|other| live(bench, other));
            assert!(still_live(&bench), "{id}");

            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!live(&bench, id), "{id}");
            // The old values are still there.
            assert!(bench.inst(id).data.is_some(), "{id}");
            assert!(still_live(&bench), "{id}");
            bench.deliver_same_data(id);
            bench.frame();
            assert!(live(&bench, id), "{id}");

            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!live(&bench, id), "{id}");
            // Both in one frame, as the worker sends them: live at once.
            bench.deliver_connection(id, ConnectionState::Connected);
            bench.deliver_same_data(id);
            bench.frame();
            assert!(live(&bench, id), "{id}");
        }
    }

    #[test]
    fn a_report_adds_one_entry_and_connecting_starts_the_history_again() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(HM).history.len(), 1800);
        let mut data = bench.inst(HM).data.clone().unwrap();
        // Two reports read in one frame (a readback right after a poll): one entry, the newest.
        data.voltage = 8.0;
        bench.deliver_data(HM, data.clone());
        data.voltage = 9.0;
        bench.deliver_data(HM, data);
        bench.frame();
        let now = bench.ctx().input(|input| input.time);
        let last = bench.inst(HM).history.back().unwrap().clone();
        assert_eq!((last.t, last.voltage), (now, 9.0));
        assert_eq!(
            last,
            SupplySample::of(now, bench.inst(HM).data.as_ref().unwrap())
        );
        assert_eq!(bench.inst(HM).history.len(), 1801);
        // A frame without data adds nothing.
        bench.frame();
        assert_eq!(bench.inst(HM).history.len(), 1801);
        // The other supply's history is its own.
        assert_eq!(bench.inst(IPS).history.len(), 1800);

        bench.deliver_connection(HM, ConnectionState::Connected);
        bench.deliver_same_data(HM);
        bench.frame();
        assert_eq!(bench.inst(HM).history.len(), 1);

        // The same path for the IPS3608.
        bench.deliver_same_data(IPS);
        bench.frame();
        assert_eq!(bench.inst(IPS).history.len(), 1801);
    }

    #[test]
    fn every_action_sends_its_command_to_its_supply_only() {
        use SupplyAction::*;
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let (set_v, set_a) = match id {
                HM => ("12.0", "2.0"),
                IPS => ("5.0", "1.2"),
                _ => unreachable!("{id}"),
            };
            let store =
                format!("SavePreset(3, MemoryPreset {{ voltage: {set_v}, current: {set_a} }})");
            let cases: [(SupplyAction, &str); 10] = [
                (ScanPorts, "RefreshPorts"),
                (Disconnect, "Disconnect"),
                (Refresh, "RefreshNow"),
                (Output(false), "SetOutput(false)"),
                (Set(SupplyField::Voltage, 12.1), "SetVoltage(12.1)"),
                (Set(SupplyField::Current, 2.01), "SetCurrent(2.01)"),
                (Set(SupplyField::Ovp, 13.5), "SetOvp(13.5)"),
                (Set(SupplyField::Ocp, 2.51), "SetOcp(2.51)"),
                (Recall(2), "RecallPreset(2)"),
                (Store(3), store.as_str()),
            ];
            for (action, expected) in cases {
                act(&mut bench, id, action);
                assert_eq!(bench.sent_to(id), [expected], "{id} {action:?}");
            }
            // The HM310T has no OPP: nothing is sent for it.
            act(&mut bench, id, Set(SupplyField::Opp, 61.0));
            let opp: &[&str] = match id {
                HM => &[],
                IPS => &["SetOpp(61.0)"],
                _ => unreachable!("{id}"),
            };
            assert_eq!(bench.sent_to(id), opp, "{id}");
            act(&mut bench, id, Connect);
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{sent:?}"
            );
            act(&mut bench, id, Buzzer(false));
            let buzzer: &[&str] = match id {
                HM => &["SetBuzzer(false)"],
                IPS => &[],
                _ => unreachable!("{id}"),
            };
            assert_eq!(bench.sent_to(id), buzzer);
            // Never a value the drivers would reject, and never another supply.
            for bad in [f64::NAN, f64::INFINITY, -1.0, -0.0] {
                act(&mut bench, id, Set(SupplyField::Voltage, bad));
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            for other in others(id) {
                assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{id}: {other}");
            }
        }
    }

    #[test]
    fn nothing_is_sent_for_a_field_or_slot_the_supply_lacks() {
        use SupplyAction::*;
        let id = TEST_BARE.id;
        let mut bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[]);
        assert!(bench.inst(id).live());
        for action in [
            Set(SupplyField::Opp, 10.0),
            Set(SupplyField::Ovp, 5.0),
            Store(0),
            Recall(0),
        ] {
            act(&mut bench, id, action);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{action:?}");
        }
        // The OCP it has goes out.
        act(&mut bench, id, Set(SupplyField::Ocp, 1.0));
        assert_eq!(bench.sent_to(id), ["SetOcp(1.0)"]);
    }

    #[test]
    fn the_pending_state_leaves_missing_fields_alone() {
        let id = TEST_BARE.id;
        let bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[DemoState::SupplyPending]);
        let ui = &bench.inst(id).ui;
        for field in [SupplyField::Ovp, SupplyField::Opp] {
            assert_eq!(ui.pending[field.index()], None, "{field:?}");
        }
        // The fields it has are pending as on every other supply.
        for field in [SupplyField::Voltage, SupplyField::Current] {
            let edited = matches!(ui.pending[field.index()], Some(Pending::Edited(_)));
            assert!(edited, "{field:?}");
        }
        let ocp = ui.pending[SupplyField::Ocp.index()];
        assert!(matches!(ocp, Some(Pending::Sent { .. })), "{ocp:?}");
        assert_eq!(ui.active, Some(SupplyField::Voltage));
    }

    /// The log lines of `bench` from the `logged`-th on: source, level and message.
    fn lines_since(bench: &Bench, logged: usize) -> Vec<(String, LogLevel, String)> {
        let entries = bench.app.logs.entries().iter().skip(logged);
        let line = |entry: &crate::core::logging::LogEntry| {
            (entry.source.clone(), entry.level, entry.message.clone())
        };
        entries.map(line).collect()
    }

    /// The instrument of `entry` with its values and its control loaded from the settings file
    /// `text`.
    fn loaded_from(entry: &'static DeviceEntry, text: &str) -> SupplyInstrument {
        let mut inst = SupplyInstrument::new(entry, None);
        inst.load_settings(&deserialize_settings(text).unwrap());
        inst
    }

    #[test]
    fn an_experimental_supply_starts_locked_and_the_others_free() {
        let control = |entry: &'static DeviceEntry| SupplyInstrument::new(entry, None).control;
        assert_eq!(TEST_PROFILE.status, crate::devices::Status::Experimental);
        assert_eq!(control(&TEST_PROFILE), Control::Locked);
        // Every supply of the list and the test profiles is free but an experimental one: the
        // maintainer's two and the simulated one are free.
        let ids = supply_ids();
        for id in [HM, IPS, "sim-psu"] {
            assert!(ids.contains(&id), "{id} is not in {ids:?}");
            assert_eq!(control(find(id).unwrap()), Control::Free, "{id}");
        }
        for id in ids {
            let entry = bench_device(id).unwrap();
            if entry.status == Status::Experimental {
                assert_eq!(control(entry), Control::Locked, "{id}");
                continue;
            }
            assert_eq!(control(entry), Control::Free, "{id}");
        }
        assert_eq!(control(&TEST_PSU), Control::Free);
        // The settings of a start without an unlock keep it so.
        let mut inst = SupplyInstrument::new(&TEST_PROFILE, None);
        inst.load_settings(&AppSettings::default());
        assert_eq!(inst.control, Control::Locked);
        // So the app makes them; `with_extra` leaves the control as the app made it.
        let bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(TEST_PROFILE.id).control, Control::Locked);
        for id in REAL_SUPPLIES {
            assert_eq!(bench.inst(id).control, Control::Free, "{id}");
        }
    }

    #[test]
    fn the_unlock_is_kept_with_its_mark() {
        let id = TEST_PROFILE.id;
        let mark = supply_of(&TEST_PROFILE).mark();
        assert!(mark.starts_with("profile "), "{mark}");
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        bench.app.settings_dirty = false;
        let logged = bench.app.logs.entries().len();
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        assert!(bench.app.settings_dirty);
        let unlocked = [(
            id.to_string(),
            LogLevel::Info,
            "Control unlocked".to_string(),
        )];
        assert_eq!(lines_since(&bench, logged), unlocked);
        // A second unlock does nothing.
        bench.app.settings_dirty = false;
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert!(!bench.app.settings_dirty);
        assert_eq!(lines_since(&bench, logged), unlocked);

        // Stored in its table with the mark, beside a key it does not know.
        let file = |tables: &str| format!("{FILE_OF_TODAY}\n{tables}");
        let text = file(&format!("[devices.{id}]\nfoo = 1\n"));
        let mut settings = deserialize_settings(&text).unwrap();
        bench.inst(id).store_settings(&mut settings);
        let table = &settings.devices[id];
        assert_eq!(table[UNLOCK_KEY].as_str(), Some(mark.as_str()));
        assert_eq!(table["foo"].as_integer(), Some(1));
        let written = serialize_settings(&settings).unwrap();
        assert!(
            written.contains(&format!("\nunlocked = \"{mark}\"\n")),
            "{written}"
        );
        // Loaded from it: unlocked.
        assert_eq!(
            loaded_from(&TEST_PROFILE, &written).control,
            Control::Unlocked
        );

        // A mark of another state of its description, of a driver, mistyped or missing: locked.
        let stale = "\"profile 0000000000000000\"";
        for value in [stale, "\"revision 1\"", "true", ""] {
            let line = if value.is_empty() {
                String::new()
            } else {
                format!("unlocked = {value}\n")
            };
            let text = file(&format!("[devices.{id}]\n{line}foo = 1\n"));
            let inst = loaded_from(&TEST_PROFILE, &text);
            assert_eq!(inst.control, Control::Locked, "{value}");
            // Its table keeps what it had until the next unlock.
            let mut settings = deserialize_settings(&text).unwrap();
            let before = settings.devices[id].clone();
            inst.store_settings(&mut settings);
            assert_eq!(settings.devices[id].get(UNLOCK_KEY), before.get(UNLOCK_KEY));
        }
        let text = file(&format!("[devices.{id}]\nunlocked = {stale}\n"));
        let mut settings = deserialize_settings(&text).unwrap();
        bench.inst(id).store_settings(&mut settings);
        assert_eq!(
            settings.devices[id][UNLOCK_KEY].as_str(),
            Some(mark.as_str())
        );

        // A free supply writes no unlock, and one in its table does not change it.
        for entry in [
            find(HM).unwrap(),
            find(IPS).unwrap(),
            find("sim-psu").unwrap(),
        ] {
            let text = file(&format!(
                "[devices.{}]\nunlocked = \"revision 1\"\n",
                entry.id
            ));
            assert_eq!(
                loaded_from(entry, &text).control,
                Control::Free,
                "{}",
                entry.id
            );
            let mut settings = AppSettings::default();
            SupplyInstrument::new(entry, None).store_settings(&mut settings);
            let table = settings.devices.get(entry.id);
            assert!(table.is_none_or(|table| !table.contains_key(UNLOCK_KEY)));
        }
    }

    #[test]
    fn a_locked_supply_sends_no_write() {
        use SupplyAction::*;
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        let inst = bench.inst(id);
        assert!(inst.live() && inst.data.as_ref().unwrap().output_on);
        assert_eq!(inst.control, Control::Locked);
        let mut writes = vec![Output(true), Output(false)];
        writes.extend(SupplyField::ALL.map(|field| Set(field, 1.0)));
        writes.extend([Recall(0), Store(0), Buzzer(true)]);
        for action in writes {
            act(&mut bench, id, action);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{action:?}");
        }
        let refused = bench.with_supply(id, |inst, _| inst.switch_output_off());
        assert_eq!(refused, Err("readings only"));
        assert_eq!(bench.sent_to(id), Vec::<String>::new());

        // Reading and the connection go out.
        for (action, expected) in [
            (Refresh, "RefreshNow"),
            (ScanPorts, "RefreshPorts"),
            (Disconnect, "Disconnect"),
        ] {
            act(&mut bench, id, action);
            assert_eq!(bench.sent_to(id), [expected], "{action:?}");
        }
        assert!(!bench.inst(id).values.port.is_empty());
        act(&mut bench, id, Connect);
        let sent = bench.sent_to(id);
        assert!(
            sent.len() == 1 && sent[0].starts_with("Connect("),
            "{sent:?}"
        );
        for other in REAL_SUPPLIES {
            assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{other}");
        }

        // Unlocked, the writes of what it has go out: the lock held them back.
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        for (action, expected) in [
            (Output(false), "SetOutput(false)"),
            (Set(SupplyField::Voltage, 1.0), "SetVoltage(1.0)"),
            (Set(SupplyField::Current, 1.0), "SetCurrent(1.0)"),
        ] {
            act(&mut bench, id, action);
            assert_eq!(bench.sent_to(id), [expected], "{action:?}");
        }
        let done = bench.with_supply(id, |inst, _| inst.switch_output_off());
        assert_eq!(done, Ok(()));
        assert_eq!(bench.sent_to(id), ["SetOutput(false)"]);
    }

    #[test]
    fn a_locked_supply_with_every_part_sends_no_write_until_unlocked() {
        use SupplyAction::*;
        // The made-up supply has every part the test profile lacks: OVP, OCP, OPP, three slots
        // and a buzzer. The demo state locks it.
        let id = TEST_PSU.id;
        let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[DemoState::SupplyLocked]);
        assert_eq!(bench.inst(id).control, Control::Locked);
        let store =
            |slot: u8| format!("SavePreset({slot}, MemoryPreset {{ voltage: 5.0, current: 1.0 }})");
        let mut cases: Vec<(SupplyAction, String)> = vec![
            (Set(SupplyField::Ovp, 5.5), "SetOvp(5.5)".to_string()),
            (Set(SupplyField::Ocp, 1.25), "SetOcp(1.25)".to_string()),
            (Set(SupplyField::Opp, 40.0), "SetOpp(40.0)".to_string()),
            (Buzzer(false), "SetBuzzer(false)".to_string()),
            (Buzzer(true), "SetBuzzer(true)".to_string()),
        ];
        for slot in 0..3 {
            cases.push((Recall(slot), format!("RecallPreset({slot})")));
            cases.push((Store(slot), store(slot)));
        }
        for (action, _) in &cases {
            act(&mut bench, id, *action);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{action:?}");
        }
        assert_eq!(
            bench.with_supply(id, |inst, _| inst.switch_output_off()),
            Err("readings only")
        );
        assert_eq!(bench.sent_to(id), Vec::<String>::new());

        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        for (action, expected) in &cases {
            act(&mut bench, id, *action);
            assert_eq!(bench.sent_to(id), [expected.as_str()], "{action:?}");
        }
    }

    #[test]
    fn writable_needs_live_data_and_no_lock() {
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert!(bench.inst(id).live());
        assert!(!bench.inst(id).writable());
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert!(bench.inst(id).writable());
        // A free supply while it is live.
        assert!(bench.inst(HM).writable());

        // Connected without data of this connection, then with it, then disconnected.
        for supply in [id, HM] {
            bench.deliver_connection(supply, ConnectionState::Connected);
            bench.frame();
            assert!(!bench.inst(supply).writable(), "{supply}");
            bench.deliver_same_data(supply);
            bench.frame();
            assert!(bench.inst(supply).writable(), "{supply}");
            bench.deliver_connection(supply, ConnectionState::Disconnected);
            bench.frame();
            assert!(!bench.inst(supply).writable(), "{supply}");
        }
    }

    #[test]
    fn an_empty_port_warns_and_sends_nothing() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyOff]);
        for (id, warning) in [
            (HM, "Choose a serial port for the HM310T first."),
            (IPS, "Choose a serial port for the IPS3608 first."),
        ] {
            // Blanks count as no port.
            bench.inst_mut(id).values.port = "  ".to_string();
            let logged = bench.app.logs.entries().len();
            act(&mut bench, id, SupplyAction::Connect);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let lines: Vec<_> = bench.app.logs.entries().iter().skip(logged).collect();
            assert_eq!(lines.len(), 1, "{id}");
            let line = (
                lines[0].source.as_str(),
                lines[0].level,
                lines[0].message.as_str(),
            );
            assert_eq!(line, (id, LogLevel::Warn, warning));
        }
    }

    #[test]
    fn connect_sends_the_settings_as_connection_values() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm = &mut bench.inst_mut(HM).values;
        hm.numbers.insert("baud", 19_200);
        hm.numbers.insert("slave", 7);
        hm.numbers.insert("timeout_ms", 650);
        let ips = &mut bench.inst_mut(IPS).values;
        ips.port = " /dev/cu.usbmodem99 ".to_string();
        ips.numbers.insert("timeout_ms", 1_500);
        act(&mut bench, HM, SupplyAction::Connect);
        act(&mut bench, IPS, SupplyAction::Connect);
        let numbers = r#"{"baud": 19200, "slave": 7, "timeout_ms": 650}"#;
        let port = r#""/dev/cu.usbserial-1420""#;
        let hm = format!("Connect(ConnectionValues {{ port: {port}, numbers: {numbers} }})");
        assert_eq!(bench.sent_to(HM), [hm]);
        let ips = r#"Connect(ConnectionValues { port: "/dev/cu.usbmodem99", numbers: {"timeout_ms": 1500} })"#;
        assert_eq!(bench.sent_to(IPS), [ips]);
        // Every number the drivers' `connect` reads.
        for id in REAL_SUPPLIES {
            let keys: Vec<_> = bench.inst(id).values.numbers.keys().copied().collect();
            let expected = match id {
                HM => vec!["baud", "slave", "timeout_ms"],
                IPS => vec!["timeout_ms"],
                _ => unreachable!("{id}"),
            };
            assert_eq!(keys, expected, "{id}");
        }
    }

    #[test]
    fn a_detected_port_fills_an_empty_one_and_marks_the_settings() {
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let ctx = bench.ctx().clone();
        let ports = vec!["/dev/cu.usbmodem7".to_string(), "/dev/cu.x".to_string()];
        let found = |detected: Option<&str>| SupplyEvent::PortsUpdated {
            ports: ports.clone(),
            detected: detected.map(str::to_string),
        };
        // Drains the worker of `id` the way a frame does, without the frame's save, which in
        // demo mode clears the changed settings at once.
        let drain = |bench: &mut Bench, id: &str| {
            bench.app.settings_dirty = false;
            bench
                .app
                .with_supply(id, |inst, shell| inst.drain(shell, &ctx));
        };

        // A set port stays.
        bench.deliver(IPS, found(Some("/dev/cu.x")));
        drain(&mut bench, IPS);
        assert_eq!(bench.inst(IPS).ports, ports);
        assert_eq!(bench.inst(IPS).values.port, "/dev/cu.usbmodem14201");
        assert!(!bench.app.settings_dirty);

        bench.inst_mut(IPS).values.port.clear();
        let logged = bench.app.logs.entries().len();
        bench.deliver(IPS, found(Some("/dev/cu.x")));
        drain(&mut bench, IPS);
        assert_eq!(bench.inst(IPS).values.port, "/dev/cu.x");
        assert!(bench.app.settings_dirty);
        let lines: Vec<_> = bench.app.logs.entries().iter().skip(logged).collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (lines[0].source.as_str(), lines[0].message.as_str()),
            (IPS, "Detected IPS3608 on /dev/cu.x")
        );

        // The same for the HM310T (its worker detects none: it has no USB ids).
        bench.inst_mut(HM).values.port.clear();
        bench.deliver(HM, found(None));
        drain(&mut bench, HM);
        assert!(!bench.app.settings_dirty);
        bench.deliver(HM, found(Some("/dev/cu.usbmodem7")));
        drain(&mut bench, HM);
        assert_eq!(bench.inst(HM).ports, ports);
        assert_eq!(bench.inst(HM).values.port, "/dev/cu.usbmodem7");
        assert!(bench.app.settings_dirty);
    }

    #[test]
    fn the_supplies_take_their_settings_from_the_flat_keys_of_today() {
        let settings = AppSettings {
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            ..AppSettings::default()
        };
        let mut stored = AppSettings::default();
        for (id, port, numbers) in [
            (
                HM,
                "/dev/cu.usbserial-77",
                vec![("baud", 19_200), ("slave", 7), ("timeout_ms", 650)],
            ),
            (IPS, "/dev/cu.usbmodem99", vec![("timeout_ms", 1_500)]),
        ] {
            let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
            let info = inst.info();
            assert_eq!(inst.values, info.defaults(), "{id}: before the settings");
            // The defaults of the parameters are those of today's settings.
            inst.load_settings(&AppSettings::default());
            assert_eq!(inst.values, info.defaults(), "{id}: the default settings");

            inst.load_settings(&settings);
            let expected = ConnectionValues {
                port: port.to_string(),
                numbers: numbers.into_iter().collect(),
            };
            assert_eq!(inst.values, expected, "{id}");
            inst.store_settings(&mut stored);
        }
        // Stored into defaults, both give back every flat key they took, and nothing else
        // changed but their tables.
        assert_eq!(stored.devices.keys().collect::<Vec<_>>(), [IPS, HM]);
        stored.devices.clear();
        assert_eq!(stored, settings);
    }

    /// A number outside the range its parameter declares loads as the nearer bound: slave 0 is
    /// the Modbus broadcast address, a timeout of 0 fails every read.
    #[test]
    fn connection_numbers_out_of_range_load_as_their_bounds() {
        for (id, table, numbers) in [
            (
                HM,
                "slave = 0\ntimeout_ms = 0\nbaud = 1000000",
                vec![("baud", 115_200), ("slave", 1), ("timeout_ms", 100)],
            ),
            (
                HM,
                "slave = 300\ntimeout_ms = 60000\nbaud = 300",
                vec![("baud", 1_200), ("slave", 247), ("timeout_ms", 5_000)],
            ),
            (IPS, "timeout_ms = 0", vec![("timeout_ms", 200)]),
            (IPS, "timeout_ms = 60000", vec![("timeout_ms", 5_000)]),
        ] {
            let mut settings = AppSettings::default();
            settings
                .devices
                .insert(id.to_string(), table.parse().unwrap());
            let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
            inst.load_settings(&settings);
            let numbers: BTreeMap<&str, u64> = numbers.into_iter().collect();
            assert_eq!(inst.values.numbers, numbers, "{id}: {table}");
        }
        // The flat keys of today too.
        let settings = AppSettings {
            hanmatek_slave: 0,
            hanmatek_timeout_ms: 0,
            ..AppSettings::default()
        };
        let mut inst = SupplyInstrument::new(find(HM).unwrap(), None);
        inst.load_settings(&settings);
        let numbers = [("slave", 1), ("timeout_ms", 100)];
        for (key, value) in numbers {
            assert_eq!(inst.values.number(key), Some(value), "{key}");
        }
    }

    /// What a build of `20a0397` writes (its `serialize_settings`, `toml::to_string_pretty`) for
    /// `settings_of_today()`: every key with a value other than its default.
    const FILE_OF_TODAY: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5025
rigol_timeout_ms = 2800
rigol_waveform_rate_hz = 8
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
fnirsi_port = "/dev/cu.usbmodem99"
fnirsi_timeout_ms = 1500
selected_tab = "Fnirsi"
export_dir = "/tmp/bench-exports"

[[rigol_measurement_slots]]
channel = 2
kind = "Frequency"

[[rigol_measurement_slots]]
channel = 3
kind = "Vpp"

[[rigol_measurement_slots]]
channel = 4
kind = "DutyCycle"

[[rigol_measurement_slots]]
channel = 1
kind = "RiseTime"
"#;

    fn slots_of_today() -> Vec<MeasurementSlotConfig> {
        let slot = |channel, kind| MeasurementSlotConfig { channel, kind };
        vec![
            slot(2, MeasurementKind::Frequency),
            slot(3, MeasurementKind::Vpp),
            slot(4, MeasurementKind::DutyCycle),
            slot(1, MeasurementKind::RiseTime),
        ]
    }

    /// The values of `FILE_OF_TODAY` in the type of `20a0397`.
    fn settings_of_today() -> SettingsAt20a0397 {
        SettingsAt20a0397 {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: slots_of_today(),
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            selected_tab: TabAt20a0397::Fnirsi,
            export_dir: Some("/tmp/bench-exports".into()),
        }
    }

    /// The instrument of the supply `id` with its values loaded from `settings`.
    fn loaded(id: &str, settings: &AppSettings) -> SupplyInstrument {
        let mut inst = SupplyInstrument::new(find(id).unwrap(), None);
        inst.load_settings(settings);
        inst
    }

    /// The values of the supply `id` loaded from the settings file `text`.
    fn values_from(id: &str, text: &str) -> ConnectionValues {
        loaded(id, &deserialize_settings(text).unwrap()).values
    }

    fn values(port: &str, numbers: &[(&'static str, u64)]) -> ConnectionValues {
        ConnectionValues {
            port: port.to_string(),
            numbers: numbers.iter().copied().collect(),
        }
    }

    /// `FILE_OF_TODAY` loaded, both supplies' values changed and stored, as the app saves them.
    fn written_by_the_new_build() -> (AppSettings, String) {
        let mut settings = deserialize_settings(FILE_OF_TODAY).unwrap();
        let mut hm = loaded(HM, &settings);
        hm.values = values(
            "/dev/cu.usbserial-88",
            &[("baud", 38_400), ("slave", 9), ("timeout_ms", 700)],
        );
        let mut ips = loaded(IPS, &settings);
        ips.values = values("/dev/cu.usbmodem12", &[("timeout_ms", 1_800)]);
        hm.store_settings(&mut settings);
        ips.store_settings(&mut settings);
        let text = serialize_settings(&settings).unwrap();
        (settings, text)
    }

    #[test]
    fn a_settings_file_of_today_loads_with_every_value() {
        // The text is the one a build of `20a0397` writes for these values.
        assert_eq!(
            toml::to_string_pretty(&settings_of_today()).unwrap(),
            FILE_OF_TODAY
        );
        let settings = deserialize_settings(FILE_OF_TODAY).unwrap();
        let expected = AppSettings {
            rigol_host: "192.0.2.10".to_string(),
            rigol_port: 5025,
            rigol_timeout_ms: 2800,
            rigol_measurement_slots: Some(toml::Value::try_from(slots_of_today()).unwrap()),
            rigol_waveform_rate_hz: 8,
            hanmatek_port: "/dev/cu.usbserial-77".to_string(),
            hanmatek_baud: 19_200,
            hanmatek_slave: 7,
            hanmatek_timeout_ms: 650,
            fnirsi_port: "/dev/cu.usbmodem99".to_string(),
            fnirsi_timeout_ms: 1_500,
            selected_tab: "Fnirsi".to_string(),
            tab: None,
            active_devices: None,
            export_dir: Some("/tmp/bench-exports".into()),
            devices: BTreeMap::new(),
        };
        assert_eq!(settings, expected);
        let hm = values(
            "/dev/cu.usbserial-77",
            &[("baud", 19_200), ("slave", 7), ("timeout_ms", 650)],
        );
        assert_eq!(loaded(HM, &settings).values, hm);
        let ips = values("/dev/cu.usbmodem99", &[("timeout_ms", 1_500)]);
        assert_eq!(loaded(IPS, &settings).values, ips);
    }

    #[test]
    fn the_new_file_has_a_table_per_active_supply_and_the_flat_keys_in_step() {
        let (_, text) = written_by_the_new_build();
        assert!(text.contains("\n[devices.hanmatek-hm310t]\n"), "{text}");
        assert!(text.contains("\n[devices.fnirsi-ips3608]\n"), "{text}");
        let file: toml::Table = text.parse().unwrap();
        let table = |id: &str| file["devices"][id].as_table().unwrap().clone();
        let hm: toml::Table = r#"port = "/dev/cu.usbserial-88"
baud = 38400
slave = 9
timeout_ms = 700"#
            .parse()
            .unwrap();
        assert_eq!(table(HM), hm);
        let ips: toml::Table = r#"port = "/dev/cu.usbmodem12"
timeout_ms = 1800"#
            .parse()
            .unwrap();
        assert_eq!(table(IPS), ips);
        // Every key an entry maps holds the value of its table.
        for id in REAL_SUPPLIES {
            let keys = find(id).unwrap().legacy.unwrap().keys;
            assert_eq!(keys.len(), table(id).len(), "{id}");
            for (key, flat) in keys {
                assert_eq!(file.get(*flat), table(id).get(*key), "{id}: {flat}");
            }
        }
    }

    #[test]
    fn a_file_the_new_build_writes_loads_in_a_build_of_today() {
        let (settings, text) = written_by_the_new_build();
        let old: SettingsAt20a0397 = toml::from_str(&text).unwrap();
        assert_eq!(settings.selected_tab, "Fnirsi");
        let slots = settings.rigol_measurement_slots.clone().unwrap();
        let expected = SettingsAt20a0397 {
            rigol_host: settings.rigol_host.clone(),
            rigol_port: settings.rigol_port,
            rigol_timeout_ms: settings.rigol_timeout_ms,
            rigol_measurement_slots: slots.try_into().unwrap(),
            rigol_waveform_rate_hz: settings.rigol_waveform_rate_hz,
            hanmatek_port: "/dev/cu.usbserial-88".to_string(),
            hanmatek_baud: 38_400,
            hanmatek_slave: 9,
            hanmatek_timeout_ms: 700,
            fnirsi_port: "/dev/cu.usbmodem12".to_string(),
            fnirsi_timeout_ms: 1_800,
            selected_tab: TabAt20a0397::Fnirsi,
            export_dir: settings.export_dir.clone(),
        };
        assert_eq!(old, expected);
        // The values the new build keeps in its flat fields are the same.
        let flat = (
            settings.hanmatek_port.as_str(),
            settings.hanmatek_baud,
            settings.hanmatek_slave,
            settings.hanmatek_timeout_ms,
            settings.fnirsi_port.as_str(),
            settings.fnirsi_timeout_ms,
        );
        let in_old = (
            old.hanmatek_port.as_str(),
            old.hanmatek_baud,
            old.hanmatek_slave,
            old.hanmatek_timeout_ms,
            old.fnirsi_port.as_str(),
            old.fnirsi_timeout_ms,
        );
        assert_eq!(flat, in_old);
        assert_eq!(old.rigol_measurement_slots, slots_of_today());
    }

    #[test]
    fn a_table_value_wins_and_a_missing_or_mistyped_one_falls_back() {
        // A file of today without the IPS3608's keys (a build of before them wrote it).
        let flat = r#"rigol_host = ""
rigol_port = 5555
rigol_timeout_ms = 3000
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 450
selected_tab = "Hanmatek"
"#;
        let with = |tables: &str| format!("{flat}\n{tables}");
        let hm_flat = [("baud", 19_200), ("slave", 7), ("timeout_ms", 450)];
        assert_eq!(
            values_from(HM, flat),
            values("/dev/cu.usbserial-77", &hm_flat)
        );

        // The table's value wins; one that is missing, mistyped or negative comes from the flat
        // key.
        let tables = r#"[devices.hanmatek-hm310t]
port = 5
slave = -1
timeout_ms = 900
"#;
        let expected = [("baud", 19_200), ("slave", 7), ("timeout_ms", 900)];
        assert_eq!(
            values_from(HM, &with(tables)),
            values("/dev/cu.usbserial-77", &expected)
        );
        for baud in ["\"fast\"", "9600.0", "true"] {
            let tables = format!("[devices.hanmatek-hm310t]\nbaud = {baud}\n");
            assert_eq!(
                values_from(HM, &with(&tables)),
                values("/dev/cu.usbserial-77", &hm_flat),
                "{baud}"
            );
        }
        let tables = "[devices.hanmatek-hm310t]\nport = \"/dev/cu.usbserial-88\"\nbaud = 4800\n";
        let expected = [("baud", 4_800), ("slave", 7), ("timeout_ms", 450)];
        assert_eq!(
            values_from(HM, &with(tables)),
            values("/dev/cu.usbserial-88", &expected)
        );

        // Neither a table value nor a flat key in the file: the default.
        let ips_default = values("", &[("timeout_ms", 1_000)]);
        assert_eq!(values_from(IPS, flat), ips_default);
        let tables = "[devices.fnirsi-ips3608]\ntimeout_ms = \"slow\"\n";
        assert_eq!(values_from(IPS, &with(tables)), ips_default);
        let tables = "[devices.fnirsi-ips3608]\nport = \"/dev/cu.usbmodem5\"\n";
        assert_eq!(
            values_from(IPS, &with(tables)),
            values("/dev/cu.usbmodem5", &[("timeout_ms", 1_000)])
        );

        // A supply without flat keys: its table, else its default.
        let test_psu = |text: &str| {
            let mut inst = SupplyInstrument::new(&TEST_PSU, None);
            inst.load_settings(&deserialize_settings(text).unwrap());
            inst.values
        };
        assert_eq!(test_psu(flat), values("", &[("unit", 1)]));
        let table = |unit: &str| with(&format!("[devices.test-psu]\nunit = {unit}\n"));
        assert_eq!(test_psu(&table("5")), values("", &[("unit", 5)]));
        assert_eq!(test_psu(&table("\"x\"")), values("", &[("unit", 1)]));
    }

    #[test]
    fn the_table_of_a_device_that_is_not_active_is_kept() {
        let tables = r#"
[devices.some-psu]
port = "/dev/cu.usbserial-9"
volts = [1.5, 3.3]
limits = { voltage = 30.0, current = 5 }

[devices.sim-psu]
unit = 3

[devices.hanmatek-hm310t]
parity = "none"
"#;
        let text = format!("{FILE_OF_TODAY}{tables}");
        let read: toml::Table = text.parse().unwrap();
        let mut settings = deserialize_settings(&text).unwrap();
        // A save: every active supply stores its values.
        for id in REAL_SUPPLIES {
            loaded(id, &settings).store_settings(&mut settings);
        }
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        for id in ["some-psu", "sim-psu"] {
            assert_eq!(written["devices"][id], read["devices"][id], "{id}");
        }
        // A key an active supply does not know stays in its table too.
        assert_eq!(written["devices"][HM]["parity"].as_str(), Some("none"));
        assert_eq!(
            written["devices"][HM]["port"].as_str(),
            Some("/dev/cu.usbserial-77")
        );
    }

    #[test]
    fn a_value_that_does_not_fit_the_flat_key_leaves_it() {
        let text = format!("{FILE_OF_TODAY}\n[devices.hanmatek-hm310t]\nslave = 300\n");
        let mut settings = deserialize_settings(&text).unwrap();
        let mut hm = loaded(HM, &settings);
        // A load keeps a number to its range; a value from elsewhere may lie outside it.
        assert_eq!(hm.values.number("slave"), Some(247));
        hm.values.numbers.insert("slave", 300);
        hm.store_settings(&mut settings);
        assert_eq!(settings.hanmatek_slave, 7);
        let written: toml::Table = serialize_settings(&settings).unwrap().parse().unwrap();
        assert_eq!(written["hanmatek_slave"].as_integer(), Some(7));
        assert_eq!(written["devices"][HM]["slave"].as_integer(), Some(300));
        // A build of `20a0397` still loads the file, with the flat key's value.
        let old: SettingsAt20a0397 = toml::from_str(&written.to_string()).unwrap();
        assert_eq!(old.hanmatek_slave, 7);
    }

    /// The lines of the file at `path`.
    fn file_lines(path: &std::path::Path) -> Vec<String> {
        let text = std::fs::read_to_string(path);
        let text = text.unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        text.lines().map(str::to_string).collect()
    }

    /// `text` has the form of a local time in RFC 3339 with milliseconds and the offset:
    /// `2026-12-12T14:30:05.250+02:00`.
    fn assert_timestamp(text: &str, what: &str) {
        let form: Vec<bool> = text.chars().map(|c| c.is_ascii_digit()).collect();
        let marks: Vec<(usize, char)> = text
            .char_indices()
            .filter(|(_, c)| !c.is_ascii_digit())
            .collect();
        let sign = text.chars().nth(23).filter(|c| matches!(c, '+' | '-'));
        let expected = [
            (4, '-'),
            (7, '-'),
            (10, 'T'),
            (13, ':'),
            (16, ':'),
            (19, '.'),
            (23, sign.unwrap_or('?')),
            (26, ':'),
        ];
        assert!(
            form.len() == 29 && sign.is_some() && marks == expected,
            "{what}: {text}"
        );
    }

    /// The fields of a recorded row after its time: what `csv::row` makes of `data` read `t_s`
    /// seconds after the first row.
    fn row_after_time(info: &SupplyInfo, data: &SupplyData, t_s: f64) -> String {
        let row = csv::row(info, &SupplySample::of(0.0, data), csv::now(), t_s);
        let (_, rest) = row.split_once(',').unwrap();
        rest.to_string()
    }

    #[test]
    fn export_writes_the_trend_into_the_file_the_dialog_names() {
        let now = time::macros::datetime!(2026-12-12 14:30:00 +01:00);
        for id in supply_ids() {
            let dir = TempDir::new("supply-export");
            let path = dir.path().join("trend.csv");
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let samples: Vec<SupplySample> = bench.inst(id).history.iter().cloned().collect();
            let logged = bench.app.logs.entries().len();

            // Cancel: no file and no line.
            bench.app.save_file_answer = Some(None);
            bench.with_supply(id, |inst, shell| inst.export_csv(shell, now, 0.0));
            assert!(dir.is_empty(), "{id}");
            assert_eq!(lines_since(&bench, logged), [], "{id}");

            // The demo's history ends at the egui time 0, which is `now`.
            bench.app.save_file_answer = Some(Some(path.clone()));
            bench.with_supply(id, |inst, shell| inst.export_csv(shell, now, 0.0));
            let message = format!("Exported 1800 readings to {}", path.display());
            let line = (id.to_string(), LogLevel::Info, message);
            assert_eq!(lines_since(&bench, logged), [line], "{id}");
            assert_eq!(bench.app.settings.export_dir.as_deref(), Some(dir.path()));
            let mut expected = Vec::new();
            let info = bench.inst(id).info();
            csv::write_history(&mut expected, info, &samples, now, 0.0).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), expected, "{id}");
            let lines = file_lines(&path);
            assert_eq!(
                (lines.len(), lines[0].as_str()),
                (1801, csv::HEADER),
                "{id}"
            );
            let (first, last) = (&lines[1], &lines[1800]);
            assert!(
                first.starts_with("2026-12-12T14:15:00.500+01:00,0.000,"),
                "{first}"
            );
            assert!(
                last.starts_with("2026-12-12T14:30:00.000+01:00,899.500,"),
                "{last}"
            );
            for each in supply_ids() {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{id}: {each}");
            }
        }
    }

    #[test]
    fn an_export_that_fails_logs_its_error() {
        let dir = TempDir::new("supply-export-fails");
        let path = dir.path().join("missing").join("trend.csv");
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let logged = bench.app.logs.entries().len();
        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.with_supply(HM, |inst, shell| inst.export_csv(shell, csv::now(), 0.0));
        let lines = lines_since(&bench, logged);
        let start = format!("Export to {} failed: ", path.display());
        assert!(
            matches!(&lines[..], [(source, LogLevel::Error, message)]
                if source == HM && message.starts_with(&start)),
            "{lines:?}"
        );
    }

    #[test]
    fn a_trip_gets_one_line_in_the_log_and_a_new_one_another() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let logged = bench.app.logs.entries().len();
            let mut data = bench.inst(id).data.clone().unwrap();
            data.trips.clear();
            bench.deliver_data(id, data.clone());
            bench.frame();
            // OCP trips the output off: one line; the same trip again: none.
            data.trips = vec!["OCP".to_string()];
            data.output_on = false;
            bench.deliver_data(id, data.clone());
            bench.frame();
            bench.deliver_data(id, data.clone());
            bench.frame();
            // Cleared, then OPP: a line for OPP.
            data.trips.clear();
            bench.deliver_data(id, data.clone());
            data.trips = vec!["OPP".to_string()];
            bench.deliver_data(id, data);
            bench.frame();
            let warn = |text: &str| (id.to_string(), LogLevel::Warn, text.to_string());
            assert_eq!(
                lines_since(&bench, logged),
                [
                    warn("OCP tripped; the output is off"),
                    warn("OPP tripped; the output is off")
                ],
                "{id}"
            );
        }
    }

    #[test]
    fn a_recording_writes_a_row_per_reading_until_it_stops() {
        for id in supply_ids() {
            let dir = TempDir::new("supply-record");
            let path = dir.path().join("record.csv");
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let info = bench.inst(id).info();
            let logged = bench.app.logs.entries().len();
            bench.app.save_file_answer = Some(Some(path.clone()));
            bench.with_supply(id, |inst, shell| inst.start_recording(shell));
            let started = format!("Recording to {}", path.display());
            let line = (id.to_string(), LogLevel::Info, started);
            assert_eq!(lines_since(&bench, logged), [line], "{id}");
            assert_eq!(file_lines(&path), [csv::HEADER], "{id}");

            // Two reports in one frame are two rows, and one entry of the history.
            let history = bench.inst(id).history.len();
            let mut data = bench.inst(id).data.clone().unwrap();
            data.voltage = 8.0;
            bench.deliver_data(id, data.clone());
            let mut tripped = data.clone();
            tripped.voltage = 9.0;
            tripped.output_on = false;
            tripped.trips = vec!["OVP".to_string()];
            tripped.regulation = Some(Regulation::Cc);
            bench.deliver_data(id, tripped.clone());
            bench.frame();
            let first = bench.ctx().input(|input| input.time);
            assert_eq!(bench.inst(id).history.len(), history + 1, "{id}");
            bench.wait(0.5);
            bench.deliver_data(id, data.clone());
            bench.frame();
            let third = bench.ctx().input(|input| input.time) - first;

            let lines = file_lines(&path);
            assert_eq!(lines.len(), 4, "{id}: {lines:?}");
            let expected = [
                row_after_time(info, &data, 0.0),
                row_after_time(info, &tripped, 0.0),
                row_after_time(info, &data, third),
            ];
            for (line, expected) in lines[1..].iter().zip(expected) {
                let (time, rest) = line.split_once(',').unwrap();
                assert_timestamp(time, id);
                assert_eq!(rest, expected, "{id}");
            }

            let logged = bench.app.logs.entries().len();
            bench.with_supply(id, |inst, shell| inst.stop_recording(shell));
            let stopped = format!("Recorded 3 readings to {}", path.display());
            let line = (id.to_string(), LogLevel::Info, stopped);
            assert_eq!(lines_since(&bench, logged), [line], "{id}");
            assert!(bench.inst(id).recording.is_none(), "{id}");
            // A report after the stop adds no row.
            bench.deliver_same_data(id);
            bench.frame();
            assert_eq!(file_lines(&path).len(), 4, "{id}");
            for each in supply_ids() {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{id}: {each}");
            }
        }
    }

    #[test]
    fn the_end_of_the_connection_ends_the_recording() {
        let failed = "serial I/O failed: the port is gone (No such device or address)";
        for (state, level) in [
            (ConnectionState::Disconnected, LogLevel::Info),
            (ConnectionState::Error(failed.to_string()), LogLevel::Error),
        ] {
            for id in supply_ids() {
                let what = format!("{id} {state:?}");
                let dir = TempDir::new("supply-record-ends");
                let path = dir.path().join("record.csv");
                let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                bench.app.save_file_answer = Some(Some(path.clone()));
                bench.with_supply(id, |inst, shell| inst.start_recording(shell));
                bench.deliver_same_data(id);
                bench.frame();
                let logged = bench.app.logs.entries().len();
                bench.deliver_connection(id, state.clone());
                bench.frame();
                assert!(bench.inst(id).recording.is_none(), "{what}");
                let lines = lines_since(&bench, logged);
                let recorded = format!("Recorded 1 reading to {}", path.display());
                let levels: Vec<LogLevel> = lines.iter().map(|line| line.1).collect();
                assert_eq!(levels, [level, LogLevel::Info], "{what}: {lines:?}");
                assert_eq!(lines[1].2, recorded, "{what}");
                assert_eq!(file_lines(&path).len(), 2, "{what}");
            }
        }
    }

    #[test]
    fn a_failed_write_ends_the_recording_with_an_error() {
        let dir = TempDir::new("supply-record-fails");
        let path = dir.path().join("record.csv");
        std::fs::write(&path, "").unwrap();
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let recording = Recording::read_only(path.clone()).unwrap();
        bench.inst_mut(HM).recording = Some(recording);
        let logged = bench.app.logs.entries().len();
        bench.deliver_same_data(HM);
        bench.frame();
        assert!(bench.inst(HM).recording.is_none());
        let lines = lines_since(&bench, logged);
        let start = format!("Recording to {} failed after 0 readings: ", path.display());
        assert!(
            matches!(&lines[..], [(source, LogLevel::Error, message)]
                if source == HM && message.starts_with(&start)),
            "{lines:?}"
        );
        assert_eq!(bench.sent_to(HM), Vec::<String>::new());
    }

    #[test]
    fn a_supply_in_readings_only_records_and_exports_and_gets_no_write() {
        let dir = TempDir::new("supply-record-locked");
        let (recorded, exported) = (dir.path().join("record.csv"), dir.path().join("trend.csv"));
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[DemoState::SupplyLocked]);
        assert!(bench.inst(IPS).readings_only());
        bench.app.save_file_answer = Some(Some(recorded.clone()));
        bench.with_supply(IPS, |inst, shell| inst.start_recording(shell));
        bench.deliver_same_data(IPS);
        bench.frame();
        bench.with_supply(IPS, |inst, shell| inst.stop_recording(shell));
        assert_eq!(file_lines(&recorded).len(), 2);
        bench.app.save_file_answer = Some(Some(exported.clone()));
        let now = bench.ctx().input(|input| input.time);
        bench.with_supply(IPS, |inst, shell| inst.export_csv(shell, csv::now(), now));
        assert_eq!(
            file_lines(&exported).len(),
            1 + bench.inst(IPS).history.len()
        );
        assert_eq!(bench.sent_to(IPS), Vec::<String>::new());
    }

    #[test]
    fn the_egui_time_runs_on_from_the_last_drain() {
        let mut inst = SupplyInstrument::new(bench_device(IPS).unwrap(), None);
        assert_eq!(inst.egui_time(), 0.0, "no drain yet");
        inst.clock = Some((Instant::now() - Duration::from_millis(50), 10.0));
        assert!(inst.egui_time() >= 10.05, "{}", inst.egui_time());
    }
}
