//! The readouts of a supply page: voltage, current and power as large digits with headroom bars,
//! the CV and CC lamps and the energy and charge of the IPS3608, and the output switch.

use std::sync::Arc;

use eframe::egui::text::TextFormat;
use eframe::egui::{
    Align, Color32, CornerRadius, CursorIcon, Galley, Layout, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};

use super::layout::{self, Size};
use super::setpoint;
use super::values::{self, field_spec};
use super::{NOT_CONNECTED, ui_of};
use crate::app::HomeControlApp;
use crate::app::supplies::{Regulation, SupplyAction, SupplyData, SupplyField, SupplyKind};
use crate::ui::console::controls::{self, tip};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, UI_SEMIBOLD, palette};

/// Space left and right inside a readout column.
const PAD_X: f32 = 12.0;
/// The rows of a readout column from its top ("Sizes, A readout column"); the number row's
/// height is `number_row(size)`.
const PAD_TOP: f32 = 14.0;
const LABEL_ROW: f32 = 18.0;
const LABEL_GAP: f32 = 8.0;
const NUMBER_GAP: f32 = 10.0;
const BAR: f32 = 6.0;
const BAR_GAP: f32 = 5.0;
const SCALE_ROW: f32 = 13.0;
const SCALE_GAP: f32 = 8.0;
const SETPOINT_ROW: f32 = 26.0;
/// The slot of `Set` and `Limit` in the setpoint row.
const SETPOINT_LABEL: f32 = 34.0;
/// Between the digits' slot and the unit.
const UNIT_GAP: f32 = 8.0;
/// How far the setpoint tick reaches above and below the bar.
const TICK_OVERHANG: f32 = 4.0;
const LAMP_DOT: f32 = 8.0;
const LAMP_GAP: f32 = 6.0;
const STAT_WIDTH: f32 = 88.0;
const STAT_GAP: f32 = 12.0;
/// The output switch is its column shrunk by this.
const OUTPUT_INSET: f32 = 12.0;
/// Between the label, the state and the caption of the switch.
const OUTPUT_GAP: f32 = 9.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// `values::reading` of the measured value; "--" without data.
    pub digits: String,
    pub unit: &'static str,
    /// Characters the slot is made for: 6 (voltage, current), 7 (power).
    pub slot_chars: usize,
    /// The supply is not live: last values in `text3`.
    pub dim: bool,
    /// IPS3608 only: ("CV" or "CC", lit).
    pub lamp: Option<(&'static str, bool)>,
    /// `values::headroom` of the measured value in the protection value.
    pub fill: f32,
    /// Where the setpoint sits in the bar, 0 to 1; none for power or without data.
    pub tick: Option<f32>,
    /// The current bar while the IPS3608 limits the current.
    pub amber: bool,
    /// "OVP 13.00 V", "OCP 2.50 A", "OPP 60.00 W"; empty without data.
    pub scale: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadoutsModel {
    pub voltage: Readout,
    pub current: Readout,
    pub power: Readout,
    /// IPS3608: [("Energy", "2.1045 Wh"), ("Charge", "0.4213 Ah")]; HM310T: empty.
    pub stats: Vec<(&'static str, String)>,
    /// "ON", "OFF" or "--".
    pub output: &'static str,
    /// Solid green: live and reported on.
    pub output_lit: bool,
    pub caption: &'static str,
}

/// One reading: what is measured, in which unit, against which protection value, with which
/// setpoint tick.
struct Measure {
    measured: f64,
    decimals: usize,
    unit: &'static str,
    slot_chars: usize,
    protection: SupplyField,
    setpoint: Option<SupplyField>,
}

pub fn model(app: &HomeControlApp, kind: SupplyKind) -> ReadoutsModel {
    let data = app.supply_data(kind);
    let live = app.supply_live(kind);
    // Lamps and the amber bar only while the output of a live supply is on (deviation 13).
    let mode = data
        .as_ref()
        .filter(|data| live && data.output_on)
        .and_then(|data| data.regulation.clone());
    let fnirsi = kind == SupplyKind::Fnirsi;
    let cv = mode == Some(Regulation::Cv);
    let cc = mode == Some(Regulation::Cc);
    let voltage_decimals = match kind {
        SupplyKind::Hanmatek => 2,
        SupplyKind::Fnirsi => 3,
    };

    let readout = |measure: Measure, lamp: Option<(&'static str, bool)>, amber: bool| {
        let mut readout = Readout {
            digits: "--".to_string(),
            unit: measure.unit,
            slot_chars: measure.slot_chars,
            dim: !live,
            lamp,
            fill: 0.0,
            tick: None,
            amber,
            scale: String::new(),
        };
        if let Some(data) = &data {
            readout.digits = values::reading(measure.measured, measure.decimals);
            readout.fill = values::headroom(measure.measured, data.value(measure.protection));
            readout.tick = measure.setpoint.map(|setpoint| {
                values::headroom(data.value(setpoint), data.value(measure.protection))
            });
            readout.scale = scale(kind, data, measure.protection);
        }
        readout
    };
    let measured = |pick: fn(&SupplyData) -> f64| data.as_ref().map_or(f64::NAN, pick);

    let voltage = readout(
        Measure {
            measured: measured(|data| data.voltage),
            decimals: voltage_decimals,
            unit: "V",
            slot_chars: 6,
            protection: SupplyField::Ovp,
            setpoint: Some(SupplyField::Voltage),
        },
        fnirsi.then_some(("CV", cv)),
        false,
    );
    let current = readout(
        Measure {
            measured: measured(|data| data.current),
            decimals: 3,
            unit: "A",
            slot_chars: 6,
            protection: SupplyField::Ocp,
            setpoint: Some(SupplyField::Current),
        },
        fnirsi.then_some(("CC", cc)),
        cc,
    );
    let power = readout(
        Measure {
            measured: measured(|data| data.power),
            decimals: 3,
            unit: "W",
            slot_chars: 7,
            protection: SupplyField::Opp,
            setpoint: None,
        },
        None,
        false,
    );

    let stats = match kind {
        SupplyKind::Hanmatek => Vec::new(),
        SupplyKind::Fnirsi => {
            let snapshot = app.fnirsi_snapshot.as_ref();
            let metered = |value: Option<f32>, unit| {
                value.map_or_else(
                    || "--".to_string(),
                    |value| values::metered(f64::from(value), unit),
                )
            };
            vec![
                (
                    "Energy",
                    metered(snapshot.map(|snapshot| snapshot.energy_wh), "Wh"),
                ),
                (
                    "Charge",
                    metered(snapshot.map(|snapshot| snapshot.capacity_ah), "Ah"),
                ),
            ]
        }
    };

    let on = data.as_ref().map(|data| data.output_on);
    ReadoutsModel {
        voltage,
        current,
        power,
        stats,
        output: match on {
            Some(true) => "ON",
            Some(false) => "OFF",
            None => "--",
        },
        // Deviation 14: green only for what a live supply reports.
        output_lit: live && on == Some(true),
        caption: match (live, on) {
            (true, Some(true)) => "click to switch off",
            (true, _) => "click to switch on",
            (false, _) => "not connected",
        },
    }
}

/// "OVP 13.00 V": the protection value `field` with the decimals of its field.
fn scale(kind: SupplyKind, data: &SupplyData, field: SupplyField) -> String {
    let spec = field_spec(kind, field, data.limits);
    format!(
        "{} {}",
        field.label(),
        values::text(data.value(field), &spec)
    )
}

pub const CLICK_HOLD: f64 = 0.5;

/// What a click on the switch at `now` sends (deviation 27): `None` if `last_click`, the previous
/// click on the switch (sent or not), was less than `CLICK_HOLD` ago; otherwise the opposite of
/// what the supply reports.
pub fn output_click(reported_on: bool, last_click: Option<f64>, now: f64) -> Option<bool> {
    match last_click {
        Some(last) if now - last < CLICK_HOLD => None,
        _ => Some(!reported_on),
    }
}

/// The rows of a readout column.
struct Rows {
    label: Rect,
    number: Rect,
    bar: Rect,
    scale: Rect,
    setpoint: Rect,
}

fn number_row(size: Size) -> f32 {
    match size {
        Size::Large => 76.0,
        Size::Small => 56.0,
    }
}

fn rows(column: Rect, size: Size) -> Rows {
    let x = column.left() + PAD_X..=column.right() - PAD_X;
    let mut y = column.top() + PAD_TOP;
    let mut next = |height: f32, gap: f32| {
        let rect = Rect::from_x_y_ranges(x.clone(), y..=y + height);
        y += height + gap;
        rect
    };
    Rows {
        label: next(LABEL_ROW, LABEL_GAP),
        number: next(number_row(size), NUMBER_GAP),
        bar: next(BAR, BAR_GAP),
        scale: next(SCALE_ROW, SCALE_GAP),
        setpoint: next(SETPOINT_ROW, 0.0),
    }
}

/// Font size, slot width, unit size and unit slot of the digits ("Sizes").
struct Slot {
    size: f32,
    width: f32,
    unit_size: f32,
    unit_width: f32,
}

fn slot_of(size: Size, power: bool) -> Slot {
    let slot = |size, width, unit_size, unit_width| Slot {
        size,
        width,
        unit_size,
        unit_width,
    };
    match (size, power) {
        (Size::Large, false) => slot(76.0, 266.0, 26.0, 16.0),
        (Size::Large, true) => slot(56.0, 229.0, 22.0, 14.0),
        (Size::Small, false) => slot(56.0, 197.0, 22.0, 14.0),
        (Size::Small, true) => slot(44.0, 181.0, 18.0, 11.0),
    }
}

fn state_size(size: Size) -> f32 {
    match size {
        Size::Large => 44.0,
        Size::Small => 36.0,
    }
}

/// The distance from the top of `galley` to the baseline of its first row.
fn ascent(galley: &Galley) -> f32 {
    galley.rows.first().map_or(galley.size().y, |row| {
        row.rect.top()
            + row
                .glyphs
                .first()
                .map_or(row.rect.height(), |g| g.font_ascent)
    })
}

/// The readouts in `ui.max_rect()`: Voltage, Current and Power columns and the output switch, at
/// the size step `size` of the page (`layout::size` of the page width, from `supply::show`).
pub fn show(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind, size: Size) {
    let model = model(app, kind);
    let p = palette();
    let columns = layout::columns(ui.max_rect(), size);

    // The digits of all three columns sit on the baseline of the voltage digits: a line of the
    // voltage font centred in the number row.
    let number = rows(columns.voltage, size).number;
    let reference = ui.fonts(|fonts| {
        let font = theme::font(MONO_SEMIBOLD, slot_of(size, false).size);
        fonts.layout_no_wrap("0".to_string(), font, p.text)
    });
    let baseline = number.center().y - reference.size().y / 2.0 + ascent(&reference);

    let stroke = Stroke::new(1.0, p.line);
    for (name, label, column, readout) in [
        ("voltage", "Voltage", columns.voltage, &model.voltage),
        ("current", "Current", columns.current, &model.current),
        ("power", "Power", columns.power, &model.power),
    ] {
        ui.painter()
            .vline(column.right() - 0.5, column.y_range(), stroke);
        let rows = rows(column, size);
        let slot = slot_of(size, name == "power");
        label_row(ui, rows.label, name, label, readout.lamp);
        digits(ui, rows.number, &slot, baseline, name, readout);
        bar(ui, rows.bar, name, readout);
        scale_row(ui, rows.scale, readout);
        let (field, label) = match name {
            "voltage" => (SupplyField::Voltage, "Set"),
            "current" => (SupplyField::Current, "Limit"),
            _ => {
                stats(ui, rows.setpoint, &model.stats, readout.dim);
                continue;
            }
        };
        setpoint::row(app, ui, kind, field, label, SETPOINT_LABEL, rows.setpoint);
    }

    output_switch(app, ui, columns.output, size, kind, &model);
}

/// The section label at the left, the lamp at the right.
fn label_row(ui: &mut Ui, rect: Rect, name: &str, label: &str, lamp: Option<(&str, bool)>) {
    let p = palette();
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.readout.label", name))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls::section_label(&mut child, label);

    let Some((text, lit)) = lamp else {
        return;
    };
    let color = match (lit, text) {
        (false, _) => p.text3,
        (true, "CV") => p.ok,
        (true, _) => p.warn,
    };
    let dot = if lit { color } else { p.bg4 };
    let mut format = TextFormat::simple(theme::font(UI_SEMIBOLD, 10.0), color);
    format.extra_letter_spacing = 0.8;
    let galley = controls::fitted_format(ui, text, format, rect.width() / 2.0);
    let text_left = rect.right() - galley.size().x;
    let center = pos2(text_left - LAMP_GAP - LAMP_DOT / 2.0, rect.center().y);
    ui.painter().circle_filled(center, LAMP_DOT / 2.0, dot);
    let pos = pos2(text_left, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, color);
}

/// The digits right-aligned in their slot and the unit after them, both on `baseline`; registered
/// as `supply.readout.<name>`.
fn digits(ui: &Ui, row: Rect, slot: &Slot, baseline: f32, name: &str, readout: &Readout) {
    let p = palette();
    let left = row.left();
    let registered = Rect::from_min_size(
        pos2(left, row.top()),
        vec2(slot.width + UNIT_GAP + slot.unit_width, row.height()),
    );
    ui.interact(
        registered,
        controls::id(&format!("supply.readout.{name}")),
        Sense::hover(),
    );

    let color = if readout.dim { p.text3 } else { p.text };
    let chars = readout.digits.chars().count();
    let size = values::digit_size(slot.size, readout.slot_chars, chars);
    let mut format = TextFormat::simple(theme::font(MONO_SEMIBOLD, size), color);
    format.extra_letter_spacing = -0.03 * size;
    let galley = controls::fitted_format(ui, &readout.digits, format, slot.width);
    let pos = pos2(
        left + slot.width - galley.size().x,
        baseline - ascent(&galley),
    );
    ui.painter().galley(pos, galley, color);

    let font = theme::font(MONO, slot.unit_size);
    let unit = controls::fitted(ui, readout.unit, font, p.text3, slot.unit_width);
    let pos = pos2(left + slot.width + UNIT_GAP, baseline - ascent(&unit));
    ui.painter().galley(pos, unit, p.text3);
}

/// The colors of the fill and of the setpoint tick of a headroom bar. A supply that is not live
/// shows its last values dimmed (spec 8.8): the tick as the digits (`text` to `text3`), the fill
/// one step below it.
pub fn bar_colors(readout: &Readout) -> (Color32, Color32) {
    let p = palette();
    match (readout.dim, readout.amber) {
        (true, _) => (p.bg4, p.text3),
        (false, true) => (p.warn, p.text),
        (false, false) => (p.text2, p.text),
    }
}

/// The headroom bar, its fill and the setpoint tick; registered as `supply.bar.<name>`.
fn bar(ui: &Ui, rect: Rect, name: &str, readout: &Readout) {
    let p = palette();
    let (fill_color, tick_color) = bar_colors(readout);
    ui.interact(
        rect,
        controls::id(&format!("supply.bar.{name}")),
        Sense::hover(),
    );
    let painter = ui.painter();
    let radius = CornerRadius::same(3);
    painter.rect_filled(rect, radius, p.bg3);
    if readout.fill > 0.0 {
        let fill = Rect::from_min_size(rect.min, vec2(rect.width() * readout.fill, rect.height()));
        painter.rect_filled(fill, radius, fill_color);
    }
    if let Some(tick) = readout.tick {
        // Inside the bar; `max` last, so a bar narrower than the tick panics nowhere.
        let x = (rect.left() + rect.width() * tick)
            .min(rect.right() - 1.0)
            .max(rect.left() + 1.0);
        let tick = Rect::from_min_max(
            pos2(x - 1.0, rect.top() - TICK_OVERHANG),
            pos2(x + 1.0, rect.bottom() + TICK_OVERHANG),
        );
        painter.rect_filled(tick, CornerRadius::same(1), tick_color);
    }
}

/// "0" at the left and the protection value at the right; nothing without data.
fn scale_row(ui: &Ui, rect: Rect, readout: &Readout) {
    if readout.scale.is_empty() {
        return;
    }
    let p = palette();
    let font = theme::font(MONO, 10.0);
    let zero = controls::fitted(ui, "0", font.clone(), p.text3, rect.width() / 2.0);
    let y = rect.center().y - zero.size().y / 2.0;
    ui.painter().galley(pos2(rect.left(), y), zero, p.text3);
    let scale = controls::fitted(ui, &readout.scale, font, p.text3, rect.width() / 2.0);
    let pos = pos2(rect.right() - scale.size().x, y);
    ui.painter().galley(pos, scale, p.text3);
}

/// Energy and charge of the IPS3608 under the power readout: a section label over each value.
fn stats(ui: &mut Ui, row: Rect, stats: &[(&'static str, String)], dim: bool) {
    let p = palette();
    let color = if dim { p.text3 } else { p.text };
    for (index, (label, value)) in stats.iter().enumerate() {
        let left = row.left() + index as f32 * (STAT_WIDTH + STAT_GAP);
        let rect = Rect::from_min_size(pos2(left, row.top()), vec2(STAT_WIDTH, row.height()));
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("supply.readout.stat", index))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.spacing_mut().item_spacing.y = 2.0;
        controls::section_label(&mut child, label);
        let galley = controls::fitted(&child, value, theme::font(MONO, 11.5), color, STAT_WIDTH);
        let (place, _) = child.allocate_exact_size(galley.size(), Sense::hover());
        child.painter().galley(place.min, galley, color);
    }
}

/// The output switch: `supply.output`. A click on it while the supply is live sends what
/// `output_click` says.
fn output_switch(
    app: &mut HomeControlApp,
    ui: &mut Ui,
    column: Rect,
    size: Size,
    kind: SupplyKind,
    model: &ReadoutsModel,
) {
    let p = palette();
    let live = app.supply_live(kind);
    let rect = column.shrink(OUTPUT_INSET);
    let name = "supply.output";
    let mut response = ui.interact(rect, controls::id(name), Sense::CLICK);
    if live {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }

    let (fill, line, text) = if model.output_lit {
        (p.ok, p.ok, p.ok_ink)
    } else if !live {
        (p.bg2, p.line, p.text3)
    } else if response.hovered() {
        (p.bg3, p.line, p.text2)
    } else {
        (p.bg2, p.line, p.text2)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        fill,
        Stroke::new(1.0, line),
        StrokeKind::Inside,
    );

    let width = rect.width() - 16.0;
    let soft = text.gamma_multiply(0.8);
    let mut label = TextFormat::simple(theme::font(UI_SEMIBOLD, 10.0), soft);
    label.extra_letter_spacing = 0.9;
    let label = controls::fitted_format(ui, "OUTPUT", label, width);
    let state_size = state_size(size);
    let mut state = TextFormat::simple(theme::font(MONO_SEMIBOLD, state_size), text);
    state.extra_letter_spacing = 0.02 * state_size;
    let state = controls::fitted_format(ui, model.output, state, width);
    let caption = controls::fitted(ui, model.caption, theme::font(UI, 11.0), soft, width);
    let galleys: [Arc<Galley>; 3] = [label, state, caption];
    let total = galleys.iter().map(|galley| galley.size().y).sum::<f32>() + 2.0 * OUTPUT_GAP;
    let mut y = rect.center().y - total / 2.0;
    for galley in galleys {
        let height = galley.size().y;
        let pos = pos2(rect.center().x - galley.size().x / 2.0, y);
        ui.painter().galley(pos, galley, Color32::PLACEHOLDER);
        y += height + OUTPUT_GAP;
    }
    tip(ui, &[controls::id(name)], (!live).then_some(NOT_CONNECTED));

    if !response.clicked() || !live {
        return;
    }
    let Some(data) = app.supply_data(kind) else {
        return;
    };
    let now = ui.input(|input| input.time);
    let state = ui_of(app, kind);
    let send = output_click(data.output_on, state.output_clicked, now);
    state.output_clicked = Some(now);
    if let Some(on) = send {
        if on {
            state.switched_on = Some(now);
        }
        app.supply_act(kind, SupplyAction::Output(on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::ui::console::supply::layout;
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HM: SupplyKind = SupplyKind::Hanmatek;
    const IPS: SupplyKind = SupplyKind::Fnirsi;

    fn model_of(kind: SupplyKind, states: &[DemoState]) -> ReadoutsModel {
        model(&Bench::supply(kind, [1440.0, 900.0], states).app, kind)
    }

    fn digits(model: &ReadoutsModel) -> [&str; 3] {
        [
            model.voltage.digits.as_str(),
            model.current.digits.as_str(),
            model.power.digits.as_str(),
        ]
    }

    fn close(a: f32, b: f64) -> bool {
        (f64::from(a) - b).abs() < 1e-6
    }

    #[test]
    fn readouts_show_the_measured_values_with_the_decimals_of_the_supply() {
        let hm = model_of(HM, &[]);
        assert_eq!(digits(&hm), ["12.00", "0.482", "5.784"]);
        assert_eq!(
            [hm.voltage.unit, hm.current.unit, hm.power.unit],
            ["V", "A", "W"]
        );
        for readout in [&hm.voltage, &hm.current, &hm.power] {
            assert_eq!(readout.lamp, None);
        }
        assert_eq!(hm.voltage.fill, (12.0 / 13.0) as f32);
        assert_eq!(hm.voltage.tick, Some((12.0 / 13.0) as f32));
        assert_eq!(hm.voltage.scale, "OVP 13.00 V");
        assert!(close(hm.current.fill, 0.482 / 2.5), "{}", hm.current.fill);
        assert!(close(hm.current.tick.unwrap(), 2.0 / 2.5));
        assert_eq!(hm.current.scale, "OCP 2.50 A");
        assert_eq!(hm.power.tick, None);
        assert_eq!(hm.power.scale, "OPP 60.00 W");
        assert!(hm.stats.is_empty());
        assert_eq!(hm.output, "ON");
        assert!(hm.output_lit);
        assert_eq!(hm.caption, "click to switch off");

        let ips = model_of(IPS, &[]);
        assert_eq!(digits(&ips), ["4.862", "1.200", "5.834"]);
        let p = palette();
        assert_eq!(bar_colors(&ips.current), (p.warn, p.text));
        assert_eq!(ips.voltage.lamp, Some(("CV", false)));
        assert_eq!(ips.current.lamp, Some(("CC", true)));
        assert!(ips.current.amber);
        assert_eq!(ips.voltage.scale, "OVP 6.00 V");
        assert_eq!(ips.current.scale, "OCP 1.500 A");
        assert_eq!(ips.power.scale, "OPP 50.0 W");
        assert_eq!(
            ips.stats,
            [
                ("Energy", "2.1045 Wh".to_string()),
                ("Charge", "0.4213 Ah".to_string())
            ]
        );
    }

    #[test]
    fn a_supply_that_is_not_connected_shows_its_last_values_dimmed_and_no_green() {
        for kind in SupplyKind::ALL {
            let demo = model_of(kind, &[]);
            let off = model_of(kind, &[DemoState::SupplyOff]);
            assert_eq!(digits(&off), digits(&demo), "{kind:?}");
            assert!(
                off.voltage.dim && off.current.dim && off.power.dim,
                "{kind:?}"
            );
            // The bars are dimmed with the digits: the tick as the digits, the fill below it.
            let p = palette();
            for readout in [&off.voltage, &off.current, &off.power] {
                assert_eq!(bar_colors(readout), (p.bg4, p.text3), "{kind:?}");
            }
            assert_eq!(bar_colors(&demo.voltage), (p.text2, p.text), "{kind:?}");
            assert_eq!(off.output, "ON", "{kind:?}");
            assert!(!off.output_lit, "{kind:?}");
            assert_eq!(off.caption, "not connected", "{kind:?}");
            if kind == IPS {
                assert_eq!(off.voltage.lamp, Some(("CV", false)));
                assert_eq!(off.current.lamp, Some(("CC", false)));
                assert!(!off.current.amber);
            }

            let mixed = Bench::supply_mixed(kind, [1440.0, 900.0]);
            let none = model(&mixed.app, kind);
            assert_eq!(digits(&none), ["--", "--", "--"], "{kind:?}");
            for readout in [&none.voltage, &none.current, &none.power] {
                assert_eq!(readout.scale, "", "{kind:?}");
                assert_eq!(readout.tick, None, "{kind:?}");
                assert_eq!(readout.fill, 0.0, "{kind:?}");
            }
            assert_eq!(none.output, "--", "{kind:?}");
        }

        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.report_output(IPS, false);
        let switched_off = model(&bench.app, IPS);
        assert_eq!(switched_off.voltage.lamp, Some(("CV", false)));
        assert_eq!(switched_off.current.lamp, Some(("CC", false)));
        assert!(!switched_off.current.amber);
        assert_eq!(switched_off.output, "OFF");
        assert_eq!(switched_off.caption, "click to switch on");
    }

    /// Readings a supply should not be able to report.
    fn garbage(bench: &mut Bench, kind: SupplyKind) {
        match kind {
            SupplyKind::Hanmatek => {
                let hm = bench.app.hanmatek_snapshot.as_mut().unwrap();
                hm.voltage_display = 655.35;
                hm.power_display = 123456.789;
            }
            SupplyKind::Fnirsi => {
                let ips = bench.app.fnirsi_snapshot.as_mut().unwrap();
                ips.current_output = -0.002;
                ips.voltage_output = f32::NAN;
                ips.power_output = f32::INFINITY;
            }
        }
    }

    #[test]
    fn a_reading_beyond_its_slot_shrinks_and_garbage_shows_dashes() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        garbage(&mut bench, HM);
        let hm = model(&bench.app, HM);
        assert_eq!(hm.voltage.digits, "655.35");
        assert_eq!(hm.power.digits.chars().count(), 10, "{}", hm.power.digits);
        assert_eq!(hm.power.slot_chars, 7);

        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        garbage(&mut bench, IPS);
        let ips = model(&bench.app, IPS);
        assert_eq!(ips.current.digits, "-0.002");
        assert_eq!(ips.voltage.digits, "--");
        assert_eq!(ips.power.digits, "--");

        for kind in SupplyKind::ALL {
            for size in [[1200.0, 740.0], [1440.0, 900.0]] {
                for scale in [1.0, 2.0] {
                    let mut bench = Bench::supply_at(kind, size, &[], scale);
                    garbage(&mut bench, kind);
                    bench.frame();
                    assert_eq!(
                        bench.clipped(),
                        Vec::<String>::new(),
                        "{kind:?} {size:?} scale {scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_click_right_after_a_click_on_the_switch_is_ignored() {
        // No click before, or one at least 0.5 s ago: the opposite of what is reported.
        assert_eq!(output_click(true, None, 10.0), Some(false));
        assert_eq!(output_click(false, None, 10.0), Some(true));
        assert_eq!(output_click(true, Some(9.5), 10.0), Some(false));
        assert_eq!(output_click(false, Some(9.5), 10.0), Some(true));
        assert_eq!(output_click(true, Some(5.0), 10.0), Some(false));
        assert_eq!(output_click(false, Some(5.0), 10.0), Some(true));
        // Less than 0.5 s after the click before: nothing, in both directions.
        assert_eq!(output_click(true, Some(9.51), 10.0), None);
        assert_eq!(output_click(false, Some(9.51), 10.0), None);
        assert_eq!(output_click(true, Some(9.8), 10.0), None);
        assert_eq!(output_click(false, Some(9.8), 10.0), None);
    }

    fn switched_on(bench: &Bench, kind: SupplyKind) -> Option<f64> {
        bench.app.console.supplies[kind.index()].switched_on
    }

    fn now(bench: &Bench) -> f64 {
        bench.ctx().input(|input| input.time)
    }

    #[test]
    fn a_click_on_output_sends_the_opposite_of_what_the_supply_reports() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?}");
            assert_eq!(switched_on(&bench, kind), None, "{kind:?}");

            bench.report_output(kind, false);
            bench.wait(1.0);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");
            assert_eq!(switched_on(&bench, kind), Some(now(&bench)), "{kind:?}");
        }
    }

    #[test]
    fn two_clicks_before_the_readback_send_the_same_state_twice() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.output");
            bench.wait(0.6);
            bench.click("supply.output");
            assert_eq!(
                bench.sent_to(kind),
                ["SetOutput(false)", "SetOutput(false)"],
                "{kind:?}"
            );
        }
    }

    /// A click 0.2 s after the click before (a click is three frames).
    fn click_soon(bench: &mut Bench) {
        bench.wait(0.1);
        bench.click("supply.output");
    }

    /// A click 0.6 s after the click before.
    fn click_later(bench: &mut Bench) {
        bench.wait(0.6);
        bench.click("supply.output");
    }

    #[test]
    fn a_double_click_on_the_switch_counts_once() {
        for kind in SupplyKind::ALL {
            // Reported on; the readback arrives between the clicks.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.output");
            bench.report_output(kind, false);
            bench.frame();
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?}");
            click_later(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");

            // Reported off; the readback arrives between the clicks.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click("supply.output");
            bench.report_output(kind, true);
            bench.frame();
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");
            click_later(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?}");

            // Two clicks without a readback, from on and from off.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.output");
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click("supply.output");
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");
        }
    }

    #[test]
    fn an_ignored_click_on_the_switch_counts_as_the_previous_one() {
        for kind in SupplyKind::ALL {
            // Reported on, no readback. A click is three frames (0.05 s): "x s after the click
            // before" is a wait of x - 0.05 s and a click.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?}");
            // 0.2 s after: ignored.
            bench.wait(0.15);
            bench.click("supply.output");
            assert_eq!(
                bench.sent_to(kind),
                Vec::<String>::new(),
                "{kind:?} at 0.2 s"
            );
            // 0.4 s after the ignored click, 0.6 s after the first: ignored as well (deviation 27).
            bench.wait(0.35);
            bench.click("supply.output");
            assert_eq!(
                bench.sent_to(kind),
                Vec::<String>::new(),
                "{kind:?} at 0.6 s"
            );
            // 0.6 s after that one: sent once more.
            bench.wait(0.55);
            bench.click("supply.output");
            assert_eq!(
                bench.sent_to(kind),
                ["SetOutput(false)"],
                "{kind:?} at 1.2 s"
            );
        }
    }

    #[test]
    fn the_output_switch_does_nothing_while_the_supply_is_not_live() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?} off");

            let mut bench = Bench::supply_mixed(kind, [1440.0, 900.0]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?} mixed");
        }
    }

    #[test]
    fn the_readouts_fit_at_every_size_and_scale() {
        let names = [
            "supply.readout.voltage",
            "supply.readout.current",
            "supply.readout.power",
            "supply.bar.voltage",
            "supply.bar.current",
            "supply.bar.power",
            "supply.output",
        ];
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyTrip][..],
            &[DemoState::SupplyOff][..],
        ] {
            for (label, _, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, "supply.region.readouts", &names, &what);
                let region = bench.rect("supply.region.readouts");
                let page_width = bench.ctx().screen_rect().width();
                let columns = layout::columns(region, layout::size(page_width));
                for (name, column) in [
                    ("voltage", columns.voltage),
                    ("current", columns.current),
                    ("power", columns.power),
                ] {
                    for control in ["readout", "bar"] {
                        let rect = bench.rect(&format!("supply.{control}.{name}"));
                        assert!(
                            column.contains_rect(rect),
                            "{what}: supply.{control}.{name} at {rect:?} leaves {column:?}"
                        );
                    }
                }
            }
        }
    }
}
