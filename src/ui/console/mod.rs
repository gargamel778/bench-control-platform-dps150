//! The interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. The pages draw the
//! `BenchControlApp` state and act on it.

pub mod arming;
pub mod axis;
pub mod controls;
pub mod format;
pub mod logs;
pub mod meter;
pub mod plotting;
pub mod scope;
pub mod status_bar;
pub mod supply;
pub mod tab_bar;
#[cfg(test)]
pub(crate) mod testing;
pub mod theme;
pub mod widgets;

use eframe::egui::{self, Context};

use crate::app::BenchControlApp;
use crate::app::supplies::SupplyKind;

/// Frames after a Tab press in which the oscilloscope shortcuts are skipped,
/// besides the frame of the press. egui hands the focus to the next widget
/// only while it draws that widget; out of a text field that is the last
/// stop of the cycle, nothing has the focus in the frame after the Tab, and
/// a shortcut key there reached the scope.
pub(crate) const TAB_SETTLE_FRAMES: usize = 1;

/// Session state of the pages that `BenchControlApp` does not keep itself.
#[derive(Debug, Default)]
pub struct ConsoleState {
    pub scope: scope::ScopeUi,
    /// The supply pages, by `SupplyKind::index`.
    pub supplies: [supply::SupplyUi; 2],
    pub meter: meter::MeterUi,
    /// Frames in which the oscilloscope shortcuts are still skipped after a
    /// Tab press.
    shortcut_pause: usize,
    /// In the frame of a Tab press and the frame after it: the keys of a page do nothing.
    pub(crate) keys_paused: bool,
}

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    if ctx.input(|input| input.key_pressed(egui::Key::Tab)) {
        app.console.shortcut_pause = TAB_SETTLE_FRAMES + 1;
    }
    app.console.keys_paused = app.console.shortcut_pause > 0;
    if app.console.shortcut_pause > 0 {
        app.console.shortcut_pause -= 1;
    } else if app
        .selected_entry()
        .is_some_and(|entry| entry.kind.is_scope())
    {
        scope::shortcuts::handle_shortcuts(app, ctx);
    }

    tab_bar::show(app, ctx);
    status_bar::show(app, ctx);

    // The page of the selected device's kind; the Logs page without one.
    let Some(entry) = app.selected_entry() else {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::palette().bg1))
            .show(ctx, |ui| logs::show(app, ui));
        return;
    };
    if entry.kind.is_scope() {
        scope::show(app, ctx);
    } else if entry.kind.is_meter() {
        meter::show(app, ctx);
    } else if let Some(kind) = SupplyKind::from_id(entry.id) {
        supply::show(app, ctx, kind);
    }
}
