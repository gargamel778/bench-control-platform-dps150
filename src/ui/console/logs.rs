//! Logs page of the new interface: the activity log, newest entry first.

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};

use super::status_bar::level_color;
use super::theme::{self, MONO, UI, UI_MEDIUM, UI_SEMIBOLD, palette};
use crate::app::BenchControlApp;

const PADDING: f32 = 16.0;
const ROW_HEIGHT: f32 = 22.0;

pub fn show(app: &mut BenchControlApp, ui: &mut Ui) {
    let p = palette();
    let mut clear = false;

    egui::Frame::new()
        .inner_margin(egui::Margin::same(PADDING as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Logs")
                        .font(theme::font(UI_SEMIBOLD, 15.0))
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!("{} entries", app.logs.entries().len()))
                        .font(theme::font(UI, 11.0))
                        .color(p.text3),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let danger = egui::Button::new(
                        RichText::new("Clear")
                            .font(theme::font(UI_MEDIUM, 12.0))
                            .color(p.bad),
                    )
                    .fill(p.bad_bg)
                    .stroke(Stroke::new(1.0, p.bad_line));
                    if ui.add(danger).clicked() {
                        clear = true;
                    }
                    if ui.button("Copy All").clicked() {
                        ui.ctx().copy_text(app.logs.to_plain_text());
                    }
                });
            });
            ui.add_space(8.0);
            let line = ui.max_rect().x_range();
            ui.painter()
                .hline(line, ui.cursor().min.y, Stroke::new(1.0, p.line));
            ui.add_space(8.0);

            if app.logs.entries().is_empty() {
                ui.label(
                    RichText::new("No log entries yet.")
                        .font(theme::font(UI, 12.0))
                        .color(p.text3),
                );
                return;
            }

            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 0.0);
                    let cell = |ui: &mut Ui, width: f32, text: RichText| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, ROW_HEIGHT),
                            Layout::left_to_right(Align::Center),
                            |ui| ui.add(egui::Label::new(text).truncate()),
                        );
                    };
                    for entry in app.logs.entries().iter().rev() {
                        ui.horizontal(|ui| {
                            ui.set_height(ROW_HEIGHT);
                            let mono = theme::font(MONO, 11.0);
                            cell(
                                ui,
                                62.0,
                                RichText::new(&entry.timestamp)
                                    .font(mono.clone())
                                    .color(p.text3),
                            );
                            cell(
                                ui,
                                44.0,
                                RichText::new(entry.level.label())
                                    .font(mono.clone())
                                    .color(level_color(entry.level)),
                            );
                            cell(
                                ui,
                                76.0,
                                RichText::new(&entry.source).font(mono).color(p.text2),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&entry.message)
                                        .font(theme::font(UI, 12.0))
                                        .color(p.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&entry.message);
                        });
                    }
                });
        });

    if clear {
        app.logs.clear();
    }
}
