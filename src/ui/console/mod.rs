//! The "New" interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. It works on the same
//! `HomeControlApp` state as the Classic card UI.

#[allow(dead_code)] // until Task 6
pub mod controls;
#[allow(dead_code)] // until Task 6
pub mod format;
pub mod logs;
pub mod scope;
pub mod standin;
pub mod status_bar;
pub mod tab_bar;
#[cfg(test)]
pub(crate) mod testing;
pub mod theme;
pub mod widgets;

use eframe::egui::{self, Context};

use crate::app::HomeControlApp;
use crate::core::types::AppTab;

/// Session state of the new interface, apart from the Classic input buffers.
#[derive(Debug, Default)]
pub struct ConsoleState {
    pub scope: scope::ScopeUi,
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
    if tab == AppTab::Rigol {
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
        _ => standin::show(app, ctx),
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
