//! What the shell (`BenchControlApp`) asks of an instrument, and the `Shell` it lends for the
//! call. Every active device gets one, in tab order: the scope (`ScopeInstrument`), the meter
//! (`MeterInstrument`) and the multimeter (`MultimeterInstrument`), each next to its page, and
//! the supplies (`SupplyInstrument`).

use std::any::Any;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Context as TaskContext, Poll, Waker};

use eframe::egui::Context;

use super::capture::{DemoState, DemoVariant};
use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::settings::AppSettings;
use crate::core::types::AppTab;
use crate::devices::DeviceEntry;
use crate::ui::console::tab_bar::{TabAction, TabSummary};

/// Why an instrument in readings only refuses a write.
pub(crate) const READINGS_ONLY: &str = "readings only";

/// The save a dialog answers: the device that asked, and what for (each instrument names its
/// own, such as `"record"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SaveKey {
    pub device: &'static str,
    pub purpose: &'static str,
}

impl SaveKey {
    pub const fn new(device: &'static str, purpose: &'static str) -> Self {
        Self { device, purpose }
    }
}

/// The file a save dialog gives, `None` on Cancel, once the user answered.
pub(crate) type SaveAnswer = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// Test builds only: what opens a stand-in for the native dialog, given the suggested name.
#[cfg(test)]
pub(crate) type SaveOpener = Box<dyn FnMut(&str) -> SaveAnswer>;

/// Test builds only: a stand-in for the native dialog, open until the test gives the user's
/// answer (`answer`).
#[cfg(test)]
#[derive(Clone, Default)]
pub(crate) struct StandInDialog(std::sync::Arc<std::sync::Mutex<Option<Option<PathBuf>>>>);

#[cfg(test)]
impl StandInDialog {
    /// What opens it, for `SaveDialog::opener`.
    pub fn opener(&self) -> SaveOpener {
        let slot = std::sync::Arc::clone(&self.0);
        Box::new(move |_name| {
            let slot = std::sync::Arc::clone(&slot);
            Box::pin(std::future::poll_fn(move |_| {
                let answer = slot.lock().unwrap().take();
                answer.map_or(Poll::Pending, Poll::Ready)
            }))
        })
    }

    /// The user answers the open dialog: the file, or `None` for Cancel.
    pub fn answer(&self, path: Option<PathBuf>) {
        *self.0.lock().unwrap() = Some(path);
    }
}

/// The native save dialog, which never blocks a frame: it opens without waiting
/// (`rfd::AsyncFileDialog`: on macOS a sheet on the window, on Linux and Windows a dialog run on
/// a thread of rfd's), the shell polls it every frame (`poll`), and the instrument that asked
/// takes the answer in a later frame (`Instrument::save_answered`). A blocking dialog runs
/// its own event loop inside the frame, and winit on macOS aborts the app on the first event
/// that loop hands it ("tried to handle event while another event is currently being handled").
#[derive(Default)]
pub(crate) struct SaveDialog {
    /// The dialog open now, and the save it answers.
    open: Option<(SaveKey, SaveAnswer)>,
    /// The answer the user gave, until the save it answers takes it.
    answer: Option<(SaveKey, Option<PathBuf>)>,
    /// Test builds only: opens a stand-in for the native dialog, given the suggested name.
    #[cfg(test)]
    pub opener: Option<SaveOpener>,
}

impl SaveDialog {
    /// Whether a dialog is open: the shell keeps the frames coming until it is answered.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Polls the open dialog; the save it answers once the user answered.
    pub fn poll(&mut self) -> Option<SaveKey> {
        let (key, answer) = self.open.as_mut()?;
        let mut cx = TaskContext::from_waker(Waker::noop());
        let Poll::Ready(path) = answer.as_mut().poll(&mut cx) else {
            return None;
        };
        let key = *key;
        self.open = None;
        self.answer = Some((key, path));
        Some(key)
    }

    /// Drops an answer that no save took.
    pub fn forget_answer(&mut self) {
        self.answer = None;
    }
}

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
    /// The save dialog: the one open, or the answer it gave.
    pub save_dialog: &'a mut SaveDialog,
    /// Test builds only: what the next `pick_save_file` returns at once instead of asking;
    /// `Some(None)` is Cancel. Taken by that call.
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

    /// The file the user picked for the save `key` in the native save dialog. The first call
    /// opens the dialog on `suggested_name`, in the folder of the last save, and gives `None`;
    /// once the user answered, the shell calls the instrument's `save_answered`, whose call of
    /// the same action gets the file here, or `None` on Cancel. While another save's dialog is
    /// open, nothing opens and a line says so. Demo mode opens no dialog: a line of the app says
    /// the file is not saved.
    pub fn pick_save_file(&mut self, key: SaveKey, suggested_name: &str) -> Option<PathBuf> {
        // A test answers for the dialog at once; `Some(None)` is Cancel.
        #[cfg(test)]
        if let Some(answer) = self.save_file_answer.take() {
            return answer.map(|path| self.remember_export_dir(path));
        }
        if self
            .save_dialog
            .answer
            .as_ref()
            .is_some_and(|(answered, _)| *answered == key)
        {
            let (_, path) = self.save_dialog.answer.take()?;
            return path.map(|path| self.remember_export_dir(path));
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
        if self.save_dialog.is_open() {
            self.record(
                key.device,
                LogLevel::Info,
                format!("{suggested_name} is not saved: a save dialog is open"),
            );
            return None;
        }
        let answer = self.open_save_dialog(suggested_name);
        self.save_dialog.open = Some((key, answer));
        None
    }

    /// Opens the native save dialog without waiting for it.
    fn open_save_dialog(&mut self, suggested_name: &str) -> SaveAnswer {
        // A test build never opens the native dialog, also when a test left demo mode.
        #[cfg(test)]
        {
            let Some(opener) = self.save_dialog.opener.as_mut() else {
                panic!("a test reached the native file dialog");
            };
            opener(suggested_name)
        }
        #[cfg(not(test))]
        {
            let mut dialog = rfd::AsyncFileDialog::new().set_file_name(suggested_name);
            if let Some(dir) = self.export_dir.as_ref() {
                dialog = dialog.set_directory(dir);
            }
            // Called here, on the UI thread: on macOS the sheet opens now; on Linux and Windows
            // rfd starts the dialog on a thread of its own at the first poll, in the next frame
            // (`BenchControlApp::answer_save_dialog`). It answers later.
            let answer = dialog.save_file();
            Box::pin(async move { answer.await.map(|file| file.path().to_path_buf()) })
        }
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
    /// The user answered the save dialog of its save `purpose`: it calls that save's action
    /// again, whose `Shell::pick_save_file` now gives the file (or `None` on Cancel).
    fn save_answered(&mut self, _purpose: &'static str, _shell: &mut Shell<'_>) {}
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

    use super::{SaveDialog, SaveKey, Shell, StandInDialog};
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
        save_dialog: SaveDialog,
    }

    /// The save of the tests.
    const KEY: SaveKey = SaveKey::new("sim-psu", "record");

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
                save_dialog: &mut self.save_dialog,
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
        let picked = lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv");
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
            lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv"),
            None
        );
        assert_eq!(
            (lent.answer, lent.export_dir, lent.changed),
            (None, None, false)
        );

        // Demo mode without an answer: a line of the app and nothing.
        let mut lent = Lent::default();
        assert_eq!(
            lent.shell(true, AppTab::Logs).pick_save_file(KEY, "x.csv"),
            None
        );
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
            lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv")
        }));
        let panic = opened.expect_err("a test reached the dialog");
        let message = panic.downcast_ref::<&str>().copied();
        assert_eq!(message, Some("a test reached the native file dialog"));
    }

    #[test]
    fn the_save_dialog_opens_without_blocking_and_answers_in_a_later_frame() {
        let dir = TempDir::new("shell-dialog-later");
        let path = dir.path().join("x.csv");
        let dialog = StandInDialog::default();
        let mut lent = Lent::default();
        lent.save_dialog.opener = Some(dialog.opener());

        // The click opens the dialog and gets nothing yet.
        assert_eq!(
            lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv"),
            None
        );
        assert!(lent.save_dialog.is_open());
        assert_eq!(lent.save_dialog.poll(), None, "no answer yet");

        // Another save while it is open opens nothing and says so.
        let other = SaveKey::new("sim-psu", "trend");
        assert_eq!(
            lent.shell(false, AppTab::Logs)
                .pick_save_file(other, "y.csv"),
            None
        );
        let lines: Vec<&str> = lent
            .logs
            .entries()
            .iter()
            .map(|entry| entry.message.as_str())
            .collect();
        assert_eq!(lines, ["y.csv is not saved: a save dialog is open"]);

        // The user answers: the poll names the save, whose second call gets the file, once.
        dialog.answer(Some(path.clone()));
        assert_eq!(lent.save_dialog.poll(), Some(KEY));
        assert!(!lent.save_dialog.is_open());
        let picked = lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv");
        assert_eq!(picked, Some(path));
        assert_eq!(
            lent.export_dir.as_deref(),
            Some(dir.path()),
            "its folder is remembered"
        );
        assert!(lent.changed, "the settings are marked");

        // Cancel: the second call gets nothing.
        assert_eq!(
            lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv"),
            None
        );
        dialog.answer(None);
        assert_eq!(lent.save_dialog.poll(), Some(KEY));
        assert_eq!(
            lent.shell(false, AppTab::Logs).pick_save_file(KEY, "x.csv"),
            None
        );
        assert!(!lent.save_dialog.is_open());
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
