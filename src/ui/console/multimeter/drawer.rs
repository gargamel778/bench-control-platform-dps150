//! The console's drawer of the multimeter page, under the trend: its header with Clear and close,
//! and the log of the lines the console sent or refused with what came of each.

use eframe::egui::{Layout, Margin, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::icons::ICON_CLOSE;

use super::console::RowKind;
use super::instrument::MultimeterInstrument;
use crate::ui::console::controls::{self, tip};
use crate::ui::console::theme::{self, MONO, UI, palette};
use crate::ui::console::widgets::{paint_from, slot};

/// Height of the header row.
const HEADER: f32 = 30.0;
/// Space at the left and right of the drawer.
const PADDING: f32 = 12.0;
/// Space at the right of the header.
const HEADER_RIGHT: f32 = 8.0;
/// Space above and below the log.
const LOG_PADDING: f32 = 6.0;
/// Height of a row of the log.
const LOG_ROW: f32 = 20.0;
/// Width of the time column; every other text starts after it.
const TIME_WIDTH: f32 = 74.0;
/// Space between the controls of a row.
const GAP: f32 = 6.0;
const CLEAR_WIDTH: f32 = 48.0;
/// Width of `icon_button`.
const ICON_SIZE: f32 = 26.0;
/// The size of the log's texts.
const MONO_SIZE: f32 = 11.5;
const EMPTY: &str = "No commands yet.";

const CLEAR: &str = "multimeter.console.clear";
const CLOSE: &str = "multimeter.console.close";
/// The rows of the log, each as `id(LOG).with(index)` for its hover text.
const LOG: &str = "multimeter.console.log";

/// The drawer in the region `ui.max_rect()`: the header row and under it the log.
pub(crate) fn show(inst: &mut MultimeterInstrument, ui: &mut Ui) {
    let area = ui.max_rect();
    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let stroke = Stroke::new(1.0, palette().line2);
    ui.painter()
        .hline(header.x_range(), header.bottom() - 0.5, stroke);
    header_row(inst, ui, header);
    let body = Rect::from_min_max(pos2(area.left(), header.bottom()), area.max);
    if body.height() > 0.0 {
        log(inst, ui, body);
    }
}

/// The label `SCPI console` at the left, Clear and the close button at the right.
fn header_row(inst: &mut MultimeterInstrument, ui: &mut Ui, header: Rect) {
    let label = Rect::from_min_max(pos2(header.left() + PADDING, header.top()), header.max);
    slot(ui, label, "multimeter.drawer.label", true, |ui| {
        controls::section_label(ui, "SCPI console")
    });
    let close = Rect::from_min_max(
        pos2(header.right() - HEADER_RIGHT - ICON_SIZE, header.top()),
        pos2(header.right() - HEADER_RIGHT, header.bottom()),
    );
    let clear = Rect::from_min_max(
        pos2(close.left() - GAP - CLEAR_WIDTH, header.top()),
        pos2(close.left() - GAP, header.bottom()),
    );
    slot(ui, clear, "multimeter.drawer.clear", true, |ui| {
        if controls::small_button(ui, CLEAR, "Clear", CLEAR_WIDTH).clicked() {
            inst.console.entries.clear();
        }
    });
    slot(ui, close, "multimeter.drawer.close", true, |ui| {
        if controls::icon_button(ui, CLOSE, ICON_CLOSE, false).clicked() {
            inst.ui.console_open = false;
        }
    });
}

/// The rows of the log in a scroll area that sticks to the newest: the time in `text3` on a
/// line's row, the line in `text`, a reply in `text2`, a late reply in `warn`, an error in `bad`,
/// each cut at the drawer's edge with its whole text on hover. Without entries `EMPTY`.
fn log(inst: &MultimeterInstrument, ui: &mut Ui, body: Rect) {
    let p = palette();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("multimeter.drawer.log")
            .max_rect(body)
            .layout(Layout::top_down(eframe::egui::Align::Min)),
    );
    // The scroll area would paint its content 3 px beyond its rect.
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    let rows = inst.console.rows();
    let mono = theme::font(MONO, MONO_SIZE);
    ScrollArea::vertical()
        .id_salt("multimeter.console.scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut child, |ui| {
            eframe::egui::Frame::new()
                .inner_margin(Margin::symmetric(PADDING as i8, LOG_PADDING as i8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    let width = ui.available_width();
                    if rows.is_empty() {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(width, LOG_ROW), Sense::hover());
                        let font = theme::font(UI, 12.0);
                        let galley = controls::fitted(ui, EMPTY, font, p.text3, rect.width());
                        paint_from(ui, rect, galley);
                        return;
                    }
                    for (index, (time, text, kind)) in rows.iter().enumerate() {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(width, LOG_ROW), Sense::hover());
                        let time_rect =
                            Rect::from_min_size(rect.min, vec2(TIME_WIDTH, rect.height()));
                        if !time.is_empty() {
                            let galley = controls::cut(ui, time, mono.clone(), p.text3, TIME_WIDTH);
                            paint_from(ui, time_rect, galley);
                        }
                        let text_rect =
                            Rect::from_min_max(pos2(time_rect.right(), rect.top()), rect.max);
                        let color = match kind {
                            RowKind::Line => p.text,
                            RowKind::Reply => p.text2,
                            RowKind::Late => p.warn,
                            RowKind::Error => p.bad,
                        };
                        let galley =
                            controls::cut(ui, text, mono.clone(), color, text_rect.width());
                        let elided = galley.elided;
                        paint_from(ui, text_rect, galley);
                        // A text cut at the edge shows whole on hover.
                        let id = controls::id(LOG).with(index);
                        ui.interact(text_rect, id, Sense::hover());
                        tip(ui, &[id], elided.then_some(text.as_str()));
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol_dm858::demo;
    use crate::devices::rigol_dm858::model::REFUSED_REMOTE;
    use crate::ui::console::testing::{Bench, Driver};

    #[test]
    fn the_drawer_shows_the_demos_entries() {
        let mut bench = Bench::multimeter([1200.0, 740.0], &[DemoState::MultimeterConsole]);
        assert_eq!(
            bench.multimeter_inst().console.entries.len(),
            demo::CONSOLE.len()
        );
        let region = bench.rect("multimeter.region.console");
        let texts = bench.texts_in(region);
        let reply = "Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22";
        assert_eq!(
            texts,
            [
                "SCPI CONSOLE",
                "Clear",
                ICON_CLOSE,
                "12:00:01",
                "*IDN?",
                reply,
                "12:00:09",
                "FUNCtion?",
                "\"VOLT\"",
                "12:00:15",
                "CONFigure:VOLTage:DC 10",
                "12:00:21",
                "SYSTem:REMote",
                REFUSED_REMOTE,
            ]
        );

        // The refusal is cut at the drawer's edge and whole on hover.
        let refusal = bench.item(LOG, 6);
        assert!(region.contains_rect(refusal), "{refusal:?}");
        let added = bench.hover_texts(refusal.center());
        assert!(added.iter().any(|text| text == REFUSED_REMOTE), "{added:?}");

        // Clear empties the log.
        bench.click(CLEAR);
        bench.frame();
        assert!(bench.multimeter_inst().console.entries.is_empty());
        let texts = bench.texts_in(bench.rect("multimeter.region.console"));
        assert!(texts.iter().any(|text| text == EMPTY), "{texts:?}");

        // The close button closes the drawer; the trend has its whole region again.
        let open = bench.rect("multimeter.region.trend");
        bench.click(CLOSE);
        bench.frame();
        assert!(!bench.multimeter_inst().ui.console_open);
        assert!(!bench.shown("multimeter.region.console"));
        let closed = bench.rect("multimeter.region.trend");
        assert_eq!(closed.top(), open.top());
        assert_eq!(closed.bottom(), open.bottom() + 190.0);
    }
}
