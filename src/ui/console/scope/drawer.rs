//! The SCPI drawer of the oscilloscope page.

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{
    self, Align, EventFilter, Key, Label, Layout, Margin, Rect, RichText, ScrollArea, Stroke,
    TextEdit, Ui, UiBuilder, pos2, vec2,
};
use egui_material_icons::icons::ICON_CLOSE;

use super::instrument::ScopeInstrument;
use super::slot;
use crate::ui::console::controls;
use crate::ui::console::theme::{self, MONO, UI, palette};

/// Height of the header row.
const HEADER: f32 = 30.0;
/// Height of the input row.
const INPUT_ROW: f32 = 42.0;
/// Space at the left and right of the drawer.
const PADDING: f32 = 12.0;
/// Space at the right of the header.
const HEADER_RIGHT: f32 = 8.0;
/// Space above and below the log.
const LOG_PADDING: f32 = 6.0;
/// Height of a line of the log.
const LOG_ROW: f32 = 20.0;
/// Width of the time column; the reply is indented as far.
const TIME_WIDTH: f32 = 74.0;
/// Space between the controls of a row.
const GAP: f32 = 6.0;
const FIELD_HEIGHT: f32 = 26.0;
/// The narrowest a single-line `TextEdit` gets: egui 0.31.1 never makes its
/// inner width less than 24 px (`MIN_WIDTH` in `text_edit/builder.rs`) and
/// adds its default margin of 4 px on each side.
const FIELD_MIN_WIDTH: f32 = 24.0 + 2.0 * 4.0;
const QUERY_WIDTH: f32 = 52.0;
const SEND_WIDTH: f32 = 48.0;
const CLEAR_WIDTH: f32 = 48.0;
/// Width of `icon_button`.
const ICON_SIZE: f32 = 26.0;
/// What the disabled Query and Send say while the scope is not connected.
const NOT_CONNECTED: &str = "Not connected: connect the scope to send";

/// One entry of the console as the drawer shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time: String,
    pub command: String,
    pub reply: Option<String>,
    pub failed: bool,
}

/// The console history, oldest first. `reply` is the response, or the error
/// if the command failed.
pub(crate) fn lines(inst: &ScopeInstrument) -> Vec<Line> {
    inst.console_history
        .iter()
        .map(|entry| Line {
            time: entry.timestamp.clone(),
            command: entry.command.clone(),
            reply: entry.error.clone().or_else(|| entry.response.clone()),
            failed: entry.error.is_some(),
        })
        .collect()
}

/// The drawer: header, log and input row in the region `ui.max_rect()`.
pub(crate) fn show(inst: &mut ScopeInstrument, ui: &mut Ui) {
    let area = ui.max_rect();
    let stroke = Stroke::new(1.0, palette().line2);
    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let input = Rect::from_min_max(pos2(area.left(), area.bottom() - INPUT_ROW), area.max);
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

fn header_row(inst: &mut ScopeInstrument, ui: &mut Ui, header: Rect) {
    let label = Rect::from_min_max(pos2(header.left() + PADDING, header.top()), header.max);
    slot(ui, label, "drawer.label", true, |ui| {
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
    slot(ui, clear, "drawer.clear", true, |ui| {
        if controls::small_button(ui, "scope.drawer.clear", "Clear", CLEAR_WIDTH).clicked() {
            inst.console_history.clear();
        }
    });
    slot(ui, close, "drawer.close", true, |ui| {
        if controls::icon_button(ui, "scope.drawer.close", ICON_CLOSE, false).clicked() {
            inst.ui.drawer_open = false;
        }
    });
}

/// The entries in a scroll area that sticks to the newest one. The labels
/// are selectable.
fn log(inst: &ScopeInstrument, ui: &mut Ui, body: Rect) {
    let p = palette();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("drawer.log")
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    // The scroll area would paint its content 3 px beyond its rect.
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    child.style_mut().interaction.selectable_labels = true;
    let entries = lines(inst);
    let mono = theme::font(MONO, 11.5);
    ScrollArea::vertical()
        .id_salt("scope.drawer.log")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(&mut child, |ui| {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(PADDING as i8, LOG_PADDING as i8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    if entries.is_empty() {
                        let text = RichText::new("No commands yet.")
                            .font(theme::font(UI, 12.0))
                            .color(p.text3);
                        ui.add(Label::new(text).selectable(false));
                        return;
                    }
                    for line in &entries {
                        let size = vec2(ui.available_width(), LOG_ROW);
                        ui.allocate_ui_with_layout(
                            size,
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(TIME_WIDTH, LOG_ROW),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_min_width(TIME_WIDTH);
                                        let time = RichText::new(&line.time)
                                            .font(mono.clone())
                                            .color(p.text3);
                                        ui.add(Label::new(time));
                                    },
                                );
                                let command = RichText::new(&line.command)
                                    .font(mono.clone())
                                    .color(p.text);
                                ui.add(Label::new(command).truncate());
                            },
                        );
                        if let Some(reply) = &line.reply {
                            let color = if line.failed { p.bad } else { p.text2 };
                            egui::Frame::new()
                                .inner_margin(Margin {
                                    left: TIME_WIDTH as i8,
                                    ..Margin::ZERO
                                })
                                .show(ui, |ui| {
                                    let reply = RichText::new(reply)
                                        .font(mono.clone())
                                        .color(color)
                                        .line_height(Some(LOG_ROW));
                                    ui.add(Label::new(reply).wrap());
                                });
                        }
                    }
                });
        });
}

/// The command field and the Query and Send buttons. Enter sends a query if
/// the text ends in "?", else a command, and the field keeps the keyboard.
/// While the scope is not connected, neither the buttons nor Enter send.
fn input_row(inst: &mut ScopeInstrument, ui: &mut Ui, row: Rect) {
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

    let id = controls::id("scope.drawer.input");
    // A window too narrow for the field leaves it out; the buttons stay.
    if field.width() >= FIELD_MIN_WIDTH {
        command_field(inst, ui, field, id);
    }

    // Nothing goes out while the scope is not connected; the log stays to be read.
    let connected = inst.connection.is_connected();
    let off = (!connected).then_some(NOT_CONNECTED);
    slot(ui, query, "drawer.query", connected, |ui| {
        let button = controls::small_button(ui, "scope.drawer.query", "Query", QUERY_WIDTH);
        hold_keyboard_while_pressed(ui, &button, id);
        if button.clicked() {
            inst.send_query();
            keep_keyboard(ui, id);
        }
        controls::tip(ui, &[controls::id("scope.drawer.query")], off);
    });
    slot(ui, send, "drawer.send", connected, |ui| {
        let button = controls::small_button(ui, "scope.drawer.send", "Send", SEND_WIDTH);
        hold_keyboard_while_pressed(ui, &button, id);
        if button.clicked() {
            inst.send_command();
            keep_keyboard(ui, id);
        }
        controls::tip(ui, &[controls::id("scope.drawer.send")], off);
    });
}

/// The command field `id` in `field`: Enter sends, Up and Down step through
/// the history. It asks for the keyboard in the drawer's first frame.
fn command_field(inst: &mut ScopeInstrument, ui: &mut Ui, field: Rect, id: egui::Id) {
    if !inst.ui.drawer_was_open {
        keep_keyboard(ui, id);
    }
    let mut child = ui.new_child(UiBuilder::new().id_salt("drawer.input").max_rect(field));
    let response = child.add_sized(
        field.size(),
        TextEdit::singleline(&mut inst.console_input)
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
            inst.console_history_up();
        }
        if down {
            inst.console_history_down();
        }
        if up || down {
            // The field itself moved the caret to the start or the end.
            let end = inst.console_input.chars().count();
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
            state.store(ui.ctx(), id);
        }
    }
    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    if enter && inst.connection.is_connected() {
        if inst.console_input.trim().ends_with('?') {
            inst.send_query();
        } else {
            inst.send_command();
        }
        keep_keyboard(ui, id);
    }
}

/// While `button` is pressed, the field `id` keeps the keyboard if it had it
/// in the frame before: the press takes the focus away from the field, and
/// on release the lock of `keep_keyboard` only takes if the field still had
/// the focus in the frame before.
fn hold_keyboard_while_pressed(ui: &Ui, button: &egui::Response, id: egui::Id) {
    if button.is_pointer_button_down_on() && ui.memory(|memory| memory.had_focus_last_frame(id)) {
        keep_keyboard(ui, id);
    }
}

/// Give the keyboard to the field `id` and keep the arrow keys in it.
/// egui creates the focus without a key filter, and the field only sets its
/// own in the next frame; without the lock an arrow key in between would move
/// the focus to another control. The lock takes only if the field had the
/// focus in the frame before: after Enter, and after a click on Query or Send
/// started while the field had the focus (`hold_keyboard_while_pressed`). In
/// the drawer's first frame the field sets it one frame later.
fn keep_keyboard(ui: &Ui, id: egui::Id) {
    let filter = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| {
        memory.request_focus(id);
        memory.set_focus_lock_filter(id, filter);
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::scope::instrument::ConsoleEntry;
    use crate::ui::console::testing::{Bench, Driver, SCALES, assert_laid_out};

    #[test]
    fn the_console_lists_the_oldest_entry_first() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
        let inst = bench.scope_inst_mut();
        let shown = lines(inst);
        assert_eq!(shown.len(), 4);
        assert_eq!(
            (
                shown[0].command.as_str(),
                shown[0].reply.as_deref(),
                shown[0].failed
            ),
            (":TRIGger:EDGE:LEVel?", Some("1.650000E+0"), false)
        );
        assert_eq!(shown[3].command, "*IDN?");

        inst.console_history.push_back(ConsoleEntry {
            timestamp: "12:00:00".to_string(),
            command: ":BAD".to_string(),
            response: None,
            error: Some("timed out".to_string()),
        });
        let last = lines(inst).pop().unwrap();
        assert_eq!(
            (last.command.as_str(), last.reply.as_deref(), last.failed),
            (":BAD", Some("timed out"), true)
        );
    }

    #[test]
    fn the_console_sends_commands_and_keeps_the_keyboard() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        assert!(!bench.shown("scope.region.drawer"));
        bench.click("scope.scpi");
        bench.frames(2);
        assert_eq!(bench.rect("scope.region.drawer").height(), 190.0);
        // The field has the focus as soon as the drawer is open.
        assert!(bench.ctx().wants_keyboard_input());

        bench.type_into("scope.drawer.input", "*IDN?");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::QueryScpi("*IDN?".to_string())]
        );
        assert!(bench.scope_inst().console_input.is_empty());
        bench.type_into("scope.drawer.input", ":RUN");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SendScpi(":RUN".to_string())]
        );

        // The field kept the focus: a key is text for it, not a shortcut of the page.
        bench.frame();
        assert!(bench.ctx().wants_keyboard_input());
        bench.key(Key::S);
        assert!(bench.sent().is_empty());
        // Up brings back the last command; the buttons send whatever the field holds.
        bench.key(Key::ArrowUp);
        assert_eq!(bench.scope_inst().console_input, ":RUN");
        bench.click("scope.drawer.query");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::QueryScpi(":RUN".to_string())]
        );

        bench.click("scope.drawer.close");
        bench.frame();
        assert!(!bench.scope_inst().ui.drawer_open && !bench.shown("scope.region.drawer"));
    }

    #[test]
    fn the_console_sends_nothing_while_the_scope_is_not_connected() {
        for state in [DemoState::ScopeOff, DemoState::ScopeFailed] {
            let mut bench = Bench::scope([1440.0, 900.0], &[state, DemoState::Drawer]);
            // The log stays to be read.
            assert_eq!(lines(bench.scope_inst()).len(), 4);
            type_text(&mut bench, "*IDN?");
            bench.key(Key::Enter);
            bench.click("scope.drawer.query");
            bench.click("scope.drawer.send");
            assert_eq!(bench.sent(), Vec::<RigolCommand>::new(), "{state:?}");
            assert_eq!(bench.scope_inst().console_input, "*IDN?");
            for button in ["scope.drawer.query", "scope.drawer.send"] {
                let over = bench.rect(button).center();
                let said = bench.hover_texts(over);
                assert!(said.iter().any(|text| text == NOT_CONNECTED), "{said:?}");
            }
        }
    }

    #[test]
    fn the_drawer_fits_and_cuts_no_text_in_the_smallest_window() {
        let names = [
            "scope.drawer.clear",
            "scope.drawer.close",
            "scope.drawer.input",
            "scope.drawer.query",
            "scope.drawer.send",
        ];
        let states = [DemoState::Wide, DemoState::Drawer];
        for scale in SCALES {
            let mut bench = Bench::scope_at([1200.0, 740.0], &states, scale);
            let region = bench.rect("scope.region.drawer");
            assert_laid_out(&bench, region, &names);
            assert_eq!(bench.clipped(), Vec::<String>::new(), "{scale}");
        }
        let mut bench = Bench::scope([1200.0, 740.0], &states);
        // The plot keeps 290 px above the open drawer.
        assert_eq!(bench.rect("scope.region.plot").height(), 290.0);
        bench.click("scope.drawer.clear");
        assert!(bench.scope_inst().console_history.is_empty());
    }

    /// Whether the command field has the keyboard focus.
    fn field_focused(bench: &Bench) -> bool {
        let field = controls::id("scope.drawer.input");
        bench.ctx().memory(|memory| memory.has_focus(field))
    }

    /// Click the field and type `text`, without Enter.
    fn type_text(bench: &mut Bench, text: &str) {
        bench.click("scope.drawer.input");
        bench.step(vec![Event::Text(text.to_string())], 1.0 / 60.0);
    }

    #[test]
    fn the_field_keeps_the_keyboard_after_query_and_send() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
        type_text(&mut bench, "*IDN?");
        bench.click("scope.drawer.query");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::QueryScpi("*IDN?".to_string())]
        );
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));
        bench.key(Key::S);
        assert!(bench.sent().is_empty());

        type_text(&mut bench, ":RUN");
        bench.click("scope.drawer.send");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SendScpi(":RUN".to_string())]
        );
        assert!(bench.ctx().wants_keyboard_input() && field_focused(&bench));
        bench.key(Key::S);
        assert!(bench.sent().is_empty());
    }

    #[test]
    fn an_arrow_key_just_after_enter_stays_in_the_field() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
        bench.type_into("scope.drawer.input", ":RUN");
        // No history step to go back to: the key may only not move the focus.
        bench.key(Key::ArrowDown);
        bench.frame();
        assert!(field_focused(&bench));
        bench.key(Key::Enter);
        assert!(
            bench
                .sent()
                .iter()
                .all(|command| matches!(command, RigolCommand::SendScpi(_)))
        );
    }

    #[test]
    fn a_recalled_command_has_the_caret_at_its_end() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
        bench.type_into("scope.drawer.input", ":CHAN1:DISP");
        bench.key(Key::ArrowUp);
        bench.step(vec![Event::Text(" ON".to_string())], 1.0 / 60.0);
        assert_eq!(bench.scope_inst().console_input, ":CHAN1:DISP ON");
    }

    #[test]
    fn a_page_too_narrow_for_the_field_leaves_it_out() {
        for width in (400..=460).step_by(4) {
            let mut bench = Bench::scope([width as f32, 740.0], &[DemoState::Drawer]);
            bench.frame();
            assert!(bench.shown("scope.region.drawer"), "{width}");
            let region = bench.rect("scope.region.drawer");
            let mut names = vec!["scope.drawer.query", "scope.drawer.send"];
            if bench.shown("scope.drawer.input") {
                names.push("scope.drawer.input");
            }
            assert_laid_out(&bench, region, &names);
        }
        let bench = Bench::scope([1200.0, 740.0], &[DemoState::Drawer]);
        assert!(bench.shown("scope.drawer.input"));
    }

    #[test]
    fn an_arrow_key_just_after_a_click_on_query_or_send_stays_in_the_field() {
        for (button, text) in [
            ("scope.drawer.send", ":RUN"),
            ("scope.drawer.query", ":RUN?"),
        ] {
            let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
            type_text(&mut bench, text);
            bench.click(button);
            bench.sent();
            bench.key(Key::ArrowDown);
            assert!(field_focused(&bench), "{button}");
            // The field is empty: Enter sends nothing, and no control took the key.
            bench.key(Key::Enter);
            assert_eq!(bench.sent(), Vec::<RigolCommand>::new(), "{button}");
        }
    }
}
