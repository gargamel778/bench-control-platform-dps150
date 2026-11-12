//! The SCPI drawer of the oscilloscope page.

use eframe::egui::{
    self, Align, Key, Label, Layout, Margin, Rect, RichText, ScrollArea, Stroke, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};
use egui_material_icons::icons::ICON_CLOSE;

use super::slot;
use crate::app::HomeControlApp;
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
const QUERY_WIDTH: f32 = 52.0;
const SEND_WIDTH: f32 = 48.0;
const CLEAR_WIDTH: f32 = 48.0;
/// Width of `icon_button`.
const ICON_SIZE: f32 = 26.0;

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
pub fn lines(app: &HomeControlApp) -> Vec<Line> {
    app.rigol_console_history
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
pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    let area = ui.max_rect();
    let stroke = Stroke::new(1.0, palette().line2);
    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let input = Rect::from_min_max(pos2(area.left(), area.bottom() - INPUT_ROW), area.max);
    ui.painter()
        .hline(header.x_range(), header.bottom() - 0.5, stroke);
    ui.painter()
        .hline(input.x_range(), input.top() + 0.5, stroke);

    header_row(app, ui, header);
    let body = Rect::from_min_max(
        pos2(area.left(), header.bottom()),
        pos2(area.right(), input.top()),
    );
    if body.height() > 0.0 {
        log(app, ui, body);
    }
    input_row(app, ui, input);
}

fn header_row(app: &mut HomeControlApp, ui: &mut Ui, header: Rect) {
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
            app.rigol_console_history.clear();
        }
    });
    slot(ui, close, "drawer.close", true, |ui| {
        if controls::icon_button(ui, "scope.drawer.close", ICON_CLOSE, false).clicked() {
            app.console.scope.drawer_open = false;
        }
    });
}

/// The entries in a scroll area that sticks to the newest one. The labels
/// are selectable.
fn log(app: &HomeControlApp, ui: &mut Ui, body: Rect) {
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
    let entries = lines(app);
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
fn input_row(app: &mut HomeControlApp, ui: &mut Ui, row: Rect) {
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
    if !app.console.scope.drawer_was_open {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    let mut child = ui.new_child(UiBuilder::new().id_salt("drawer.input").max_rect(field));
    let response = child.add_sized(
        field.size(),
        TextEdit::singleline(&mut app.rigol_console_input)
            .id(id)
            .font(theme::font(MONO, 12.0))
            .hint_text(RichText::new("SCPI command").color(palette().text3))
            .vertical_align(Align::Center),
    );
    if response.has_focus() {
        if ui.input(|input| input.key_pressed(Key::ArrowUp)) {
            app.console_history_up();
        }
        if ui.input(|input| input.key_pressed(Key::ArrowDown)) {
            app.console_history_down();
        }
    }
    if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
        if app.rigol_console_input.trim().ends_with('?') {
            app.send_rigol_query();
        } else {
            app.send_rigol_command();
        }
        response.request_focus();
    }

    slot(ui, query, "drawer.query", true, |ui| {
        if controls::small_button(ui, "scope.drawer.query", "Query", QUERY_WIDTH).clicked() {
            app.send_rigol_query();
        }
    });
    slot(ui, send, "drawer.send", true, |ui| {
        if controls::small_button(ui, "scope.drawer.send", "Send", SEND_WIDTH).clicked() {
            app.send_rigol_command();
        }
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui::Key;

    use super::*;
    use crate::app::ConsoleEntry;
    use crate::app::capture::DemoState;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::testing::{Bench, Driver, assert_laid_out};

    #[test]
    fn the_console_lists_the_oldest_entry_first() {
        let mut app = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]).app;
        let shown = lines(&app);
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

        app.rigol_console_history.push_back(ConsoleEntry {
            timestamp: "12:00:00".to_string(),
            command: ":BAD".to_string(),
            response: None,
            error: Some("timed out".to_string()),
        });
        let last = lines(&app).pop().unwrap();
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
        assert!(bench.app.rigol_console_input.is_empty());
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
        assert_eq!(bench.app.rigol_console_input, ":RUN");
        bench.click("scope.drawer.query");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::QueryScpi(":RUN".to_string())]
        );

        bench.click("scope.drawer.close");
        bench.frame();
        assert!(!bench.app.console.scope.drawer_open && !bench.shown("scope.region.drawer"));
    }

    #[test]
    fn the_drawer_fits_and_cuts_no_text_in_the_smallest_window() {
        let mut bench = Bench::scope([1200.0, 740.0], &[DemoState::Wide, DemoState::Drawer]);
        let region = bench.rect("scope.region.drawer");
        let names = [
            "scope.drawer.clear",
            "scope.drawer.close",
            "scope.drawer.input",
            "scope.drawer.query",
            "scope.drawer.send",
        ];
        assert_laid_out(&bench, region, &names);
        assert_eq!(bench.clipped(), Vec::<String>::new());
        // The plot keeps 290 px above the open drawer.
        assert_eq!(bench.rect("scope.region.plot").height(), 290.0);
        bench.click("scope.drawer.clear");
        assert!(bench.app.rigol_console_history.is_empty());
    }
}
