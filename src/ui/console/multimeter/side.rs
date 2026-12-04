//! The side column of the multimeter page: the connection with its fields, Connect /
//! Disconnect and Remote, what the multimeter says of itself, and the block `Control` with Unlock and what
//! the lock means.

use eframe::egui::{
    self, Align, DragValue, Rangef, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::instrument::{Control, MultimeterInstrument};
use super::{connect_click, remote_click};
use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::rigol_dm858::model::{Identity, TIMEOUT_MS_MAX, TIMEOUT_MS_MIN};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, UI, palette};
use crate::ui::console::widgets::{
    self, Chip, ChipKind, Rows, error_cause, kv_row, paint_from, section_header, slot,
};

/// Space left and right inside the column.
const PAD_X: f32 = 12.0;
/// The header row of a section: section label left, a chip right.
const HEADER_ROW: f32 = 32.0;
/// Below the last row of a section.
const SECTION_END: f32 = 8.0;
/// A row of the connection fields, and between their two rows.
const FIELD_ROW: f32 = 26.0;
const FIELD_GAP: f32 = 6.0;
/// The label slots of the connection fields: "Host" and "Port", and "Timeout".
const SHORT_LABEL: f32 = 40.0;
const LONG_LABEL: f32 = 54.0;
const PORT_WIDTH: f32 = 60.0;
/// Between the port field and the label "Timeout".
const TIMEOUT_GAP: f32 = 10.0;
/// Between the connection fields and Connect / Disconnect.
const BUTTON_GAP: f32 = 6.0;
/// The height of `controls::button`.
const BUTTON_HEIGHT: f32 = 26.0;
const CONNECT_WIDTH: f32 = 96.0;
/// Remote, right of Connect / Disconnect.
const REMOTE_WIDTH: f32 = 76.0;
const REMOTE_GAP: f32 = 8.0;
const HINT_ROW: f32 = 24.0;
/// A row of a label and a value.
const KV_ROW: f32 = 24.0;
/// A line of the note.
const NOTE_LINE: f32 = 16.0;

const NO_DATA: &str = "--";
const HINT: &str = "Polled twice a second.";
/// The lines of the block `Control` while control is locked, a line each: the page only reads
/// until it is unlocked, a connection locks the multimeter's keys, Local at the multimeter or
/// Disconnect frees them, and the page follows what is set at its panel.
const LOCKED_NOTE: [&str; 5] = [
    "The page only reads the multimeter until",
    "control is unlocked. Its keys are locked",
    "while the app is connected; Local at the",
    "multimeter or Disconnect frees them, and",
    "the page follows what is set there.",
];
/// The lines of the block while control is unlocked or free: what the page sets, that after
/// Local both the panel and the page set the multimeter, and that Remote locks its keys again.
const UNLOCKED_NOTE: [&str; 5] = [
    "This page sets the function, the range",
    "and the rate. Local at the multimeter",
    "frees its keys; then its panel and this",
    "page both set it. Remote locks the keys",
    "again.",
];
/// The lines the block has room for, in every state.
const NOTE_LINES: usize = 5;
/// The width of Unlock.
const UNLOCK_WIDTH: f32 = 92.0;
/// The hover texts of Unlock: locked, armed and unlocked.
const UNLOCK_TIP: &str = "Click twice to let the app set the multimeter: its function, range and \
                          rate, and the lines of the console.\nNobody has confirmed yet that the \
                          app sets this multimeter right: check each setting on its display.";
const UNLOCK_ARMED_TIP: &str = "Click again within 3 s to unlock control.\nNobody has confirmed \
                                yet that the app sets this multimeter right: check each setting \
                                on its display.";
const UNLOCKED_TIP: &str = "Control is unlocked: check each setting on the multimeter's display.";
/// The hover text of Remote while it is enabled.
const REMOTE_TIP: &str = "Closes the connection and opens it again: the multimeter's keys are \
                          locked again after Local. Its display shows \"unlocked\" for a moment. \
                          Statistics and trend stay.";

const CHIP: &str = "multimeter.connection.chip";
const HOST: &str = "multimeter.connection.host";
const ERROR: &str = "multimeter.connection.error";
const CONNECT: &str = "multimeter.connect";
const REMOTE: &str = "multimeter.remote";
const MODEL: &str = "multimeter.device.model";
const SERIAL: &str = "multimeter.device.serial";
const FIRMWARE: &str = "multimeter.device.firmware";
const NOTE_NAME: &str = "multimeter.note";
const UNLOCK: &str = "multimeter.unlock";

/// The column in `ui.max_rect()`: Connection, Device and Control, one below the other.
pub(crate) fn show(inst: &mut MultimeterInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let mut rows = Rows {
        x: area.left() + PAD_X..=area.right() - PAD_X,
        y: area.top(),
    };
    connection_section(inst, shell, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    device_section(inst, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    control_section(inst, shell, ui, &mut rows);
}

/// The chip of the connection's state.
fn connection_chip(connection: &ConnectionState) -> Chip {
    let (text, kind) = match connection {
        ConnectionState::Connected => ("Connected", ChipKind::Ok),
        ConnectionState::Connecting => ("Connecting", ChipKind::Warn),
        ConnectionState::Error(_) => ("Error", ChipKind::Bad),
        ConnectionState::Disconnected => ("Not connected", ChipKind::Neutral),
    };
    Chip {
        text: text.to_string(),
        kind,
    }
}

fn connection_section(
    inst: &mut MultimeterInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    rows: &mut Rows,
) {
    let p = palette();
    let chip = connection_chip(&inst.connection);
    section_header(ui, rows.next(HEADER_ROW), "Connection", Some((CHIP, &chip)));
    let fields = rows.next(FIELD_ROW + FIELD_GAP + FIELD_ROW);
    connection_fields(inst, shell, ui, fields);

    rows.next(BUTTON_GAP);
    let row = rows.next(BUTTON_HEIGHT);
    let button = Rect::from_min_size(row.min, vec2(CONNECT_WIDTH, BUTTON_HEIGHT));
    let connected = inst.connection == ConnectionState::Connected;
    let connecting = inst.connection == ConnectionState::Connecting;
    let label = if connected {
        "Disconnect"
    } else if connecting {
        "Connecting..."
    } else {
        "Connect"
    };
    let now = ui.input(|input| input.time);
    slot(ui, button, "multimeter.side.connect", !connecting, |ui| {
        let clicked = controls::button(ui, CONNECT, label, CONNECT_WIDTH, Look::Plain).clicked();
        if clicked && !connecting {
            connect_click(inst, shell, now);
        }
    });
    tip(
        ui,
        &[controls::id(CONNECT)],
        connecting.then_some("Connecting..."),
    );
    let remote = Rect::from_min_size(
        pos2(button.right() + REMOTE_GAP, row.top()),
        vec2(REMOTE_WIDTH, BUTTON_HEIGHT),
    );
    slot(ui, remote, "multimeter.side.remote", connected, |ui| {
        let clicked = controls::button(ui, REMOTE, "Remote", REMOTE_WIDTH, Look::Plain).clicked();
        if clicked && connected {
            remote_click(inst, now);
        }
    });
    let text = if connected {
        REMOTE_TIP
    } else {
        widgets::NOT_CONNECTED
    };
    tip(ui, &[controls::id(REMOTE)], Some(text));

    // The hint, or in its place the error of the last connect: its cause first, cut at its end,
    // and the whole text on hover.
    let line = rows.next(HINT_ROW);
    match &inst.connection {
        ConnectionState::Error(error) => {
            let font = theme::font(UI, 11.0);
            let cause = error_cause(error);
            paint_from(
                ui,
                line,
                controls::cut(ui, cause, font, p.bad, line.width()),
            );
            let id = controls::id(ERROR);
            ui.interact(line, id, Sense::hover());
            tip(ui, &[id], Some(error));
        }
        _ => hint(ui, line, HINT),
    }
    rows.next(SECTION_END);
}

/// Host as a text field, port (1 to 65535) and reply deadline (`TIMEOUT_MS_MIN` to
/// `TIMEOUT_MS_MAX` ms) as number fields in `area`: Host in its top row, Port and Timeout in its
/// bottom row. The host field has the id `controls::id("multimeter.connection.host")`. A change
/// is a changed setting.
fn connection_fields(
    inst: &mut MultimeterInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    area: Rect,
) {
    let top = area.top();
    let bottom = area.bottom() - FIELD_ROW;
    // A label of `label_width` and a field of `width` side by side, from `x` on in the row at
    // `y`. Returns the right edge of the field.
    let mut changed = false;
    let mut field = |ui: &mut Ui,
                     (x, y): (f32, f32),
                     (label, label_width, width): (&str, f32, f32),
                     add: &mut dyn FnMut(&mut Ui) -> egui::Response| {
        let label_rect = Rect::from_min_size(pos2(x, y), vec2(label_width, FIELD_ROW));
        let font = theme::font(UI, 12.0);
        let galley = controls::fitted(ui, label, font, palette().text3, label_width);
        paint_from(ui, label_rect, galley);
        let rect = Rect::from_min_size(pos2(label_rect.right(), y), vec2(width, FIELD_ROW));
        let salt = ("multimeter.connection", label);
        let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect));
        changed |= add(&mut child).changed();
        rect.right()
    };
    let host = controls::id(HOST);
    field(
        ui,
        (area.left(), top),
        ("Host", SHORT_LABEL, area.width() - SHORT_LABEL),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                TextEdit::singleline(&mut inst.settings.host)
                    .id(host)
                    .vertical_align(Align::Center),
            )
        },
    );
    let port_end = field(
        ui,
        (area.left(), bottom),
        ("Port", SHORT_LABEL, PORT_WIDTH),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                DragValue::new(&mut inst.settings.port).range(1..=65535),
            )
        },
    );
    let timeout_x = port_end + TIMEOUT_GAP;
    let timeout_width = area.right() - timeout_x - LONG_LABEL;
    field(
        ui,
        (timeout_x, bottom),
        ("Timeout", LONG_LABEL, timeout_width),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                DragValue::new(&mut inst.settings.timeout_ms)
                    .speed(10)
                    .range(TIMEOUT_MS_MIN..=TIMEOUT_MS_MAX)
                    .suffix(" ms"),
            )
        },
    );
    if changed {
        shell.mark_settings_changed();
    }
}

/// Model, serial number and firmware as the multimeter says them; `--` before it did.
fn device_section(inst: &MultimeterInstrument, ui: &mut Ui, rows: &mut Rows) {
    let p = palette();
    section_header(ui, rows.next(HEADER_ROW), "Device", None);
    let identity = inst.identity.as_ref();
    let text = |pick: fn(&Identity) -> &str| identity.map_or(NO_DATA, pick);
    for (name, label, value) in [
        (MODEL, "Model", text(|i| &i.model)),
        (SERIAL, "Serial", text(|i| &i.serial)),
        (FIRMWARE, "Firmware", text(|i| &i.firmware)),
    ] {
        let row = rows.next(KV_ROW);
        kv_row(ui, row, label, value, theme::font(MONO, 12.0), p.text);
        ui.interact(row, controls::id(name), Sense::hover());
    }
    rows.next(SECTION_END);
}

/// The block `Control`: its header with Unlock at the right, absent while control is free, and
/// under it the lines of what the lock means, `LOCKED_NOTE` while locked, else `UNLOCKED_NOTE`, in
/// room for `NOTE_LINES` lines in every state, so that nothing moves on unlock.
fn control_section(
    inst: &mut MultimeterInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    rows: &mut Rows,
) {
    let header = rows.next(HEADER_ROW);
    section_header(ui, header, "Control", None);
    if inst.control != Control::Free {
        let top = header.center().y - BUTTON_HEIGHT / 2.0;
        let button = Rect::from_min_size(
            pos2(header.right() - UNLOCK_WIDTH, top),
            vec2(UNLOCK_WIDTH, BUTTON_HEIGHT),
        );
        unlock_button(inst, shell, ui, button);
    }
    let lines: &[&str] = match inst.control {
        Control::Locked => &LOCKED_NOTE,
        Control::Free | Control::Unlocked => &UNLOCKED_NOTE,
    };
    let note = rows.next(NOTE_LINE * NOTE_LINES as f32);
    ui.interact(note, controls::id(NOTE_NAME), Sense::hover());
    for (index, line) in lines.iter().enumerate() {
        let top = note.top() + index as f32 * NOTE_LINE;
        let rect = Rect::from_x_y_ranges(note.x_range(), Rangef::new(top, top + NOTE_LINE));
        hint(ui, rect, line);
    }
    rows.next(SECTION_END);
}

/// Unlock in `rect`, `multimeter.unlock`, enabled while the multimeter is connected and control
/// is locked: a first click arms it ("Click again"), a second one 0.5 to 3 s later
/// (`arming::arm_click`) unlocks; after that it reads "Unlocked", disabled. A lost connection
/// drops the arming. Its hover text says what it allows and to check each setting.
fn unlock_button(inst: &mut MultimeterInstrument, shell: &mut Shell<'_>, ui: &mut Ui, rect: Rect) {
    let now = ui.input(|input| input.time);
    let locked = inst.control == Control::Locked;
    let connected = inst.connection == ConnectionState::Connected;
    let enabled = locked && connected;
    let state = &mut inst.ui;
    state.unlock_armed = arming::still_armed(state.unlock_armed, now).filter(|_| enabled);
    if let Some(at) = state.unlock_armed {
        ui.ctx()
            .request_repaint_after(arming::repaint_after_end(at, now));
    }
    let (label, look) = match (locked, state.unlock_armed) {
        (false, _) => ("Unlocked", Look::Plain),
        (true, Some(_)) => ("Click again", Look::Armed),
        (true, None) => ("Unlock", Look::Plain),
    };
    slot(ui, rect, "multimeter.side.unlock", enabled, |ui| {
        let clicked = controls::button(ui, UNLOCK, label, UNLOCK_WIDTH, look).clicked();
        if !clicked || !enabled {
            return;
        }
        let (armed, act) = arming::arm_click(inst.ui.unlock_armed, now);
        inst.ui.unlock_armed = armed;
        if act {
            inst.unlock(shell);
        }
    });
    let text = match (locked, connected, inst.ui.unlock_armed) {
        (false, _, _) => UNLOCKED_TIP,
        (true, false, _) => widgets::NOT_CONNECTED,
        (true, true, Some(_)) => UNLOCK_ARMED_TIP,
        (true, true, None) => UNLOCK_TIP,
    };
    tip(ui, &[controls::id(UNLOCK)], Some(text));
}

/// A hint of the column in `rect`: `UI` 11 in `text3`.
fn hint(ui: &Ui, rect: Rect, text: &str) {
    let font = theme::font(UI, 11.0);
    let galley = controls::fitted(ui, text, font, palette().text3, rect.width());
    paint_from(ui, rect, galley);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::logging::LogLevel;
    use crate::devices::rigol_dm858::demo;
    use crate::devices::rigol_dm858::runtime::{Command, Event};
    use crate::ui::console::testing::{
        Bench, Driver, SIZES, assert_region_fits, multimeter_benches,
    };

    const SIDE: &str = "multimeter.region.side";

    /// The named controls of the column; the error's line while the connection failed.
    fn column_controls(bench: &Bench) -> Vec<&'static str> {
        let mut names = vec![
            CHIP, HOST, CONNECT, REMOTE, MODEL, SERIAL, FIRMWARE, NOTE_NAME,
        ];
        if bench.multimeter_inst().control != Control::Free {
            names.push(UNLOCK);
        }
        if matches!(
            bench.multimeter_inst().connection,
            ConnectionState::Error(_)
        ) {
            names.push(ERROR);
        }
        names
    }

    #[test]
    fn the_side_column_fits_at_every_size_and_scale() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 9] = [
            &[],
            &[MultimeterOff],
            &[MultimeterOverload],
            &[MultimeterAc],
            &[MultimeterOhm],
            &[MultimeterRaw],
            &[MultimeterWaiting],
            &[MultimeterWide],
            &[MultimeterWide, MultimeterOff],
        ];
        // Each free, as the DM858 starts, and locked, with Unlock.
        for states in state_sets {
            for lock in [&[][..], &[MultimeterLocked][..]] {
                let states = [states, lock].concat();
                for (label, mut bench) in multimeter_benches(&states) {
                    let what = format!("{label} {states:?}");
                    let names = column_controls(&bench);
                    assert_eq!(names.contains(&UNLOCK), !lock.is_empty(), "{what}");
                    assert_region_fits(&mut bench, SIDE, &names, &what);
                }
            }
        }
        for size in SIZES {
            let mut bench = Bench::multimeter_mixed(size);
            let what = format!("DM858 mixed at {}x{}", size[0], size[1]);
            let names = column_controls(&bench);
            assert!(names.contains(&ERROR), "{what}");
            assert_region_fits(&mut bench, SIDE, &names, &what);
        }
    }

    #[test]
    fn the_connection_chip_and_the_button_follow_the_connection() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        for (state, chip, button) in [
            (ConnectionState::Connected, "Connected", "Disconnect"),
            (ConnectionState::Connecting, "Connecting", "Connecting..."),
            (ConnectionState::Error("x".into()), "Error", "Connect"),
            (ConnectionState::Disconnected, "Not connected", "Connect"),
        ] {
            let what = format!("{state:?}");
            let event = Event::ConnectionStateChanged(state);
            bench.multimeter_events.send(event).unwrap();
            bench.frame();
            let texts = bench.texts_in(bench.rect(SIDE));
            for text in [chip, button] {
                assert!(
                    texts.iter().any(|t| t == text),
                    "{what}: {text} in {texts:?}"
                );
            }
        }
        let hint = bench.texts_in(bench.rect(SIDE));
        assert!(hint.iter().any(|t| t == HINT), "{hint:?}");
    }

    #[test]
    fn the_device_rows_show_the_identity() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let connected = Event::ConnectionStateChanged(ConnectionState::Connected);
        bench.multimeter_events.send(connected).unwrap();
        bench.frame();
        let texts = bench.texts_in(bench.rect(SIDE));
        let dashes = texts.iter().filter(|text| *text == NO_DATA).count();
        assert_eq!(dashes, 3, "{texts:?}");

        let logged = bench.app.logs.entries().len();
        let event = Event::Identity(demo::identity());
        bench.multimeter_events.send(event).unwrap();
        bench.frame();
        let texts = bench.texts_in(bench.rect(SIDE));
        for text in ["DM858", "DM8A000000000", "00.01.00.00.22"] {
            assert!(texts.iter().any(|t| t == text), "{text} in {texts:?}");
        }
        let entries = bench.app.logs.entries().iter().skip(logged);
        let lines: Vec<(LogLevel, &str)> = entries
            .map(|entry| (entry.level, entry.message.as_str()))
            .collect();
        let line = "DM858, serial DM8A000000000, firmware 00.01.00.00.22";
        assert_eq!(lines, [(LogLevel::Info, line)]);
    }

    #[test]
    fn unlock_takes_two_clicks_and_needs_a_connection() {
        let locked = [DemoState::MultimeterLocked];
        let mut bench = Bench::multimeter([1440.0, 900.0], &locked);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        // Its hover text says what it allows.
        let at = bench.rect(UNLOCK).center();
        let added = bench.hover_texts(at);
        assert!(added.iter().any(|text| text == UNLOCK_TIP), "{added:?}");
        bench.click(UNLOCK);
        bench.frame();
        assert!(bench.multimeter_inst().ui.unlock_armed.is_some());
        assert!(
            bench
                .painted_texts()
                .iter()
                .any(|text| text == "Click again")
        );
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        bench.wait(1.0);
        bench.click(UNLOCK);
        assert_eq!(bench.multimeter_inst().control, Control::Unlocked);
        assert_eq!(bench.multimeter_inst().ui.unlock_armed, None);
        bench.frame();
        let texts = bench.texts_in(bench.rect(UNLOCK));
        assert_eq!(texts, ["Unlocked"]);
        // A click on it does nothing.
        let logged = bench.app.logs.entries().len();
        bench.wait(1.0);
        bench.click(UNLOCK);
        assert_eq!(bench.multimeter_inst().control, Control::Unlocked);
        assert_eq!(bench.multimeter_inst().ui.unlock_armed, None);
        assert_eq!(bench.app.logs.entries().len(), logged);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());

        // A second click 0.2 s after the first arms anew.
        let mut bench = Bench::multimeter([1440.0, 900.0], &locked);
        let at = bench.rect(UNLOCK).center();
        // The bench's pointer jumps onto Unlock in one `PointerMoved`: egui sees no velocity, so
        // `last_move_time` stays at minus infinity, the pointer counts as still and the hover
        // text's `tooltip_delay` as long over, and the hover text opens in that frame. A tooltip's
        // first frame is a sizing pass placed for a guessed 64 x 32, whose invisible area covers
        // Unlock here; the press in the next frame hits that `Order::Tooltip` area, not the
        // button. After one hover the tooltip knows its size and opens below Unlock. A real
        // pointer moves onto the button, and egui repaints right after the sizing pass.
        bench.hover_texts(at);
        bench.click(UNLOCK);
        let first = bench.multimeter_inst().ui.unlock_armed;
        assert!(first.is_some());
        bench.wait(0.15);
        bench.click(UNLOCK);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        let second = bench.multimeter_inst().ui.unlock_armed;
        assert!(second > first, "{first:?} {second:?}");

        // A lost connection drops the arming.
        let lost = Event::ConnectionStateChanged(ConnectionState::Error("x".into()));
        bench.multimeter_events.send(lost).unwrap();
        bench.frame();
        assert_eq!(bench.multimeter_inst().ui.unlock_armed, None);

        // Not connected: disabled, and it says why.
        let off = [DemoState::MultimeterOff, DemoState::MultimeterLocked];
        let mut bench = Bench::multimeter([1440.0, 900.0], &off);
        let at = bench.rect(UNLOCK).center();
        let added = bench.hover_texts(at);
        assert!(
            added.iter().any(|text| text == widgets::NOT_CONNECTED),
            "{added:?}"
        );
        for _ in 0..2 {
            bench.click(UNLOCK);
            bench.wait(1.0);
        }
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        assert_eq!(bench.multimeter_inst().ui.unlock_armed, None);
        assert_eq!(bench.texts_in(bench.rect(UNLOCK)), ["Unlock"]);
    }

    #[test]
    fn remote_sits_right_of_disconnect_and_works_while_locked() {
        // Its first click in a fresh bench, without a hover before it, counts.
        let mut bench = Bench::multimeter([1200.0, 740.0], &[DemoState::MultimeterLocked]);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        let (connect, remote) = (bench.rect(CONNECT), bench.rect(REMOTE));
        assert_eq!(remote.y_range(), connect.y_range());
        assert_eq!(remote.left(), connect.right() + 8.0);
        assert_eq!(remote.width(), 76.0);
        assert!(bench.rect(SIDE).contains_rect(remote), "{remote:?}");
        assert_eq!(bench.texts_in(remote), ["Remote"]);
        assert!(enabled(&bench), "locked and connected");
        bench.click(REMOTE);
        assert_eq!(bench.multimeter_sent(), [Command::Reconnect]);
        assert_eq!(bench.multimeter_inst().control, Control::Locked);
        let added = bench.hover_texts(bench.rect(REMOTE).center());
        assert!(added.iter().any(|text| text == REMOTE_TIP), "{added:?}");

        // Not connected or connecting: disabled, and it says why.
        let mut bench = Bench::multimeter([1200.0, 740.0], &[DemoState::MultimeterOff]);
        assert!(!enabled(&bench), "off");
        bench.click(REMOTE);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
        let added = bench.hover_texts(bench.rect(REMOTE).center());
        assert!(
            added.iter().any(|text| text == widgets::NOT_CONNECTED),
            "{added:?}"
        );
        let connecting = Event::ConnectionStateChanged(ConnectionState::Connecting);
        bench.multimeter_events.send(connecting).unwrap();
        bench.frame();
        assert!(!enabled(&bench), "connecting");
        bench.wait(1.0);
        bench.click(REMOTE);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    /// Whether Remote was enabled in the last frame.
    fn enabled(bench: &Bench) -> bool {
        let response = bench.ctx().read_response(controls::id(REMOTE));
        response.is_some_and(|response| response.enabled())
    }

    #[test]
    fn the_block_says_what_the_lock_means_and_nothing_moves() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterLocked]);
        let side = bench.texts_in(bench.rect(SIDE));
        assert!(side.iter().any(|text| text == "CONTROL"), "{side:?}");
        let note = bench.texts_in(bench.rect(NOTE_NAME));
        assert_eq!(note, LOCKED_NOTE);
        let names = column_controls(&bench);
        let before: Vec<Rect> = names.iter().map(|name| bench.rect(name)).collect();
        let page = page_rects(&bench);

        bench.with_multimeter(|multimeter, shell| multimeter.unlock(shell));
        bench.frame();
        let note = bench.texts_in(bench.rect(NOTE_NAME));
        assert_eq!(note, UNLOCKED_NOTE);
        assert_eq!(
            UNLOCKED_NOTE,
            [
                "This page sets the function, the range",
                "and the rate. Local at the multimeter",
                "frees its keys; then its panel and this",
                "page both set it. Remote locks the keys",
                "again.",
            ]
        );
        let after: Vec<Rect> = names.iter().map(|name| bench.rect(name)).collect();
        assert_eq!(after, before);
        assert_eq!(page_rects(&bench), page);

        // Free, as the DM858 starts: the header without Unlock, the same lines, nothing moved.
        let free = Bench::multimeter([1440.0, 900.0], &[]);
        assert_eq!(free.multimeter_inst().control, Control::Free);
        assert!(!free.shown(UNLOCK));
        assert_eq!(free.texts_in(free.rect(NOTE_NAME)), UNLOCKED_NOTE);
        let side = free.texts_in(free.rect(SIDE));
        assert!(side.iter().any(|text| text == "CONTROL"), "{side:?}");
        let names = column_controls(&free);
        assert!(!names.contains(&UNLOCK), "{names:?}");
        for name in names {
            assert_eq!(free.rect(name), bench.rect(name), "{name}");
        }
        assert_eq!(page_rects(&free), page);
    }

    /// The rects of the named controls of the page outside the side column. Of the band's chips
    /// only the row and the first chip's left edge: unlocked, each chip has a list and the
    /// expand mark that says so, and is wider.
    fn page_rects(bench: &Bench) -> Vec<Rect> {
        let mut rects: Vec<Rect> = [
            "multimeter.region.band",
            "multimeter.region.stats",
            "multimeter.region.trend",
            "multimeter.band.reading",
            "multimeter.stats.reset",
            "multimeter.trend.window",
            "multimeter.trend.plot",
        ]
        .iter()
        .map(|name| bench.rect(name))
        .collect();
        for chip in [
            "multimeter.band.function",
            "multimeter.band.range",
            "multimeter.band.rate",
        ] {
            let rect = bench.rect(chip);
            let left = if chip == "multimeter.band.function" {
                rect.left()
            } else {
                0.0
            };
            rects.push(Rect::from_x_y_ranges(left..=left, rect.y_range()));
        }
        rects
    }

    #[test]
    fn a_failed_connect_shows_the_cause_of_its_error_first_and_the_whole_text_on_hover() {
        let mut bench = Bench::multimeter_mixed([1200.0, 740.0]);
        // Before, the line showed the whole text and cut it before its cause.
        let shown = bench.texts_in(bench.rect(ERROR));
        assert_eq!(shown, ["Connection refused (os error 61)"]);
        let at = bench.rect(ERROR).center();
        let added = bench.hover_texts(at);
        assert!(
            added.iter().any(|text| text == demo::CONNECT_ERROR),
            "{added:?}"
        );
    }
}
