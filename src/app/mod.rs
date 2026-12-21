//! Application orchestration layer.
//!
//! `BenchControlApp` is the shell: it holds one instrument per active device, in tab order,
//! drains and ticks them every frame, draws the pages, persists the user settings and steps a
//! pending capture. The instruments forward the commands to their device worker threads and turn
//! the workers' events into the state their pages draw.

use std::sync::Arc;

use eframe::egui::{self, Context, Vec2};

use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::{
    AppSettings, copy_settings_once, load_settings, old_settings_path, save_settings, settings_path,
};
use crate::core::types::{AppTab, ConnectionState, Wake};
use crate::devices::{self, DeviceEntry, Kind};
use crate::ui;
use crate::ui::console::meter::instrument::MeterInstrument;
use crate::ui::console::multimeter::instrument::MultimeterInstrument;
use crate::ui::console::scope::instrument::ScopeInstrument;
use crate::ui::console::supply::instrument::SupplyInstrument;
use crate::ui::console::tab_bar::{MAX_ACTIVE_DEVICES, TabAction};
use instrument::{Instrument, SaveDialog, Shell};

pub(crate) mod capture;
pub(crate) mod demo;
pub(crate) mod instrument;

pub use capture::DevOptions;

/// The value of `selected_tab` in the settings for the Logs page.
const LOGS_TAB: &str = "Logs";

/// The Logs page in `BCP_TAB` and in the settings key `tab`.
pub(crate) const LOGS_ID: &str = "logs";

/// How often a frame polls an open save dialog for its answer.
const SAVE_DIALOG_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// Central application state for the desktop UI: the shell.
///
/// It keeps transport and protocol logic out of the UI layer and holds no device state: each
/// active device's instrument holds its own, and its worker does the blocking device work. The
/// shell keeps the settings file, the log, the page shown, demo mode, the capture, the window's
/// minimum size, the Tab pause of the keys and the save dialog it lends (`Shell`).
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
    /// Test builds only: what the next save dialog returns instead of asking; `Some(None)` is
    /// Cancel. Taken by that call (`Shell::pick_save_file`).
    #[cfg(test)]
    pub(crate) save_file_answer: Option<Option<std::path::PathBuf>>,
    /// The native save dialog it lends: the one open, polled every frame, or its answer.
    pub(crate) save_dialog: SaveDialog,
    /// Smallest window size last sent to the window, in egui points, with
    /// the zoom it was sent at (the window turns it into pixels with that zoom).
    pub(crate) min_size_sent: Option<(egui::Vec2, f32)>,
    pub(crate) logs: LogStore,
    /// The instrument of every active device, in tab order.
    pub(crate) instruments: Vec<Box<dyn Instrument>>,
    /// The Tab pause of the pages' keys.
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

        // Demo mode gets handles without a worker thread, so that nothing in
        // it (Connect, Scan, an output control) can reach an instrument. A
        // worker wakes the UI with each of its events.
        let demo = dev.demo.is_some();
        let wake = (!demo).then(|| {
            let ctx = cc.egui_ctx.clone();
            let wake: Wake = Arc::new(move || ctx.request_repaint());
            wake
        });
        // Every active device gets its instrument, with its values from the settings; in demo
        // mode without a worker. An inactive one has none.
        let mut instruments = Vec::new();
        for &entry in &active {
            let mut instrument = instrument_for(entry, wake.clone());
            instrument.load_settings(&settings);
            instruments.push(instrument);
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
            save_dialog: SaveDialog::default(),
            min_size_sent: None,
            logs: LogStore::default(),
            instruments,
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
                for instrument in &mut app.instruments {
                    instrument.start();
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

    /// The shortcuts of the page shown, for the status bar: its instrument's hints; none on the
    /// Logs page.
    pub(crate) fn selected_hints(&self) -> &'static [(&'static str, &'static str)] {
        let AppTab::Device(id) = self.selected else {
            return &[];
        };
        let mut instruments = self.instruments.iter();
        let shown = instruments.find(|instrument| instrument.entry().id == id);
        shown.map_or(&[], |instrument| instrument.hints())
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
        let size = min_window_size();
        if self.min_size_sent != Some((size, zoom)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
            self.min_size_sent = Some((size, zoom));
        }
    }

    /// Polls the open save dialog; once the user answered, hands the answer to the instrument
    /// that asked (`save_answered`). An answer no save takes is dropped.
    pub(crate) fn answer_save_dialog(&mut self) {
        let Some(key) = self.save_dialog.poll() else {
            return;
        };
        self.with_instrument(key.device, |instrument, shell| {
            instrument.save_answered(key.purpose, shell);
        });
        self.save_dialog.forget_answer();
    }

    /// Keeps the frames coming while a save dialog is open, so that a later frame polls it.
    /// Asked after the pages drew, so that it counts for a dialog a click opened in this frame.
    fn keep_polling_save_dialog(&self, ctx: &Context) {
        if self.save_dialog.is_open() {
            ctx.request_repaint_after(SAVE_DIALOG_POLL);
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
            selected: self.selected,
            export_dir: &mut self.settings.export_dir,
            save_dialog: &mut self.save_dialog,
            #[cfg(test)]
            save_file_answer: &mut self.save_file_answer,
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

    /// Whether "All outputs off" has anything to switch off: an instrument whose output is live
    /// and that is not in readings only.
    pub(crate) fn any_output_live(&self) -> bool {
        self.instruments
            .iter()
            .any(|instrument| instrument.output_live() && !instrument.readings_only())
    }

    /// The names of the instruments whose connection ended while their output was last reported
    /// on: "All outputs off" cannot reach them.
    pub(crate) fn outputs_left_on(&self) -> Vec<&'static str> {
        let left = self.instruments.iter();
        let left = left.filter(|instrument| instrument.output_left_on());
        left.map(|instrument| instrument.entry().name).collect()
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
    /// skipped and named in the log line, never silently. Every other one ends a sequence on its
    /// way (`stop_sequence`), which switching its output off would have ended: one with its
    /// output off would go on stepping the setpoints it puts out once the output comes on.
    pub(crate) fn all_outputs_off(&mut self) {
        let mut switched = false;
        let mut skipped = Vec::new();
        for instrument in &mut self.instruments {
            if !instrument.output_live() {
                instrument.stop_sequence();
                continue;
            }
            match instrument.switch_output_off() {
                Ok(()) => switched = true,
                Err(reason) => {
                    instrument.stop_sequence();
                    skipped.push((instrument.entry().name, reason));
                }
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

    /// Every instrument takes the events its worker sent since the last frame, in tab order.
    fn drain_runtime_events(&mut self, ctx: &Context) {
        let (instruments, mut shell) = self.split();
        for instrument in instruments {
            instrument.drain(&mut shell, ctx);
        }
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
}

impl eframe::App for BenchControlApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.drain_runtime_events(ctx);
        self.answer_save_dialog();
        let (instruments, mut shell) = self.split();
        for instrument in instruments {
            instrument.tick(&mut shell, ctx);
        }

        self.sync_min_size(ctx);
        ui::console::show(self, ctx);
        self.keep_polling_save_dialog(ctx);
        self.persist_settings_if_needed();
        self.step_capture(ctx);
    }
}

/// The instrument of the active device `entry`, by its kind; with `wake` its worker runs, without
/// it (demo mode) it has an idle handle.
fn instrument_for(entry: &'static DeviceEntry, wake: Option<Wake>) -> Box<dyn Instrument> {
    match entry.kind {
        Kind::Scope => Box::new(ScopeInstrument::new(entry, wake)),
        Kind::Supply(_) => Box::new(SupplyInstrument::new(entry, wake)),
        Kind::Meter => Box::new(MeterInstrument::new(entry, wake)),
        Kind::Multimeter => Box::new(MultimeterInstrument::new(entry, wake)),
    }
}

/// The smallest inner size of the window, in egui points: the fixed pages
/// need 1200 x 740 points at any zoom.
pub(crate) fn min_window_size() -> Vec2 {
    Vec2::new(1200.0, 740.0)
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

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crate::devices::rigol::model::RigolWaveform;
    use crate::ui::console::meter::instrument::MeterInstrument;
    use crate::ui::console::multimeter::instrument::MultimeterInstrument;
    use crate::ui::console::scope::instrument::ScopeInstrument;
    use crate::ui::console::tab_bar::TabAction;

    /// The device id of the oscilloscope.
    const SCOPE: &str = "rigol-dho924s";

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
        assert_eq!(app.instruments.len(), 4);
        for instrument in &app.instruments {
            let id = instrument.entry().id;
            let any: &dyn std::any::Any = instrument.as_ref();
            if let Some(meter) = any.downcast_ref::<MeterInstrument>() {
                assert!(!meter.has_worker(), "{id}");
                continue;
            }
            if let Some(scope) = any.downcast_ref::<ScopeInstrument>() {
                assert!(!scope.has_worker(), "{id}");
                continue;
            }
            let supply = app
                .supply(id)
                .unwrap_or_else(|| panic!("{id} is neither a supply, the meter nor the scope"));
            assert_eq!(supply.handle.receiver().try_recv().err(), closed, "{id}");
        }
    }

    #[test]
    fn demo_mode_runs_no_multimeter_worker() {
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::devices::find;

        // As `BCP_DEMO=1 BCP_DEVICES=rigol-dm858` starts it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            devices: Some(vec![find("rigol-dm858").unwrap()]),
            ..Default::default()
        };
        let app = BenchControlApp::new(&cc, dev);
        assert_eq!(app.instruments.len(), 1);
        let any: &dyn std::any::Any = app.instruments[0].as_ref();
        let multimeter = any.downcast_ref::<MultimeterInstrument>();
        let multimeter = multimeter.expect("the multimeter's instrument");
        assert!(!multimeter.has_worker());
    }

    /// The ids of the instruments of `app`, in their order.
    fn instrument_ids(app: &super::BenchControlApp) -> Vec<&'static str> {
        let instruments = app.instruments.iter();
        instruments
            .map(|instrument| instrument.entry().id)
            .collect()
    }

    #[test]
    fn the_app_holds_one_instrument_per_active_device_in_tab_order() {
        use super::instrument::Instrument;
        use crate::core::types::AppTab;
        use crate::ui::console::supply::instrument::SupplyInstrument;
        use crate::ui::console::testing::{Bench, HM, IPS};
        const METER: &str = "fnirsi-fnb58";

        // The starter devices: the scope, the two supplies and the meter.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let ids = instrument_ids(&bench.app);
        assert_eq!(ids, [SCOPE, HM, IPS, METER]);
        for id in [HM, IPS] {
            assert_eq!(bench.app.supply(id).map(|supply| supply.entry.id), Some(id));
            let found = bench.app.instrument::<SupplyInstrument>(id);
            assert_eq!(found.map(|supply| supply.entry.id), Some(id));
            assert_eq!(
                bench.app.supply_mut(id).map(|supply| supply.entry.id),
                Some(id)
            );
        }
        let meter = bench.app.instrument::<MeterInstrument>(METER);
        assert_eq!(meter.map(|meter| meter.entry().id), Some(METER));
        assert_eq!(bench.meter_inst().entry().id, METER);
        let scope = bench.app.instrument::<ScopeInstrument>(SCOPE);
        assert_eq!(scope.map(|scope| scope.entry().id), Some(SCOPE));
        assert_eq!(bench.scope_inst().entry().id, SCOPE);
        for id in [SCOPE, METER, "nope"] {
            assert!(bench.app.supply(id).is_none(), "{id}");
            assert!(bench.app.supply_mut(id).is_none(), "{id}");
        }
        for id in [HM, IPS, SCOPE, "nope"] {
            let meter = bench.app.instrument::<MeterInstrument>(id);
            assert!(meter.is_none(), "{id}");
        }
        for id in [HM, IPS, METER, "nope"] {
            let scope = bench.app.instrument::<ScopeInstrument>(id);
            assert!(scope.is_none(), "{id}");
        }

        // `BCP_DEVICES=fnirsi-fnb58,hanmatek-hm310t`: the meter, then the HM310T; with the
        // scope after the meter, the scope second.
        for ids in [[METER, HM], [METER, SCOPE]] {
            let bench = Bench::with_devices(&ids, AppTab::Device(METER), [1440.0, 900.0], &[]);
            assert_eq!(instrument_ids(&bench.app), ids);
        }
    }

    #[test]
    fn an_inactive_meter_has_no_instrument() {
        use super::BenchControlApp;
        use crate::core::types::AppTab;
        use crate::ui::console::testing::{Bench, HM};
        const METER: &str = "fnirsi-fnb58";

        // As `BCP_DEMO=1 BCP_DEVICES=hanmatek-hm310t,rigol-dho924s` starts it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let mut app = BenchControlApp::new(&cc, demo_with("hanmatek-hm310t,rigol-dho924s"));
        assert_eq!(instrument_ids(&app), [HM, SCOPE]);
        assert!(app.instrument::<MeterInstrument>(METER).is_none());
        assert!(app.with_instrument(METER, |_, _| ()).is_none());
        let sources = app.logs.entries().iter().map(|entry| entry.source.as_str());
        assert!(!sources.collect::<Vec<_>>().contains(&METER));

        // Its tab button reaches nobody.
        let ids = [HM, "rigol-dho924s"];
        let mut bench = Bench::with_devices(&ids, AppTab::Device(HM), [1440.0, 900.0], &[]);
        let logged = bench.app.logs.entries().len();
        bench.app.tab_action(METER, TabAction::Connect);
        assert_eq!(bench.app.logs.entries().len(), logged);
        assert_eq!(instrument_ids(&bench.app), [HM, SCOPE]);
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

    /// A sequence ends on a supply whose output is off already, which nothing switches, and on a
    /// supply in readings only, which is skipped: Stop writes nothing. A supply whose output it
    /// switches off gets that write alone; its worker ends the sequence on it.
    #[test]
    fn all_outputs_off_ends_a_sequence_where_it_switches_no_output() {
        use std::time::Duration;

        use crate::kinds::supply::sequence::{Progress, RunState};
        use crate::kinds::supply::worker::SupplyEvent;
        use crate::ui::console::testing::{Bench, Driver, HM, IPS, TEST_PROFILE};

        let locked = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        bench.report_output(HM, false);
        let running = Progress {
            state: RunState::Running,
            step: 1,
            first: 1,
            last: 2,
            cycle: 1,
            cycles: 1,
            voltage: 5.0,
            current: 0.5,
            left: Some(Duration::from_secs(1)),
            swept: None,
        };
        for id in [HM, IPS, locked] {
            bench.deliver(id, SupplyEvent::Run(running.clone()));
        }
        bench.frame();
        for id in [HM, IPS, locked] {
            assert!(bench.inst(id).sequence_active(), "{id}");
        }
        bench.app.all_outputs_off();
        assert_eq!(bench.sent_to(HM), ["Sequence(Stop)"]);
        assert_eq!(bench.sent_to(IPS), ["SetOutput(false)"]);
        assert_eq!(bench.sent_to(locked), ["Sequence(Stop)"]);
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
        // The locked supply's output alone leaves the button disabled; the click it cannot get
        // would switch nothing and say so.
        assert!(!bench.app.any_output_live());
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
    fn the_settings_sync_writes_every_active_instrument_and_nothing_else() {
        use crate::ui::console::testing::{Bench, HM, IPS};

        // The step of a save before the file is written, here in demo mode, which saves nothing.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let app = &mut bench.app;
        let unknown: toml::Table = "port = \"/dev/cu.x\"\nunit = 3\n".parse().unwrap();
        app.settings.devices.insert("some-psu".to_string(), unknown);
        let before = app.settings.clone();

        // Every active instrument writes its table and its flat keys: the values of their demo.
        app.sync_settings();
        let mut expected = before.clone();
        expected.rigol_host = "192.168.1.50".to_string();
        let scope: toml::Table = r#"host = "192.168.1.50"
port = 5555
timeout_ms = 3000
waveform_rate_hz = 4
measurement_slots = [
  { channel = 1, kind = "Frequency" },
  { channel = 1, kind = "Vpp" },
  { channel = 1, kind = "Vrms" },
  { channel = 1, kind = "DutyCycle" },
]
"#
        .parse()
        .unwrap();
        expected.rigol_measurement_slots = Some(scope["measurement_slots"].clone());
        expected.devices.insert(SCOPE.to_string(), scope);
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

    /// The minimum sizes the frames since the last call sent to the window.
    fn min_sizes_sent(bench: &mut crate::ui::console::testing::Bench) -> Vec<eframe::egui::Vec2> {
        use eframe::egui::ViewportCommand;
        bench
            .viewport_commands()
            .into_iter()
            .filter_map(|command| match command {
                ViewportCommand::MinInnerSize(size) => Some(size),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_app_sends_the_minimum_when_zoom_changes() {
        use eframe::egui::Vec2;

        use crate::ui::console::testing::{Bench, Driver};

        // The window gets the minimum in egui points at the zoom of the frame
        // and turns it into pixels with that zoom: every zoom change needs
        // the command again, even when the points stay the same.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let start = vec![Vec2::new(1200.0, 740.0)];
        assert_eq!(min_sizes_sent(&mut bench), start);
        bench.frames(2);
        assert_eq!(min_sizes_sent(&mut bench), Vec::<Vec2>::new());
        for zoom in [1.1, 1.5, 2.0, 1.0] {
            bench.ctx().set_zoom_factor(zoom);
            bench.frames(2);
            assert_eq!(min_sizes_sent(&mut bench), start, "zoom {zoom}");
        }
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

        // The app: a tab per device in that order, an instrument per supply and meter, the first
        // page.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = demo_with("fnirsi-ips3608,fnirsi-fnb58,hanmatek-hm310t");
        let app = BenchControlApp::new(&cc, dev);
        let expected = ["fnirsi-ips3608", "fnirsi-fnb58", "hanmatek-hm310t"];
        assert_eq!(ids(&app.active), expected);
        assert_eq!(instrument_ids(&app), expected);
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
        // A file of its own, neither the settings of a test build nor the user's.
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
        // The rest of the file loaded (the scope's demo data set its instrument's host); without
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
    fn an_inactive_scope_and_meter_have_no_instrument() {
        use super::BenchControlApp;
        use crate::core::types::AppTab;
        use crate::devices::devices;
        use crate::ui::console::tab_bar::TAB_BAR_HEIGHT;
        use crate::ui::console::testing::{Bench, HM};
        const METER: &str = "fnirsi-fnb58";

        // As `BCP_DEMO=1 BCP_DEVICES=hanmatek-hm310t` starts it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let mut app = BenchControlApp::new(&cc, demo_with(HM));
        assert_eq!(ids(&app.active), [HM]);
        assert_eq!(app.selected, AppTab::Device(HM));
        // Neither has an instrument: no handle and no demo data.
        assert_eq!(instrument_ids(&app), [HM]);
        assert!(app.instrument::<ScopeInstrument>(SCOPE).is_none());
        assert!(app.instrument::<MeterInstrument>(METER).is_none());
        for id in [SCOPE, METER] {
            assert!(app.with_instrument(id, |_, _| ()).is_none(), "{id}");
        }
        let sources: Vec<&str> = app
            .logs
            .entries()
            .iter()
            .map(|entry| entry.source.as_str())
            .collect();
        assert_eq!(sources, ["app", HM], "no line of the scope or the meter");

        // One tab, the HM310T's, and no hints of the scope; their tab buttons reach nobody.
        let mut bench = Bench::with_devices(&[HM], AppTab::Device(HM), [1440.0, 900.0], &[]);
        let names: Vec<&str> = devices().iter().map(|entry| entry.name).collect();
        let tabs: Vec<String> = bench
            .painted_rects()
            .into_iter()
            .filter(|(text, rect)| rect.max.y <= TAB_BAR_HEIGHT && names.contains(&text.as_str()))
            .map(|(text, _)| text)
            .collect();
        assert_eq!(tabs, ["HM310T"]);
        assert!(bench.app.selected_hints().is_empty());
        let logged = bench.app.logs.entries().len();
        for id in [SCOPE, METER] {
            bench.app.tab_action(id, TabAction::Connect);
        }
        assert_eq!(bench.app.logs.entries().len(), logged);
        assert_eq!(instrument_ids(&bench.app), [HM]);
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
        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::Status;
        use crate::kinds::supply::sequence::{Progress, RunAction, RunEnd, RunState};
        use crate::kinds::supply::worker::SupplyEvent;
        use crate::kinds::supply::{SupplyAction, SupplyField};
        use crate::ui::console::supply::instrument::Control;
        use crate::ui::console::testing::{Bench, Driver, bench_device, supply_ids};
        use std::time::Duration;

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
                    SupplyEvent::PollFailed("no answer from the supply".to_string()),
                ]);
                // A sequence that runs, and each way it ends.
                let progress = Progress {
                    state: RunState::Running,
                    step: 1,
                    first: 1,
                    last: 2,
                    cycle: 1,
                    cycles: 1,
                    voltage: 5.0,
                    current: 0.5,
                    left: Some(Duration::from_secs(1)),
                    swept: None,
                };
                let ends = [
                    RunEnd::Finished,
                    RunEnd::Stopped,
                    RunEnd::Disconnected,
                    RunEnd::ConnectionLost,
                    RunEnd::Tripped("OVP".to_string()),
                    RunEnd::OutputSwitchedOff,
                    RunEnd::OutputWentOff,
                    RunEnd::Failed("no answer".to_string()),
                ];
                for end in ends {
                    events.push(SupplyEvent::Run(progress.clone()));
                    let state = RunState::Ended(end);
                    events.push(SupplyEvent::Run(Progress {
                        state,
                        ..progress.clone()
                    }));
                }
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
                        SupplyEvent::PollFailed(_) => "PollFailed",
                        SupplyEvent::Run(_) => "Run",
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
                // Each setting at the value it reports, and one at an index past its settings, which
                // the instrument drops.
                for (index, value) in data.settings.iter().enumerate() {
                    let value = value.value;
                    actions.push(SupplyAction::Setting { index, value });
                }
                let index = inst.info().settings.len();
                actions.push(SupplyAction::Setting { index, value: 1.0 });
                // A sequence through all it takes; its start goes first, so that the others act
                // on it.
                for action in [
                    RunAction::Start,
                    RunAction::Pause,
                    RunAction::Resume,
                    RunAction::Next,
                    RunAction::Stop,
                ] {
                    actions.push(SupplyAction::Run(action));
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
                        | SupplyAction::Buzzer(_)
                        | SupplyAction::Setting { .. }
                        | SupplyAction::Run(_) => {}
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
                // The tab bar acts through the instruments, on a test profile too.
                let connect = in_the_tab_bar(&bench, |text| text == "Connect");
                bench.click_at(connect.center());
                let what = format!("{id} {as_made}: the tab's Connect");
                let sent = sent_without_output(&mut bench, &what);
                assert!(reached(&sent), "{what} sent nothing");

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
        use crate::kinds::supply::{SettingKind, SupplyField};
        use crate::ui::console::supply::instrument::Control;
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
            // The settings: each toggle's switch, each other setting's stepper and buttons.
            let mut setting_steppers = Vec::new();
            for setting in info.settings {
                let name = format!("supply.setting.{}", setting.key);
                if setting.kind == SettingKind::Toggle {
                    add(&bench, name.clone(), bench.rect(&name));
                    continue;
                }
                for part in ["minus", "plus", "value"] {
                    add(&bench, format!("{name} {part}"), bench.part(&name, part));
                }
                for button in ["apply", "discard"] {
                    let button = format!("{name}.{button}");
                    if bench.shown(&button) {
                        add(&bench, button.clone(), bench.rect(&button));
                    }
                }
                setting_steppers.push(name);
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
            for name in steppers.iter().chain(&setting_steppers) {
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
    fn exactly_the_active_devices_start_a_worker() {
        use std::io::ErrorKind;
        use std::net::TcpListener;

        use super::{BenchControlApp, DevOptions};
        use crate::core::settings::{
            AppSettings, old_settings_path, serialize_settings, settings_path,
        };
        use crate::devices::Status;
        use crate::kinds::supply::worker::{SupplyCommand, SupplyEvent, next_event};
        use crate::ui::console::testing::{settings_files, supply_ids};
        const SIM: &str = "sim-psu";

        // The one test that starts the app outside demo mode. First the list of each start,
        // through the parser of `BCP_DEVICES`: one device, the simulated supply, which reaches no
        // instrument, or the scope, which gets no Connect. Never the meter, whose first command
        // scans USB, and never a real supply.
        let parsed = |id: &str| {
            let get = |key: &str| (key == "BCP_DEVICES").then(|| id.to_string());
            let dev = DevOptions::parse(get).unwrap();
            assert!(dev.demo.is_none(), "{id}");
            assert_eq!(ids(dev.devices.as_deref().unwrap_or_default()), [id]);
            dev
        };
        let sim = parsed(SIM);
        assert_eq!(sim.devices.as_ref().unwrap()[0].status, Status::Simulated);
        assert!(parsed(SCOPE).devices.unwrap()[0].kind.is_scope());

        // Test builds keep both settings files under the temporary directory. A start outside
        // demo mode copies the old one to the new one; the lock keeps them from the tests that
        // write either.
        let path = settings_path().unwrap();
        let temp = std::env::temp_dir();
        assert!(path.starts_with(&temp));
        assert!(old_settings_path().unwrap().starts_with(&temp));
        let _files = settings_files();
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        // The app holds the instrument of `id` alone, and its handle reaches a worker.
        let only = |app: &BenchControlApp, id: &str| {
            assert!(!app.is_demo(), "{id}");
            assert_eq!(ids(&app.active), [id]);
            let instruments = app.instruments.iter();
            let started: Vec<&str> = instruments
                .map(|instrument| instrument.entry().id)
                .collect();
            assert_eq!(started, [id]);
        };

        // The simulated supply: no other device has an instrument, so no handle; its worker
        // answers.
        let mut app = BenchControlApp::new(&cc, sim);
        only(&app, SIM);
        assert!(app.instrument::<ScopeInstrument>(SCOPE).is_none());
        assert!(app.instrument::<MeterInstrument>("fnirsi-fnb58").is_none());
        for id in supply_ids().into_iter().filter(|id| *id != SIM) {
            assert!(app.supply(id).is_none(), "{id}");
        }
        let sim = app.supply(SIM).unwrap();
        assert!(
            !sim.handle.is_idle(),
            "the simulated supply's handle is idle"
        );
        sim.handle.send(SupplyCommand::Refresh);
        let answer = next_event(&sim.handle);
        let expected = SupplyEvent::Notice("Sim PSU is not connected".to_string());
        assert_eq!(answer, expected);
        // Dropping the app sends `Shutdown` and joins the worker.
        drop(app);

        // The scope, its table in the settings on a local port. Its worker starts; the start
        // sends it only `SetMeasurementSlots` and this test nothing (no frame, no click, no
        // Connect): without `Connect` the worker has no host and opens no connection.
        let start_scope = |port: u16| -> BenchControlApp {
            let table = format!("host = \"127.0.0.1\"\nport = {port}\ntimeout_ms = 500\n");
            let mut settings = AppSettings::default();
            let table = table.parse().unwrap();
            settings.devices.insert(SCOPE.to_string(), table);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serialize_settings(&settings).unwrap()).unwrap();
            let mut app = BenchControlApp::new(&cc, parsed(SCOPE));
            // Read and removed before any assert, so that no other test finds the file.
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_dir(path.parent().unwrap());
            only(&app, SCOPE);
            let scope = app.instrument::<ScopeInstrument>(SCOPE).unwrap();
            assert!(scope.has_worker(), "the scope's handle is idle");
            let settings = &scope.settings;
            assert_eq!((settings.host.as_str(), settings.port), ("127.0.0.1", port));
            app
        };
        // Nothing listens on the port of a listener dropped before the start: the app starts,
        // holds the scope with its worker and drops it.
        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = gone.local_addr().unwrap().port();
        drop(gone);
        drop(start_scope(port));

        // A listener of this test on the port: once the drop has joined the worker, which handled
        // every command sent before its `Shutdown`, no connection has arrived.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        drop(start_scope(listener.local_addr().unwrap().port()));
        let accepted = listener.accept().map(|(_, from)| from);
        assert!(
            matches!(&accepted, Err(error) if error.kind() == ErrorKind::WouldBlock),
            "the scope's worker connected: {accepted:?}"
        );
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
    fn the_table_of_an_inactive_scope_is_kept() {
        use super::BenchControlApp;
        use crate::core::settings::{deserialize_settings, serialize_settings};
        const METER: &str = "fnirsi-fnb58";

        // The table and the flat keys disagree, and the flat slot list is short: as read, neither
        // is the scope's to repair while it is not active.
        const FILE: &str = r#"rigol_host = "192.0.2.10"
rigol_port = 5555
rigol_timeout_ms = 2800
rigol_measurement_slots = [{ channel = 7, kind = "Period" }]
rigol_waveform_rate_hz = 7
hanmatek_port = "/dev/cu.usbserial-77"
hanmatek_baud = 19200
hanmatek_slave = 7
hanmatek_timeout_ms = 650
selected_tab = "Fnb58"

[devices.rigol-dho924s]
host = "192.0.2.30"
port = 5025
timeout_ms = "slow"
measurement_slots = 5
probe = "10x"
"#;
        // As `BCP_DEMO=1 BCP_DEVICES=fnirsi-fnb58` starts it.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let mut app = BenchControlApp::new(&cc, demo_with(METER));
        assert_eq!(ids(&app.active), [METER]);
        app.settings = deserialize_settings(FILE).unwrap();
        // A save: every active instrument writes its values, then the file is written.
        app.sync_settings();
        let written: toml::Table = serialize_settings(&app.settings).unwrap().parse().unwrap();
        let read: toml::Table = FILE.parse().unwrap();
        assert_eq!(written["devices"][SCOPE], read["devices"][SCOPE]);
        for key in [
            "rigol_host",
            "rigol_port",
            "rigol_timeout_ms",
            "rigol_measurement_slots",
            "rigol_waveform_rate_hz",
        ] {
            assert_eq!(written[key], read[key], "{key}");
        }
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
    fn a_save_through_the_shell_adds_the_table_to_a_file_of_today_and_changes_nothing_else() {
        use super::capture::DemoVariant;
        use super::{BenchControlApp, DevOptions};
        use crate::core::settings::{read_settings, serialize_settings};
        use crate::devices::rigol::demo;
        use crate::frozen::{FILE_OF_0_8_0, SCOPE_TABLE_OF_0_8_0};
        use crate::ui::console::testing::{HM, IPS};

        // The app as a start builds it on the file a build of 0.8.0 writes, but in demo mode: no
        // worker. The file's `active_devices` give the tabs.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            ..Default::default()
        };
        let loaded = read_settings(FILE_OF_0_8_0);
        let warnings = loaded.as_ref().map(|(_, warnings)| warnings.len());
        assert_eq!(warnings, Ok(0));
        let mut app = BenchControlApp::with_settings(&cc, dev, loaded, Vec::new());
        assert_eq!(ids(&app.active), [SCOPE, HM, IPS]);
        for id in [HM, IPS] {
            assert!(app.supply(id).unwrap().handle.is_idle(), "{id}");
        }
        let scope = app.instrument::<ScopeInstrument>(SCOPE).unwrap();
        assert!(!scope.has_worker());

        // The demo data put its host into the scope and its ports into the supplies. A start
        // outside demo mode holds what each instrument loaded from the file, so each loads it
        // again, as `with_settings` did before the demo data.
        assert_eq!(scope.settings.host, demo::HOST);
        for instrument in &mut app.instruments {
            instrument.load_settings(&app.settings);
        }

        // A save: every active instrument writes its values, and the file gets the text of the
        // settings (`save_settings`): the file of 0.8.0 as it was, then the scope's table.
        app.sync_settings();
        let written = serialize_settings(&app.settings).unwrap();
        assert_eq!(written, format!("{FILE_OF_0_8_0}{SCOPE_TABLE_OF_0_8_0}"));
    }

    #[test]
    fn the_tab_key_wins_and_selected_tab_keeps_an_old_name() {
        use super::tab_from_settings;
        use crate::core::settings::{AppSettings, serialize_settings};
        use crate::core::types::AppTab;
        use crate::devices::{STARTER, find};
        use crate::frozen::{SettingsAt20a0397, TabAt20a0397};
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
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::ui::console::scope::instrument::{ScreenshotStatus, WaveformStatus};

        // As under BCP_DEMO: handles without a worker.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            ..Default::default()
        };
        let mut app = BenchControlApp::new(&cc, dev);
        let scope = scope_of(&mut app);
        assert!(!scope.has_worker());

        scope.refresh_waveform();
        assert_eq!(scope.waveform_status, WaveformStatus::Ready);
        scope.fetch_screenshot();
        assert_eq!(scope.screenshot_status, ScreenshotStatus::Idle);

        // No file dialog either; one log line per attempt instead.
        let logged = app.logs.entries().len();
        with_scope(&mut app, |scope, shell| scope.export_waveform(shell));
        with_scope(&mut app, |scope, shell| scope.save_screenshot(shell));
        start_recording(&mut app);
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
        bench.with_meter(|meter, shell| meter.start_recording(shell));
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(bench.app.save_file_answer, None, "the answer is taken once");

        let path = dir.path().join("bench.csv");
        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.with_meter(|meter, shell| meter.start_recording(shell));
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
        bench.with_meter(|meter, shell| meter.start_recording(shell));
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        let last = &bench.app.logs.entries().back().unwrap().message;
        assert!(
            last.starts_with("Demo mode: fnb58-") && last.ends_with(".csv is not saved"),
            "{last}"
        );
    }

    #[test]
    fn a_save_dialog_answers_its_save_in_a_later_frame_without_blocking_one() {
        use super::instrument::StandInDialog;
        use crate::devices::fnb58::runtime::Fnb58Command;
        use crate::ui::console::testing::{Bench, TempDir};

        let dir = TempDir::new("app-save-later");
        let path = dir.path().join("record.csv");
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        // Taken out of demo mode, where no dialog opens; a stand-in opens instead of the native
        // one. No frame runs after this, so the settings are not saved.
        bench.app.demo = None;
        let dialog = StandInDialog::default();
        bench.app.save_dialog.opener = Some(dialog.opener());

        // The click opens the dialog and returns; frames go on, and nothing records yet.
        bench.with_meter(|meter, shell| meter.start_recording(shell));
        for _ in 0..3 {
            bench.app.answer_save_dialog();
        }
        assert!(bench.app.save_dialog.is_open());
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());

        // The answer reaches the meter in the next poll, which starts the recording.
        dialog.answer(Some(path.clone()));
        bench.app.answer_save_dialog();
        assert!(!bench.app.save_dialog.is_open());
        assert_eq!(bench.meter_sent(), [Fnb58Command::StartRecording { path }]);
    }

    #[test]
    fn a_supply_records_to_the_file_a_later_answer_gives() {
        use super::instrument::StandInDialog;
        use super::{BenchControlApp, DevOptions, capture::DemoVariant};
        use crate::ui::console::supply::instrument::SupplyInstrument;
        use crate::ui::console::testing::TempDir;

        const IPS: &str = "fnirsi-ips3608";
        let dir = TempDir::new("app-supply-save-later");
        let path = dir.path().join("record.csv");
        // Built in demo mode (handles without a worker), then taken out of it: the dialog opens
        // only out of demo mode, and here a stand-in opens instead of the native one.
        let cc = eframe::CreationContext::_new_kittest(eframe::egui::Context::default());
        let dev = DevOptions {
            demo: Some(DemoVariant::Connected),
            ..Default::default()
        };
        let mut app = BenchControlApp::new(&cc, dev);
        app.demo = None;
        let dialog = StandInDialog::default();
        app.save_dialog.opener = Some(dialog.opener());
        let record = |app: &mut BenchControlApp| {
            app.with_instrument(IPS, |instrument, shell| {
                let any: &mut dyn std::any::Any = instrument;
                let supply = any.downcast_mut::<SupplyInstrument>().unwrap();
                supply.start_recording(shell);
            })
        };
        let started = format!("Recording to {}", path.display());
        let logged = |app: &BenchControlApp| {
            app.logs
                .entries()
                .iter()
                .any(|entry| entry.message == started)
        };

        // The click opens the dialog and returns; frames go on, and nothing records yet.
        record(&mut app);
        for _ in 0..3 {
            app.answer_save_dialog();
        }
        assert!(app.save_dialog.is_open());
        assert!(!logged(&app));

        // The answer reaches the supply in the next poll, which starts the recording.
        dialog.answer(Some(path.clone()));
        app.answer_save_dialog();
        assert!(!app.save_dialog.is_open());
        assert!(logged(&app), "the recording started");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("time,t_s,"), "{text}");
    }

    #[test]
    fn a_supply_exports_its_trend_to_the_file_a_later_answer_gives() {
        use super::instrument::StandInDialog;
        use crate::ui::console::supply::csv;
        use crate::ui::console::testing::{Bench, Driver, IPS, TempDir};

        let dir = TempDir::new("app-supply-export-later");
        let path = dir.path().join("trend.csv");
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.deliver_same_data(IPS);
        bench.frame();
        let now = bench.ctx().input(|input| input.time);
        let rows = bench.inst(IPS).history.len();
        assert!(rows > 0);
        // Out of demo mode with a stand-in dialog, as in the meter's test above.
        bench.app.demo = None;
        let dialog = StandInDialog::default();
        bench.app.save_dialog.opener = Some(dialog.opener());

        // The click opens the dialog; nothing is written before the answer.
        bench.with_supply(IPS, |inst, shell| inst.export_csv(shell, csv::now(), now));
        bench.app.answer_save_dialog();
        assert!(bench.app.save_dialog.is_open());
        assert!(!path.exists());

        // The answer writes the trend in the next poll, a row per reading under the header.
        dialog.answer(Some(path.clone()));
        bench.app.answer_save_dialog();
        assert!(!bench.app.save_dialog.is_open());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("time,t_s,"), "{text}");
        assert_eq!(text.lines().count(), 1 + rows);
        assert_eq!(bench.sent_to(IPS), Vec::<String>::new());
    }

    #[test]
    fn each_save_of_the_scope_takes_its_file_from_a_later_answer() {
        use super::instrument::{Shell, StandInDialog};
        use crate::devices::rigol::runtime::RigolCommand;
        use crate::ui::console::scope::instrument::ScopeInstrument;
        use crate::ui::console::testing::{Bench, TempDir};

        let dir = TempDir::new("app-scope-save-later");
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        // Out of demo mode with a stand-in dialog, as in the meter's test above.
        bench.app.demo = None;
        let dialog = StandInDialog::default();
        bench.app.save_dialog.opener = Some(dialog.opener());
        bench.scope_inst_mut().screenshot_png_cache = Some(png_2x2());
        let _ = bench.sent();

        // Save PNG writes the fetched screenshot once the user picked its file, not before.
        let png = dir.path().join("scope.png");
        bench.with_scope(|scope, shell| scope.save_screenshot_to_file(shell));
        bench.app.answer_save_dialog();
        assert!(bench.app.save_dialog.is_open());
        assert!(!png.exists(), "nothing is written before the answer");
        dialog.answer(Some(png.clone()));
        bench.app.answer_save_dialog();
        assert_eq!(std::fs::read(&png).ok(), Some(png_2x2()));

        // The screenshot to file goes to the worker with the file picked, not before.
        let shot = dir.path().join("shot.png");
        bench.with_scope(|scope, shell| scope.save_screenshot(shell));
        bench.app.answer_save_dialog();
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new());
        dialog.answer(Some(shot.clone()));
        bench.app.answer_save_dialog();
        assert_eq!(
            bench.sent(),
            [RigolCommand::CaptureScreenshot { path: shot }]
        );

        // So does the waveform CSV, of the channel the page shows.
        let csv = dir.path().join("wave.csv");
        bench.with_scope(|scope, shell| scope.export_waveform(shell));
        bench.app.answer_save_dialog();
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new());
        dialog.answer(Some(csv.clone()));
        bench.app.answer_save_dialog();
        let channel = bench.scope_inst().waveform_channel;
        let export = RigolCommand::ExportWaveform { channel, path: csv };
        assert_eq!(bench.sent(), [export]);

        // Cancel: each save writes nothing, sends nothing and logs nothing.
        let saves: [fn(&mut ScopeInstrument, &mut Shell<'_>); 3] = [
            ScopeInstrument::save_screenshot_to_file,
            ScopeInstrument::save_screenshot,
            ScopeInstrument::export_waveform,
        ];
        std::fs::remove_file(&png).expect("the PNG is there");
        let logged = bench.app.logs.entries().len();
        for save in saves {
            bench.with_scope(save);
            dialog.answer(None);
            bench.app.answer_save_dialog();
            assert!(!bench.app.save_dialog.is_open());
        }
        assert!(!png.exists());
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new());
        assert_eq!(bench.app.logs.entries().len(), logged);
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
        start_recording(&mut app);
    }

    /// The scope's instrument of `app`. Panics if the scope is not active.
    fn scope_of(app: &mut super::BenchControlApp) -> &mut ScopeInstrument {
        app.instrument(SCOPE).expect("the scope is active")
    }

    /// Calls `f` with the scope's instrument of `app` and the shell, as a frame hands them to its
    /// page. Panics if the scope is not active.
    fn with_scope<R>(
        app: &mut super::BenchControlApp,
        f: impl FnOnce(&mut ScopeInstrument, &mut super::instrument::Shell<'_>) -> R,
    ) -> R {
        let done = app.with_instrument(SCOPE, |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            any.downcast_mut().map(|scope| f(scope, shell))
        });
        done.flatten().expect("the scope is active")
    }

    /// What Record does on the meter of `app`: `start_recording` with the shell. Panics if the
    /// meter is not active.
    fn start_recording(app: &mut super::BenchControlApp) {
        let started = app.with_instrument("fnirsi-fnb58", |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            let meter = any.downcast_mut::<MeterInstrument>();
            meter.map(|meter| meter.start_recording(shell))
        });
        started.flatten().expect("the meter is active");
    }

    #[test]
    fn the_last_recording_is_kept_when_it_ends() {
        use crate::devices::fnb58::runtime::Fnb58Event;
        use crate::ui::console::testing::{Bench, Driver};
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let running = bench.meter_inst().recording.clone().unwrap();
        assert_eq!(bench.meter_inst().last_recording, None);
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().recording, None);
        assert_eq!(bench.meter_inst().last_recording, Some(running.clone()));
        // A new recording leaves the last one alone until it ends itself.
        let mut next = running.clone();
        next.rows = 5;
        bench
            .meter_events
            .send(Fnb58Event::Recording(Some(next.clone())))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().last_recording, Some(running));
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().last_recording, Some(next));
        // A `Recording(None)` while nothing records leaves the last recording alone.
        let last = bench.meter_inst().last_recording.clone();
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().recording, None);
        assert_eq!(bench.meter_inst().last_recording, last);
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

        use crate::core::logging::LogLevel::{self, Error, Info};
        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::rigol::demo;
        use crate::devices::rigol::model::Field;
        use crate::devices::rigol::runtime::RigolEvent;
        use crate::ui::console::scope::instrument::{
            ConsoleEntry, PendingStep, ScreenshotStatus, SteppedSetting, WaveformCursorTarget,
            WaveformStatus,
        };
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
            bench.scope_inst_mut().ui.moved = Some(moved);
            bench.scope_inst_mut().ui.drag_from = dragged;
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
            let inst = bench.scope_inst();
            assert_eq!(inst.connection, reported);
            let scope = &inst.ui;
            assert_eq!((scope.moved, scope.drag_from), (Some(moved), dragged));
            assert!(inst.snapshot.is_some(), "{reported:?}");
            assert!(inst.waveforms[..2].iter().all(Option::is_some));
        }

        // An error forgets the moved view and leaves the rest as it was.
        let error = "Failed to connect to 192.168.1.50:5555: Connection refused (os error 61)";
        let mut bench = away();
        let time_cursors = bench.scope_inst().waveform_time_cursors;
        let logged = from_scope(&mut bench, state(ConnectionState::Error(error.into())));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, error)]);
        let inst = bench.scope_inst();
        assert_eq!(inst.connection, ConnectionState::Error(error.into()));
        let scope = &inst.ui;
        assert_eq!((scope.moved, scope.drag_from), (None, None));
        assert!(inst.snapshot.is_some());
        assert!(inst.waveforms[..2].iter().all(Option::is_some));
        assert_eq!(inst.waveform_status, WaveformStatus::Ready);
        assert!(inst.waveform_last_fetch.is_some());
        assert_eq!(inst.waveform_time_cursors, time_cursors);

        // A disconnect forgets the moved view and clears waveforms, statuses, cursors and the
        // snapshot; the screenshot, its PNG and its error text stay.
        let mut bench = away();
        let png = png_2x2();
        from_scope(&mut bench, RigolEvent::ScreenshotFetched(png.clone()));
        let inst = bench.scope_inst_mut();
        inst.screenshot_status = ScreenshotStatus::Error;
        inst.screenshot_error = Some("Screenshot failed".to_string());
        inst.waveform_status = WaveformStatus::Error;
        inst.waveform_error = Some("Waveform refresh failed".to_string());
        inst.waveform_voltage_cursors = [Some(1.0), Some(2.0)];
        inst.set_waveform_cursor_target(Some(WaveformCursorTarget::TimeA));
        assert!(inst.waveform_last_fetch.is_some());
        assert!(inst.waveform_time_cursors.iter().all(Option::is_some));
        let logged = from_scope(&mut bench, state(ConnectionState::Disconnected));
        assert_eq!(
            logged_since(&bench, logged, SCOPE_LOG),
            [(Info, "Disconnected")]
        );
        let inst = bench.scope_inst();
        assert_eq!(inst.connection, ConnectionState::Disconnected);
        let scope = &inst.ui;
        assert_eq!((scope.moved, scope.drag_from), (None, None));
        assert_eq!(inst.screenshot_status, ScreenshotStatus::Idle);
        assert_eq!(inst.screenshot_error.as_deref(), Some("Screenshot failed"));
        let texture = inst.screenshot_texture.as_ref();
        assert_eq!(texture.map(|texture| texture.size()), Some([2, 2]));
        assert_eq!(inst.screenshot_png_cache.as_ref(), Some(&png));
        assert_eq!(inst.waveform_status, WaveformStatus::Idle);
        assert!(inst.waveforms.iter().all(Option::is_none));
        assert_eq!(inst.waveform_error, None);
        assert_eq!(inst.waveform_last_fetch, None);
        assert_eq!(inst.waveform_time_cursors, [None, None]);
        assert_eq!(inst.waveform_voltage_cursors, [None, None]);
        assert_eq!(inst.waveform_cursor_target, None);
        assert!(inst.snapshot.is_none());

        // A snapshot drops the sent steps, keeps the unsent ones and the waveform of every
        // channel it reports on.
        let mut bench = Bench::scope(size, &[]);
        let step = |setting, sent| PendingStep {
            setting,
            value: 1e-3,
            changed_at: Instant::now(),
            sent,
        };
        *bench.scope_inst_mut().pending_steps_mut() = vec![
            step(SteppedSetting::TimebaseScale, true),
            step(SteppedSetting::TimebaseOffset, false),
        ];
        let mut snapshot = demo::snapshot();
        snapshot.channels[1].enabled = Field::ok(false);
        let event = RigolEvent::SnapshotUpdated(Box::new(snapshot.clone()));
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let inst = bench.scope_inst();
        let pending: Vec<SteppedSetting> = inst
            .pending_steps()
            .iter()
            .map(|pending| pending.setting)
            .collect();
        assert_eq!(pending, [SteppedSetting::TimebaseOffset]);
        assert!(inst.waveforms[0].is_some() && inst.waveforms[1].is_none());
        let stored = format!("{:?}", inst.snapshot);
        assert_eq!(stored, format!("{:?}", Some(&snapshot)));
        assert_eq!(inst.waveform_status, WaveformStatus::Ready);
        // Every channel off: no waveform. The status, its error and the armed cursor go only
        // with a snapshot after one without a shown channel that is on: the check reads the
        // snapshot before the new one is stored.
        let inst = bench.scope_inst_mut();
        inst.waveform_status = WaveformStatus::Error;
        inst.waveform_error = Some("Waveform refresh failed".to_string());
        inst.set_waveform_cursor_target(Some(WaveformCursorTarget::VoltageB));
        for channel in &mut snapshot.channels {
            channel.enabled = Field::ok(false);
        }
        let event = RigolEvent::SnapshotUpdated(Box::new(snapshot.clone()));
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let inst = bench.scope_inst();
        assert!(inst.waveforms.iter().all(Option::is_none));
        assert_eq!(inst.waveform_status, WaveformStatus::Error);
        let waveform_error = inst.waveform_error.as_deref();
        assert_eq!(waveform_error, Some("Waveform refresh failed"));
        let armed = Some(WaveformCursorTarget::VoltageB);
        assert_eq!(inst.waveform_cursor_target, armed);
        let logged = from_scope(&mut bench, RigolEvent::SnapshotUpdated(Box::new(snapshot)));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let inst = bench.scope_inst();
        assert_eq!(inst.waveform_status, WaveformStatus::Idle);
        assert_eq!(inst.waveform_error, None);
        assert_eq!(inst.waveform_cursor_target, None);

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
        let inst = bench.scope_inst_mut();
        inst.waveform_status = WaveformStatus::Error;
        inst.waveform_error = Some("Waveform refresh failed".to_string());
        inst.waveform_last_fetch = None;
        inst.waveform_time_cursors = [Some(4.0), Some(12.0)];
        inst.waveform_voltage_cursors = [Some(2.0), None];
        let event = RigolEvent::WaveformsUpdated(vec![ch1.clone(), ch2.clone(), ch5]);
        let logged = from_scope(&mut bench, event);
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), no_line);
        let inst = bench.scope_inst();
        let stored = |index: usize| {
            let waveform = inst.waveforms[index].as_ref();
            waveform.map(|waveform| (waveform.channel, waveform.points.clone()))
        };
        assert_eq!(stored(0), Some((1, ch1.points)));
        assert_eq!(stored(1), Some((2, ch2.points)));
        assert_eq!((stored(2), stored(3)), (None, None));
        assert_eq!(inst.waveform_status, WaveformStatus::Ready);
        assert_eq!(inst.waveform_error, None);
        assert!(inst.waveform_last_fetch.is_some());
        assert_eq!(inst.waveform_time_cursors, [Some(4.0), Some(7.0)]);
        assert_eq!(inst.waveform_voltage_cursors, [Some(2.0), Some(6.5)]);

        // A failed waveform fetch; the waveforms of before stay.
        let message =
            "Waveform refresh failed: timed out waiting for a response from 192.168.1.50:5555";
        let mut bench = Bench::scope(size, &[]);
        let logged = from_scope(&mut bench, RigolEvent::WaveformError(message.into()));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, message)]);
        let inst = bench.scope_inst();
        assert_eq!(inst.waveform_status, WaveformStatus::Error);
        assert_eq!(inst.waveform_error.as_deref(), Some(message));
        assert!(inst.waveforms[..2].iter().all(Option::is_some));

        // A screenshot: decoded into a texture and kept as PNG.
        let png = png_2x2();
        let mut bench = Bench::scope(size, &[]);
        assert_eq!(bench.scope_inst().screenshot_status, ScreenshotStatus::Idle);
        assert!(bench.scope_inst().screenshot_texture.is_none());
        let logged = from_scope(&mut bench, RigolEvent::ScreenshotFetched(png.clone()));
        let fetched = format!("Screenshot fetched ({} bytes)", png.len());
        assert_eq!(
            logged_since(&bench, logged, SCOPE_LOG),
            [(Info, fetched.as_str())]
        );
        let inst = bench.scope_inst();
        let texture_size = |inst: &ScopeInstrument| {
            let texture = inst.screenshot_texture.as_ref();
            texture.map(|texture| texture.size())
        };
        assert_eq!(inst.screenshot_status, ScreenshotStatus::Ready);
        assert_eq!(texture_size(inst), Some([2, 2]));
        assert_eq!(inst.screenshot_png_cache.as_ref(), Some(&png));
        assert_eq!(inst.screenshot_error, None);
        assert!(inst.screenshot_last_fetch.is_some());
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
        let inst = bench.scope_inst();
        assert_eq!(inst.screenshot_status, ScreenshotStatus::Error);
        let error = inst.screenshot_error.as_deref().unwrap_or_default();
        assert!(error.starts_with("PNG decode failed: "), "{error}");
        assert_eq!(texture_size(inst), Some([2, 2]));
        assert_eq!(inst.screenshot_png_cache.as_ref(), Some(&png));

        // A failed screenshot.
        let message = "Screenshot failed: timed out";
        let mut bench = Bench::scope(size, &[]);
        let logged = from_scope(&mut bench, RigolEvent::ScreenshotError(message.into()));
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Error, message)]);
        assert_eq!(
            bench.scope_inst().screenshot_status,
            ScreenshotStatus::Error
        );
        assert_eq!(
            bench.scope_inst().screenshot_error.as_deref(),
            Some(message)
        );

        // The console: an entry for each result; a log line with the error if there is one, else
        // with the response if there is one.
        let mut bench = Bench::scope(size, &[]);
        let entries = bench.scope_inst().console_history.len();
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
            let history = &bench.scope_inst().console_history;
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
        let command = |entry: Option<&ConsoleEntry>| entry.map(|entry| entry.command.clone());
        let history = &bench.scope_inst().console_history;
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
        let history = &bench.scope_inst().console_history;
        assert_eq!(history.len(), 80);
        assert_eq!(command(history.front()), first);
        from_scope(&mut bench, result(80));
        let history = &bench.scope_inst().console_history;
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
        use crate::devices::fnb58::model::{Fnb58Reading, FoundMeter, RecordingStatus};
        use crate::devices::fnb58::runtime::Fnb58Event;
        use crate::ui::console::testing::{Bench, Driver};

        let size = [1440.0, 900.0];
        let no_line = Vec::<(LogLevel, &str)>::new();

        // The meters found: a line for each the first time, none while a list was there.
        let mut bench = Bench::meter_mixed(size);
        assert!(bench.meter_inst().found.is_empty());
        let meter = |serial: &str| FoundMeter {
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
        assert_eq!(bench.meter_inst().found, two);
        for list in [vec![meter("FN58A2301148")], two.clone(), Vec::new()] {
            let logged = from_meter(&mut bench, Fnb58Event::DevicesUpdated(list.clone()));
            assert_eq!(logged_since(&bench, logged, METER_LOG), no_line, "{list:?}");
            assert_eq!(bench.meter_inst().found, list);
        }
        // After an empty list a meter is detected again.
        let one = vec![meter("FN58A2309999")];
        let logged = from_meter(&mut bench, Fnb58Event::DevicesUpdated(one.clone()));
        assert_eq!(
            logged_since(&bench, logged, METER_LOG),
            [(Info, "Detected FNB58 (serial FN58A2309999)")]
        );
        assert_eq!(bench.meter_inst().found, one);

        // Readings: the newest is the reading, the history keeps the last 6000.
        let mut bench = Bench::meter(size, &[]);
        let demo: Vec<Fnb58Reading> = bench.meter_inst().history.iter().copied().collect();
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
        let history = &bench.meter_inst().history;
        assert_eq!(history.len(), 6_000);
        let ends = (history.front().copied(), history.back().copied());
        assert_eq!(ends, (Some(demo[0]), Some(reading(5_399))));
        assert_eq!(bench.meter_inst().reading, Some(reading(5_399)));
        from_meter(&mut bench, Fnb58Event::Reading(reading(5_400)));
        let history = &bench.meter_inst().history;
        assert_eq!(history.len(), 6_000);
        let ends = (history.front().copied(), history.back().copied());
        assert_eq!(ends, (Some(demo[1]), Some(reading(5_400))));
        assert_eq!(bench.meter_inst().reading, Some(reading(5_400)));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);

        // The connection: a line each; a new connection clears the history.
        let error = "FNB58 stopped answering";
        let reading = bench.meter_inst().reading;
        for (reported, line, history) in [
            (ConnectionState::Connecting, (Info, "Connecting"), 6_000),
            (ConnectionState::Disconnected, (Info, "Disconnected"), 6_000),
            (ConnectionState::Error(error.into()), (Error, error), 6_000),
            (ConnectionState::Connected, (Info, "Connected"), 0),
        ] {
            let event = Fnb58Event::ConnectionStateChanged(reported.clone());
            let logged = from_meter(&mut bench, event);
            assert_eq!(logged_since(&bench, logged, METER_LOG), [line]);
            let meter = bench.meter_inst();
            assert_eq!(meter.connection, reported);
            assert_eq!(meter.history.len(), history, "{reported:?}");
            assert_eq!(meter.reading, reading, "{reported:?}");
        }

        // A recording runs, then ends: it stays as the last recording.
        assert!(bench.meter_inst().recording.is_some());
        assert_eq!(bench.meter_inst().last_recording, None);
        let next = RecordingStatus {
            path: PathBuf::from("/Users/bench/fnb58-next.csv"),
            rows: 5,
        };
        let logged = from_meter(&mut bench, Fnb58Event::Recording(Some(next.clone())));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);
        assert_eq!(bench.meter_inst().recording, Some(next.clone()));
        assert_eq!(bench.meter_inst().last_recording, None);
        let logged = from_meter(&mut bench, Fnb58Event::Recording(None));
        assert_eq!(logged_since(&bench, logged, METER_LOG), no_line);
        assert_eq!(bench.meter_inst().recording, None);
        assert_eq!(bench.meter_inst().last_recording, Some(next));

        // A notice: a line.
        let notice = "Recording stopped: disk full";
        let logged = from_meter(&mut bench, Fnb58Event::Notice(notice.into()));
        assert_eq!(logged_since(&bench, logged, METER_LOG), [(Info, notice)]);
    }

    #[test]
    fn the_scope_and_the_meter_log_under_their_device_ids() {
        use super::capture::DemoState;
        use super::instrument::Instrument;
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
        bench.scope_inst_mut().settings.host.clear();
        bench.with_scope(|scope, shell| scope.connect(shell));
        let warning = "Enter a Rigol host or IP address first.";
        assert_eq!(logged_since(&bench, logged, SCOPE_LOG), [(Warn, warning)]);

        let dir = TempDir::new("scope-log");
        bench.scope_inst_mut().screenshot_png_cache = Some(png_2x2());
        let saved = dir.path().join("scope.png");
        let logged = bench.app.logs.entries().len();
        bench.app.save_file_answer = Some(Some(saved.clone()));
        bench.with_scope(|scope, shell| scope.save_screenshot_to_file(shell));
        let message = format!("Screenshot saved to {}", saved.display());
        let lines = logged_since(&bench, logged, SCOPE_LOG);
        assert_eq!(lines, [(Info, message.as_str())]);

        let unwritable = dir.path().join("missing").join("scope.png");
        let logged = bench.app.logs.entries().len();
        bench.app.save_file_answer = Some(Some(unwritable));
        bench.with_scope(|scope, shell| scope.save_screenshot_to_file(shell));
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

        use crate::core::types::{AppTab, ConnectionState};
        use crate::devices::rigol::demo;
        use crate::devices::rigol::model::Field;
        use crate::devices::rigol::runtime::{RigolCommand, RigolEvent};
        use crate::ui::console::scope::instrument::{ScreenshotStatus, WaveformStatus};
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
        bench.scope_inst_mut().screenshot_auto_refresh = true;
        bench.frame();
        assert_eq!(bench.sent(), [RigolCommand::FetchScreenshot]);
        assert_eq!(
            bench.scope_inst().screenshot_status,
            ScreenshotStatus::Fetching
        );
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "while it fetches");
        from_scope(&mut bench, RigolEvent::ScreenshotFetched(png_2x2()));
        assert_eq!(
            bench.scope_inst().screenshot_status,
            ScreenshotStatus::Ready
        );
        assert_eq!(bench.sent(), nothing, "just fetched");
        bench.scope_inst_mut().screenshot_last_fetch = ago(1.0);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "1 s after the fetch");
        bench.scope_inst_mut().screenshot_last_fetch = ago(2.0);
        bench.frame();
        assert_eq!(bench.sent(), [RigolCommand::FetchScreenshot]);
        let disconnected = ConnectionState::Disconnected;
        from_scope(&mut bench, RigolEvent::ConnectionStateChanged(disconnected));
        bench.scope_inst_mut().screenshot_last_fetch = ago(10.0);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "not connected");

        // Live waveforms on the scope's page: one refresh per interval of the rate.
        let mut bench = Bench::scope(size, &[]);
        let refresh = RigolCommand::RefreshWaveforms {
            channels: vec![1, 2],
        };
        bench.scope_inst_mut().waveform_live = true;
        bench.scope_inst_mut().waveform_last_fetch = Some(Instant::now());
        bench.frame();
        assert_eq!(bench.sent(), nothing, "just fetched");
        // The default rate, 4 per second.
        assert_eq!(bench.scope_inst().waveform_rate_hz(), 4);
        bench.scope_inst_mut().waveform_last_fetch = ago(0.25);
        bench.frame();
        assert_eq!(bench.sent(), std::slice::from_ref(&refresh));
        assert_eq!(bench.scope_inst().waveform_status, WaveformStatus::Fetching);
        bench.frames(3);
        assert_eq!(bench.sent(), nothing, "while it fetches");
        from_scope(&mut bench, RigolEvent::WaveformsUpdated(demo::waveforms()));
        assert_eq!(bench.sent(), nothing, "just fetched");
        // 2 per second: none 0.25 s after the last fetch, one 0.5 s after it.
        bench.with_scope(|scope, shell| scope.set_waveform_rate_hz(shell, 2));
        bench.scope_inst_mut().waveform_last_fetch = ago(0.25);
        bench.frame();
        assert_eq!(bench.sent(), nothing, "0.25 s at 2 per second");
        bench.scope_inst_mut().waveform_last_fetch = ago(0.5);
        bench.frame();
        assert_eq!(bench.sent(), std::slice::from_ref(&refresh));
        from_scope(&mut bench, RigolEvent::WaveformsUpdated(demo::waveforms()));
        // None while another page is shown, one once the scope's page is back.
        for tab in [AppTab::Device(HM), AppTab::Device(METER), AppTab::Logs] {
            bench.app.select(tab);
            bench.scope_inst_mut().waveform_last_fetch = ago(10.0);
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
            bench.scope_inst_mut().waveform_live = true;
            let event = RigolEvent::ConnectionStateChanged(reported.clone());
            from_scope(&mut bench, event);
            assert!(bench.scope_inst().snapshot.is_some(), "{reported:?}");
            bench.scope_inst_mut().waveform_last_fetch = ago(10.0);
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
            let inst = bench.scope_inst_mut();
            inst.waveform_live = true;
            inst.snapshot.as_mut().unwrap().channels[0].enabled = Field::ok(false);
            inst.waveform_status = WaveformStatus::Error;
            inst.waveform_error = Some("Waveform refresh failed".to_string());
            inst.waveform_last_fetch = ago(10.0);
            assert_eq!(inst.waveform_channel, 1);
            bench.frame();
            bench
        };
        let mut bench = focus_off(AppTab::Device(SCOPE));
        assert_eq!(bench.sent(), nothing, "the focus channel off");
        let inst = bench.scope_inst();
        assert!(inst.waveforms[0].is_none() && inst.waveforms[1].is_some());
        assert_eq!(inst.waveform_status, WaveformStatus::Idle);
        assert_eq!(inst.waveform_error, None);
        // Another page: untouched.
        let mut bench = focus_off(AppTab::Device(METER));
        assert_eq!(
            bench.sent(),
            nothing,
            "the focus channel off, the meter's page"
        );
        let inst = bench.scope_inst();
        assert!(inst.waveforms[..2].iter().all(Option::is_some));
        assert_eq!(inst.waveform_status, WaveformStatus::Error);
        let waveform_error = inst.waveform_error.as_deref();
        assert_eq!(waveform_error, Some("Waveform refresh failed"));

        // The plot's hover: true while the pointer is over the plot, false after any other frame.
        let mut bench = Bench::scope(size, &[]);
        let plot = bench.rect("scope.plot").center();
        let toolbar = bench.rect("scope.region.toolbar").center();
        bench.step(vec![Event::PointerMoved(plot)], FRAME_DT);
        assert!(bench.scope_inst().waveform_plot_hovered);
        bench.step(vec![Event::PointerMoved(toolbar)], FRAME_DT);
        assert!(!bench.scope_inst().waveform_plot_hovered);
        bench.scope_inst_mut().waveform_plot_hovered = true;
        bench.frame();
        assert!(
            !bench.scope_inst().waveform_plot_hovered,
            "the pointer on the toolbar"
        );
        // Another page draws no plot: the frame alone puts it back.
        bench.app.select(AppTab::Device(METER));
        bench.frame();
        bench.scope_inst_mut().waveform_plot_hovered = true;
        bench.frame();
        assert!(
            !bench.scope_inst().waveform_plot_hovered,
            "the meter's page"
        );
        assert_eq!(bench.sent(), nothing);
    }
}
