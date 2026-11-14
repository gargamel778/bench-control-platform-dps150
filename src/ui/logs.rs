use eframe::egui::{RichText, ScrollArea, Ui};

use crate::app::BenchControlApp;
use crate::core::logging::LogLevel;
use crate::ui::theme;

pub fn show(app: &mut BenchControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Logs", "Activity and diagnostics");

    // Toolbar
    ui.horizontal(|ui| {
        if ui.button("Copy All").clicked() {
            ui.ctx().copy_text(app.logs.to_plain_text());
        }
        if theme::danger_button(ui, "Clear").clicked() {
            app.logs.clear();
        }
        ui.add_space(8.0);
        let entry_count = app.logs.entries().len();
        theme::muted(ui, &format!("{entry_count} entries"));
    });
    ui.add_space(4.0);

    // Log entries
    ScrollArea::vertical().show(ui, |ui| {
        if app.logs.entries().is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                theme::muted(ui, "No log entries yet.");
            });
            return;
        }

        for entry in app.logs.entries().iter().rev() {
            let level_color = match entry.level {
                LogLevel::Info => theme::MUTED,
                LogLevel::Warn => theme::WARN,
                LogLevel::Error => theme::ERROR,
            };

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&entry.timestamp)
                        .size(11.0)
                        .monospace()
                        .color(theme::MUTED),
                );
                ui.label(
                    RichText::new(entry.level.label())
                        .size(11.0)
                        .monospace()
                        .strong()
                        .color(level_color),
                );
                ui.label(
                    RichText::new(&entry.source)
                        .size(11.0)
                        .monospace()
                        .color(theme::ACCENT_WARM),
                );
                ui.label(
                    RichText::new(&entry.message)
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                );
            });
        }
    });
}
