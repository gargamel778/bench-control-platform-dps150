//! The trend of the multimeter page: the values since the statistics restarted, over the last 1, 5
//! or 15 minutes of the time the readings carry, the newest at the right. A reply out of range
//! leaves a gap. The scene is computed from the instrument's `history` (pure) and painted with
//! egui's painter, so that it is tested without a window. The window acts on `trend_window_s`,
//! sends nothing and so works while the multimeter is not connected; so does the toggle at the
//! right of its header row, which opens and closes the console's drawer.

use std::collections::VecDeque;

use eframe::egui::text::TextFormat;
use eframe::egui::{Align, Layout, Pos2, Rect, Sense, Ui, UiBuilder, pos2};

use super::instrument::MultimeterInstrument;
use super::values;
use crate::devices::rigol_dm858::model::Function;
use crate::ui::console::axis;
use crate::ui::console::controls::{self, Seg};
use crate::ui::console::plotting;
use crate::ui::console::theme::{self, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{paint_to, slot};

/// The windows of the trend: seconds and label.
pub const WINDOWS: [(f64, &str); 3] = [(60.0, "1 min"), (300.0, "5 min"), (900.0, "15 min")];
/// Rows of the value grid.
pub const ROWS: usize = 4;
pub const HINT: &str = "No readings yet";
/// The axis spans at least this, in the unit of its labels: a step of 0.001, which their three
/// decimals print, so that a steady value does not fill the plot with the noise of its last digit.
const MIN_SPAN: f64 = 0.004;

/// The labels of the time grid of each window of `WINDOWS`, from the left edge to "now".
const TIMES: [&[&str]; 3] = [
    &["-60 s", "-50 s", "-40 s", "-30 s", "-20 s", "-10 s", "now"],
    &["-5 min", "-4 min", "-3 min", "-2 min", "-1 min", "now"],
    &["-15 min", "-12 min", "-9 min", "-6 min", "-3 min", "now"],
];

/// One reply of the multimeter in the trend: its time since the connection opened and its value
/// in the function's base unit; none for a reply out of range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// The runs of the line, oldest first: a sample without a value ends a run.
    pub lines: Vec<Vec<Pos2>>,
    /// ROWS + 1 value labels from the bottom up ("10.000 V"); empty with the hint.
    pub labels: Vec<String>,
    /// The unit of the labels; empty with the hint.
    pub unit: &'static str,
    /// The function's label, in the plot's top left corner; empty without a function.
    pub title: &'static str,
    /// `HINT` with fewer than two values in the window; `show` puts `values::NOT_COUNTED` in its
    /// place while the reading is shown as sent.
    pub hint: Option<&'static str>,
}

/// The labels of the time grid of the window `window_s`; "now" alone for a window that is not one
/// of `WINDOWS`.
fn time_labels(window_s: f64) -> &'static [&'static str] {
    let index = WINDOWS.iter().position(|(seconds, _)| *seconds == window_s);
    index.map_or(&["now"], |index| TIMES[index])
}

/// The samples of the last `window_s` seconds before the newest (with 1e-9), the newest at the
/// right edge of `plot`. The values in the unit `values::digits` gives the largest magnitude among
/// them, on an axis around them of at least `MIN_SPAN`. Fewer than two values give the hint.
pub fn scene(
    history: &VecDeque<Sample>,
    window_s: f64,
    function: Option<Function>,
    plot: Rect,
) -> Scene {
    let title = function.map_or("", Function::label);
    let newest = history.back().map_or(0.0, |sample| sample.t);
    let shown: Vec<&Sample> = history
        .iter()
        .filter(|sample| newest - sample.t <= window_s + 1e-9)
        .collect();
    let values: Vec<f64> = shown.iter().filter_map(|sample| sample.value).collect();
    let Some(function) = function.filter(|_| values.len() >= 2) else {
        return Scene {
            lines: Vec::new(),
            labels: Vec::new(),
            unit: "",
            title,
            hint: Some(HINT),
        };
    };
    let largest = values
        .iter()
        .fold(0.0, |largest: f64, value| largest.max(value.abs()));
    let (_, unit) = values::digits(largest, function);
    let units = function.units().iter();
    let factor = units
        .copied()
        .find(|(_, each)| *each == unit)
        .map_or(1.0, |(factor, _)| factor);
    let (low, high) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value / factor), high.max(value / factor))
        });
    let axis = axis::axis_around(low, high, MIN_SPAN, ROWS);
    let x_of = |t: f64| plot.right() - ((newest - t) / window_s * f64::from(plot.width())) as f32;
    let mut lines = Vec::new();
    let mut run = Vec::new();
    for sample in shown {
        match sample.value {
            Some(value) => {
                let y = axis.y(value / factor, plot.bottom(), plot.height());
                run.push(pos2(x_of(sample.t), y));
            }
            None if !run.is_empty() => lines.push(std::mem::take(&mut run)),
            None => {}
        }
    }
    if !run.is_empty() {
        lines.push(run);
    }
    Scene {
        lines,
        labels: axis.labels(unit),
        unit,
        title,
        hint: None,
    }
}

/// Space around the header row and the plot box.
const PAD: f32 = 16.0;
const HEADER: f32 = 40.0;
/// Between the items of the header row.
const HEADER_GAP: f32 = 10.0;
const WINDOW_SEGMENT: f32 = 46.0;
/// The toggle of the console at the right end of the header row, `controls::toggle`'s height.
const CONSOLE_WIDTH: f32 = 64.0;
const TOGGLE_HEIGHT: f32 = 18.0;
/// Inside the plot box around the plot: the value labels at the left, as wide as `1000.001 kOhm`
/// (an axis around a value just below 1000 of its unit), the time labels below.
const PLOT_LEFT: f32 = 88.0;
const PLOT_RIGHT: f32 = 12.0;
const PLOT_TOP: f32 = 10.0;
const PLOT_BOTTOM: f32 = 20.0;
/// The title: from the plot's left and top edges, its size and letter spacing.
const TITLE_LEFT: f32 = 8.0;
const TITLE_TOP: f32 = 6.0;
const TITLE_SIZE: f32 = 11.0;
const TITLE_SPACING: f32 = 0.44;

const WINDOW: &str = "multimeter.trend.window";
const PLOT: &str = "multimeter.trend.plot";
const NOTE: &str = "Restarts on a new function";
const CONSOLE: &str = "multimeter.trend.console";

/// The trend in `ui.max_rect()`: a header row with the label, the window, the note and the
/// console's toggle, under it the plot box `multimeter.trend.plot`.
pub(crate) fn show(inst: &mut MultimeterInstrument, ui: &mut Ui) {
    let p = palette();
    let area = ui.max_rect();
    let header = Rect::from_x_y_ranges(
        area.left() + PAD..=area.right() - PAD,
        area.top()..=area.top() + HEADER,
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt("multimeter.trend.header")
            .max_rect(header)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = HEADER_GAP;
    controls::section_label(&mut row, "Trend");
    let segments = WINDOWS.map(|(_, label)| (WINDOW_SEGMENT, Seg::Text(label)));
    // A window that is not one of `WINDOWS` selects no segment.
    let window = inst.trend_window_s;
    let selected = WINDOWS.iter().position(|(seconds, _)| *seconds == window);
    if let Some(index) = controls::segmented(&mut row, WINDOW, &segments, selected, true) {
        inst.trend_window_s = WINDOWS[index].0;
    }
    let toggle = Rect::from_min_max(
        pos2(
            header.right() - CONSOLE_WIDTH,
            header.center().y - TOGGLE_HEIGHT / 2.0,
        ),
        pos2(header.right(), header.center().y + TOGGLE_HEIGHT / 2.0),
    );
    slot(ui, toggle, "multimeter.trend.toggle", true, |ui| {
        let open = inst.ui.console_open;
        if controls::toggle(ui, CONSOLE, "Console", CONSOLE_WIDTH, open).clicked() {
            inst.ui.console_open = !open;
        }
    });
    // The note ends `HEADER_GAP` left of the toggle.
    let note_end = toggle.left() - HEADER_GAP;
    let room = (note_end - row.min_rect().right() - HEADER_GAP).max(0.0);
    let note = controls::fitted(ui, NOTE, theme::font(UI, 11.0), p.text3, room);
    let note_rect = Rect::from_x_y_ranges(header.left()..=note_end, header.y_range());
    paint_to(ui, note_rect, note);

    let plot_box = Rect::from_min_max(
        pos2(area.left() + PAD, header.bottom()),
        pos2(area.right() - PAD, area.bottom() - PAD),
    );
    ui.interact(plot_box, controls::id(PLOT), Sense::hover());
    let plot = Rect::from_min_max(
        pos2(plot_box.left() + PLOT_LEFT, plot_box.top() + PLOT_TOP),
        pos2(
            plot_box.right() - PLOT_RIGHT,
            plot_box.bottom() - PLOT_BOTTOM,
        ),
    );
    let window = inst.trend_window_s;
    let mut scene = scene(&inst.history, window, inst.stats.function(), plot);
    if scene.hint.is_some() && values::shown_as_sent(inst) {
        scene.hint = Some(values::NOT_COUNTED);
    }
    paint(ui, plot_box, plot, &scene, time_labels(window));
}

/// The plot box, its grid, the line, the value and time labels, the title and the hint.
fn paint(ui: &Ui, plot_box: Rect, plot: Rect, scene: &Scene, times: &[&str]) {
    let p = palette();
    plotting::plot_box(ui, plot_box);
    plotting::grid(ui, plot, ROWS, times.len());
    let lines = plotting::line_painter(ui, plot);
    for run in &scene.lines {
        plotting::line(&lines, run, p.series_v);
    }
    plotting::left_labels(ui, plot_box, plot, ROWS, &scene.labels, p.plot_text);
    plotting::time_labels(ui, plot_box, plot, times);
    let mut format = TextFormat::simple(theme::font(UI_SEMIBOLD, TITLE_SIZE), p.series_v);
    format.extra_letter_spacing = TITLE_SPACING;
    let width = (plot.width() - TITLE_LEFT).max(0.0);
    let title = controls::fitted_format(ui, scene.title, format, width);
    let at = pos2(plot.left() + TITLE_LEFT, plot.top() + TITLE_TOP);
    ui.painter().galley(at, title, p.series_v);
    if let Some(hint) = scene.hint {
        plotting::hint(ui, plot, hint);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol_dm858::runtime::Command;
    use crate::ui::console::multimeter::instrument::Control;
    use crate::ui::console::multimeter::layout::MIN_TREND;
    use crate::ui::console::testing::{
        Bench, Driver, SIZES, assert_region_fits, multimeter_benches,
    };

    const NAMES: [&str; 3] = [WINDOW, PLOT, CONSOLE];

    #[test]
    fn the_scene_scales_to_the_largest_value_and_breaks_at_a_gap() {
        let plot = Rect::from_min_max(pos2(100.0, 0.0), pos2(700.0, 400.0));
        let sample = |t: f64, value: Option<f64>| Sample { t, value };
        let history: VecDeque<Sample> = [
            sample(0.0, Some(9.9990)),
            sample(0.5, Some(9.9996)),
            sample(1.0, None),
            sample(1.5, Some(10.0002)),
            sample(2.0, Some(10.0000)),
        ]
        .into();
        let drawn = scene(&history, 60.0, Some(Function::DcVoltage), plot);
        assert_eq!(
            (drawn.hint, drawn.unit, drawn.title),
            (None, "V", "DC VOLTAGE")
        );
        // Two runs of points: a sample without a value leaves a gap.
        assert_eq!(drawn.lines.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
        assert_eq!(drawn.lines[1][1].x, 700.0);
        assert_eq!(drawn.labels.len(), ROWS + 1);
        assert!(drawn.labels.iter().all(|label| label.ends_with(" V")));
        // Samples older than the window are left out; fewer than two values give the hint.
        let old: VecDeque<Sample> = [sample(0.0, Some(1.0)), sample(100.0, Some(1.0))].into();
        assert_eq!(
            scene(&old, 60.0, Some(Function::DcVoltage), plot).hint,
            Some(HINT)
        );
        assert_eq!(scene(&VecDeque::new(), 60.0, None, plot).hint, Some(HINT));
    }

    #[test]
    fn the_values_take_the_unit_of_the_largest_and_three_decimals() {
        let plot = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 400.0));
        let sample = |t: f64, value: f64| Sample {
            t,
            value: Some(value),
        };
        let ohms: VecDeque<Sample> = [sample(0.0, 4702.1), sample(0.5, 4702.6)].into();
        let drawn = scene(&ohms, 60.0, Some(Function::Resistance), plot);
        assert_eq!((drawn.unit, drawn.title), ("kOhm", "RESISTANCE 2-WIRE"));
        assert_eq!(
            drawn.labels,
            [
                "4.700 kOhm",
                "4.701 kOhm",
                "4.702 kOhm",
                "4.703 kOhm",
                "4.704 kOhm"
            ]
        );
        // The values in mA, the largest magnitude a negative one.
        let amps: VecDeque<Sample> = [sample(0.0, -0.012), sample(0.5, 0.0005)].into();
        let drawn = scene(&amps, 60.0, Some(Function::DcCurrent), plot);
        assert_eq!(drawn.unit, "mA");
        assert!(drawn.labels.iter().all(|label| label.ends_with(" mA")));
        // The older sample half a second of the minute left of the right edge.
        assert!((drawn.lines[0][0].x - 595.0).abs() < 1e-3);
    }

    #[test]
    fn each_window_has_its_time_labels() {
        assert_eq!(
            time_labels(60.0),
            ["-60 s", "-50 s", "-40 s", "-30 s", "-20 s", "-10 s", "now"]
        );
        assert_eq!(
            time_labels(300.0),
            ["-5 min", "-4 min", "-3 min", "-2 min", "-1 min", "now"]
        );
        assert_eq!(
            time_labels(900.0),
            ["-15 min", "-12 min", "-9 min", "-6 min", "-3 min", "now"]
        );
        assert_eq!(time_labels(45.0), ["now"]);
    }

    #[test]
    fn the_trend_fits_at_every_size_and_scale() {
        use DemoState::*;
        for states in [&[][..], &[MultimeterWide][..], &[MultimeterRaw][..]] {
            for (label, mut bench) in multimeter_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &what);
                if states.contains(&MultimeterRaw) {
                    // A reading shown as sent: the hint says it is not counted.
                    let painted = bench.painted_texts();
                    let hint = values::NOT_COUNTED;
                    assert!(painted.iter().any(|text| text == hint), "{what}: no hint");
                }
                if bench.ctx().screen_rect().width() > 1201.0 {
                    continue;
                }
                // The time labels of every window at the smallest size.
                for (seconds, _) in WINDOWS {
                    bench.multimeter_inst_mut().trend_window_s = seconds;
                    bench.frame();
                    let what = format!("{what} {seconds} s");
                    assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &what);
                }
            }
        }
        for size in SIZES {
            let mut bench = Bench::multimeter_mixed(size);
            let what = format!("DM858 mixed at {}x{}", size[0], size[1]);
            assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &what);
        }
    }

    #[test]
    fn the_widest_value_labels_fit_at_every_size_and_scale() {
        // A 1 MOhm resistor that reads just below 1000 kOhm: the axis around it reaches above
        // 1000, the widest labels a realistic trend has.
        for (label, mut bench) in multimeter_benches(&[]) {
            let inst = bench.multimeter_inst_mut();
            inst.reset();
            for (t, value) in [(0.0, 999_998.0), (0.5, 999_999.0)] {
                inst.stats.add(Function::Resistance, value);
                inst.history.push_back(Sample {
                    t,
                    value: Some(value),
                });
            }
            bench.frame();
            assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &label);
            let painted = bench.painted_texts();
            let widest = painted.iter().filter(|text| text.ends_with(" kOhm"));
            assert!(
                widest.clone().any(|text| text.len() == 13),
                "{label}: {painted:?}"
            );
        }
    }

    #[test]
    fn the_console_toggle_opens_and_closes_the_drawer() {
        let locked = [DemoState::MultimeterLocked];
        let off = [DemoState::MultimeterOff, DemoState::MultimeterLocked];
        for states in [&locked[..], &off[..]] {
            let mut bench = Bench::multimeter([1440.0, 900.0], states);
            let trend = bench.rect("multimeter.region.trend");
            assert!(!bench.multimeter_inst().ui.console_open);
            assert!(!bench.shown("multimeter.region.console"));
            // The note ends 10 left of the toggle.
            let toggle = bench.rect(CONSOLE);
            assert_eq!(toggle.width(), 64.0);
            assert_eq!(toggle.right(), trend.right() - PAD);
            let note = bench
                .painted_rects()
                .into_iter()
                .find(|(text, _)| text == NOTE)
                .map(|(_, rect)| rect);
            let note = note.expect("the note");
            assert!(
                (note.right() - (toggle.left() - 10.0)).abs() < 0.5,
                "{note:?}"
            );
            assert_eq!(bench.texts_in(toggle), ["Console"]);

            bench.click(CONSOLE);
            bench.frame();
            assert!(bench.multimeter_inst().ui.console_open, "{states:?}");
            assert!(bench.shown("multimeter.region.console"), "{states:?}");
            assert!(bench.rect("multimeter.region.trend").height() < trend.height());
            bench.click(CONSOLE);
            bench.frame();
            assert!(!bench.multimeter_inst().ui.console_open, "{states:?}");
            assert!(!bench.shown("multimeter.region.console"), "{states:?}");
            assert_eq!(bench.rect("multimeter.region.trend"), trend);
            assert_eq!(bench.multimeter_inst().control, Control::Locked);
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
        }
    }

    #[test]
    fn the_trend_fits_above_the_open_drawer_at_every_size_and_scale() {
        use DemoState::*;
        for states in [
            &[MultimeterConsole][..],
            &[MultimeterWide, MultimeterConsole][..],
        ] {
            for (label, mut bench) in multimeter_benches(states) {
                let what = format!("{label} {states:?}");
                assert!(bench.shown("multimeter.region.console"), "{what}");
                let trend = bench.rect("multimeter.region.trend");
                assert!(trend.height() >= MIN_TREND, "{what}");
                assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &what);
                for (seconds, _) in WINDOWS {
                    bench.multimeter_inst_mut().trend_window_s = seconds;
                    bench.frame();
                    let what = format!("{what} {seconds} s");
                    assert_region_fits(&mut bench, "multimeter.region.trend", &NAMES, &what);
                }
            }
        }
    }

    #[test]
    fn the_window_changes_the_trend_and_sends_nothing() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        assert_eq!(bench.multimeter_inst().trend_window_s, 300.0);
        for (index, (seconds, _)) in WINDOWS.into_iter().enumerate() {
            bench.click_item(WINDOW, index);
            assert_eq!(bench.multimeter_inst().trend_window_s, seconds);
        }
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
        // Also while the multimeter is not connected.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOff]);
        bench.click_item(WINDOW, 0);
        assert_eq!(bench.multimeter_inst().trend_window_s, 60.0);
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }
}
