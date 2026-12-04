//! The console's drawer of the multimeter page, under the trend: its header with Clear and close,
//! the log of the lines the console sent or refused with what came of each, and the input row
//! with the field, Query and Send.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{
    self, Align, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};
use egui_material_icons::icons::ICON_CLOSE;

use super::console::RowKind;
use super::instrument::{Control, MultimeterInstrument};
use crate::core::types::ConnectionState;
use crate::ui::console::controls::{self, tip};
use crate::ui::console::theme::{self, MONO, UI, palette};
use crate::ui::console::widgets::{hold_keyboard_while_pressed, keep_keyboard, paint_from, slot};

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
/// Height of the input row.
const INPUT_ROW: f32 = 42.0;
const FIELD_HEIGHT: f32 = 26.0;
/// The narrowest a single-line `TextEdit` gets: egui 0.31.1 never makes its
/// inner width less than 24 px (`MIN_WIDTH` in `text_edit/builder.rs`) and
/// adds its default margin of 4 px on each side.
const FIELD_MIN_WIDTH: f32 = 24.0 + 2.0 * 4.0;
const QUERY_WIDTH: f32 = 52.0;
const SEND_WIDTH: f32 = 48.0;
/// What the disabled Query and Send say while the multimeter is not connected, and while control
/// is locked.
const NOT_CONNECTED: &str = "Not connected: connect the multimeter to send";
const LOCKED: &str = "Locked: unlock control to send";
/// The size of the log's texts.
const MONO_SIZE: f32 = 11.5;
const EMPTY: &str = "No commands yet.";

const CLEAR: &str = "multimeter.console.clear";
const CLOSE: &str = "multimeter.console.close";
const INPUT: &str = "multimeter.console.input";
const QUERY: &str = "multimeter.console.query";
const SEND: &str = "multimeter.console.send";
/// The rows of the log, each as `id(LOG).with(index)` for its hover text.
const LOG: &str = "multimeter.console.log";

/// The drawer in the region `ui.max_rect()`: the header row, the log and the input row.
pub(crate) fn show(inst: &mut MultimeterInstrument, ui: &mut Ui) {
    let area = ui.max_rect();
    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let input = Rect::from_min_max(pos2(area.left(), area.bottom() - INPUT_ROW), area.max);
    let stroke = Stroke::new(1.0, palette().line2);
    ui.painter()
        .hline(header.x_range(), header.bottom() - 0.5, stroke);
    ui.painter()
        .hline(input.x_range(), input.top() + 0.5, stroke);
    header_row(inst, ui, header);
    let body = Rect::from_min_max(
        pos2(area.left(), header.bottom()),
        pos2(area.right(), input.top()),
    );
    if body.height() > 0.0 {
        log(inst, ui, body);
    }
    input_row(inst, ui, input);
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

/// Why Query and Send are off: not connected, or control locked; none while they send.
fn why_off(inst: &MultimeterInstrument) -> Option<&'static str> {
    if inst.connection != ConnectionState::Connected {
        Some(NOT_CONNECTED)
    } else if inst.control == Control::Locked {
        Some(LOCKED)
    } else {
        None
    }
}

/// The field and the Query and Send buttons. Enter sends a query if the line has a question mark,
/// else a command, and the field keeps the keyboard. While the multimeter is not connected or
/// control is locked, neither the buttons nor Enter send.
fn input_row(inst: &mut MultimeterInstrument, ui: &mut Ui, row: Rect) {
    let inner = row.shrink2(vec2(PADDING, 0.0));
    let send = Rect::from_min_max(pos2(inner.right() - SEND_WIDTH, inner.top()), inner.max);
    let query = Rect::from_min_max(
        pos2(send.left() - GAP - QUERY_WIDTH, inner.top()),
        pos2(send.left() - GAP, inner.bottom()),
    );
    let field = Rect::from_center_size(
        pos2((inner.left() + query.left() - GAP) / 2.0, inner.center().y),
        vec2(query.left() - GAP - inner.left(), FIELD_HEIGHT),
    );

    let id = controls::id(INPUT);
    // A window too narrow for the field leaves it out; the buttons stay.
    if field.width() >= FIELD_MIN_WIDTH {
        command_field(inst, ui, field, id);
    }

    let off = why_off(inst);
    let enabled = off.is_none();
    slot(ui, query, "multimeter.drawer.query", enabled, |ui| {
        let button = controls::small_button(ui, QUERY, "Query", QUERY_WIDTH);
        hold_keyboard_while_pressed(ui, &button, id);
        if button.clicked() {
            inst.console_query();
            keep_keyboard(ui, id);
        }
        tip(ui, &[controls::id(QUERY)], off);
    });
    slot(ui, send, "multimeter.drawer.send", enabled, |ui| {
        let button = controls::small_button(ui, SEND, "Send", SEND_WIDTH);
        hold_keyboard_while_pressed(ui, &button, id);
        if button.clicked() {
            inst.console_send();
            keep_keyboard(ui, id);
        }
        tip(ui, &[controls::id(SEND)], off);
    });
}

/// The field `id` in `field`: Enter sends, Up and Down step through the lines sent. It asks for
/// the keyboard in the drawer's first frame.
fn command_field(inst: &mut MultimeterInstrument, ui: &mut Ui, field: Rect, id: egui::Id) {
    if !inst.ui.console_was_open {
        keep_keyboard(ui, id);
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("multimeter.drawer.input")
            .max_rect(field),
    );
    let response = child.add_sized(
        field.size(),
        TextEdit::singleline(&mut inst.console.input)
            .id(id)
            .font(theme::font(MONO, 12.0))
            .hint_text(RichText::new("SCPI command").color(palette().text3))
            .vertical_align(Align::Center),
    );
    if response.has_focus() {
        let (up, down) = ui.input(|input| {
            (
                input.key_pressed(Key::ArrowUp),
                input.key_pressed(Key::ArrowDown),
            )
        });
        if up {
            inst.console.up();
        }
        if down {
            inst.console.down();
        }
        if up || down {
            // The field itself moved the caret to the start or the end.
            let end = inst.console.input.chars().count();
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
            state.store(ui.ctx(), id);
        }
    }
    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    if enter && why_off(inst).is_none() {
        if inst.console.input.contains('?') {
            inst.console_query();
        } else {
            inst.console_send();
        }
        keep_keyboard(ui, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol_dm858::demo;
    use crate::devices::rigol_dm858::model::REFUSED_REMOTE;
    use crate::devices::rigol_dm858::runtime::Command;
    use crate::ui::console::testing::{Bench, Driver, SCALES, assert_laid_out};
    use eframe::egui::{Event, Key};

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
                // The input row: the field's hint, its empty text, the two buttons.
                "SCPI command",
                "",
                "Query",
                "Send",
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

    /// The page with control free, as the DM858 starts, and the drawer open, its four entries in
    /// the log.
    fn open() -> Bench {
        Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterConsole])
    }

    /// Whether the field has the keyboard focus.
    fn field_focused(bench: &Bench) -> bool {
        let field = controls::id(INPUT);
        bench.ctx().memory(|memory| memory.has_focus(field))
    }

    /// Click the field and type `text`, without Enter.
    fn type_text(bench: &mut Bench, text: &str) {
        bench.click(INPUT);
        bench.step(vec![Event::Text(text.to_string())], 1.0 / 60.0);
    }

    fn entries(bench: &Bench) -> usize {
        bench.multimeter_inst().console.entries.len()
    }

    #[test]
    fn the_console_sends_a_query_and_a_command_and_keeps_the_keyboard() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.click("multimeter.trend.console");
        bench.frames(2);
        // The field has the focus as soon as the drawer is open.
        assert!(field_focused(&bench));

        type_text(&mut bench, "*IDN?");
        bench.click(QUERY);
        assert_eq!(
            bench.multimeter_sent(),
            [Command::Query("*IDN?".to_string())]
        );
        assert!(bench.multimeter_inst().console.input.is_empty());
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));

        type_text(&mut bench, "CONFigure:VOLTage:DC 10");
        bench.click(SEND);
        let line = "CONFigure:VOLTage:DC 10".to_string();
        assert_eq!(bench.multimeter_sent(), [Command::Send(line)]);
        assert!(bench.multimeter_inst().console.input.is_empty());
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));
        // A sent line's entry comes with its result, not with the click.
        assert_eq!(entries(&bench), 0);
    }

    #[test]
    fn enter_sends_a_line_with_a_question_mark_as_a_query() {
        let mut bench = open();
        bench.type_into(INPUT, "VOLT:DC:RANG? MAX");
        let line = "VOLT:DC:RANG? MAX".to_string();
        assert_eq!(bench.multimeter_sent(), [Command::Query(line)]);
        bench.type_into(INPUT, "VOLTage:DC:NPLC 0.4");
        let line = "VOLTage:DC:NPLC 0.4".to_string();
        assert_eq!(bench.multimeter_sent(), [Command::Send(line)]);
        assert!(field_focused(&bench));
    }

    #[test]
    fn the_console_refuses_a_line_break_a_question_mark_in_send_and_remote() {
        use crate::devices::rigol_dm858::model::{REFUSED_LINE_BREAK, REFUSED_QUERY_AS_SEND};
        let mut bench = open();
        for (text, how, refusal) in [
            ("*IDN?\nCONF?", QUERY, REFUSED_LINE_BREAK),
            ("*IDN?", SEND, REFUSED_QUERY_AS_SEND),
            ("syst:rem", SEND, REFUSED_REMOTE),
            (":SYSTEM:REMOTE", QUERY, REFUSED_REMOTE),
            ("*CLS;SYST:REM", "Enter", REFUSED_REMOTE),
        ] {
            let before = entries(&bench);
            bench.multimeter_inst_mut().console.input = text.to_string();
            bench.frame();
            if how == "Enter" {
                bench.click(INPUT);
                bench.key(Key::Enter);
            } else {
                bench.click(how);
            }
            bench.frame();
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{text}");
            assert_eq!(entries(&bench), before + 1, "{text}");
            let newest = bench.multimeter_inst().console.entries.back().cloned();
            let newest = newest.expect("an entry");
            assert_eq!(newest.error.as_deref(), Some(refusal), "{text}");
            assert_eq!(newest.line, text.trim(), "{text}");
            assert_eq!(bench.multimeter_inst().console.input, text, "{text}");
        }
        // A field of blanks adds no entry.
        for how in [QUERY, SEND, "Enter"] {
            let before = entries(&bench);
            bench.multimeter_inst_mut().console.input = "   ".to_string();
            bench.frame();
            if how == "Enter" {
                bench.click(INPUT);
                bench.key(Key::Enter);
            } else {
                bench.click(how);
            }
            bench.frame();
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{how}");
            assert_eq!(entries(&bench), before, "{how}");
        }
    }

    #[test]
    fn the_console_sends_nothing_while_locked_or_not_connected() {
        // Locked and connected; free and not connected.
        let locked = || {
            let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterLocked]);
            bench.multimeter_inst_mut().ui.console_open = true;
            bench.frames(2);
            bench
        };
        let off = || {
            Bench::multimeter(
                [1440.0, 900.0],
                &[DemoState::MultimeterOff, DemoState::MultimeterConsole],
            )
        };
        for (what, mut bench, said) in [("locked", locked(), LOCKED), ("off", off(), NOT_CONNECTED)]
        {
            assert!(bench.shown(INPUT), "{what}");
            let before = entries(&bench);
            type_text(&mut bench, "*IDN?");
            bench.key(Key::Enter);
            bench.click(QUERY);
            bench.click(SEND);
            bench.frame();
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{what}");
            assert_eq!(entries(&bench), before, "{what}");
            assert_eq!(bench.multimeter_inst().console.input, "*IDN?", "{what}");
            for button in [QUERY, SEND] {
                let over = bench.rect(button).center();
                let added = bench.hover_texts(over);
                assert!(
                    added.iter().any(|text| text == said),
                    "{what} {button}: {added:?}"
                );
            }
        }
    }

    #[test]
    fn the_field_keeps_the_keyboard_after_query_and_send() {
        let mut bench = open();
        type_text(&mut bench, "*IDN?");
        bench.click(QUERY);
        assert_eq!(
            bench.multimeter_sent(),
            [Command::Query("*IDN?".to_string())]
        );
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));
        bench.key(Key::S);
        assert!(bench.multimeter_sent().is_empty());

        type_text(&mut bench, "VOLTage:DC:NPLC 5");
        bench.click(SEND);
        let line = "VOLTage:DC:NPLC 5".to_string();
        assert_eq!(bench.multimeter_sent(), [Command::Send(line)]);
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));
        bench.key(Key::S);
        assert!(bench.multimeter_sent().is_empty());
    }

    #[test]
    fn an_arrow_key_just_after_enter_stays_in_the_field() {
        let mut bench = open();
        bench.type_into(INPUT, "VOLTage:DC:NPLC 5");
        // No history step to go back to: the key may only not move the focus.
        bench.key(Key::ArrowDown);
        bench.frame();
        assert!(field_focused(&bench));
        bench.key(Key::Enter);
        let sent = bench.multimeter_sent();
        assert!(
            sent.iter()
                .all(|command| matches!(command, Command::Send(_))),
            "{sent:?}"
        );
    }

    #[test]
    fn a_recalled_command_has_the_caret_at_its_end() {
        let mut bench = open();
        bench.type_into(INPUT, "VOLTage:DC:NPLC");
        bench.key(Key::ArrowUp);
        bench.step(vec![Event::Text(" 5".to_string())], 1.0 / 60.0);
        assert_eq!(bench.multimeter_inst().console.input, "VOLTage:DC:NPLC 5");
    }

    #[test]
    fn a_page_too_narrow_for_the_field_leaves_it_out() {
        let mut left_out = false;
        for width in (400..=460).step_by(4) {
            let mut bench =
                Bench::multimeter([width as f32, 740.0], &[DemoState::MultimeterConsole]);
            bench.frame();
            assert!(bench.shown("multimeter.region.console"), "{width}");
            let region = bench.rect("multimeter.region.console");
            let mut names = vec![QUERY, SEND];
            if bench.shown(INPUT) {
                names.push(INPUT);
            } else {
                left_out = true;
            }
            assert_laid_out(&bench, region, &names);
        }
        assert!(left_out);
        let bench = Bench::multimeter([1200.0, 740.0], &[DemoState::MultimeterConsole]);
        assert!(bench.shown(INPUT));
    }

    #[test]
    fn the_drawer_fits_and_cuts_no_text_in_the_smallest_window() {
        let names = [CLEAR, CLOSE, INPUT, QUERY, SEND];
        for states in [
            &[DemoState::MultimeterWide, DemoState::MultimeterConsole][..],
            &[DemoState::MultimeterOff, DemoState::MultimeterConsole][..],
        ] {
            for scale in SCALES {
                let mut bench = Bench::multimeter_at([1200.0, 740.0], states, scale);
                let region = bench.rect("multimeter.region.console");
                assert_laid_out(&bench, region, &names);
                assert_eq!(bench.clipped(), Vec::<String>::new(), "{states:?} {scale}");
                // The trend keeps its room above the open drawer.
                assert_eq!(region.height(), 190.0);
                assert_eq!(bench.rect("multimeter.region.trend").height(), 218.0);
            }
        }
    }
}
