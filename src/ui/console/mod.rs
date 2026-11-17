//! The interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. Every page is drawn by its
//! instrument (`Instrument::show`) and takes its keys through it
//! (`Instrument::keys`).

pub mod arming;
pub mod axis;
pub mod controls;
pub mod format;
pub mod logs;
pub mod meter;
pub mod multimeter;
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

/// Frames after a Tab press in which the shortcuts of a page are skipped,
/// besides the frame of the press. egui hands the focus to the next widget
/// only while it draws that widget; out of a text field that is the last
/// stop of the cycle, nothing has the focus in the frame after the Tab, and
/// a shortcut key there reached the scope.
pub(crate) const TAB_SETTLE_FRAMES: usize = 1;

/// The Tab pause of the pages' keys; every other session state of a page is its instrument's.
#[derive(Debug, Default)]
pub struct ConsoleState {
    /// Frames in which the shortcuts of a page are still skipped after a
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
    } else if let Some(entry) = app.selected_entry() {
        // The keys of the selected device's page (the scope's shortcuts).
        app.with_instrument(entry.id, |instrument, shell| instrument.keys(shell, ctx));
    }

    tab_bar::show(app, ctx);
    status_bar::show(app, ctx);

    // The selected device's page, drawn by its instrument (`scope::show`, `supply::show`,
    // `meter::show`); the Logs page without one.
    let Some(entry) = app.selected_entry() else {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::palette().bg1))
            .show(ctx, |ui| logs::show(app, ui));
        return;
    };
    app.with_instrument(entry.id, |instrument, shell| instrument.show(shell, ctx));
}
