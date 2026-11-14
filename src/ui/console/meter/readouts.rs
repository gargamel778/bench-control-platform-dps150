//! The readouts of the meter page: voltage, current and power as large digits; D+, D- and the
//! temperature as rows next to them.

use std::sync::Arc;

use eframe::egui::text::TextFormat;
use eframe::egui::{Color32, Galley, Rangef, Rect, Sense, Stroke, Ui, pos2};

use super::layout::{self, Size};
use crate::app::HomeControlApp;
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::Fnb58Reading;
use crate::ui::console::controls::{self, ascent};
use crate::ui::console::supply::values::{digit_size, reading};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, palette};
use crate::ui::console::widgets::{paint_from, slot};

/// The characters the slot of the large digits is made for: `48.0000`, `480.000`.
pub const SLOT_CHARS: usize = 7;

/// Space left and right inside a column.
const PAD_X: f32 = 12.0;
/// The rows of a readout column above the number row ("Sizes, A readout column").
const PAD_TOP: f32 = 14.0;
const LABEL_ROW: f32 = 18.0;
const LABEL_GAP: f32 = 8.0;
/// Between the digits' slot and the unit.
const UNIT_GAP: f32 = 8.0;
/// Letter spacing of the digits, times their size.
const DIGIT_SPACING: f32 = -0.03;
/// The rows of the extra column, the slot of a label and the slot of a value ("Extra column").
const EXTRA_ROW: f32 = 26.0;
const EXTRA_LABEL: f32 = 80.0;
const EXTRA_VALUE: f32 = 70.0;

/// The number row of a readout column at one size step.
struct NumberRow {
    /// Size of the digits, and the height of the row.
    digits: f32,
    /// The digits are right-aligned in a slot this wide.
    slot: f32,
    /// Size of the unit, and the width of its slot.
    unit: f32,
    unit_slot: f32,
}

const LARGE: NumberRow = NumberRow {
    digits: 56.0,
    slot: 226.0,
    unit: 22.0,
    unit_slot: 14.0,
};
const SMALL: NumberRow = NumberRow {
    digits: 44.0,
    slot: 179.0,
    unit: 18.0,
    unit_slot: 11.0,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// `reading(value, decimals)`; "--" without a reading.
    pub digits: String,
    pub unit: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadoutsModel {
    /// 4, 4 and 3 decimals (spec 9.2).
    pub voltage: Readout,
    pub current: Readout,
    pub power: Readout,
    /// ("D+", "0.602 V"), ("D-", "0.598 V"), ("Temperature", "27.4 °C"); "--" without a reading.
    pub extra: [(&'static str, String); 3],
    /// A reading is shown and the meter is not connected.
    pub dim: bool,
}

pub fn model(app: &HomeControlApp) -> ReadoutsModel {
    let shown = app.fnb58_reading.as_ref();
    // Without a reading every value is NaN, which `reading` writes as "--".
    let value = |pick: fn(&Fnb58Reading) -> f64| shown.map_or(f64::NAN, pick);
    let readout = |pick, decimals, unit| Readout {
        digits: reading(value(pick), decimals),
        unit,
    };
    ReadoutsModel {
        voltage: readout(|r| r.voltage, 4, "V"),
        current: readout(|r| r.current, 4, "A"),
        power: readout(|r| r.power, 3, "W"),
        extra: [
            ("D+", with_unit(value(|r| r.dp), 3, "V")),
            ("D-", with_unit(value(|r| r.dn), 3, "V")),
            (
                "Temperature",
                with_unit(value(|r| r.temperature), 1, "\u{00B0}C"),
            ),
        ],
        dim: shown.is_some() && app.fnb58_connection != ConnectionState::Connected,
    }
}

/// "0.602 V": `reading(value, decimals)` and `unit`; "--" if `value` is not finite.
fn with_unit(value: f64, decimals: usize, unit: &str) -> String {
    if value.is_finite() {
        format!("{} {unit}", reading(value, decimals))
    } else {
        "--".to_string()
    }
}

/// The readouts in `ui.max_rect()`: Voltage, Current and Power columns, each with a line at its
/// right edge, and the extra column, at the size step `size` of the page (`layout::size` of the
/// page width, from `meter::show`).
pub fn show(app: &HomeControlApp, ui: &mut Ui, size: Size) {
    let model = model(app);
    let p = palette();
    let number_row = match size {
        Size::Large => &LARGE,
        Size::Small => &SMALL,
    };
    let columns = layout::columns(ui.max_rect());
    let color = if model.dim { p.text3 } else { p.text };

    // The three number rows lie at the same height: one line of the digit font centred in them
    // gives every reading its baseline and the height of its slot.
    let number_top = columns.voltage.top() + PAD_TOP + LABEL_ROW + LABEL_GAP;
    let (line, baseline) = digit_line(ui, number_top, number_row.digits);

    let stroke = Stroke::new(1.0, p.line);
    for (name, label, column, readout) in [
        ("voltage", "Voltage", columns.voltage, &model.voltage),
        ("current", "Current", columns.current, &model.current),
        ("power", "Power", columns.power, &model.power),
    ] {
        ui.painter()
            .vline(column.right() - 0.5, column.y_range(), stroke);
        let left = column.left() + PAD_X;
        let label_row = Rect::from_x_y_ranges(
            left..=column.right() - PAD_X,
            Rangef::new(column.top() + PAD_TOP, column.top() + PAD_TOP + LABEL_ROW),
        );
        slot(ui, label_row, ("meter.readout.label", name), true, |ui| {
            controls::section_label(ui, label)
        });
        let right = left + number_row.slot + UNIT_GAP + number_row.unit_slot;
        let digits_and_unit = Rect::from_x_y_ranges(left..=right, line);
        let id = controls::id(&format!("meter.readout.{name}"));
        ui.interact(digits_and_unit, id, Sense::hover());
        number(ui, left, baseline, number_row, readout, color);
    }

    extra(ui, columns.extra, &model.extra, color);
}

/// The line of the digit font at `size` centred in the number row that starts at `top` and is
/// `size` high: its vertical range and its baseline. A reading drawn smaller on that baseline stays
/// inside the line.
fn digit_line(ui: &Ui, top: f32, size: f32) -> (Rangef, f32) {
    let font = theme::font(MONO_SEMIBOLD, size);
    let zero = ui
        .painter()
        .layout_no_wrap("0".to_owned(), font, Color32::PLACEHOLDER);
    let height = zero.size().y;
    let line_top = top + (size - height) / 2.0;
    (
        Rangef::new(line_top, line_top + height),
        line_top + ascent(&zero),
    )
}

/// The digits of `readout` right-aligned in the slot that starts at `left`, a reading of more than
/// `SLOT_CHARS` characters smaller (`digit_size`); the unit after the slot. Both on `baseline`.
fn number(ui: &Ui, left: f32, baseline: f32, row: &NumberRow, readout: &Readout, color: Color32) {
    let size = digit_size(row.digits, SLOT_CHARS, readout.digits.chars().count());
    let mut format = TextFormat::simple(theme::font(MONO_SEMIBOLD, size), color);
    format.extra_letter_spacing = DIGIT_SPACING * size;
    let digits = controls::fitted_format(ui, &readout.digits, format, row.slot);
    on_baseline(ui, left + row.slot - digits.size().x, baseline, digits);

    let font = theme::font(MONO, row.unit);
    let unit = controls::fitted(ui, readout.unit, font, palette().text3, row.unit_slot);
    on_baseline(ui, left + row.slot + UNIT_GAP, baseline, unit);
}

/// `galley` from `x`, with the baseline of its first row on `baseline`.
fn on_baseline(ui: &Ui, x: f32, baseline: f32, galley: Arc<Galley>) {
    let pos = pos2(x, baseline - ascent(&galley));
    ui.painter().galley(pos, galley, palette().text);
}

/// D+, D- and the temperature in `column`: three rows centred in its height, registered together
/// as `meter.readout.extra`; in each the label at the left and the value right-aligned.
fn extra(ui: &Ui, column: Rect, rows: &[(&'static str, String); 3], color: Color32) {
    let p = palette();
    let height = EXTRA_ROW * rows.len() as f32;
    let area = Rect::from_x_y_ranges(
        column.left() + PAD_X..=column.right() - PAD_X,
        Rangef::new(
            column.center().y - height / 2.0,
            column.center().y + height / 2.0,
        ),
    );
    ui.interact(area, controls::id("meter.readout.extra"), Sense::hover());
    for (index, (label, value)) in rows.iter().enumerate() {
        let top = area.top() + index as f32 * EXTRA_ROW;
        let row = Rect::from_x_y_ranges(area.x_range(), Rangef::new(top, top + EXTRA_ROW));
        let font = theme::font(UI, 12.0);
        paint_from(
            ui,
            row,
            controls::fitted(ui, label, font, p.text3, EXTRA_LABEL),
        );
        let value = controls::fitted(ui, value, theme::font(MONO, 12.0), color, EXTRA_VALUE);
        // Right-aligned: the value starts its own width before the row's right edge.
        let left = row.right() - value.size().x;
        paint_from(
            ui,
            Rect::from_x_y_ranges(left..=row.right(), row.y_range()),
            value,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::fnb58::runtime::Fnb58Event;
    use crate::ui::console::testing::{Bench, Driver, SIZES, assert_region_fits, meter_benches};

    const CONTROLS: [&str; 4] = [
        "meter.readout.voltage",
        "meter.readout.current",
        "meter.readout.power",
        "meter.readout.extra",
    ];

    /// The largest voltage the protocol can carry: `u32::MAX` in steps of 10 uV.
    const LARGEST: f64 = 42949.67295;

    fn model_of(states: &[DemoState]) -> ReadoutsModel {
        model(&Bench::meter([1440.0, 900.0], states).app)
    }

    fn digits(model: &ReadoutsModel) -> [&str; 3] {
        [
            model.voltage.digits.as_str(),
            model.current.digits.as_str(),
            model.power.digits.as_str(),
        ]
    }

    fn extra_values(model: &ReadoutsModel) -> [&str; 3] {
        model.extra.each_ref().map(|(_, value)| value.as_str())
    }

    #[test]
    fn readouts_show_the_decimals_of_the_spec() {
        let demo = model_of(&[]);
        assert_eq!(digits(&demo), ["5.0812", "0.4213", "2.141"]);
        assert_eq!(
            [demo.voltage.unit, demo.current.unit, demo.power.unit],
            ["V", "A", "W"]
        );
        assert_eq!(
            demo.extra,
            [
                ("D+", "0.602 V".to_string()),
                ("D-", "0.598 V".to_string()),
                ("Temperature", "27.4 \u{00B0}C".to_string()),
            ]
        );
        assert!(!demo.dim);

        let wide = model_of(&[DemoState::MeterWide]);
        assert_eq!(digits(&wide), ["48.0000", "10.0000", "480.000"]);
        assert_eq!(
            extra_values(&wide),
            ["3.300 V", "3.300 V", "100.0 \u{00B0}C"]
        );
        assert!(!wide.dim);
    }

    #[test]
    fn without_a_reading_the_readouts_show_dashes() {
        let none = model(&Bench::meter_mixed([1440.0, 900.0]).app);
        assert_eq!(digits(&none), ["--", "--", "--"]);
        assert_eq!(
            [none.voltage.unit, none.current.unit, none.power.unit],
            ["V", "A", "W"]
        );
        assert_eq!(
            none.extra.each_ref().map(|(label, _)| *label),
            ["D+", "D-", "Temperature"]
        );
        assert_eq!(extra_values(&none), ["--", "--", "--"]);
        assert!(!none.dim, "no reading is shown, so none is dimmed");
    }

    #[test]
    fn a_meter_that_is_not_connected_shows_its_last_values_dimmed() {
        let demo = model_of(&[]);
        let off = model_of(&[DemoState::MeterOff]);
        assert_eq!(digits(&off), digits(&demo));
        assert_eq!(off.extra, demo.extra);
        assert!(off.dim);

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        for state in [
            ConnectionState::Error("FNB58 stream stalled".into()),
            ConnectionState::Connecting,
        ] {
            bench.app.fnb58_connection = state.clone();
            let shown = model(&bench.app);
            assert_eq!(digits(&shown), digits(&demo), "{state:?}");
            assert_eq!(shown.extra, demo.extra, "{state:?}");
            assert!(shown.dim, "{state:?}");
        }
    }

    #[test]
    fn a_reading_beyond_its_slot_shrinks_and_is_never_cut() {
        assert_eq!(SLOT_CHARS, 7);
        assert_eq!(digit_size(56.0, SLOT_CHARS, 10), 38.0);
        assert_eq!(digit_size(44.0, SLOT_CHARS, 10), 29.0);
        for size in SIZES {
            let what = format!("{}x{}, scale 2", size[0], size[1]);
            let mut bench = Bench::meter_at(size, &[], 2.0);
            let mut reading = bench.app.fnb58_reading.expect("the demo has a reading");
            reading.voltage = LARGEST;
            bench
                .meter_events
                .send(Fnb58Event::Reading(reading))
                .unwrap();
            bench.frame();
            assert_eq!(model(&bench.app).voltage.digits, "42949.6730", "{what}");
            assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}");
            let slot = bench.rect("meter.readout.voltage");
            // The tab bar paints the same digits; the readout's are the ones in the readouts.
            let region = bench.rect("meter.region.readouts");
            let painted: Vec<Rect> = bench
                .painted_rects()
                .into_iter()
                .filter(|(text, rect)| text.starts_with("42949.") && rect.intersects(region))
                .map(|(_, rect)| rect)
                .collect();
            assert_eq!(
                painted.len(),
                1,
                "{what}: the digits painted at {painted:?}"
            );
            assert!(
                slot.contains_rect(painted[0]),
                "{what}: the digits at {:?} leave their slot {slot:?}",
                painted[0]
            );
        }
    }

    #[test]
    fn the_meter_readouts_fit_at_every_size_and_scale() {
        for states in [
            &[][..],
            &[DemoState::MeterWide][..],
            &[DemoState::MeterOff][..],
        ] {
            for (label, mut bench) in meter_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, "meter.region.readouts", &CONTROLS, &what);
                assert_in_columns(&bench, &what);
            }
        }
        for size in SIZES {
            let what = format!("FNB58 mixed at {}x{}", size[0], size[1]);
            let mut bench = Bench::meter_mixed(size);
            assert_region_fits(&mut bench, "meter.region.readouts", &CONTROLS, &what);
            assert_in_columns(&bench, &what);
        }
    }

    /// Every readout lies inside its column of `layout::columns`.
    fn assert_in_columns(bench: &Bench, what: &str) {
        let columns = layout::columns(bench.rect("meter.region.readouts"));
        let columns = [
            columns.voltage,
            columns.current,
            columns.power,
            columns.extra,
        ];
        for (name, column) in CONTROLS.into_iter().zip(columns) {
            let rect = bench.rect(name);
            assert!(
                column.contains_rect(rect),
                "{what}: {name} at {rect:?} leaves its column {column:?}"
            );
        }
    }
}
