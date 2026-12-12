//! The right column of a supply page: Protection, Settings (`settings.rs`) for a supply that
//! declares settings, Connection and Device.

use eframe::egui::{
    Align, Color32, DragValue, FontId, Layout, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::instrument::{Control, SupplyInstrument};
use super::{
    NOT_AVAILABLE, NOT_CONNECTED, connect_or_disconnect, header, not_available, not_available_look,
    paint_from, write_blocked,
};
use super::{setpoint, settings};
use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::kinds::supply::{ConnectionValues, ParamKind, SupplyAction, SupplyField};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{
    self, Chip, ChipKind, Dot, KV_LABEL, Rows, cut_row, kv_row, section_header, slot,
};

/// Space left and right inside a section.
const PAD_X: f32 = 12.0;
/// The header row of a section: section label left, chip right.
pub(super) const HEADER_ROW: f32 = 32.0;
/// Below the last row of a section.
pub(super) const SECTION_END: f32 = 8.0;
const PROTECTION_ROW: f32 = 30.0;
/// The slot of `OVP`, `OCP`, `OPP`.
const PROTECTION_LABEL: f32 = 40.0;
/// A row of a label and a value.
const KV_ROW: f32 = 24.0;
const FIELD_ROW: f32 = 30.0;
/// The slot of `Port`, `Path` and the label of a number in a row of its own.
const FIELD_LABEL: f32 = 58.0;
const FIELD_HEIGHT: f32 = 26.0;
/// Width of a number field in a row of its own.
const NUMBER_FIELD: f32 = 80.0;
/// Between a number field and the label of the number beside it.
const BESIDE_GAP: f32 = 12.0;
/// The label and the field of a number beside the one before.
const BESIDE_LABEL: f32 = 40.0;
const BESIDE_FIELD: f32 = 56.0;
const BUTTON_ROW: f32 = 34.0;
const BUTTON_WIDTH: f32 = 92.0;
const BUTTON_GAP: f32 = 8.0;
const HINT_ROW: f32 = 18.0;
/// The bare switch of `controls::switch`.
const SWITCH_WIDTH: f32 = 28.0;

const NO_DATA: &str = "--";
const NO_PORTS: &str = "No ports found";
const SELECT_PORT: &str = "Select port";
/// The lines of a supply in readings only, and of one the user unlocked: two fixed lines each.
const LOCKED_LINES: [&str; 2] = [
    "Readings only: nobody has confirmed yet that the",
    "app sets this supply right. All outputs off skips it.",
];
const UNLOCKED_LINES: [&str; 2] = [
    "Control unlocked. Check each value you set at",
    "the supply: nobody has confirmed them yet.",
];
/// The hover texts of Unlock: locked, armed and unlocked.
const UNLOCK_TIP: &str = "Click twice to let the app set this supply: the output, the setpoints, \
                          the protection and the memory.\nNobody has confirmed yet that the app \
                          sets this supply right: check each value at the supply.";
const UNLOCK_ARMED_TIP: &str = "Click again within 3 s to unlock control.\nNobody has confirmed \
                                yet that the app sets this supply right: check each value at the \
                                supply.";
const UNLOCKED_TIP: &str = "Control is unlocked: check each value at the supply.";

/// The read-only rows of Protection, as label and value: the supply's protection rows with the
/// values it reported.
pub(crate) fn protection_rows(supply: &SupplyInstrument) -> Vec<(&'static str, String)> {
    let data = supply.data.as_ref();
    let values = data.map(|data| data.protection_values.as_slice());
    let labels = supply.info().protection_rows.iter();
    let rows = labels
        .enumerate()
        .map(|(index, label)| (*label, value_at(values, index)));
    rows.collect()
}

/// A row of the Device section.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    pub label: &'static str,
    pub value: String,
    /// The value is a text the supply reports (a model name): it may be cut and shows in full on
    /// hover.
    pub cut: bool,
}

/// The rows of the Device section; a value the supply has not reported reads "--".
pub(crate) fn device_rows(supply: &SupplyInstrument) -> Vec<DeviceRow> {
    let data = supply.data.as_ref();
    let values = data.map(|data| data.device_values.as_slice());
    let rows = supply.info().device_rows.iter().enumerate();
    rows.map(|(index, row)| DeviceRow {
        label: row.label,
        value: value_at(values, index),
        cut: row.cut,
    })
    .collect()
}

/// The value `index` of `values`, or "--".
fn value_at(values: Option<&[String]>, index: usize) -> String {
    let value = values.and_then(|values| values.get(index));
    value.map_or_else(|| NO_DATA.to_string(), String::clone)
}

/// With data: `Some(reported)`, or `None` if the supply does not expose its buzzer.
pub(crate) fn buzzer(supply: &SupplyInstrument) -> Option<bool> {
    let data = supply.data.as_ref();
    data.and_then(|data| data.buzzer)
}

/// The column in `ui.max_rect()`: Protection, Settings for a supply that declares settings,
/// Connection and Device, one below the other.
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let mut rows = Rows {
        x: area.left() + PAD_X..=area.right() - PAD_X,
        y: area.top(),
    };
    protection(inst, shell, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    if !inst.info().settings.is_empty() {
        settings::show(inst, shell, ui, &mut rows);
        widgets::separator(ui, area.x_range(), rows.y);
    }
    connection(inst, shell, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    device(inst, shell, ui, &mut rows);
}

/// The Protection section: its chip, a row each for OVP, OCP and OPP, then the supply's protection
/// rows. A field the supply lacks keeps its row, with its label faded and "not available" where
/// the stepper is on a supply that has it.
fn protection(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui, rows: &mut Rows) {
    let model = header::model(inst);
    let live = inst.live();
    let info = inst.info();
    let chip = model.protection.as_ref();
    let name = "supply.side.protection";
    section_header(
        ui,
        rows.next(HEADER_ROW),
        "Protection",
        chip.map(|chip| (name, chip)),
    );
    if chip.is_some() {
        tip(ui, &[controls::id(name)], model.note);
    }
    for (field, label) in [
        (SupplyField::Ovp, "OVP"),
        (SupplyField::Ocp, "OCP"),
        (SupplyField::Opp, "OPP"),
    ] {
        let rect = rows.next(PROTECTION_ROW);
        // The label is painted here, in the font of "Sizes, Side"; the row gets an empty one.
        let label_rect = Rect::from_min_size(rect.min, vec2(PROTECTION_LABEL, rect.height()));
        let has = info.has(field);
        protection_label(ui, label_rect, label, live && has);
        if field == SupplyField::Opp && has && model.note.is_some() {
            let label_id = controls::id("supply.side.opp");
            ui.interact(label_rect, label_id, Sense::hover());
            tip(ui, &[label_id], model.note);
        }
        if has {
            setpoint::row(inst, shell, ui, field, "", PROTECTION_LABEL, rect);
        } else {
            let left = setpoint::value_left(rect, PROTECTION_LABEL);
            let place = Rect::from_x_y_ranges(left..=rect.right(), rect.y_range());
            not_available(ui, place);
        }
    }
    let color = value_color(live);
    for (label, value) in protection_rows(inst) {
        kv_row(ui, rows.next(KV_ROW), label, &value, mono(), color);
    }
    rows.next(SECTION_END);
}

/// `OVP`, `OCP`, `OPP` in their slot, faded unless `lit`: faded like the row while the supply is
/// not live, and always for a field the supply lacks.
fn protection_label(ui: &mut Ui, rect: Rect, label: &str, lit: bool) {
    let p = palette();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.side.label", label))
            .max_rect(rect),
    );
    if !lit {
        child.disable();
    }
    let font = theme::font(UI_SEMIBOLD, 11.0);
    let galley = controls::fitted(&child, label, font, p.text2, rect.width());
    paint_from(&child, rect, galley);
}

/// The connection parameters of the supply in their order: a port as the Port list and the Path
/// field; a number in a row of its own, or `beside` in the row of the number before it. Then Scan
/// ports (with a port), Connect / Disconnect and, for a supply that is not free, Unlock; the
/// supply's hint, drawn only while connected, and the two lines of a supply that is not free,
/// there whether it is locked or not, so that nothing moves on unlock or on a connect.
fn connection(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui, rows: &mut Rows) {
    let model = header::model(inst);
    let info = inst.info();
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

    let mut changed = false;
    // The row and the field of the last number in a row of its own, for one beside it.
    let mut last_number: Option<(Rect, Rect)> = None;
    for param in info.connection {
        match param.kind {
            ParamKind::Port => {
                port_rows(inst, ui, rows, param.label, &mut changed);
                last_number = None;
            }
            ParamKind::Number {
                min,
                max,
                speed,
                suffix,
                ..
            } => {
                let control = format!("supply.{}", param.key);
                let field = match last_number {
                    Some((row, before)) if param.beside => {
                        let rest = before.right() + BESIDE_GAP..=row.right();
                        let rest = Rect::from_x_y_ranges(rest, row.y_range());
                        field_slot(ui, rest, param.label, BESIDE_LABEL, Some(BESIDE_FIELD))
                    }
                    _ => {
                        let row = rows.next(FIELD_ROW);
                        let label = param.label;
                        let field = field_slot(ui, row, label, FIELD_LABEL, Some(NUMBER_FIELD));
                        last_number = Some((row, field));
                        field
                    }
                };
                let value = DragValue::new(number_mut(&mut inst.values, param.key))
                    .speed(speed)
                    .range(min..=max)
                    .suffix(suffix);
                changed |= number(ui, field, &control, value);
            }
        }
    }
    if changed {
        shell.mark_settings_changed();
    }

    // Scan ports, with a port, and Connect / Disconnect.
    let row = rows.next(BUTTON_ROW);
    let button = |x: f32| {
        Rect::from_min_size(
            pos2(x, row.center().y - FIELD_HEIGHT / 2.0),
            vec2(BUTTON_WIDTH, FIELD_HEIGHT),
        )
    };
    let mut left = row.left();
    if info.has_port() {
        let scan = button(left);
        slot(ui, scan, "supply.side.scan", true, |ui| {
            let clicked =
                controls::button(ui, "supply.scan", "Scan ports", BUTTON_WIDTH, Look::Plain)
                    .clicked();
            if clicked {
                inst.act(shell, SupplyAction::ScanPorts);
            }
        });
        left = scan.right() + BUTTON_GAP;
    }
    let connect = button(left);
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
                connect_or_disconnect(inst, shell);
            }
        },
    );
    if inst.control != Control::Free {
        unlock_button(inst, shell, ui, button(connect.right() + BUTTON_GAP));
    }

    // The supply's hint speaks of the connection: shown only while there is one, in a row kept
    // always, so that nothing moves.
    if let Some(hint) = info.connection_hint {
        let row = rows.next(HINT_ROW);
        if inst.connection == ConnectionState::Connected {
            hint_row(ui, row, hint);
        }
    }
    let lines = match inst.control {
        Control::Free => None,
        Control::Locked => Some(LOCKED_LINES),
        Control::Unlocked => Some(UNLOCKED_LINES),
    };
    for line in lines.into_iter().flatten() {
        hint_row(ui, rows.next(HINT_ROW), line);
    }
    rows.next(SECTION_END);
}

/// A hint of the Connection section in its row.
fn hint_row(ui: &Ui, rect: Rect, hint: &str) {
    let p = palette();
    let galley = controls::fitted(ui, hint, theme::font(UI, 11.0), p.text3, rect.width());
    paint_from(ui, rect, galley);
}

/// Unlock in `rect`, `supply.unlock`, enabled while the supply is live and locked: a first click
/// arms it ("Click again"), a second one 0.5 to 3 s later (`arming::arm_click`) unlocks; after
/// that it reads "Unlocked", disabled. Its hover text says what it allows and to check each value
/// at the supply.
fn unlock_button(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui, rect: Rect) {
    let now = ui.input(|input| input.time);
    let locked = inst.control == Control::Locked;
    let enabled = locked && inst.live();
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
    let name = "supply.unlock";
    slot(ui, rect, "supply.side.unlock", enabled, |ui| {
        let clicked = controls::button(ui, name, label, BUTTON_WIDTH, look).clicked();
        if !clicked || !enabled {
            return;
        }
        let (armed, act) = arming::arm_click(inst.ui.unlock_armed, now);
        inst.ui.unlock_armed = armed;
        if act {
            inst.unlock(shell);
        }
    });
    let text = match (locked, inst.live(), inst.ui.unlock_armed) {
        (false, _, _) => UNLOCKED_TIP,
        (true, false, _) => NOT_CONNECTED,
        (true, true, Some(_)) => UNLOCK_ARMED_TIP,
        (true, true, None) => UNLOCK_TIP,
    };
    tip(ui, &[controls::id(name)], Some(text));
}

/// The Port list (`label`, the ports of the last scan; with none, one row that does nothing) and
/// the Path field, both on the saved port. Sets `changed` when either changed it.
fn port_rows(
    inst: &mut SupplyInstrument,
    ui: &mut Ui,
    rows: &mut Rows,
    label: &str,
    changed: &mut bool,
) {
    let field = field_slot(ui, rows.next(FIELD_ROW), label, FIELD_LABEL, None);
    let ports = inst.ports.clone();
    let saved = inst.values.port.clone();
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
        inst.values.port = port.clone();
        *changed = true;
    }

    // Path: the same setting, typed.
    let field = field_slot(ui, rows.next(FIELD_ROW), "Path", FIELD_LABEL, None);
    ui.interact(field, controls::id("supply.path"), Sense::hover());
    let mut child = field_ui(ui, field, "supply.side.path");
    let edit = TextEdit::singleline(&mut inst.values.port)
        .id(controls::id("supply.path").with("edit"))
        .vertical_align(Align::Center);
    *changed |= child.add_sized(field.size(), edit).changed();
}

/// The saved number `key` of the supply; its values hold every number of its parameters.
fn number_mut<'a>(values: &'a mut ConnectionValues, key: &'static str) -> &'a mut u64 {
    values.numbers.entry(key).or_default()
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

/// The Device rows of the supply, a row whose value may be cut as `supply.side.cut.<index>`, and
/// the buzzer of a supply that has one.
fn device(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui, rows: &mut Rows) {
    let live = inst.live();
    let color = value_color(live);
    section_header(ui, rows.next(HEADER_ROW), "Device", None);
    for (index, row) in device_rows(inst).into_iter().enumerate() {
        let rect = rows.next(KV_ROW);
        if row.cut {
            // A value the supply reports as text: it may be cut and shows in full on hover.
            let value = row.value.as_str();
            let name = format!("supply.side.cut.{index}");
            cut_row(ui, rect, &name, row.label, value, Some(value), color);
        } else {
            kv_row(ui, rect, row.label, &row.value, mono(), color);
        }
    }
    if inst.info().has_buzzer {
        buzzer_row(inst, shell, ui, rows.next(KV_ROW), live);
    }
    rows.next(SECTION_END);
}

/// The buzzer: a switch while the supply exposes it, enabled while the supply is writable; else a
/// text.
fn buzzer_row(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    rect: Rect,
    live: bool,
) {
    let p = palette();
    let Some(on) = buzzer(inst) else {
        let (value, font, color) = match inst.data {
            Some(_) => {
                let (font, color) = not_available_look();
                (NOT_AVAILABLE, font, color)
            }
            None => (NO_DATA, mono(), value_color(live)),
        };
        kv_row(ui, rect, "Buzzer", value, font, color);
        return;
    };
    let galley = controls::fitted(ui, "Buzzer", theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let switch = Rect::from_x_y_ranges(rect.right() - SWITCH_WIDTH..=rect.right(), rect.y_range());
    let writable = inst.writable();
    slot(ui, switch, "supply.side.buzzer", writable, |ui| {
        let clicked = controls::switch(ui, "supply.buzzer", "", on).clicked();
        if clicked && writable {
            inst.act(shell, SupplyAction::Buzzer(!on));
        }
    });
    tip(ui, &[controls::id("supply.buzzer")], write_blocked(inst));
}

pub(super) fn mono() -> FontId {
    theme::font(MONO, 12.0)
}

/// Values of a supply that is not live are its last ones: dimmed.
pub(super) fn value_color(live: bool) -> Color32 {
    let p = palette();
    if live { p.text } else { p.text3 }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, TextEdit};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::devices::Status;
    use crate::kinds::supply::SupplyField;
    use crate::ui::console::controls;
    use crate::ui::console::supply::SupplyUi;
    use crate::ui::console::supply::instrument::Control;
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::readouts;
    use crate::ui::console::supply::setpoint::row_model;
    use crate::ui::console::supply::tests::{
        all_controls, assert_lacking_rows, buzzer_shown, connection_controls, lacking, pending,
        setting_controls, warnings,
    };
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_BARE, TEST_PARTIAL_PROFILE, TEST_PROFILE,
        TEST_PSU, assert_region_fits, supply_benches, supply_entry, supply_ids,
    };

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

    /// The saved port of the supply `id`.
    fn port(bench: &Bench, id: &str) -> String {
        bench.inst(id).values.port.clone()
    }

    fn set_port(bench: &mut Bench, id: &str, port: &str) {
        bench.inst_mut(id).values.port = port.to_string();
    }

    /// The ports of the last scan of the supply `id`, then one frame.
    fn set_ports(bench: &mut Bench, id: &str, ports: Vec<String>) {
        bench.inst_mut(id).ports = ports;
        bench.frame();
    }

    /// The saved number `key` of the supply `id`.
    fn number_of(bench: &Bench, id: &str, key: &str) -> u64 {
        let number = bench.inst(id).values.number(key);
        number.unwrap_or_else(|| panic!("{id} has no {key}"))
    }

    fn timeout(bench: &Bench, id: &str) -> u64 {
        number_of(bench, id, "timeout_ms")
    }

    fn edited(bench: &Bench, id: &str, field: SupplyField) -> bool {
        matches!(pending(bench, id, field), Some(Pending::Edited(_)))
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
    fn the_column_lists_the_device_and_protection_rows() {
        let hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        assert_eq!(
            pairs(device_rows(hm.inst(HM))),
            rows(&[("Model", "3010"), ("Comm address", "1")])
        );
        assert_eq!(cut_labels(device_rows(hm.inst(HM))), Vec::<&str>::new());
        assert_eq!(buzzer(hm.inst(HM)), Some(true));
        assert_eq!(protection_rows(hm.inst(HM)), Vec::new());

        let ips = Bench::supply(IPS, [1440.0, 900.0], &[]);
        assert_eq!(
            protection_rows(ips.inst(IPS)),
            rows(&[("OTP", "80 \u{00B0}C"), ("LVP", "10.0 V")])
        );
        assert_eq!(cut_labels(device_rows(ips.inst(IPS))), ["Model"]);
        assert_eq!(
            pairs(device_rows(ips.inst(IPS))),
            rows(&[
                ("Model", "IPS3608"),
                ("Limits", "36 V / 8 A"),
                ("Internal rail", "48.02 V"),
                ("Temperature", "31.4 \u{00B0}C"),
                ("Brightness", "10"),
                ("Volume", "5"),
                ("Metering", "ON"),
            ])
        );
        // The header writes the limits in the same form, also those of the widest state.
        for states in [&[][..], &[DemoState::SupplyWide][..]] {
            let ips = Bench::supply(IPS, [1440.0, 900.0], states);
            let limits = device_rows(ips.inst(IPS))[1].value.clone();
            let sub = super::header::model(ips.inst(IPS)).sub;
            assert_eq!(sub, format!("FNIRSI, {limits}"), "{states:?}");
        }

        for id in supply_ids() {
            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
            let all = [
                protection_rows(mixed.inst(id)),
                pairs(device_rows(mixed.inst(id))),
            ]
            .concat();
            let info = mixed.inst(id).info();
            let count = info.protection_rows.len() + info.device_rows.len();
            assert_eq!(all.len(), count, "{id}");
            assert!(all.iter().all(|(_, value)| value == "--"), "{id}: {all:?}");
            assert_eq!(buzzer(mixed.inst(id)), None, "{id}");
        }
        let mixed = Bench::supply_mixed(IPS, [1440.0, 900.0]);
        assert_eq!(protection_rows(mixed.inst(IPS)).len(), 2);
    }

    /// The texts a rest of the pointer on the control `name` adds (`Bench::hover_texts`), its
    /// hover text among them.
    fn hover_texts(bench: &mut Bench, name: &str) -> Vec<String> {
        let over = bench.rect(name).center();
        bench.hover_texts(over)
    }

    #[test]
    fn the_page_asks_the_contract_not_the_name() {
        let id = TEST_PSU.id;
        let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[]);
        let info = bench.inst(id).info();
        let note = info.note.unwrap();
        // No port: no Port list, no Path field, no Scan button; Connect is there.
        for name in ["supply.port", "supply.path", "supply.scan"] {
            assert!(!bench.shown(name), "{name}");
        }
        assert!(bench.shown("supply.side.connect"));
        // Its one number field, named by its key, and no other.
        assert!(bench.shown("supply.unit"));
        for name in ["supply.baud", "supply.slave", "supply.timeout_ms"] {
            assert!(!bench.shown(name), "{name}");
        }
        // The free rows with the values it reported, the first device row cut.
        assert_eq!(
            protection_rows(bench.inst(id)),
            rows(&[("OTP", "70 \u{00B0}C")])
        );
        assert_eq!(
            pairs(device_rows(bench.inst(id))),
            rows(&[("Model", "TEST-1 rev B"), ("Firmware", "1.0")])
        );
        assert_eq!(cut_labels(device_rows(bench.inst(id))), ["Model"]);
        assert!(bench.shown("supply.side.cut.0") && !bench.shown("supply.side.cut.1"));
        let texts = bench.painted_texts();
        for text in [
            "OTP",
            "70 \u{00B0}C",
            "Model",
            "TEST-1 rev B",
            "Firmware",
            "1.0",
        ] {
            assert!(texts.iter().any(|painted| painted == text), "{text}");
        }
        // The buzzer, Energy and Charge; no CV or CC lamp.
        assert!(bench.shown("supply.buzzer"));
        let readouts = readouts::model(bench.inst(id));
        let stats: Vec<&str> = readouts.stats.iter().map(|(label, _)| *label).collect();
        assert_eq!(stats, ["Energy", "Charge"]);
        assert_eq!((readouts.voltage.lamp, readouts.current.lamp), (None, None));
        // The stats' labels are section labels, in capitals.
        for text in ["Buzzer", "ENERGY", "CHARGE"] {
            assert!(texts.iter().any(|painted| painted == text), "{text}");
        }
        // No lamp in the readouts (the tab of the IPS3608 shows its "CC").
        let readouts = bench.rect("supply.region.readouts");
        let painted = bench.painted_rects().into_iter();
        let lamps: Vec<_> = painted
            .filter(|(text, rect)| readouts.contains_rect(*rect) && (text == "CV" || text == "CC"))
            .collect();
        assert_eq!(lamps, Vec::new());
        // Three memory tiles.
        for n in 1..=3 {
            assert!(bench.shown(&format!("supply.memory.{n}")), "M{n}");
        }
        assert!(!bench.shown("supply.memory.4"));
        // The note is the hover text of both Protection chips.
        for chip in ["supply.header.protection", "supply.side.protection"] {
            let texts = hover_texts(&mut bench, chip);
            assert!(texts.iter().any(|text| text == note), "{chip}: {texts:?}");
        }

        // Before the first data every row reads "--".
        bench.inst_mut(id).data = None;
        bench.frame();
        let all = [
            protection_rows(bench.inst(id)),
            pairs(device_rows(bench.inst(id))),
        ]
        .concat();
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|(_, value)| value == "--"), "{all:?}");
        for label in ["OTP", "Model", "Firmware", "Buzzer"] {
            let texts = bench.painted_texts();
            assert!(texts.iter().any(|painted| painted == label), "{label}");
        }
    }

    #[test]
    fn a_missing_field_keeps_its_row_and_reads_not_available() {
        let size = [1440.0, 900.0];
        let hm = Bench::supply(HM, size, &[]);
        // The HM310T has no OPP: the made-up supply with OVP, OCP and OPP shows where its stepper is.
        let psu = Bench::with_extra(&TEST_PSU, size, &[]);
        let bench = Bench::with_extra(&TEST_BARE, size, &[]);
        // The made-up supply has the HM310T's connection params.
        let bare = TEST_BARE.kind.supply().expect("a supply");
        assert_eq!(bare.info.connection, supply_entry(HM).info.connection);
        // No control for the OVP and the OPP the supply lacks.
        for name in ["supply.set.ovp", "supply.set.opp"] {
            assert!(!bench.shown(name), "{name}");
        }
        // Nothing moved: the OCP and Connect sit where the HM310T has them.
        for name in ["supply.set.ocp", "supply.side.connect"] {
            assert_eq!(bench.rect(name), hm.rect(name), "{name}");
        }
        // Each missing row keeps its label and reads "not available" where its stepper was.
        let side = bench.rect("supply.region.side");
        let painted = bench.painted_rects().into_iter();
        let in_side: Vec<(String, Rect)> = painted
            .filter(|(_, rect)| side.contains_rect(*rect))
            .collect();
        for label in ["OVP", "OCP", "OPP"] {
            assert!(in_side.iter().any(|(text, _)| text == label), "{label}");
        }
        let mut missing: Vec<Rect> = in_side
            .iter()
            .filter(|(text, _)| text == "not available")
            .map(|(_, rect)| *rect)
            .collect();
        missing.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(missing.len(), 2, "{missing:?}");
        for ((rect, name), with) in missing
            .into_iter()
            .zip(["supply.set.ovp", "supply.set.opp"])
            .zip([&hm, &psu])
        {
            let stepper = with.rect(name);
            assert!(
                stepper.contains_rect(rect),
                "not available at {rect:?} is not where {name} is, at {stepper:?}"
            );
        }
    }

    #[test]
    fn protection_values_are_sent_only_after_apply() {
        for id in REAL_SUPPLIES {
            let (ovp, ocp) = match id {
                HM => ("SetOvp(13.1)", "SetOcp(2.51)"),
                IPS => ("SetOvp(6.1)", "SetOcp(1.51)"),
                _ => unreachable!("{id}"),
            };
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.ovp", "plus");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert!(bench.shown("supply.set.ovp.apply"), "{id}");
            bench.wait(1.0);
            bench.click("supply.set.ovp.apply");
            assert_eq!(bench.sent_to(id), [ovp], "{id}");
            bench.wait(1.0);
            // The HM310T has no OPP, so no field to type into.
            if id == HM {
                assert!(!bench.shown("supply.set.opp"), "{id}");
            } else {
                bench.type_into("supply.set.opp", "40");
                assert_eq!(bench.sent_to(id), ["SetOpp(40.0)"], "{id}");
            }

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.ocp", "plus");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [ocp], "{id}");
        }
    }

    #[test]
    fn the_connection_section_works_without_a_connection() {
        for id in REAL_SUPPLIES {
            let off = &[DemoState::SupplyOff];
            let mut bench = Bench::supply(id, [1440.0, 900.0], off);
            let saved = port(&bench, id);
            set_ports(&mut bench, id, vec![saved, "/dev/cu.other".to_string()]);
            bench.pick("supply.port", 1);
            assert_eq!(port(&bench, id), "/dev/cu.other", "{id}");
            bench.wait(1.0);
            bench.click("supply.scan");
            assert_eq!(bench.sent_to(id), ["RefreshPorts"], "{id}");
            bench.wait(1.0);
            bench.click("supply.side.connect");
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1
                    && sent[0].starts_with("Connect(")
                    && sent[0].contains("/dev/cu.other"),
                "{id}: {sent:?}"
            );

            let mut bench = Bench::supply(id, [1440.0, 900.0], off);
            set_port(&mut bench, id, "");
            bench.frame();
            bench.click("supply.side.connect");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let expected = match id {
                HM => "Choose a serial port for the HM310T first.",
                IPS => "Choose a serial port for the IPS3608 first.",
                _ => unreachable!("{id}"),
            };
            assert_eq!(warnings(&bench), [expected], "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click("supply.side.connect");
            assert_eq!(bench.sent_to(id), ["Disconnect"], "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], off);
            let saved = port(&bench, id);
            set_ports(&mut bench, id, Vec::new());
            bench.click("supply.port");
            bench.frame();
            assert!(
                bench
                    .painted_texts()
                    .iter()
                    .any(|text| text == "No ports found"),
                "{id}"
            );
            bench.click_item("supply.port", 0);
            assert_eq!(port(&bench, id), saved, "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
    }

    #[test]
    fn number_fields_hold_their_values_to_their_ranges() {
        type NumberCase = (&'static str, &'static str, fn(&Bench) -> u64, u64);
        let hm_cases: [NumberCase; 6] = [
            (
                "supply.baud",
                "999999",
                |b| number_of(b, HM, "baud"),
                115_200,
            ),
            ("supply.baud", "5", |b| number_of(b, HM, "baud"), 1_200),
            ("supply.slave", "300", |b| number_of(b, HM, "slave"), 247),
            ("supply.slave", "0", |b| number_of(b, HM, "slave"), 1),
            ("supply.timeout_ms", "1", |b| timeout(b, HM), 100),
            ("supply.timeout_ms", "99999", |b| timeout(b, HM), 5_000),
        ];
        for (name, text, read, expected) in hm_cases {
            let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
            type_number(&mut bench, name, text);
            assert_eq!(read(&bench), expected, "{name} {text}");
            assert_eq!(bench.sent_to(HM), Vec::<String>::new(), "{name} {text}");
        }
        for (text, expected) in [("1", 200), ("99999", 5_000)] {
            let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
            type_number(&mut bench, "supply.timeout_ms", text);
            assert_eq!(timeout(&bench, IPS), expected, "{text}");
            assert_eq!(bench.sent_to(IPS), Vec::<String>::new(), "{text}");
        }
    }

    /// Plus on the voltage (`Bench::click_step`), then a click on the Port list and one frame.
    fn step_and_open_the_list(bench: &mut Bench, id: &str) {
        bench.click_step(id, SupplyField::Voltage, "plus");
        bench.click("supply.port");
        bench.frame();
        assert!(list_open(bench), "{id}");
        assert!(
            !row_model(bench.inst(id), SupplyField::Voltage).active,
            "{id}"
        );
        bench.inst_mut(id).ui.active = Some(SupplyField::Voltage);
    }

    #[test]
    fn enter_and_escape_do_nothing_while_the_port_list_is_open() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            // A supply without a port has no list.
            if !bench.inst(id).info().has_port() {
                assert!(!bench.shown("supply.port"), "{id}");
                continue;
            }
            step_and_open_the_list(&mut bench, id);
            bench.key(Key::Escape);
            assert!(!list_open(&bench), "{id}");
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            step_and_open_the_list(&mut bench, id);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
    }

    #[test]
    fn with_twelve_ports_the_list_scrolls_and_the_page_stays_quiet() {
        let twelve: Vec<String> = (0..12).map(|n| format!("/dev/cu.port{n:02}")).collect();
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            // A supply without a port has no list.
            if !bench.inst(id).info().has_port() {
                assert!(!bench.shown("supply.port"), "{id}");
                continue;
            }
            let saved = port(&bench, id);
            set_ports(&mut bench, id, twelve.clone());
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.click("supply.port");
            bench.frame();
            bench.key(Key::Tab);
            bench.frames(2);
            let focused = bench.ctx().memory(|memory| memory.focused());
            let focused = focused.unwrap_or_else(|| panic!("{id}: nothing has the focus"));
            assert!(
                TextEdit::load_state(bench.ctx(), focused).is_none(),
                "{id}: a text input has the focus"
            );
            assert_eq!(controls::name_of(focused), None, "{id}");
            bench.key(Key::Enter);
            bench.key(Key::Space);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
            assert_eq!(port(&bench, id), saved, "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            set_ports(&mut bench, id, twelve.clone());
            bench.pick("supply.port", 1);
            assert_eq!(port(&bench, id), twelve[1], "{id}");
        }
    }

    #[test]
    fn the_buzzer_switch_sends_the_opposite_of_what_is_reported() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.click("supply.buzzer");
        assert_eq!(bench.sent_to(HM), ["SetBuzzer(false)"]);

        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.inst_mut(HM).data.as_mut().unwrap().buzzer = None;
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
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let info = bench.inst(id).info();
            if info.has_port() {
                bench.click_step(id, SupplyField::Voltage, "plus");
                bench.click("supply.path");
                bench.frame();
                bench.step(vec![Event::Text("x".to_string())], DT);
                bench.key(Key::Enter);
                bench.frames(2);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
                assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
                assert!(port(&bench, id).contains('x'), "{id}");
            }

            // Each number of the supply, typed in the middle of its range.
            for param in info.connection {
                let ParamKind::Number { min, max, .. } = param.kind else {
                    continue;
                };
                let (key, value) = (param.key, min + (max - min) / 2);
                let what = format!("{id} {key}");
                let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                bench.click_step(id, SupplyField::Voltage, "plus");
                bench.click(&format!("supply.{key}"));
                bench.frame();
                bench.step(vec![Event::Text(value.to_string())], DT);
                bench.key(Key::Enter);
                bench.frames(2);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
                assert!(edited(&bench, id, SupplyField::Voltage), "{what}");
                assert_eq!(number_of(&bench, id, key), value, "{what}");
            }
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
            &[DemoState::SupplyLocked][..],
            &[DemoState::SupplyWide, DemoState::SupplyLocked][..],
        ] {
            for (label, id, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                let mut names = [
                    "supply.set.ovp",
                    "supply.set.ocp",
                    "supply.set.opp",
                    "supply.side.connect",
                ]
                .map(String::from)
                .to_vec();
                // No control for a protection field the supply lacks (`assert_lacking_rows`).
                let lacks = lacking(bench.inst(id).info());
                let lacked = |key: &str| lacks.iter().any(|field| field.key() == key);
                names.retain(|name| !name.strip_prefix("supply.set.").is_some_and(lacked));
                // The controls of its settings and of its connection parameters, Unlock, and the
                // buzzer it exposes.
                names.extend(setting_controls(bench.inst(id)));
                names.extend(connection_controls(bench.inst(id).info()));
                if bench.inst(id).control != Control::Free {
                    names.push("supply.unlock".to_string());
                }
                if buzzer_shown(bench.inst(id)) {
                    names.push("supply.buzzer".to_string());
                }
                if states.contains(&DemoState::SupplyPending) {
                    for field in ["ovp", "opp"] {
                        if lacked(field) {
                            continue;
                        }
                        names.push(format!("supply.set.{field}.apply"));
                        names.push(format!("supply.set.{field}.discard"));
                    }
                }
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                assert_region_fits(&mut bench, region, &names, &what);
                assert_lacking_rows(&bench, id, &what);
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

    const LOCKED_LINES: [&str; 2] = [
        "Readings only: nobody has confirmed yet that the",
        "app sets this supply right. All outputs off skips it.",
    ];
    const UNLOCKED_LINES: [&str; 2] = [
        "Control unlocked. Check each value you set at",
        "the supply: nobody has confirmed them yet.",
    ];

    /// The rect of the first of `lines`, each painted once in the side column, each from the
    /// left edge of the one before and below it.
    fn lines_in_side(bench: &Bench, lines: [&str; 2]) -> Rect {
        let [first, second] = lines.map(|line| in_side(bench, line));
        assert!(
            (first.left() - second.left()).abs() < 0.5,
            "{first:?} {second:?}"
        );
        assert!(first.bottom() <= second.top(), "{first:?} {second:?}");
        first
    }

    /// Whether one of `lines` was painted.
    fn painted_any(bench: &Bench, lines: [&str; 2]) -> bool {
        bench
            .painted_texts()
            .iter()
            .any(|text| lines.contains(&text.as_str()))
    }

    /// The rect of the text `text` painted in the side column, the only one there.
    fn in_side(bench: &Bench, text: &str) -> Rect {
        let side = bench.rect("supply.region.side");
        let painted = bench.painted_rects().into_iter();
        let found: Vec<Rect> = painted
            .filter(|(painted, rect)| painted == text && side.contains_rect(*rect))
            .map(|(_, rect)| rect)
            .collect();
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        found[0]
    }

    /// The texts painted on the Unlock button.
    fn unlock_label(bench: &Bench) -> Vec<String> {
        bench.texts_in(bench.rect("supply.unlock"))
    }

    /// The log lines "Control unlocked" of the supply `id`.
    fn unlocked_lines(bench: &Bench, id: &str) -> usize {
        let entries = bench.app.logs.entries().iter();
        let lines =
            entries.filter(|entry| entry.source == id && entry.message == "Control unlocked");
        lines.count()
    }

    #[test]
    fn a_locked_supply_shows_its_line_and_the_unlock_button() {
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert!(bench.inst(id).live());
        assert_eq!(bench.inst(id).control, Control::Locked);
        // The line in the Connection section: below its buttons, above the Device section.
        let line = lines_in_side(&bench, LOCKED_LINES);
        let connection = in_side(&bench, "CONNECTION");
        let device = in_side(&bench, "DEVICE");
        assert!(connection.bottom() < line.top(), "{line:?}");
        let last = in_side(&bench, LOCKED_LINES[1]);
        assert!(last.bottom() < device.top(), "{last:?}");
        // Unlock right of Connect, in its row, above the line.
        let connect = bench.rect("supply.side.connect");
        let unlock = bench.rect("supply.unlock");
        assert!(unlock.left() >= connect.right(), "{unlock:?} {connect:?}");
        assert!((unlock.center().y - connect.center().y).abs() < 0.5);
        assert!(unlock.bottom() <= line.top(), "{unlock:?} {line:?}");
        assert_eq!(unlock_label(&bench), ["Unlock"]);

        // Unlocked with two clicks: nothing moves, the line and the button say so.
        // The named controls it has: it lacks OVP, OCP and OPP.
        let names = all_controls(&bench, id).into_iter();
        let names: Vec<String> = names.filter(|name| bench.shown(name)).collect();
        assert!(
            names.iter().any(|name| name == "supply.unlock"),
            "{names:?}"
        );
        assert!(names.len() > 15, "{names:?}");
        let before: Vec<Rect> = names.iter().map(|name| bench.rect(name)).collect();
        bench.click("supply.unlock");
        bench.wait(1.0);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        let after: Vec<Rect> = names.iter().map(|name| bench.rect(name)).collect();
        assert_eq!(after, before, "{names:?}");
        let unlocked = lines_in_side(&bench, UNLOCKED_LINES);
        assert_eq!(unlocked.min, line.min);
        assert!(!painted_any(&bench, LOCKED_LINES));
        assert_eq!(unlock_label(&bench), ["Unlocked"]);
        // It stays so: a click on the button does nothing.
        bench.wait(1.0);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        assert_eq!(unlocked_lines(&bench, id), 1);
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
    }

    #[test]
    fn unlock_says_on_hover_what_it_allows_and_to_check_each_value() {
        let check = "Nobody has confirmed yet that the app sets this supply right: check each \
                     value at the supply.";
        let locked = format!(
            "Click twice to let the app set this supply: the output, the setpoints, the \
             protection and the memory.\n{check}"
        );
        let armed = format!("Click again within 3 s to unlock control.\n{check}");
        let unlocked = "Control is unlocked: check each value at the supply.";
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        let texts = hover_texts(&mut bench, "supply.unlock");
        assert!(texts.contains(&locked), "{texts:?}");
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(unlock_label(&bench), ["Click again"]);
        let texts = hover_texts(&mut bench, "supply.unlock");
        assert!(texts.contains(&armed), "{texts:?}");
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        bench.frame();
        let texts = hover_texts(&mut bench, "supply.unlock");
        assert!(texts.iter().any(|text| text == unlocked), "{texts:?}");
    }

    #[test]
    fn the_connection_hint_shows_only_while_connected_and_nothing_moves() {
        let hint = "Disconnect hands control back to the front panel.";
        let size = [1440.0, 900.0];
        let connected = Bench::supply(IPS, size, &[]);
        let shown = in_side(&connected, hint);
        let device = in_side(&connected, "DEVICE");
        assert!(shown.bottom() < device.top(), "{shown:?} {device:?}");
        let mixed = Bench::supply_mixed(IPS, size);
        for (what, bench) in [
            (
                "not connected",
                Bench::supply(IPS, size, &[DemoState::SupplyOff]),
            ),
            ("failed", mixed),
        ] {
            let texts = bench.painted_texts();
            assert!(!texts.iter().any(|text| text == hint), "{what}: {texts:?}");
            // Its row stays: the Device section does not move.
            assert_eq!(in_side(&bench, "DEVICE"), device, "{what}");
        }
    }

    #[test]
    fn two_clicks_unlock_and_a_burst_does_not() {
        let id = TEST_PROFILE.id;
        let size = [1440.0, 900.0];
        let mut bench = Bench::with_extra(&TEST_PROFILE, size, &[]);
        // A click arms (a click is three frames, 0.05 s).
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(unlock_label(&bench), ["Click again"]);
        // 0.2 s after it: too soon, it arms anew.
        bench.wait(0.15 - DT);
        bench.click("supply.unlock");
        assert_eq!(bench.inst(id).control, Control::Locked);
        // 1.0 s after the first, 0.8 s after the second: unlocked, one line.
        bench.wait(0.75);
        bench.click("supply.unlock");
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        assert_eq!(unlocked_lines(&bench, id), 1);
        assert_eq!(bench.inst(id).ui.unlock_armed, None);

        // An arming is over after 3 s: a click 3.1 s after it arms anew.
        let mut bench = Bench::with_extra(&TEST_PROFILE, size, &[]);
        bench.click("supply.unlock");
        bench.wait(3.05);
        bench.frame();
        assert_eq!(unlock_label(&bench), ["Unlock"]);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(unlock_label(&bench), ["Click again"]);
        bench.wait(1.0);
        bench.click("supply.unlock");
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        assert_eq!(unlocked_lines(&bench, id), 1);
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
    }

    /// Two clicks on Unlock, 1 s apart.
    fn click_twice(bench: &mut Bench) {
        bench.click("supply.unlock");
        bench.wait(1.0);
        bench.click("supply.unlock");
        bench.frame();
    }

    #[test]
    fn the_unlock_waits_for_live_data() {
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[DemoState::SupplyOff]);
        assert!(!bench.inst(id).live());
        click_twice(&mut bench);
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(bench.inst(id).ui.unlock_armed, None);
        assert_eq!(unlock_label(&bench), ["Unlock"]);
        let texts = hover_texts(&mut bench, "supply.unlock");
        assert!(texts.iter().any(|text| text == NOT_CONNECTED), "{texts:?}");
        // The line is there while it is not connected.
        lines_in_side(&bench, LOCKED_LINES);

        // Connected, before its first report: still nothing.
        bench.deliver_connection(id, ConnectionState::Connected);
        bench.frames(2);
        assert!(!bench.inst(id).live());
        click_twice(&mut bench);
        assert_eq!(bench.inst(id).control, Control::Locked);
        // With live data two clicks unlock.
        bench.deliver_same_data(id);
        bench.frames(2);
        click_twice(&mut bench);
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        assert_eq!(unlocked_lines(&bench, id), 1);
    }

    #[test]
    fn leaving_the_page_or_losing_the_connection_disarms_unlock() {
        let id = TEST_PROFILE.id;
        let size = [1440.0, 900.0];
        // Armed, then the page is left for the Logs and shown again: a click 0.9 s after the one
        // that armed, which would unlock, arms anew.
        let mut bench = Bench::with_extra(&TEST_PROFILE, size, &[]);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(unlock_label(&bench), ["Click again"]);
        bench.app.selected = AppTab::Logs;
        bench.frame();
        bench.app.selected = AppTab::Device(id);
        bench.frame();
        assert_eq!(bench.inst(id).ui.unlock_armed, None);
        assert_eq!(unlock_label(&bench), ["Unlock"]);
        bench.wait(0.8);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(unlock_label(&bench), ["Click again"]);
        assert_eq!(unlocked_lines(&bench, id), 0);

        // Armed, then the connection ends and comes back with data: the same.
        let mut bench = Bench::with_extra(&TEST_PROFILE, size, &[]);
        bench.click("supply.unlock");
        bench.deliver_connection(id, ConnectionState::Disconnected);
        bench.frame();
        bench.deliver_connection(id, ConnectionState::Connected);
        bench.deliver_same_data(id);
        bench.frame();
        assert!(bench.inst(id).live());
        assert_eq!(bench.inst(id).ui.unlock_armed, None);
        assert_eq!(unlock_label(&bench), ["Unlock"]);
        bench.wait(0.8);
        bench.click("supply.unlock");
        bench.frame();
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(unlock_label(&bench), ["Click again"]);
        assert_eq!(unlocked_lines(&bench, id), 0);

        // Leaving and the end of the connection each drop the arming themselves: the button also
        // drops it while the supply is not live.
        let ends: [fn(&mut SupplyUi); 2] = [SupplyUi::leave, SupplyUi::reset];
        for end in ends {
            let mut ui = SupplyUi {
                unlock_armed: Some(1.0),
                ..Default::default()
            };
            end(&mut ui);
            assert_eq!(ui.unlock_armed, None);
        }
    }

    #[test]
    fn the_opp_label_has_the_note_only_on_a_supply_with_an_opp() {
        let size = [1440.0, 900.0];
        // The made-up supply has an OPP and a note: a rest on its OPP label shows the note.
        let id = TEST_PSU.id;
        let mut bench = Bench::with_extra(&TEST_PSU, size, &[]);
        let info = bench.inst(id).info();
        let note = info.note.expect("the made-up supply has a note");
        assert!(info.has(SupplyField::Opp));
        assert!(bench.shown("supply.side.opp"));
        let label = in_side(&bench, "OPP");
        let texts = bench.hover_texts(label.center());
        assert!(texts.iter().any(|text| text == note), "{texts:?}");

        // The partial test profile and the HM310T have a note but no OPP: their faded OPP label
        // shows none.
        for id in [TEST_PARTIAL_PROFILE.id, HM] {
            let mut bench = Bench::supply(id, size, &[]);
            let info = bench.inst(id).info();
            let note = info.note.expect("a note");
            assert!(!info.has(SupplyField::Opp), "{id}");
            assert!(!bench.shown("supply.side.opp"), "{id}");
            let label = in_side(&bench, "OPP");
            let texts = bench.hover_texts(label.center());
            assert!(!texts.iter().any(|text| text == note), "{id}: {texts:?}");
        }
    }

    #[test]
    fn a_free_supply_has_no_line_and_no_unlock() {
        for id in supply_ids() {
            let bench = Bench::supply(id, [1440.0, 900.0], &[]);
            if bench.inst(id).entry.status == Status::Experimental {
                // Not free: the bench unlocks it, so it has Unlock and the line that says so.
                assert_eq!(bench.inst(id).control, Control::Unlocked, "{id}");
                assert_eq!(unlock_label(&bench), ["Unlocked"], "{id}");
                lines_in_side(&bench, UNLOCKED_LINES);
                assert!(!painted_any(&bench, LOCKED_LINES), "{id}");
                continue;
            }
            assert_eq!(bench.inst(id).control, Control::Free, "{id}");
            assert!(!bench.shown("supply.unlock"), "{id}");
            for lines in [LOCKED_LINES, UNLOCKED_LINES] {
                assert!(!painted_any(&bench, lines), "{id}: {lines:?}");
            }
        }
        // The HM310T's Device section where it was before there was an Unlock: its header and
        // rows, 24 high, from 420 down (the side column starts at 96).
        let bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        for (text, centre) in [
            ("DEVICE", 436.0),
            ("Model", 464.0),
            ("Comm address", 488.0),
            ("Buzzer", 512.0),
        ] {
            let rect = in_side(&bench, text);
            let y = rect.center().y;
            assert!((y - centre).abs() < 1.0, "{text} at {y}, expected {centre}");
        }
        let buzzer = bench.rect("supply.buzzer");
        assert!((buzzer.center().y - 512.0).abs() < 0.5, "{buzzer:?}");
        assert_eq!(buzzer.right(), 1428.0);
    }
}
