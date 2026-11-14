//! The right column of a supply page: Protection, Connection and Device.

use eframe::egui::{
    Align, Color32, DragValue, FontId, Galley, Layout, Rect, Sense, TextEdit, Ui, UiBuilder, pos2,
    vec2,
};
use std::sync::Arc;

use super::setpoint;
use super::{NOT_CONNECTED, connect_or_disconnect, header, paint_from};
use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyAction, SupplyField, SupplyKind};
use crate::devices::fnirsi::model::FnirsiSnapshot;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind, Dot, slot};

/// Space left and right inside a section.
const PAD_X: f32 = 12.0;
/// The header row of a section: section label left, chip right.
const HEADER_ROW: f32 = 32.0;
/// Below the last row of a section.
const SECTION_END: f32 = 8.0;
const PROTECTION_ROW: f32 = 30.0;
/// The slot of `OVP`, `OCP`, `OPP`.
const PROTECTION_LABEL: f32 = 40.0;
/// A row of a label and a value.
const KV_ROW: f32 = 24.0;
/// The slot of the label of a key-value row.
const KV_LABEL: f32 = 96.0;
/// Between the label slot and the value of a key-value row.
const KV_GAP: f32 = 12.0;
const FIELD_ROW: f32 = 30.0;
/// The slot of `Port`, `Path`, `Baud`, `Timeout`.
const FIELD_LABEL: f32 = 58.0;
const FIELD_HEIGHT: f32 = 26.0;
/// Width of the Baud and the Timeout field.
const NUMBER_FIELD: f32 = 80.0;
/// Between the Baud field and the `Slave` label.
const SLAVE_GAP: f32 = 12.0;
const SLAVE_LABEL: f32 = 40.0;
const SLAVE_FIELD: f32 = 56.0;
const BUTTON_ROW: f32 = 34.0;
const BUTTON_WIDTH: f32 = 92.0;
const BUTTON_GAP: f32 = 8.0;
const HINT_ROW: f32 = 18.0;
/// The bare switch of `controls::switch`.
const SWITCH_WIDTH: f32 = 28.0;

const NO_DATA: &str = "--";
const NO_PORTS: &str = "No ports found";
const SELECT_PORT: &str = "Select port";
const HINT: &str = "Disconnect hands control back to the front panel.";

/// The read-only rows of Protection, as label and value: OTP and LVP of the IPS3608.
pub fn protection_rows(app: &HomeControlApp, kind: SupplyKind) -> Vec<(&'static str, String)> {
    match kind {
        SupplyKind::Hanmatek => Vec::new(),
        SupplyKind::Fnirsi => {
            let snapshot = app.fnirsi_snapshot.as_ref();
            vec![
                (
                    "OTP",
                    or_dashes(snapshot.map(|s| format!("{:.0} \u{00B0}C", s.otp))),
                ),
                (
                    "LVP",
                    or_dashes(snapshot.map(|s| format!("{:.1} V", s.lvp))),
                ),
            ]
        }
    }
}

/// A row of the Device section.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    pub label: &'static str,
    pub value: String,
    /// The value is a text the supply reports (the IPS3608's model): it may be cut and shows in
    /// full on hover.
    pub cut: bool,
}

/// The rows of the Device section, in Classic's formats.
pub fn device_rows(app: &HomeControlApp, kind: SupplyKind) -> Vec<DeviceRow> {
    let row = |label, value, cut| DeviceRow { label, value, cut };
    match kind {
        SupplyKind::Hanmatek => {
            let snapshot = app.hanmatek_snapshot.as_ref();
            vec![
                row(
                    "Model",
                    or_dashes(snapshot.map(|s| s.model_id.to_string())),
                    false,
                ),
                row(
                    "Comm address",
                    or_dashes(snapshot.map(|s| s.communication_address.to_string())),
                    false,
                ),
            ]
        }
        SupplyKind::Fnirsi => {
            let snapshot = app.fnirsi_snapshot.as_ref();
            let reported = |label, value: fn(&FnirsiSnapshot) -> String| {
                row(label, or_dashes(snapshot.map(value)), true)
            };
            let row = |label, value: fn(&FnirsiSnapshot) -> String| {
                row(label, or_dashes(snapshot.map(value)), false)
            };
            vec![
                reported("Model", |s| s.model.clone()),
                row("Limits", |s| {
                    format!("{:.1} V / {:.2} A", s.max_voltage, s.max_current)
                }),
                row("Internal rail", |s| format!("{:.2} V", s.input_voltage)),
                row("Temperature", |s| format!("{:.1} \u{00B0}C", s.temperature)),
                row("Brightness", |s| s.brightness.to_string()),
                row("Volume", |s| s.volume.to_string()),
                row("Metering", |s| {
                    if s.metering_enabled { "ON" } else { "OFF" }.to_string()
                }),
            ]
        }
    }
}

fn or_dashes(value: Option<String>) -> String {
    value.unwrap_or_else(|| NO_DATA.to_string())
}

/// HM310T with data: `Some(reported)`, or `None` if the supply does not expose the buzzer.
pub fn buzzer(app: &HomeControlApp) -> Option<bool> {
    app.hanmatek_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.buzzer_enabled)
}

/// Hands out the rows of the column from the top.
struct Rows {
    x: std::ops::RangeInclusive<f32>,
    y: f32,
}

impl Rows {
    fn next(&mut self, height: f32) -> Rect {
        let rect = Rect::from_x_y_ranges(self.x.clone(), self.y..=self.y + height);
        self.y += height;
        rect
    }
}

/// The column in `ui.max_rect()`: Protection, Connection and Device, one below the other.
pub fn show(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind) {
    let area = ui.max_rect();
    let mut rows = Rows {
        x: area.left() + PAD_X..=area.right() - PAD_X,
        y: area.top(),
    };
    let separator = |ui: &Ui, y: f32| {
        let stroke = eframe::egui::Stroke::new(1.0, palette().line);
        ui.painter().hline(area.x_range(), y - 0.5, stroke);
    };
    protection(app, ui, kind, &mut rows);
    separator(ui, rows.y);
    connection(app, ui, kind, &mut rows);
    separator(ui, rows.y);
    device(app, ui, kind, &mut rows);
}

fn protection(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind, rows: &mut Rows) {
    let model = header::model(app, kind);
    let live = app.supply_live(kind);
    let chip = model.protection.as_ref();
    let name = "supply.side.protection";
    section_header(
        ui,
        rows.next(HEADER_ROW),
        "Protection",
        chip.map(|chip| (name, chip)),
    );
    if chip.is_some() {
        tip(ui, &[controls::id(name)], model.provisional);
    }
    for (field, label) in [
        (SupplyField::Ovp, "OVP"),
        (SupplyField::Ocp, "OCP"),
        (SupplyField::Opp, "OPP"),
    ] {
        let rect = rows.next(PROTECTION_ROW);
        // The label is painted here, in the font of "Sizes, Side"; the row gets an empty one.
        let label_rect = Rect::from_min_size(rect.min, vec2(PROTECTION_LABEL, rect.height()));
        protection_label(ui, label_rect, label, live);
        if field == SupplyField::Opp && model.provisional.is_some() {
            let label_id = controls::id("supply.side.opp");
            ui.interact(label_rect, label_id, Sense::hover());
            tip(ui, &[label_id], model.provisional);
        }
        setpoint::row(app, ui, kind, field, "", PROTECTION_LABEL, rect);
    }
    let color = value_color(live);
    for (label, value) in protection_rows(app, kind) {
        kv_row(ui, rows.next(KV_ROW), label, &value, mono(), color);
    }
    rows.next(SECTION_END);
}

/// `OVP`, `OCP`, `OPP` in their slot, faded like the row while the supply is not live.
fn protection_label(ui: &mut Ui, rect: Rect, label: &str, live: bool) {
    let p = palette();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.side.label", label))
            .max_rect(rect),
    );
    if !live {
        child.disable();
    }
    let font = theme::font(UI_SEMIBOLD, 11.0);
    let galley = controls::fitted(&child, label, font, p.text2, rect.width());
    paint_from(&child, rect, galley);
}

fn connection(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind, rows: &mut Rows) {
    let model = header::model(app, kind);
    let chip = Chip {
        text: model.state.to_string(),
        kind: match model.dot {
            Dot::Ok => ChipKind::Ok,
            Dot::Busy => ChipKind::Warn,
            Dot::Off => ChipKind::Neutral,
            Dot::Error => ChipKind::Bad,
        },
    };
    let name = "supply.side.connection";
    section_header(ui, rows.next(HEADER_ROW), "Connection", Some((name, &chip)));

    // Port: the ports of the last scan; with none, one row that does nothing.
    let field = field_slot(ui, rows.next(FIELD_ROW), "Port", FIELD_LABEL, None);
    let ports = match kind {
        SupplyKind::Hanmatek => app.hanmatek_ports.clone(),
        SupplyKind::Fnirsi => app.fnirsi_ports.clone(),
    };
    let saved = port_mut(app, kind).clone();
    let list = if ports.is_empty() {
        vec![NO_PORTS.to_string()]
    } else {
        ports.clone()
    };
    let selected = ports.iter().position(|port| *port == saved);
    let text = if saved.is_empty() {
        SELECT_PORT
    } else {
        &saved
    };
    let mut child = field_ui(ui, field, "supply.side.port");
    let picked = controls::dropdown(
        &mut child,
        "supply.port",
        text,
        field.width(),
        &list,
        selected,
    );
    if let Some(port) = picked.and_then(|index| ports.get(index)) {
        *port_mut(app, kind) = port.clone();
        app.mark_settings_dirty();
    }

    // Path: the same setting, typed.
    let field = field_slot(ui, rows.next(FIELD_ROW), "Path", FIELD_LABEL, None);
    ui.interact(field, controls::id("supply.path"), Sense::hover());
    let mut child = field_ui(ui, field, "supply.side.path");
    let edit = TextEdit::singleline(port_mut(app, kind))
        .id(controls::id("supply.path").with("edit"))
        .vertical_align(Align::Center);
    let mut changed = child.add_sized(field.size(), edit).changed();

    // Baud, Slave and Timeout with Classic's ranges.
    match kind {
        SupplyKind::Hanmatek => {
            let row = rows.next(FIELD_ROW);
            let baud = field_slot(ui, row, "Baud", FIELD_LABEL, Some(NUMBER_FIELD));
            let value = DragValue::new(&mut app.settings.hanmatek_baud).range(1_200..=115_200);
            changed |= number(ui, baud, "supply.baud", value);
            let rest = Rect::from_x_y_ranges(baud.right() + SLAVE_GAP..=row.right(), row.y_range());
            let slave = field_slot(ui, rest, "Slave", SLAVE_LABEL, Some(SLAVE_FIELD));
            let value = DragValue::new(&mut app.settings.hanmatek_slave).range(1..=247);
            changed |= number(ui, slave, "supply.slave", value);

            let field = field_slot(
                ui,
                rows.next(FIELD_ROW),
                "Timeout",
                FIELD_LABEL,
                Some(NUMBER_FIELD),
            );
            let value = DragValue::new(&mut app.settings.hanmatek_timeout_ms)
                .speed(10)
                .range(100..=5_000)
                .suffix(" ms");
            changed |= number(ui, field, "supply.timeout", value);
        }
        SupplyKind::Fnirsi => {
            let field = field_slot(
                ui,
                rows.next(FIELD_ROW),
                "Timeout",
                FIELD_LABEL,
                Some(NUMBER_FIELD),
            );
            let value = DragValue::new(&mut app.settings.fnirsi_timeout_ms)
                .speed(10)
                .range(200..=5_000)
                .suffix(" ms");
            changed |= number(ui, field, "supply.timeout", value);
        }
    }
    if changed {
        app.mark_settings_dirty();
    }

    // Scan ports and Connect / Disconnect.
    let row = rows.next(BUTTON_ROW);
    let button = |x: f32| {
        Rect::from_min_size(
            pos2(x, row.center().y - FIELD_HEIGHT / 2.0),
            vec2(BUTTON_WIDTH, FIELD_HEIGHT),
        )
    };
    let scan = button(row.left());
    let connect = button(scan.right() + BUTTON_GAP);
    slot(ui, scan, "supply.side.scan", true, |ui| {
        if controls::button(ui, "supply.scan", "Scan ports", BUTTON_WIDTH, Look::Plain).clicked() {
            app.supply_act(kind, SupplyAction::ScanPorts);
        }
    });
    slot(
        ui,
        connect,
        "supply.side.connect",
        model.connect_enabled,
        |ui| {
            let label = model.connect_label;
            let clicked =
                controls::button(ui, "supply.side.connect", label, BUTTON_WIDTH, Look::Plain)
                    .clicked();
            if clicked {
                connect_or_disconnect(app, kind);
            }
        },
    );

    if kind == SupplyKind::Fnirsi {
        let rect = rows.next(HINT_ROW);
        let p = palette();
        let galley = controls::fitted(ui, HINT, theme::font(UI, 11.0), p.text3, rect.width());
        paint_from(ui, rect, galley);
    }
    rows.next(SECTION_END);
}

fn port_mut(app: &mut HomeControlApp, kind: SupplyKind) -> &mut String {
    match kind {
        SupplyKind::Hanmatek => &mut app.settings.hanmatek_port,
        SupplyKind::Fnirsi => &mut app.settings.fnirsi_port,
    }
}

/// The label of a field in `label_width` at the left of `row`, and the rect of its field: `width`
/// wide, or to the right edge of `row`; `FIELD_HEIGHT` high, vertically centred.
fn field_slot(ui: &Ui, row: Rect, label: &str, label_width: f32, width: Option<f32>) -> Rect {
    let p = palette();
    let label_rect = Rect::from_min_size(row.min, vec2(label_width, row.height()));
    let galley = controls::fitted(ui, label, theme::font(UI, 12.0), p.text3, label_width);
    paint_from(ui, label_rect, galley);
    let left = label_rect.right();
    let right = width.map_or(row.right(), |width| left + width);
    Rect::from_x_y_ranges(
        left..=right,
        row.center().y - FIELD_HEIGHT / 2.0..=row.center().y + FIELD_HEIGHT / 2.0,
    )
}

/// A child `Ui` of `rect` for one field.
fn field_ui(ui: &mut Ui, rect: Rect, salt: &str) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .id_salt(salt)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    )
}

/// The number field `value` in `rect`, which is registered as `name`. Returns whether it changed.
fn number(ui: &mut Ui, rect: Rect, name: &str, value: DragValue<'_>) -> bool {
    ui.interact(rect, controls::id(name), Sense::hover());
    let mut child = field_ui(ui, rect, name);
    child.add_sized(rect.size(), value).changed()
}

fn device(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind, rows: &mut Rows) {
    let live = app.supply_live(kind);
    let color = value_color(live);
    section_header(ui, rows.next(HEADER_ROW), "Device", None);
    for row in device_rows(app, kind) {
        let rect = rows.next(KV_ROW);
        if row.cut {
            cut_row(ui, rect, &row, color);
        } else {
            kv_row(ui, rect, row.label, &row.value, mono(), color);
        }
    }
    if kind == SupplyKind::Hanmatek {
        buzzer_row(app, ui, rows.next(KV_ROW), live);
    }
    rows.next(SECTION_END);
}

/// A row whose value the supply reports as text (the IPS3608's model): the value may be cut and
/// shows in full on hover, as `supply.side.model`.
fn cut_row(ui: &mut Ui, rect: Rect, row: &DeviceRow, color: Color32) {
    let p = palette();
    let value = row.value.as_str();
    let galley = controls::fitted(ui, row.label, theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let value_rect = Rect::from_x_y_ranges(
        rect.left() + KV_LABEL + KV_GAP..=rect.right(),
        rect.y_range(),
    );
    let galley = controls::cut(ui, value, mono(), color, value_rect.width());
    paint_to(ui, value_rect, galley);
    let name = controls::id("supply.side.model");
    ui.interact(value_rect, name, Sense::hover());
    tip(ui, &[name], Some(value));
}

/// The buzzer of the HM310T: a switch while the supply exposes it, else a text.
fn buzzer_row(app: &mut HomeControlApp, ui: &mut Ui, rect: Rect, live: bool) {
    let p = palette();
    let Some(on) = buzzer(app) else {
        let (value, font, color) = match app.hanmatek_snapshot {
            Some(_) => ("not available", theme::font(UI, 12.0), p.text3),
            None => (NO_DATA, mono(), value_color(live)),
        };
        kv_row(ui, rect, "Buzzer", value, font, color);
        return;
    };
    let galley = controls::fitted(ui, "Buzzer", theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let switch = Rect::from_x_y_ranges(rect.right() - SWITCH_WIDTH..=rect.right(), rect.y_range());
    slot(ui, switch, "supply.side.buzzer", live, |ui| {
        let clicked = controls::switch(ui, "supply.buzzer", "", on).clicked();
        if clicked && live {
            app.supply_act(SupplyKind::Hanmatek, SupplyAction::Buzzer(!on));
        }
    });
    let off = (!live).then_some(NOT_CONNECTED);
    tip(ui, &[controls::id("supply.buzzer")], off);
}

/// A section label at the left of `rect`, and `chip` at its right, registered as its name.
fn section_header(ui: &mut Ui, rect: Rect, label: &str, chip: Option<(&str, &Chip)>) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.side.section", label))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls::section_label(&mut child, label);
    let Some((name, chip)) = chip else {
        return;
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    widgets::chip(&mut child, chip);
    ui.interact(child.min_rect(), controls::id(name), Sense::hover());
}

/// A label at the left of `rect` and `value` at its right.
fn kv_row(ui: &Ui, rect: Rect, label: &str, value: &str, font: FontId, color: Color32) {
    let p = palette();
    let galley = controls::fitted(ui, label, theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let width = rect.width() - KV_LABEL - KV_GAP;
    let galley = controls::fitted(ui, value, font, color, width);
    paint_to(ui, rect, galley);
}

fn mono() -> FontId {
    theme::font(MONO, 12.0)
}

/// Values of a supply that is not live are its last ones: dimmed.
fn value_color(live: bool) -> Color32 {
    let p = palette();
    if live { p.text } else { p.text3 }
}

/// `galley` vertically centred in `rect`, ending at its right edge.
fn paint_to(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let pos = pos2(
        rect.right() - galley.size().x,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, palette().text);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, TextEdit};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::app::supplies::SupplyField;
    use crate::ui::console::controls;
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::setpoint::row_model;
    use crate::ui::console::supply::tests::{pending, warnings};
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HM: SupplyKind = SupplyKind::Hanmatek;
    const IPS: SupplyKind = SupplyKind::Fnirsi;
    const DT: f64 = 1.0 / 60.0;

    fn rows(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        pairs
            .iter()
            .map(|(label, value)| (*label, value.to_string()))
            .collect()
    }

    fn pairs(rows: Vec<DeviceRow>) -> Vec<(&'static str, String)> {
        rows.into_iter().map(|row| (row.label, row.value)).collect()
    }

    /// The labels of the rows that may be cut.
    fn cut_labels(rows: Vec<DeviceRow>) -> Vec<&'static str> {
        rows.into_iter()
            .filter(|row| row.cut)
            .map(|row| row.label)
            .collect()
    }

    fn port(bench: &Bench, kind: SupplyKind) -> String {
        match kind {
            SupplyKind::Hanmatek => bench.app.settings.hanmatek_port.clone(),
            SupplyKind::Fnirsi => bench.app.settings.fnirsi_port.clone(),
        }
    }

    fn set_port(bench: &mut Bench, kind: SupplyKind, port: &str) {
        match kind {
            SupplyKind::Hanmatek => bench.app.settings.hanmatek_port = port.to_string(),
            SupplyKind::Fnirsi => bench.app.settings.fnirsi_port = port.to_string(),
        }
    }

    fn set_ports(bench: &mut Bench, kind: SupplyKind, ports: Vec<String>) {
        match kind {
            SupplyKind::Hanmatek => bench.app.hanmatek_ports = ports,
            SupplyKind::Fnirsi => bench.app.fnirsi_ports = ports,
        }
        bench.frame();
    }

    fn timeout(bench: &Bench, kind: SupplyKind) -> u64 {
        match kind {
            SupplyKind::Hanmatek => bench.app.settings.hanmatek_timeout_ms,
            SupplyKind::Fnirsi => bench.app.settings.fnirsi_timeout_ms,
        }
    }

    fn edited(bench: &Bench, kind: SupplyKind, field: SupplyField) -> bool {
        matches!(pending(bench, kind, field), Some(Pending::Edited(_)))
    }

    fn list_open(bench: &Bench) -> bool {
        bench.ctx().memory(|memory| memory.any_popup_open())
    }

    /// Click the number field `name`, type `text`, press Enter (checked, statement 20).
    fn type_number(bench: &mut Bench, name: &str, text: &str) {
        bench.click(name);
        bench.frames(2);
        bench.step(vec![Event::Text(text.to_string())], DT);
        bench.key(Key::Enter);
        bench.frames(2);
    }

    #[test]
    fn the_column_lists_what_the_classic_cards_listed() {
        let hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        assert_eq!(
            pairs(device_rows(&hm.app, HM)),
            rows(&[("Model", "3010"), ("Comm address", "1")])
        );
        assert_eq!(cut_labels(device_rows(&hm.app, HM)), Vec::<&str>::new());
        assert_eq!(buzzer(&hm.app), Some(true));
        assert_eq!(protection_rows(&hm.app, HM), Vec::new());

        let ips = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert_eq!(
            protection_rows(&ips.app, IPS),
            rows(&[("OTP", "80 \u{00B0}C"), ("LVP", "10.0 V")])
        );
        assert_eq!(cut_labels(device_rows(&ips.app, IPS)), ["Model"]);
        assert_eq!(
            pairs(device_rows(&ips.app, IPS)),
            rows(&[
                ("Model", "IPS3608"),
                ("Limits", "36.0 V / 8.00 A"),
                ("Internal rail", "48.02 V"),
                ("Temperature", "31.4 \u{00B0}C"),
                ("Brightness", "10"),
                ("Volume", "5"),
                ("Metering", "ON"),
            ])
        );

        for kind in SupplyKind::ALL {
            let mixed = Bench::supply_mixed(kind, [1440.0, 900.0]);
            let all = [
                protection_rows(&mixed.app, kind),
                pairs(device_rows(&mixed.app, kind)),
            ]
            .concat();
            assert!(!device_rows(&mixed.app, kind).is_empty(), "{kind:?}");
            assert!(
                all.iter().all(|(_, value)| value == "--"),
                "{kind:?}: {all:?}"
            );
            assert_eq!(buzzer(&mixed.app), None, "{kind:?}");
        }
        let mixed = Bench::supply_mixed(IPS, [1440.0, 900.0]);
        assert_eq!(protection_rows(&mixed.app, IPS).len(), 2);
    }

    #[test]
    fn protection_values_are_sent_only_after_apply() {
        for kind in SupplyKind::ALL {
            let (ovp, ocp) = match kind {
                SupplyKind::Hanmatek => ("SetOvp(13.1)", "SetOcp(2.51)"),
                SupplyKind::Fnirsi => ("SetOvp(6.1)", "SetOcp(1.51)"),
            };
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.ovp", "plus");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(bench.shown("supply.set.ovp.apply"), "{kind:?}");
            bench.wait(1.0);
            bench.click("supply.set.ovp.apply");
            assert_eq!(bench.sent_to(kind), [ovp], "{kind:?}");
            bench.wait(1.0);
            bench.type_into("supply.set.opp", "40");
            assert_eq!(bench.sent_to(kind), ["SetOpp(40.0)"], "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.ocp", "plus");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [ocp], "{kind:?}");
        }
    }

    #[test]
    fn the_connection_section_works_without_a_connection() {
        for kind in SupplyKind::ALL {
            let off = &[DemoState::SupplyOff];
            let mut bench = Bench::supply(kind, [1440.0, 900.0], off);
            let saved = port(&bench, kind);
            set_ports(&mut bench, kind, vec![saved, "/dev/cu.other".to_string()]);
            bench.pick("supply.port", 1);
            assert_eq!(port(&bench, kind), "/dev/cu.other", "{kind:?}");
            bench.wait(1.0);
            bench.click("supply.scan");
            assert_eq!(bench.sent_to(kind), ["RefreshPorts"], "{kind:?}");
            bench.wait(1.0);
            bench.click("supply.side.connect");
            let sent = bench.sent_to(kind);
            assert!(
                sent.len() == 1
                    && sent[0].starts_with("Connect(")
                    && sent[0].contains("/dev/cu.other"),
                "{kind:?}: {sent:?}"
            );

            let mut bench = Bench::supply(kind, [1440.0, 900.0], off);
            set_port(&mut bench, kind, "");
            bench.frame();
            bench.click("supply.side.connect");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            let expected = match kind {
                SupplyKind::Hanmatek => "Choose a Hanmatek serial port first.",
                SupplyKind::Fnirsi => "Choose an IPS3608 serial port first.",
            };
            assert_eq!(warnings(&bench), [expected], "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.side.connect");
            assert_eq!(bench.sent_to(kind), ["Disconnect"], "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], off);
            let saved = port(&bench, kind);
            set_ports(&mut bench, kind, Vec::new());
            bench.click("supply.port");
            bench.frame();
            assert!(
                bench
                    .painted_texts()
                    .iter()
                    .any(|text| text == "No ports found"),
                "{kind:?}"
            );
            bench.click_item("supply.port", 0);
            assert_eq!(port(&bench, kind), saved, "{kind:?}");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
        }
    }

    #[test]
    fn number_fields_keep_the_ranges_of_classic() {
        let hm_cases: [(&str, &str, fn(&Bench) -> u64, u64); 6] = [
            (
                "supply.baud",
                "999999",
                |b| u64::from(b.app.settings.hanmatek_baud),
                115_200,
            ),
            (
                "supply.baud",
                "5",
                |b| u64::from(b.app.settings.hanmatek_baud),
                1_200,
            ),
            (
                "supply.slave",
                "300",
                |b| u64::from(b.app.settings.hanmatek_slave),
                247,
            ),
            (
                "supply.slave",
                "0",
                |b| u64::from(b.app.settings.hanmatek_slave),
                1,
            ),
            (
                "supply.timeout",
                "1",
                |b| b.app.settings.hanmatek_timeout_ms,
                100,
            ),
            (
                "supply.timeout",
                "99999",
                |b| b.app.settings.hanmatek_timeout_ms,
                5_000,
            ),
        ];
        for (name, text, read, expected) in hm_cases {
            let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
            type_number(&mut bench, name, text);
            assert_eq!(read(&bench), expected, "{name} {text}");
            assert_eq!(bench.sent_to(HM), Vec::<String>::new(), "{name} {text}");
        }
        for (text, expected) in [("1", 200), ("99999", 5_000)] {
            let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
            type_number(&mut bench, "supply.timeout", text);
            assert_eq!(bench.app.settings.fnirsi_timeout_ms, expected, "{text}");
            assert_eq!(bench.sent_to(IPS), Vec::<String>::new(), "{text}");
        }
    }

    /// Plus on the voltage, then a click on the Port list and one frame.
    fn step_and_open_the_list(bench: &mut Bench, kind: SupplyKind) {
        bench.click_part("supply.set.voltage", "plus");
        bench.click("supply.port");
        bench.frame();
        assert!(list_open(bench), "{kind:?}");
        assert!(
            !row_model(&bench.app, kind, SupplyField::Voltage).active,
            "{kind:?}"
        );
        bench.app.console.supplies[kind.index()].active = Some(SupplyField::Voltage);
    }

    #[test]
    fn enter_and_escape_do_nothing_while_the_port_list_is_open() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_and_open_the_list(&mut bench, kind);
            bench.key(Key::Escape);
            assert!(!list_open(&bench), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_and_open_the_list(&mut bench, kind);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
        }
    }

    #[test]
    fn with_twelve_ports_the_list_scrolls_and_the_page_stays_quiet() {
        let twelve: Vec<String> = (0..12).map(|n| format!("/dev/cu.port{n:02}")).collect();
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            let saved = port(&bench, kind);
            set_ports(&mut bench, kind, twelve.clone());
            bench.click_part("supply.set.voltage", "plus");
            bench.click("supply.port");
            bench.frame();
            bench.key(Key::Tab);
            bench.frames(2);
            let focused = bench.ctx().memory(|memory| memory.focused());
            let focused = focused.unwrap_or_else(|| panic!("{kind:?}: nothing has the focus"));
            assert!(
                TextEdit::load_state(bench.ctx(), focused).is_none(),
                "{kind:?}: a text input has the focus"
            );
            assert_eq!(controls::name_of(focused), None, "{kind:?}");
            bench.key(Key::Enter);
            bench.key(Key::Space);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert_eq!(port(&bench, kind), saved, "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            set_ports(&mut bench, kind, twelve.clone());
            bench.pick("supply.port", 1);
            assert_eq!(port(&bench, kind), twelve[1], "{kind:?}");
        }
    }

    #[test]
    fn the_buzzer_switch_sends_the_opposite_of_what_is_reported() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.click("supply.buzzer");
        assert_eq!(bench.sent_to(HM), ["SetBuzzer(false)"]);

        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.app.hanmatek_snapshot.as_mut().unwrap().buzzer_enabled = None;
        bench.frame();
        assert!(!bench.shown("supply.buzzer"));

        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyOff]);
        bench.click("supply.buzzer");
        assert_eq!(bench.sent_to(HM), Vec::<String>::new());

        let bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert!(!bench.shown("supply.buzzer"));
    }

    #[test]
    fn enter_in_the_path_or_a_number_field_applies_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.click("supply.path");
            bench.frame();
            bench.step(vec![Event::Text("x".to_string())], DT);
            bench.key(Key::Enter);
            bench.frames(2);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert!(port(&bench, kind).contains('x'), "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.click("supply.timeout");
            bench.frame();
            bench.step(vec![Event::Text("300".to_string())], DT);
            bench.key(Key::Enter);
            bench.frames(2);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert_eq!(timeout(&bench, kind), 300, "{kind:?}");
        }
    }

    #[test]
    fn the_column_fits_at_every_size_and_scale() {
        let region = "supply.region.side";
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyTrip][..],
            &[DemoState::SupplyOff][..],
            &[DemoState::SupplyPending][..],
            &[DemoState::SupplyWide, DemoState::SupplyPending][..],
        ] {
            for (label, kind, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                let mut names = vec![
                    "supply.set.ovp",
                    "supply.set.ocp",
                    "supply.set.opp",
                    "supply.port",
                    "supply.path",
                    "supply.timeout",
                    "supply.scan",
                    "supply.side.connect",
                ];
                if kind == HM {
                    names.extend(["supply.baud", "supply.slave", "supply.buzzer"]);
                }
                if states.contains(&DemoState::SupplyPending) {
                    names.extend([
                        "supply.set.ovp.apply",
                        "supply.set.ovp.discard",
                        "supply.set.opp.apply",
                        "supply.set.opp.discard",
                    ]);
                }
                assert_region_fits(&mut bench, region, &names, &what);
                let screen = bench.ctx().screen_rect();
                if screen.width() == 1200.0 && screen.height() == 740.0 {
                    let bottom = bench.rect(region).bottom();
                    let lowest = names
                        .iter()
                        .map(|name| bench.rect(name).bottom())
                        .fold(f32::MIN, f32::max);
                    assert!(lowest < bottom, "{what}: {lowest} reaches {bottom}");
                }
            }
        }
    }
}
