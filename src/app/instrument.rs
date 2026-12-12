//! What the shell (`BenchControlApp`) asks of an instrument, and the `Shell` it lends for the
//! call. Every active device gets one, in tab order: the scope (`ScopeInstrument`), the meter
//! (`MeterInstrument`) and the multimeter (`MultimeterInstrument`), each next to its page, and
//! the supplies (`SupplyInstrument`).

use std::any::Any;
use std::path::PathBuf;

use eframe::egui::Context;
use rfd::FileDialog;

use super::capture::{DemoState, DemoVariant};
use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::AppSettings;
use crate::core::types::AppTab;
use crate::devices::DeviceEntry;
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// Why an instrument in readings only refuses a write.
pub(crate) const READINGS_ONLY: &str = "readings only";

/// What the shell lends an instrument for one call: the log, the flag that saves the settings,
/// the save dialog with its folder, and what the frame knows.
pub(crate) struct Shell<'a> {
    pub logs: &'a mut LogStore,
    pub settings_changed: &'a mut bool,
    /// In the frame of a Tab press and the frame after it: the keys of a page do nothing.
    pub keys_paused: bool,
    /// Demo mode: sample data, settings neither read nor saved.
    pub demo: bool,
    /// The page shown: a device of the tab bar, or the Logs page.
    pub selected: AppTab,
    /// The folder the save dialog opens in; saved with the settings.
    pub export_dir: &'a mut Option<PathBuf>,
    /// Test builds only: what the next `pick_save_file` returns instead of asking; `Some(None)`
    /// is Cancel. Taken by that call.
    #[cfg(test)]
    pub save_file_answer: &'a mut Option<Option<PathBuf>>,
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

    /// Whether the page of the device `id` is shown.
    pub fn shown(&self, id: &str) -> bool {
        matches!(self.selected, AppTab::Device(shown) if shown == id)
    }

    /// The file the user picks in the native save dialog, which opens on `suggested_name` in the
    /// folder of the last save; `None` on Cancel. Demo mode opens no dialog: a line of the app
    /// says the file is not saved.
    pub fn pick_save_file(&mut self, suggested_name: &str) -> Option<PathBuf> {
        // A test answers for the dialog; `Some(None)` is Cancel.
        #[cfg(test)]
        if let Some(answer) = self.save_file_answer.take() {
            return answer.map(|path| self.remember_export_dir(path));
        }
        // Demo mode has no worker that would write the file.
        if self.demo {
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
        if let Some(dir) = self.export_dir.as_ref() {
            dialog = dialog.set_directory(dir);
        }
        let path = dialog.save_file()?;
        Some(self.remember_export_dir(path))
    }

    /// The folder of `path` is where the next save dialog opens; saved with the settings.
    fn remember_export_dir(&mut self, path: PathBuf) -> PathBuf {
        if let Some(parent) = path.parent() {
            *self.export_dir = Some(parent.to_path_buf());
            self.mark_settings_changed();
        }
        path
    }
}

/// An instrument of the shell. Nothing here blocks: the I/O runs on the instrument's worker.
pub(crate) trait Instrument: Any {
    /// The instrument's device in the list.
    fn entry(&self) -> &'static DeviceEntry;
    /// The first commands of a normal run (`RefreshPorts` for a supply with a port,
    /// `RefreshDevices` for the meter, `SetMeasurementSlots` for the scope; none for the
    /// multimeter, which is asked nothing before Connect).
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
    /// Puts in the demo state `state`; a state of another kind leaves it as it is.
    fn apply_state(&mut self, shell: &mut Shell<'_>, state: DemoState);
    /// Draws its page.
    fn show(&mut self, shell: &mut Shell<'_>, ctx: &Context);
    /// The keys of its page, in every frame its page is shown and the keys are not paused, before
    /// the page is drawn.
    fn keys(&mut self, _shell: &mut Shell<'_>, _ctx: &Context) {}
    /// The shortcuts of its page, key and what it does, for the status bar.
    fn hints(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }
    /// Its output is on while it is connected: "All outputs off" switches it off, or skips it and
    /// names it while it is in readings only.
    fn output_live(&self) -> bool {
        false
    }
    /// Its connection ended while its output was last reported on: "All outputs off" cannot reach
    /// it, and its hover names it.
    fn output_left_on(&self) -> bool {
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
    /// Ends a sequence of its own that is on its way, for "All outputs off" where it switches no
    /// output: one that is off already, or in readings only. Writes nothing to the instrument.
    fn stop_sequence(&mut self) {}
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    use super::Shell;
    use crate::core::logging::{LogLevel, LogStore};
    use crate::core::types::AppTab;
    use crate::ui::console::testing::TempDir;

    /// What a shell lends: the log, the settings flag, the export folder and the test's answer.
    #[derive(Default)]
    struct Lent {
        logs: LogStore,
        changed: bool,
        export_dir: Option<PathBuf>,
        answer: Option<Option<PathBuf>>,
    }

    impl Lent {
        /// A shell on these, in demo mode or not, on the page `selected`.
        fn shell(&mut self, demo: bool, selected: AppTab) -> Shell<'_> {
            Shell {
                logs: &mut self.logs,
                settings_changed: &mut self.changed,
                keys_paused: false,
                demo,
                selected,
                export_dir: &mut self.export_dir,
                save_file_answer: &mut self.answer,
            }
        }
    }

    #[test]
    fn the_shell_answers_the_save_dialog_as_the_app_did() {
        let dir = TempDir::new("shell-dialog");
        let path = dir.path().join("x.csv");

        // A test's answer is taken, and its folder is where the next dialog opens: saved with the
        // settings.
        let mut lent = Lent {
            answer: Some(Some(path.clone())),
            ..Lent::default()
        };
        let picked = lent.shell(false, AppTab::Logs).pick_save_file("x.csv");
        assert_eq!(picked, Some(path));
        assert_eq!(lent.answer, None, "the answer is taken once");
        assert_eq!(lent.export_dir.as_deref(), Some(dir.path()));
        assert!(lent.changed, "the settings are marked");
        assert!(lent.logs.entries().is_empty());

        // Cancel: nothing, the folder and the settings stay.
        let mut lent = Lent {
            answer: Some(None),
            ..Lent::default()
        };
        assert_eq!(
            lent.shell(false, AppTab::Logs).pick_save_file("x.csv"),
            None
        );
        assert_eq!(
            (lent.answer, lent.export_dir, lent.changed),
            (None, None, false)
        );

        // Demo mode without an answer: a line of the app and nothing.
        let mut lent = Lent::default();
        assert_eq!(lent.shell(true, AppTab::Logs).pick_save_file("x.csv"), None);
        let lines: Vec<(&str, LogLevel, &str)> = lent
            .logs
            .entries()
            .iter()
            .map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()))
            .collect();
        assert_eq!(
            lines,
            [("app", LogLevel::Info, "Demo mode: x.csv is not saved")]
        );
        assert_eq!((lent.export_dir, lent.changed), (None, false));

        // A test build without an answer, out of demo mode, never opens the dialog.
        let mut lent = Lent::default();
        let opened = catch_unwind(AssertUnwindSafe(|| {
            lent.shell(false, AppTab::Logs).pick_save_file("x.csv")
        }));
        let panic = opened.expect_err("a test reached the dialog");
        let message = panic.downcast_ref::<&str>().copied();
        assert_eq!(message, Some("a test reached the native file dialog"));
    }

    #[test]
    fn the_shell_says_whether_a_page_is_shown() {
        let mut lent = Lent::default();
        let shell = lent.shell(false, AppTab::Device("fnirsi-fnb58"));
        assert!(shell.shown("fnirsi-fnb58"));
        assert!(!shell.shown("rigol-dho924s"));
        let shell = lent.shell(false, AppTab::Logs);
        assert!(!shell.shown("fnirsi-fnb58") && !shell.shown("logs"));
    }
}
