//! The readouts of a supply page: voltage, current and power as large digits with headroom bars,
//! the CV and CC lamps of a supply that reports its regulation mode, the energy and charge of one
//! that counts them, and the output switch.

use std::sync::Arc;

use eframe::egui::text::TextFormat;
use eframe::egui::{
    Align, Color32, CornerRadius, CursorIcon, Galley, Layout, Rect, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};

use super::instrument::SupplyInstrument;
use super::layout::{self, Size};
use super::setpoint;
use super::values;
use super::write_blocked;
use crate::app::instrument::Shell;
use crate::kinds::supply::{Regulation, SupplyAction, SupplyData, SupplyField, SupplyInfo};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, DigitSlot, tip};
use crate::ui::console::format::reading;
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
    /// `format::reading` of the measured value; "--" without data.
    pub digits: String,
    pub unit: &'static str,
    /// Characters the slot is made for: 6 (voltage, current), 7 (power).
    pub slot_chars: usize,
    /// The supply is not live, or its last poll failed: last values in `text3`.
    pub dim: bool,
    /// A supply with a regulation mode only: ("CV" or "CC", lit).
    pub lamp: Option<(&'static str, bool)>,
    /// `values::headroom` of the measured value in the protection value, or in the limit of the
    /// quantity for a supply that lacks the protection field.
    pub fill: f32,
    /// Where the setpoint sits in the bar, 0 to 1; none for power or without data.
    pub tick: Option<f32>,
    /// The current bar while the supply limits the current (CC).
    pub amber: bool,
    /// "OVP 13.00 V", "OCP 2.50 A", "OPP 60.00 W"; "max 30 V" for a supply that lacks the
    /// protection field; empty without data.
    pub scale: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadoutsModel {
    pub voltage: Readout,
    pub current: Readout,
    pub power: Readout,
    /// A supply with totals: [("Energy", "2.1045 Wh"), ("Charge", "0.4213 Ah")]; else empty.
    pub stats: Vec<(&'static str, String)>,
    /// "ON", "OFF" or "--".
    pub output: &'static str,
    /// Solid green: live and reported on, also in readings only.
    pub output_lit: bool,
    /// What a click does: "click to switch off" or "click to switch on"; while the supply is not
    /// live "last reported state" under the state it reported before, else "not connected";
    /// "readings only" while it is live and locked.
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

pub(crate) fn model(supply: &SupplyInstrument) -> ReadoutsModel {
    let info = supply.info();
    let data = supply.data.clone();
    let live = supply.live();
    // Lamps and the amber bar only while the output of a live supply is on: with the output off
    // nothing regulates.
    let mode = data
        .as_ref()
        .filter(|data| live && data.output_on)
        .and_then(|data| data.regulation.clone());
    let lamps = info.has_regulation;
    let cv = mode == Some(Regulation::Cv);
    let cc = mode == Some(Regulation::Cc);
    let [voltage_decimals, current_decimals, power_decimals] = info.readout_decimals;

    let readout = |measure: Measure, lamp: Option<(&'static str, bool)>, amber: bool| {
        let mut readout = Readout {
            digits: "--".to_string(),
            unit: measure.unit,
            slot_chars: measure.slot_chars,
            dim: !live || supply.stale,
            lamp,
            fill: 0.0,
            tick: None,
            amber,
            scale: String::new(),
        };
        if let Some(data) = &data {
            let top = bar_top(info, data, measure.protection);
            readout.digits = reading(measure.measured, measure.decimals);
            readout.fill = values::headroom(measure.measured, top);
            readout.tick = measure
                .setpoint
                .map(|setpoint| values::headroom(data.value(setpoint), top));
            readout.scale = scale(info, data, measure.protection);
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
        lamps.then_some(("CV", cv)),
        false,
    );
    let current = readout(
        Measure {
            measured: measured(|data| data.current),
            decimals: current_decimals,
            unit: "A",
            slot_chars: 6,
            protection: SupplyField::Ocp,
            setpoint: Some(SupplyField::Current),
        },
        lamps.then_some(("CC", cc)),
        cc,
    );
    let power = readout(
        Measure {
            measured: measured(|data| data.power),
            decimals: power_decimals,
            unit: "W",
            slot_chars: 7,
            protection: SupplyField::Opp,
            setpoint: None,
        },
        None,
        false,
    );

    let stats = if info.has_totals {
        let totals = data.as_ref().and_then(|data| data.totals);
        let metered = |value: Option<f64>, unit| {
            value.map_or_else(|| "--".to_string(), |value| values::metered(value, unit))
        };
        vec![
            (
                "Energy",
                metered(totals.map(|totals| totals.energy_wh), "Wh"),
            ),
            (
                "Charge",
                metered(totals.map(|totals| totals.charge_ah), "Ah"),
            ),
        ]
    } else {
        Vec::new()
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
        // Green only for what a live supply reports: a last state from before a disconnect is
        // no output that is on now.
        output_lit: live && on == Some(true),
        caption: match (live, supply.writable(), on) {
            (false, _, Some(_)) => "last reported state",
            (false, _, None) => "not connected",
            (true, false, _) => "readings only",
            (true, true, Some(true)) => "click to switch off",
            (true, true, _) => "click to switch on",
        },
    }
}

/// What a bar fills up to: the protection value `field`, or the limit of its quantity that the
/// data reports for a supply that lacks the field.
fn bar_top(info: &SupplyInfo, data: &SupplyData, field: SupplyField) -> f64 {
    if info.has(field) {
        data.value(field)
    } else {
        info.field_spec(field, data.limits).max
    }
}

/// "OVP 13.00 V": the protection value `field` with the decimals of its field; "max 30 V", the
/// limit of its quantity as the header writes it, for a supply that lacks the field.
fn scale(info: &SupplyInfo, data: &SupplyData, field: SupplyField) -> String {
    let spec = info.field_spec(field, data.limits);
    if !info.has(field) {
        return format!("max {} {}", values::plain(spec.max, 2), spec.unit);
    }
    format!(
        "{} {}",
        field.label(),
        values::text(data.value(field), &spec)
    )
}

/// What a click on the switch at `now` sends: `None` if `last_click`, the previous click on the
/// switch (sent or not), was less than `arming::CLICK_HOLD` ago (`arming::too_soon`); otherwise
/// the opposite of what the supply reports. So a double click counts once, whenever the readback
/// arrives: without the hold, a readback between its clicks would let the second toggle back, and
/// a double click from off would send a short pulse to the load.
pub fn output_click(reported_on: bool, last_click: Option<f64>, now: f64) -> Option<bool> {
    if arming::too_soon(last_click, now) {
        None
    } else {
        Some(!reported_on)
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

/// Font size, slot width, unit size and unit slot of the digits.
fn slot_of(size: Size, power: bool) -> DigitSlot {
    let slot = |size, width, unit_size, unit_width| DigitSlot {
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

/// The readouts in `ui.max_rect()`: Voltage, Current and Power columns and the output switch, at
/// the size step `size` of the page (`layout::size` of the page width, from `supply::show`).
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui, size: Size) {
    let model = model(inst);
    let p = palette();
    let columns = layout::columns(ui.max_rect(), size);

    // The digits of all three columns sit on the baseline of the voltage digits: a line of the
    // voltage font centred in the number row.
    let number = rows(columns.voltage, size).number;
    let (_, baseline) = controls::digit_line(ui, number.y_range(), slot_of(size, false).size);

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
        setpoint::row(inst, shell, ui, field, label, SETPOINT_LABEL, rows.setpoint);
    }

    output_switch(inst, shell, ui, columns.output, size, &model);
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
fn digits(ui: &Ui, row: Rect, slot: &DigitSlot, baseline: f32, name: &str, readout: &Readout) {
    let p = palette();
    let left = row.left();
    let registered = Rect::from_min_size(pos2(left, row.top()), vec2(slot.span(), row.height()));
    ui.interact(
        registered,
        controls::id(&format!("supply.readout.{name}")),
        Sense::hover(),
    );

    let color = if readout.dim { p.text3 } else { p.text };
    let (at, chars) = (pos2(left, baseline), readout.slot_chars);
    let (digits, unit) = (&readout.digits, readout.unit);
    controls::digits_and_unit(ui, at, slot, chars, digits, unit, color);
}

/// The colors of the fill and of the setpoint tick of a headroom bar. A supply that is not live
/// shows its last values dimmed, so that they do not pass for current ones: the tick as the digits
/// (`text` to `text3`), the fill one step below it.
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

/// Energy and charge under the power readout: a section label over each value.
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

/// The output switch: `supply.output`. A click on it while the supply is writable sends what
/// `output_click` says; in readings only it shows the reported state and does nothing.
fn output_switch(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    column: Rect,
    size: Size,
    model: &ReadoutsModel,
) {
    let p = palette();
    let live = inst.live();
    let writable = inst.writable();
    let rect = column.shrink(OUTPUT_INSET);
    let name = "supply.output";
    let mut response = ui.interact(rect, controls::id(name), Sense::CLICK);
    if writable {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }

    let (fill, line, text) = if model.output_lit {
        (p.ok, p.ok, p.ok_ink)
    } else if !live {
        (p.bg2, p.line, p.text3)
    } else if writable && response.hovered() {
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
    tip(ui, &[controls::id(name)], write_blocked(inst));

    if !response.clicked() || !writable {
        return;
    }
    let Some(output_on) = inst.data.as_ref().map(|data| data.output_on) else {
        return;
    };
    let now = ui.input(|input| input.time);
    let state = &mut inst.ui;
    let send = output_click(output_on, state.output_clicked, now);
    state.output_clicked = Some(now);
    if let Some(on) = send {
        if on {
            state.switched_on = Some(now);
        }
        inst.act(shell, SupplyAction::Output(on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::logging::LogLevel;
    use crate::kinds::supply::worker::SupplyEvent;
    use crate::ui::console::supply::layout;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_BARE, TEST_PROFILE, TEST_PSU,
        assert_region_fits, supply_benches, supply_ids,
    };

    fn model_of(id: &str, states: &[DemoState]) -> ReadoutsModel {
        model(Bench::supply(id, [1440.0, 900.0], states).inst(id))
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
        // The HM310T has no OPP: the power's bar goes up to its 300 W limit.
        assert_eq!(hm.power.tick, None);
        assert!(close(hm.power.fill, 5.784 / 300.0), "{}", hm.power.fill);
        assert_eq!(hm.power.scale, "max 300 W");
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
    fn a_bar_whose_protection_field_the_supply_lacks_reaches_up_to_the_limit() {
        // The bare supply lacks OVP and OPP and has OCP: 12 V set and measured, 1 A limit, 0.5 A
        // measured, OCP 1.5 A, 6 W; it reports the limits 30 V, 5 A and 150 W.
        let id = TEST_BARE.id;
        let mut bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[]);
        let bare = model(bench.inst(id));
        let volts = &bare.voltage;
        assert_eq!(volts.scale, "max 30 V");
        assert!(close(volts.fill, 12.0 / 30.0), "{}", volts.fill);
        assert!(close(volts.tick.unwrap(), 12.0 / 30.0));
        assert_eq!(bare.power.scale, "max 150 W");
        assert!(close(bare.power.fill, 6.0 / 150.0), "{}", bare.power.fill);
        assert_eq!(bare.power.tick, None);
        // The OCP it has scales its bar as on every other supply.
        assert_eq!(bare.current.scale, "OCP 1.500 A");
        assert!(close(bare.current.fill, 0.5 / 1.5), "{}", bare.current.fill);
        assert!(close(bare.current.tick.unwrap(), 1.0 / 1.5));

        // The limit is the one the data reports.
        bench.inst_mut(id).data.as_mut().unwrap().limits.voltage = 24.5;
        let bare = model(bench.inst(id));
        let volts = &bare.voltage;
        assert_eq!(volts.scale, "max 24.5 V");
        assert!(close(volts.fill, 12.0 / 24.5), "{}", volts.fill);
        assert!(close(volts.tick.unwrap(), 12.0 / 24.5));
    }

    #[test]
    fn the_readouts_take_their_decimals_from_the_contract() {
        for (id, voltage) in [(HM, "12.00"), (IPS, "4.862")] {
            let bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert_eq!(model(bench.inst(id)).voltage.digits, voltage, "{id}");
        }
        // A made-up supply with decimals of its own for all three: 1, 2 and 2.
        let bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[]);
        assert_eq!(
            digits(&model(bench.inst(TEST_PSU.id))),
            ["5.0", "0.25", "1.25"]
        );
    }

    #[test]
    fn a_supply_that_is_not_connected_shows_its_last_values_dimmed_and_no_green() {
        for id in REAL_SUPPLIES {
            let demo = model_of(id, &[]);
            let off = model_of(id, &[DemoState::SupplyOff]);
            assert_eq!(digits(&off), digits(&demo), "{id}");
            assert!(off.voltage.dim && off.current.dim && off.power.dim, "{id}");
            // The bars are dimmed with the digits: the tick as the digits, the fill below it.
            let p = palette();
            for readout in [&off.voltage, &off.current, &off.power] {
                assert_eq!(bar_colors(readout), (p.bg4, p.text3), "{id}");
            }
            assert_eq!(bar_colors(&demo.voltage), (p.text2, p.text), "{id}");
            assert_eq!(off.output, "ON", "{id}");
            assert!(!off.output_lit, "{id}");
            // The state is the one reported before the connection ended.
            assert_eq!(off.caption, "last reported state", "{id}");
            if id == IPS {
                assert_eq!(off.voltage.lamp, Some(("CV", false)));
                assert_eq!(off.current.lamp, Some(("CC", false)));
                assert!(!off.current.amber);
            }

            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
            let none = model(mixed.inst(id));
            assert_eq!(digits(&none), ["--", "--", "--"], "{id}");
            for readout in [&none.voltage, &none.current, &none.power] {
                assert_eq!(readout.scale, "", "{id}");
                assert_eq!(readout.tick, None, "{id}");
                assert_eq!(readout.fill, 0.0, "{id}");
            }
            assert_eq!(none.output, "--", "{id}");
            assert_eq!(none.caption, "not connected", "{id}");
        }

        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.report_output(IPS, false);
        let switched_off = model(bench.inst(IPS));
        assert_eq!(switched_off.voltage.lamp, Some(("CV", false)));
        assert_eq!(switched_off.current.lamp, Some(("CC", false)));
        assert!(!switched_off.current.amber);
        assert_eq!(switched_off.output, "OFF");
        assert_eq!(switched_off.caption, "click to switch on");
    }

    /// Readings a supply should not be able to report.
    fn garbage(bench: &mut Bench, id: &str) {
        match id {
            HM => {
                let hm = bench.inst_mut(HM).data.as_mut().unwrap();
                hm.voltage = f64::from(655.35_f32);
                hm.power = f64::from(123_456.79_f32);
            }
            IPS => {
                let ips = bench.inst_mut(IPS).data.as_mut().unwrap();
                ips.current = f64::from(-0.002_f32);
                ips.voltage = f64::NAN;
                ips.power = f64::INFINITY;
            }
            _ => unreachable!("{id}"),
        }
    }

    #[test]
    fn a_reading_beyond_its_slot_shrinks_and_garbage_shows_dashes() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        garbage(&mut bench, HM);
        let hm = model(bench.inst(HM));
        assert_eq!(hm.voltage.digits, "655.35");
        assert_eq!(hm.power.digits.chars().count(), 10, "{}", hm.power.digits);
        assert_eq!(hm.power.slot_chars, 7);

        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        garbage(&mut bench, IPS);
        let ips = model(bench.inst(IPS));
        assert_eq!(ips.current.digits, "-0.002");
        assert_eq!(ips.voltage.digits, "--");
        assert_eq!(ips.power.digits, "--");

        for id in REAL_SUPPLIES {
            for size in [[1200.0, 740.0], [1440.0, 900.0]] {
                for scale in [1.0, 2.0] {
                    let mut bench = Bench::supply_at(id, size, &[], scale);
                    garbage(&mut bench, id);
                    bench.frame();
                    assert_eq!(
                        bench.clipped(),
                        Vec::<String>::new(),
                        "{id} {size:?} scale {scale}"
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

    fn switched_on(bench: &Bench, id: &str) -> Option<f64> {
        bench.inst(id).ui.switched_on
    }

    fn now(bench: &Bench) -> f64 {
        bench.ctx().input(|input| input.time)
    }

    #[test]
    fn a_click_on_output_sends_the_opposite_of_what_the_supply_reports() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");
            assert_eq!(switched_on(&bench, id), None, "{id}");

            bench.report_output(id, false);
            bench.wait(1.0);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");
            assert_eq!(switched_on(&bench, id), Some(now(&bench)), "{id}");
        }
    }

    #[test]
    fn two_clicks_before_the_readback_send_the_same_state_twice() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.output");
            bench.wait(0.6);
            bench.click("supply.output");
            assert_eq!(
                bench.sent_to(id),
                ["SetOutput(false)", "SetOutput(false)"],
                "{id}"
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
        for id in supply_ids() {
            // Reported on; the readback arrives between the clicks.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.output");
            bench.report_output(id, false);
            bench.frame();
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");
            click_later(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");

            // Reported off; the readback arrives between the clicks.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, false);
            bench.frame();
            bench.click("supply.output");
            bench.report_output(id, true);
            bench.frame();
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");
            click_later(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");

            // Two clicks without a readback, from on and from off.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.output");
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, false);
            bench.frame();
            bench.click("supply.output");
            click_soon(&mut bench);
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");
        }
    }

    #[test]
    fn an_ignored_click_on_the_switch_counts_as_the_previous_one() {
        for id in supply_ids() {
            // Reported on, no readback. A click is three frames (0.05 s): "x s after the click
            // before" is a wait of x - 0.05 s and a click.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id}");
            // 0.2 s after: ignored.
            bench.wait(0.15);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} at 0.2 s");
            // 0.4 s after the ignored click, 0.6 s after the first: ignored as well, since an
            // ignored click counts as the previous one.
            bench.wait(0.35);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} at 0.6 s");
            // 0.6 s after that one: sent once more.
            bench.wait(0.55);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id} at 1.2 s");
        }
    }

    #[test]
    fn a_failed_poll_dims_the_readings_until_the_next_data() {
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let logged = bench.app.logs.entries().len();
            let failed = "no answer from the supply".to_string();
            bench.deliver(id, SupplyEvent::PollFailed(failed));
            bench.frames(2);
            // Still connected, with the readings of the last good poll, dimmed.
            assert!(bench.inst(id).live(), "{id}");
            let stale = model(bench.inst(id));
            assert_eq!(digits(&stale), digits(&model_of(id, &[])), "{id}");
            assert!(
                stale.voltage.dim && stale.current.dim && stale.power.dim,
                "{id}"
            );
            let entries = bench.app.logs.entries().iter().skip(logged);
            let lines: Vec<(&str, LogLevel, &str)> = entries
                .map(|entry| (entry.source.as_str(), entry.level, entry.message.as_str()))
                .collect();
            let line = "Poll failed: no answer from the supply";
            assert_eq!(lines, [(id, LogLevel::Error, line)], "{id}");

            bench.deliver_same_data(id);
            bench.frames(2);
            let fresh = model(bench.inst(id));
            assert!(
                !fresh.voltage.dim && !fresh.current.dim && !fresh.power.dim,
                "{id}"
            );
        }
    }

    #[test]
    fn the_output_switch_does_nothing_while_the_supply_is_not_live() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} off");

            let mut bench = Bench::supply_mixed(id, [1440.0, 900.0]);
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} mixed");
        }
    }

    #[test]
    fn the_switch_says_readings_only_while_locked() {
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        let locked = model(bench.inst(id));
        // The state is a reading: "ON" in green while the supply is live.
        assert_eq!((locked.output, locked.caption), ("ON", "readings only"));
        assert!(locked.output_lit);
        let switch = bench.rect("supply.output");
        let texts = bench.texts_in(switch);
        assert!(
            texts.iter().any(|text| text == "readings only"),
            "{texts:?}"
        );
        // A click sends nothing and counts as no click on the switch.
        bench.click("supply.output");
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
        assert_eq!(bench.inst(id).ui.output_clicked, None);

        bench.report_output(id, false);
        assert_eq!(model(bench.inst(id)).caption, "readings only");
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert_eq!(model(bench.inst(id)).caption, "click to switch on");
        bench.report_output(id, true);
        assert_eq!(model(bench.inst(id)).caption, "click to switch off");

        // Not live, locked: "last reported state", as every supply that is not live.
        let off = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[DemoState::SupplyOff]);
        let off = model(off.inst(id));
        assert_eq!((off.output, off.caption), ("ON", "last reported state"));
        assert!(!off.output_lit);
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
            &[DemoState::SupplyLocked][..],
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
