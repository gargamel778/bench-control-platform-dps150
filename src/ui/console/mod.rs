//! The "New" interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. It works on the same
//! `HomeControlApp` state as the Classic card UI.

pub mod tab_bar;
pub mod theme;
pub mod widgets;

use eframe::egui::{self, Context};

use crate::app::HomeControlApp;
use crate::core::types::{AppTab, UiMode};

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

    tab_bar::show(app, ctx);

    egui::CentralPanel::default().show(ctx, |ui| {
        ui.label("New UI");
        if ui.button("Classic UI").clicked() {
            app.set_ui_mode(UiMode::Classic);
        }
    });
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
