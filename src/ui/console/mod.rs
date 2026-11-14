//! The "New" interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. It works on the same
//! `HomeControlApp` state as the Classic card UI.

pub mod arming;
pub mod axis;
pub mod controls;
pub mod format;
pub mod logs;
#[allow(dead_code)] // until Task 9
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

use crate::app::HomeControlApp;
use crate::app::supplies::SupplyKind;
use crate::core::types::AppTab;

/// Frames after a Tab press in which the oscilloscope shortcuts are skipped,
/// besides the frame of the press. egui hands the focus to the next widget
/// only while it draws that widget; out of a text field that is the last
/// stop of the cycle, nothing has the focus in the frame after the Tab, and
/// a shortcut key there reached the scope.
pub(crate) const TAB_SETTLE_FRAMES: usize = 1;

/// Session state of the new interface, apart from the Classic input buffers.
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

/// The page the new UI shows for a stored tab. It has no Overview page: the
/// tab bar is the overview.
pub fn console_tab(stored: AppTab) -> AppTab {
    match stored {
        AppTab::Overview => AppTab::Rigol,
        other => other,
    }
}

pub fn show(app: &mut HomeControlApp, ctx: &Context) {
    // Stored, not only shown: live waveform polling checks the stored tab.
    let tab = console_tab(app.settings.selected_tab);
    if tab != app.settings.selected_tab {
        app.settings.selected_tab = tab;
        app.mark_settings_dirty();
    }
    if ctx.input(|input| input.key_pressed(egui::Key::Tab)) {
        app.console.shortcut_pause = TAB_SETTLE_FRAMES + 1;
    }
    app.console.keys_paused = app.console.shortcut_pause > 0;
    if app.console.shortcut_pause > 0 {
        app.console.shortcut_pause -= 1;
    } else if tab == AppTab::Rigol {
        crate::ui::rigol::handle_shortcuts(app, ctx);
    }

    tab_bar::show(app, ctx);
    status_bar::show(app, ctx);

    match app.settings.selected_tab {
        AppTab::Logs => {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::palette().bg1))
                .show(ctx, |ui| logs::show(app, ui));
        }
        AppTab::Rigol => scope::show(app, ctx),
        AppTab::Hanmatek => supply::show(app, ctx, SupplyKind::Hanmatek),
        AppTab::Fnirsi => supply::show(app, ctx, SupplyKind::Fnirsi),
        AppTab::Fnb58 => meter::show(app, ctx),
        // `console_tab` has mapped `Overview` to `Rigol` above: not reached.
        AppTab::Overview => {}
    }
}

#[cfg(test)]
mod tests {
    use super::console_tab;
    use crate::core::types::AppTab;

    #[test]
    fn overview_maps_to_the_scope_page() {
        assert_eq!(console_tab(AppTab::Overview), AppTab::Rigol);
        for tab in [
            AppTab::Rigol,
            AppTab::Hanmatek,
            AppTab::Fnirsi,
            AppTab::Fnb58,
            AppTab::Logs,
        ] {
            assert_eq!(console_tab(tab), tab);
        }
    }
}
