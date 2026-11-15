//! What the shell (`BenchControlApp`) asks of an instrument, and the `Shell` it lends for the
//! call. Every active device of a kind that has an instrument gets one, in tab order: the
//! supplies (`SupplyInstrument`). The scope and the meter stay on the shell's own fields.

use std::any::Any;

use eframe::egui::Context;

use super::capture::{DemoState, DemoVariant};
use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::AppSettings;
use crate::devices::DeviceEntry;
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// Why an instrument in readings only refuses a write.
pub(crate) const READINGS_ONLY: &str = "readings only";

/// What the shell lends an instrument for one call: the log, the flag that saves the settings,
/// and what the frame knows.
pub(crate) struct Shell<'a> {
    pub logs: &'a mut LogStore,
    pub settings_changed: &'a mut bool,
    /// In the frame of a Tab press and the frame after it: the keys of a page do nothing.
    pub keys_paused: bool,
    /// Demo mode: sample data, settings neither read nor saved.
    #[expect(dead_code, reason = "no instrument asks it yet")]
    pub demo: bool,
}

impl Shell<'_> {
    /// One line of the Logs page.
    pub fn record(&mut self, source: &str, level: LogLevel, message: impl Into<String>) {
        self.logs.push(LogEntry::new(source, level, message));
    }

    /// The settings changed: the shell saves them at the end of the frame.
    pub fn mark_settings_changed(&mut self) {
        *self.settings_changed = true;
    }
}

/// An instrument of the shell. Nothing here blocks: the I/O runs on the instrument's worker.
pub(crate) trait Instrument: Any {
    /// The instrument's device in the list.
    fn entry(&self) -> &'static DeviceEntry;
    /// The first commands of a normal run (`RefreshPorts` for a supply with a port).
    fn start(&mut self);
    /// Takes every event its worker sent since the last frame.
    fn drain(&mut self, shell: &mut Shell<'_>, ctx: &Context);
    /// Every frame, on any page: settles its pending values.
    fn tick(&mut self, shell: &mut Shell<'_>, ctx: &Context);
    /// What its tab says.
    fn summary(&self) -> TabSummary;
    /// Connects with its settings.
    fn connect(&mut self, shell: &mut Shell<'_>);
    /// A click on the button of its tab.
    fn tab_action(&mut self, shell: &mut Shell<'_>, action: TabAction);
    /// Takes its connection values from `settings`.
    fn load_settings(&mut self, settings: &AppSettings);
    /// Writes its connection values into `settings`.
    fn store_settings(&self, settings: &mut AppSettings);
    /// Puts in the demo data of `variant`; sends nothing.
    fn apply_demo(&mut self, shell: &mut Shell<'_>, variant: DemoVariant);
    /// Puts in the demo state `state`; `false` if it is not a state of its kind.
    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState) -> bool;
    /// Draws its page.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context);
    /// Its output is on while it is connected: "All outputs off" switches it off, or skips it and
    /// names it while it is in readings only.
    fn output_live(&self) -> bool {
        false
    }
    /// It takes readings only and refuses every write: "All outputs off" skips it.
    fn readings_only(&self) -> bool {
        false
    }
    /// Switches its output off, for "All outputs off"; `Err` with the reason it refuses
    /// (`READINGS_ONLY`).
    fn switch_output_off(&mut self) -> Result<(), &'static str> {
        Ok(())
    }
}
