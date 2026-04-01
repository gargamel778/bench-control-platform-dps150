use eframe::egui::{self, RichText, ScrollArea, Ui};

use crate::app::HomeControlApp;
use crate::core::logging::LogLevel;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    ui.heading("Logs and Diagnostics");
    ui.add_space(10.0);

    crate::ui::theme::section(ui, "Recent Activity", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Copy All").clicked() {
                ui.ctx().copy_text(app.logs.to_plain_text());
            }
            if ui.button("Clear").clicked() {
                app.logs.clear();
            }
        });
        ui.add_space(8.0);
        ScrollArea::vertical().show(ui, |ui| {
            if app.logs.entries().is_empty() {
                crate::ui::theme::muted(ui, "No log entries yet.");
            }
            for entry in app.logs.entries().iter().rev() {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.timestamp).monospace().small());
                        ui.label(
                            RichText::new(entry.level.label())
                                .small()
                                .color(level_color(entry.level)),
                        );
                        ui.label(RichText::new(&entry.source).small().monospace());
                    });
                    ui.label(&entry.message);
                });
                ui.add_space(6.0);
            }
        });
    });
}

fn level_color(level: LogLevel) -> egui::Color32 {
    match level {
        LogLevel::Info => crate::ui::theme::ACCENT,
        LogLevel::Warn => crate::ui::theme::WARN,
        LogLevel::Error => crate::ui::theme::ERROR,
    }
}
