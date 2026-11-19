//! The row of statistics of the multimeter page: minimum, maximum and average of the values since
//! the last restart, the number of samples, and Reset, which takes two clicks. The app keeps the
//! statistics itself (`Stats`): a sample is one poll's reply, and a reply out of range is counted
//! apart.

use eframe::egui::{Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::instrument::MultimeterInstrument;
use super::reset_click;
use super::values;
use crate::core::types::ConnectionState;
use crate::devices::rigol_dm858::model::Function;
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO_SEMIBOLD, palette};
use crate::ui::console::widgets::{NOT_CONNECTED, slot};

/// The statistics of the values of one function since the last restart. Whoever adds to them
/// empties them first when the function changes: values of two functions are not comparable.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stats {
    /// The function of the values; none before the first.
    function: Option<Function>,
    min: Option<f64>,
    max: Option<f64>,
    sum: f64,
    /// The values taken.
    pub samples: u64,
    /// The replies out of range, which enter neither minimum, maximum nor average.
    pub out_of_range: u64,
}

impl Stats {
    /// Takes `value` of `function`.
    pub fn add(&mut self, function: Function, value: f64) {
        self.function = Some(function);
        self.min = Some(self.min.map_or(value, |min| min.min(value)));
        self.max = Some(self.max.map_or(value, |max| max.max(value)));
        self.sum += value;
        self.samples += 1;
    }

    /// Counts a reply out of range.
    pub fn add_out_of_range(&mut self) {
        self.out_of_range += 1;
    }

    /// The function of the values; none before the first value.
    pub fn function(&self) -> Option<Function> {
        self.function
    }

    pub fn min(&self) -> Option<f64> {
        self.min
    }

    pub fn max(&self) -> Option<f64> {
        self.max
    }

    /// The average of the values; none without a value.
    pub fn average(&self) -> Option<f64> {
        (self.samples > 0).then(|| self.sum / self.samples as f64)
    }
}

/// From the region's left edge to the section label and to the first tile.
const LABEL_LEFT: f32 = 16.0;
const TILES_LEFT: f32 = 82.0;
/// Between two tiles.
const TILE_GAP: f32 = 8.0;
const TILE_HEIGHT: f32 = 58.0;
/// Inside a tile: from its left and right edges to its texts, from its top to the label row and
/// to the value.
const TILE_PAD: f32 = 12.0;
const TILE_LABEL_TOP: f32 = 9.0;
const TILE_LABEL_HEIGHT: f32 = 14.0;
const TILE_VALUE_TOP: f32 = 26.0;
const VALUE_SIZE: f32 = 19.0;
/// Reset: its width and height, after the last tile and before the region's right edge.
const RESET_WIDTH: f32 = 76.0;
const RESET_HEIGHT: f32 = 26.0;
const RESET_GAP: f32 = 12.0;
const RIGHT_PAD: f32 = 16.0;

const NO_DATA: &str = "--";
/// The samples' value while the reading is shown as sent and nothing was counted.
const NOT_COUNTED_VALUE: &str = "not counted";

const MINIMUM: &str = "multimeter.stats.minimum";
const MAXIMUM: &str = "multimeter.stats.maximum";
const AVERAGE: &str = "multimeter.stats.average";
const SAMPLES: &str = "multimeter.stats.samples";
const RESET: &str = "multimeter.stats.reset";

/// `value` of `function` as a tile says it: the digits and the unit of the band's reading.
fn value_text(value: Option<f64>, function: Option<Function>) -> Option<String> {
    let (value, function) = (value?, function?);
    let (digits, unit) = values::digits(value, function);
    Some(format!("{digits} {unit}"))
}

/// The hover text of the samples' tile, with replies out of range.
fn samples_tip(stats: &Stats) -> Option<String> {
    match stats.out_of_range {
        0 => None,
        1 => Some("1 sample out of range, in none of the three".to_string()),
        n => Some(format!("{n} samples out of range, in none of the three")),
    }
}

/// The hover text of Reset.
fn reset_tip(connected: bool, armed: bool) -> &'static str {
    if !connected {
        NOT_CONNECTED
    } else if armed {
        "Click again within 3 s to restart the statistics and the trend"
    } else {
        "Click twice to restart the statistics and the trend"
    }
}

/// The row in `ui.max_rect()`: the section label, the four tiles and Reset. The values of a
/// session that ended are grey, as a reading kept after a disconnect.
pub(crate) fn show(inst: &mut MultimeterInstrument, ui: &mut Ui) {
    let p = palette();
    let area = ui.max_rect();
    let now = ui.input(|input| input.time);
    let connected = inst.connection == ConnectionState::Connected;

    let label = Rect::from_x_y_ranges(
        area.left() + LABEL_LEFT..=area.left() + TILES_LEFT,
        area.y_range(),
    );
    slot(ui, label, "multimeter.stats.label", true, |ui| {
        controls::section_label(ui, "Stats")
    });

    let reset_left = area.right() - RIGHT_PAD - RESET_WIDTH;
    let tiles_left = area.left() + TILES_LEFT;
    let tiles_width = reset_left - RESET_GAP - tiles_left - 3.0 * TILE_GAP;
    let width = (tiles_width / 4.0).max(0.0);
    let top = area.center().y - TILE_HEIGHT / 2.0;
    let stats = inst.stats;
    let function = stats.function();
    let not_counted = stats.samples == 0 && values::shown_as_sent(inst);
    let samples = if stats.samples > 0 {
        Some(stats.samples.to_string())
    } else if not_counted {
        Some(NOT_COUNTED_VALUE.to_string())
    } else {
        None
    };
    let tiles = [
        (MINIMUM, "Minimum", value_text(stats.min(), function)),
        (MAXIMUM, "Maximum", value_text(stats.max(), function)),
        (AVERAGE, "Average", value_text(stats.average(), function)),
        (SAMPLES, "Samples", samples),
    ];
    let color = if connected { p.text } else { p.text3 };
    for (index, (name, label, value)) in tiles.into_iter().enumerate() {
        let left = tiles_left + index as f32 * (width + TILE_GAP);
        let rect = Rect::from_min_size(pos2(left, top), vec2(width, TILE_HEIGHT));
        // "not counted" is quiet, as "--".
        let color = if name == SAMPLES && not_counted {
            p.text3
        } else {
            color
        };
        tile(ui, rect, name, label, value.as_deref(), color);
    }
    let tip_text = if not_counted {
        Some(values::NOT_COUNTED.to_string())
    } else {
        samples_tip(&stats)
    };
    tip(ui, &[controls::id(SAMPLES)], tip_text.as_deref());

    let armed = connected && arming::still_armed(inst.ui.reset_armed, now).is_some();
    let button = Rect::from_min_size(
        pos2(reset_left, area.center().y - RESET_HEIGHT / 2.0),
        vec2(RESET_WIDTH, RESET_HEIGHT),
    );
    slot(ui, button, "multimeter.stats.reset.slot", connected, |ui| {
        let (text, look) = if armed {
            ("Click again", Look::Armed)
        } else {
            ("Reset", Look::Plain)
        };
        let clicked = controls::button(ui, RESET, text, RESET_WIDTH, look).clicked();
        if clicked && connected {
            reset_click(inst, now);
            // The next frame shows the arming and asks for the repaint at its end.
            ui.ctx().request_repaint();
        }
    });
    tip(
        ui,
        &[controls::id(RESET)],
        Some(reset_tip(connected, armed)),
    );
}

/// A tile in `rect`, registered as `name`: filled `bg2` with a 1 px `line` border, the section
/// label `label` at its top and under it `value` in `color`, or `--` in `text3` without one.
fn tile(ui: &mut Ui, rect: Rect, name: &str, label: &str, value: Option<&str>, color: Color32) {
    let p = palette();
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        p.bg2,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    ui.interact(rect, controls::id(name), Sense::hover());
    let inner = rect.shrink2(vec2(TILE_PAD, 0.0));
    let label_row = Rect::from_x_y_ranges(
        inner.x_range(),
        rect.top() + TILE_LABEL_TOP..=rect.top() + TILE_LABEL_TOP + TILE_LABEL_HEIGHT,
    );
    slot(ui, label_row, (name, "label"), true, |ui| {
        controls::section_label(ui, label)
    });
    let (text, color) = match value {
        Some(text) => (text, color),
        None => (NO_DATA, p.text3),
    };
    let font = theme::font(MONO_SEMIBOLD, VALUE_SIZE);
    let galley = controls::fitted(ui, text, font, color, inner.width());
    let at = pos2(inner.left(), rect.top() + TILE_VALUE_TOP);
    ui.painter().galley(at, galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol_dm858::runtime::Command;
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, multimeter_benches};

    const STATS: &str = "multimeter.region.stats";
    const NAMES: [&str; 5] = [MINIMUM, MAXIMUM, AVERAGE, SAMPLES, RESET];

    #[test]
    fn statistics_take_values_and_count_out_of_range_apart() {
        let mut stats = Stats::default();
        assert_eq!(
            (stats.min(), stats.max(), stats.average(), stats.samples),
            (None, None, None, 0)
        );
        for value in [9.9991, 10.0003, 9.9997] {
            stats.add(Function::DcVoltage, value);
        }
        stats.add_out_of_range();
        assert_eq!((stats.min(), stats.max()), (Some(9.9991), Some(10.0003)));
        assert!((stats.average().unwrap() - 9.9997).abs() < 1e-9);
        assert_eq!((stats.samples, stats.out_of_range), (3, 1));
        assert_eq!(stats.function(), Some(Function::DcVoltage));
    }

    /// The texts painted inside the row of statistics in the last frame.
    fn row_texts(bench: &Bench) -> Vec<String> {
        bench.texts_in(bench.rect(STATS))
    }

    fn count(texts: &[String], text: &str) -> usize {
        texts.iter().filter(|painted| *painted == text).count()
    }

    #[test]
    fn the_tiles_show_the_statistics_of_the_demo() {
        let demo = row_texts(&Bench::multimeter([1440.0, 900.0], &[]));
        for text in ["9.99910 V", "10.0003 V", "600"] {
            assert_eq!(count(&demo, text), 1, "demo: {text} in {demo:?}");
        }
        let ohm = row_texts(&Bench::multimeter(
            [1440.0, 900.0],
            &[DemoState::MultimeterOhm],
        ));
        assert_eq!(count(&ohm, "4.70230 kOhm"), 3, "{ohm:?}");
        assert_eq!(count(&ohm, "1"), 1, "{ohm:?}");
        let mixed = row_texts(&Bench::multimeter_mixed([1440.0, 900.0]));
        assert_eq!(count(&mixed, NO_DATA), 4, "{mixed:?}");
    }

    #[test]
    fn a_sample_out_of_range_is_named_on_the_samples_tile() {
        let bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOverload]);
        let stats = bench.multimeter_inst().stats;
        assert_eq!((stats.samples, stats.out_of_range), (600, 1));
        let tip = samples_tip(&stats);
        assert_eq!(
            tip.as_deref(),
            Some("1 sample out of range, in none of the three")
        );
        let two = Stats {
            out_of_range: 2,
            ..stats
        };
        assert_eq!(
            samples_tip(&two).as_deref(),
            Some("2 samples out of range, in none of the three")
        );
        let demo = Bench::multimeter([1440.0, 900.0], &[]);
        assert_eq!(samples_tip(&demo.multimeter_inst().stats), None);
    }

    #[test]
    fn reset_takes_two_clicks_and_empties_statistics_and_trend() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let full = (bench.multimeter_inst().stats, 600);
        assert_eq!(full.0.samples, 600);
        bench.click(RESET);
        let inst = bench.multimeter_inst();
        assert!(inst.ui.reset_armed.is_some(), "one click arms");
        assert_eq!(
            (inst.stats, inst.history.len()),
            full,
            "one click empties nothing"
        );
        bench.frame();
        assert!(
            bench
                .painted_texts()
                .iter()
                .any(|text| text == "Click again")
        );
        bench.wait(1.0);
        bench.click(RESET);
        let inst = bench.multimeter_inst();
        assert_eq!(inst.stats, Stats::default());
        assert!(inst.history.is_empty());
        assert_eq!(inst.ui.reset_armed, None);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());

        // A second click 0.2 s after the first arms anew.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.click(RESET);
        let first = bench.multimeter_inst().ui.reset_armed;
        bench.wait(0.15);
        bench.click(RESET);
        let inst = bench.multimeter_inst();
        assert!(inst.ui.reset_armed > first, "armed anew");
        assert_eq!((inst.stats, inst.history.len()), full);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());

        // Not connected: Reset is off.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOff]);
        let before = (
            bench.multimeter_inst().stats,
            bench.multimeter_inst().history.len(),
        );
        for _ in 0..2 {
            bench.click(RESET);
            assert_eq!(bench.multimeter_inst().ui.reset_armed, None);
            bench.wait(1.0);
        }
        let inst = bench.multimeter_inst();
        assert_eq!((inst.stats, inst.history.len()), before);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    #[test]
    fn reset_says_on_hover_what_it_does() {
        assert_eq!(reset_tip(false, false), NOT_CONNECTED);
        assert_eq!(
            reset_tip(true, true),
            "Click again within 3 s to restart the statistics and the trend"
        );
        assert_eq!(
            reset_tip(true, false),
            "Click twice to restart the statistics and the trend"
        );
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOff]);
        let at = bench.rect(RESET).center();
        let added = bench.hover_texts(at);
        assert!(added.iter().any(|text| text == NOT_CONNECTED), "{added:?}");
    }

    #[test]
    fn the_statistics_row_fits_at_every_size_and_scale() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 4] =
            [&[], &[MultimeterWide], &[MultimeterArmed], &[MultimeterOff]];
        for states in state_sets {
            for (label, mut bench) in multimeter_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, STATS, &NAMES, &what);
            }
        }
    }
}
