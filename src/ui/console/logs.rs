//! Logs page of the new interface: the activity log, newest entry first.

use std::collections::VecDeque;

use eframe::egui::{self, Align, FontId, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};

use super::status_bar::level_color;
use super::theme::{self, MONO, UI, UI_MEDIUM, UI_SEMIBOLD, palette};
use crate::app::BenchControlApp;
use crate::core::logging::LogEntry;

const PADDING: f32 = 16.0;
const ROW_HEIGHT: f32 = 22.0;
/// The narrowest the source column gets: about ten mono characters.
const MIN_SOURCE_WIDTH: f32 = 76.0;

/// The font of the time, level and source columns: `MONO` 11.
fn column_font() -> FontId {
    theme::font(MONO, 11.0)
}

/// The width of the source column: the widest source of `entries` in `font`, rounded up to whole
/// points, at least `MIN_SOURCE_WIDTH`, so no source is cut.
fn source_width(ui: &Ui, entries: &VecDeque<LogEntry>, font: &FontId) -> f32 {
    let mut sources: Vec<&str> = Vec::new();
    for entry in entries {
        if !sources.contains(&entry.source.as_str()) {
            sources.push(&entry.source);
        }
    }
    let color = palette().text2;
    ui.fonts(|fonts| {
        sources.iter().fold(MIN_SOURCE_WIDTH, |width, source| {
            let galley = fonts.layout_no_wrap((*source).to_owned(), font.clone(), color);
            width.max(galley.size().x.ceil())
        })
    })
}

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
                    let source_width = source_width(ui, app.logs.entries(), &column_font());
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
                            let mono = column_font();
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
                                source_width,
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

#[cfg(test)]
mod tests {
    use eframe::egui::Rect;

    use super::*;
    use crate::core::logging::LogLevel;
    use crate::ui::console::status_bar::STATUS_BAR_HEIGHT;
    use crate::ui::console::testing::{Bench, Driver, SCALES};

    #[test]
    fn a_long_source_is_not_cut_and_the_message_starts_after_it() {
        // A supply logs under its device id (D10), wider than the 76 px of the old cell. Two of
        // them of different widths, alone on the page (the demo logs under the device ids too),
        // in both orders: the widest sets the column, not the first or the last.
        let widest = ("hanmatek-hm310t", "Output set ON");
        let narrower = ("fnirsi-ips3608", "Output set OFF");
        let size = [1440.0, 900.0];
        for scale in SCALES {
            for entries in [[narrower, widest], [widest, narrower]] {
                let mut bench = Bench::logs_at(size, scale);
                bench.app.logs.clear();
                for (source, message) in entries {
                    bench.app.record(source, LogLevel::Info, message);
                }
                bench.frame();
                let what = format!("{:?} first at scale {scale}", entries[0].0);
                // The status bar shows the newest entry too: only what the page painted above it.
                let on_page = |text: &str| -> Rect {
                    let painted = bench.painted_rects().into_iter();
                    let above = size[1] - STATUS_BAR_HEIGHT;
                    let mut found = painted.filter(|(t, rect)| t == text && rect.max.y <= above);
                    let found = found.next().map(|(_, rect)| rect);
                    found.unwrap_or_else(|| panic!("{what}: the page painted no {text:?}"))
                };
                let full = |source: &str| {
                    let font = column_font();
                    bench.ctx().fonts(|fonts| {
                        let galley = fonts.layout_no_wrap(source.to_owned(), font, palette().text2);
                        galley.size().x
                    })
                };
                // Both wider than the narrowest column, and of different widths.
                let widths = (full(narrower.0), full(widest.0));
                assert!(
                    MIN_SOURCE_WIDTH < widths.0 && widths.0 < widths.1,
                    "{what}: {widths:?} pt"
                );
                let column_end = on_page(widest.0).right();
                for (source, message) in entries {
                    let (source_rect, message_rect) = (on_page(source), on_page(message));
                    let full = full(source);
                    assert!(
                        source_rect.width() >= full,
                        "{what}: {source} is cut: {} of {full} pt painted",
                        source_rect.width()
                    );
                    assert!(
                        !source_rect.intersects(message_rect),
                        "{what}: {source} {source_rect:?} and {message} {message_rect:?} intersect"
                    );
                    assert!(
                        message_rect.left() > column_end,
                        "{what}: {message} starts at {} before {} ends at {column_end}",
                        message_rect.left(),
                        widest.0
                    );
                }
                assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}");
            }
        }
    }
}
