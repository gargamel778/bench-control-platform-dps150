//! The "New" interface: fixed pages, one per instrument, with a tab bar that
//! shows the live values of all instruments. It works on the same
//! `HomeControlApp` state as the Classic card UI.

pub mod logs;
pub mod status_bar;
pub mod tab_bar;
pub mod theme;
pub mod widgets;

use eframe::egui::{self, Context};

use crate::app::HomeControlApp;
use crate::core::types::AppTab;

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

    let p = theme::palette();
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            if app.settings.selected_tab == AppTab::Logs {
                logs::show(app, ui);
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(egui::RichText::new("This page is not rebuilt yet.").color(p.text3));
                });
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
