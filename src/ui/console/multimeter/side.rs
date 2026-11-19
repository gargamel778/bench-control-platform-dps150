//! The side column of the multimeter page: the connection with its fields and Connect /
//! Disconnect, what the multimeter says of itself, and the note that the page only reads.

use eframe::egui::{
    self, Align, DragValue, Rangef, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::connect_click;
use super::instrument::MultimeterInstrument;
use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::rigol_dm858::model::{Identity, TIMEOUT_MS_MAX, TIMEOUT_MS_MIN};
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
const HINT_ROW: f32 = 24.0;
/// A row of a label and a value.
const KV_ROW: f32 = 24.0;
/// A line of the note.
const NOTE_LINE: f32 = 16.0;

const NO_DATA: &str = "--";
const HINT: &str = "Polled twice a second.";
/// The note, a line each: the page reads only, a connection locks the multimeter's keys, Local
/// at the multimeter or Disconnect frees them, and the page follows what is set at its panel.
const NOTE: [&str; 5] = [
    "The page only reads the multimeter.",
    "Its keys are locked while the app is",
    "connected. Local at the multimeter or",
    "Disconnect frees them, and the page",
    "follows the function and range set there.",
];

const CHIP: &str = "multimeter.connection.chip";
const HOST: &str = "multimeter.connection.host";
const ERROR: &str = "multimeter.connection.error";
const CONNECT: &str = "multimeter.connect";
const MODEL: &str = "multimeter.device.model";
const SERIAL: &str = "multimeter.device.serial";
const FIRMWARE: &str = "multimeter.device.firmware";
const NOTE_NAME: &str = "multimeter.note";

/// The column in `ui.max_rect()`: Connection, Device and Read only, one below the other.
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
    note_section(ui, &mut rows);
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

/// The note that the page only reads, a line each of `NOTE`.
fn note_section(ui: &mut Ui, rows: &mut Rows) {
    section_header(ui, rows.next(HEADER_ROW), "Read only", None);
    let note = rows.next(NOTE_LINE * NOTE.len() as f32);
    ui.interact(note, controls::id(NOTE_NAME), Sense::hover());
    for (index, line) in NOTE.iter().enumerate() {
        let top = note.top() + index as f32 * NOTE_LINE;
        let rect = Rect::from_x_y_ranges(note.x_range(), Rangef::new(top, top + NOTE_LINE));
        hint(ui, rect, line);
    }
    rows.next(SECTION_END);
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
    use crate::devices::rigol_dm858::runtime::Event;
    use crate::ui::console::testing::{
        Bench, Driver, SIZES, assert_region_fits, multimeter_benches,
    };

    const SIDE: &str = "multimeter.region.side";

    /// The named controls of the column; the error's line while the connection failed.
    fn column_controls(bench: &Bench) -> Vec<&'static str> {
        let mut names = vec![CHIP, HOST, CONNECT, MODEL, SERIAL, FIRMWARE, NOTE_NAME];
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
        for states in state_sets {
            for (label, mut bench) in multimeter_benches(states) {
                let what = format!("{label} {states:?}");
                let names = column_controls(&bench);
                assert_region_fits(&mut bench, SIDE, &names, &what);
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
