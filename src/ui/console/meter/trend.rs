//! The trend of the meter page: voltage, current and power as three strips over one time axis,
//! the meter's sample time, ending at the newest reading (deviation 12). The scene is computed
//! from `fnb58_history` (pure) and painted with egui's painter (deviation 13). The window and
//! Clear act on what Classic's trend shows too (deviation 22), send nothing and work while the
//! meter is not connected (deviation 24).

use std::collections::VecDeque;

use eframe::egui::text::TextFormat;
use eframe::egui::{Align, Color32, Layout, Pos2, Rect, Sense, Ui, UiBuilder, pos2};

use super::clear_click;
use crate::app::BenchControlApp;
use crate::devices::fnb58::model::Fnb58Reading;
use crate::ui::console::axis::{self, Axis};
use crate::ui::console::controls::{self, Seg, tip};
use crate::ui::console::plotting;
use crate::ui::console::theme::{self, UI_SEMIBOLD, palette};

/// The windows of the trend: seconds and label, as Classic offers them.
pub const WINDOWS: [(f64, &str); 4] = [
    (30.0, "30 s"),
    (60.0, "1 min"),
    (300.0, "5 min"),
    (600.0, "10 min"),
];
/// Rows of each strip's value grid.
pub const ROWS: usize = 3;
/// The voltage axis spans at least this (deviation 11).
pub const VOLT_MIN_SPAN: f64 = 0.1;
pub const HINT: &str = "No readings yet";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Series {
    Voltage,
    Current,
    Power,
}

impl Series {
    const ALL: [Series; 3] = [Series::Voltage, Series::Current, Series::Power];

    fn value(self, reading: &Fnb58Reading) -> f64 {
        match self {
            Self::Voltage => reading.voltage,
            Self::Current => reading.current,
            Self::Power => reading.power,
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Voltage => "V",
            Self::Current => "A",
            Self::Power => "W",
        }
    }

    /// The title in the strip.
    fn title(self) -> &'static str {
        match self {
            Self::Voltage => "VOLTAGE",
            Self::Current => "CURRENT",
            Self::Power => "POWER",
        }
    }

    fn color(self) -> Color32 {
        let p = palette();
        match self {
            Self::Voltage => p.series_v,
            Self::Current => p.series_a,
            Self::Power => p.series_w,
        }
    }

    /// The control name of the strip's plot box.
    fn name(self) -> &'static str {
        match self {
            Self::Voltage => "meter.trend.voltage",
            Self::Current => "meter.trend.current",
            Self::Power => "meter.trend.power",
        }
    }

    /// The axis for the finite values from `low` to `high` (deviation 11): voltage around them,
    /// at least `VOLT_MIN_SPAN`; current and power from zero to above `high`.
    fn axis(self, low: f64, high: f64) -> Axis {
        match self {
            Self::Voltage => axis::axis_around(low, high, VOLT_MIN_SPAN, ROWS),
            Self::Current | Self::Power => axis::axis_from_zero(high, ROWS),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    pub series: Series,
    /// The line, oldest first; empty with fewer than two readings in the window.
    pub points: Vec<Pos2>,
    /// ROWS + 1 value labels from the bottom up ("5.00 V"); empty with fewer than two readings.
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Voltage, current, power.
    pub strips: [Strip; 3],
    pub hint: Option<&'static str>,
}

/// The time grid of each window of `WINDOWS`, by its seconds: its columns, and whether its labels
/// are in minutes.
const TIME_GRIDS: [(f64, usize, bool); 4] = [
    (30.0, 6, false),
    (60.0, 6, false),
    (300.0, 5, true),
    (600.0, 5, true),
];

/// Labels of the time grid from the left edge to "now": 30 s "-30 s".."-5 s","now" (six columns);
/// 60 s "-60 s".."-10 s","now"; 300 s "-5 min".."-1 min","now" (five); 600 s "-10 min","-8 min",
/// "-6 min","-4 min","-2 min","now"; any other value: its seconds ("-45 s") and "now".
pub fn time_labels(window_s: f64) -> Vec<String> {
    let (columns, in_minutes) = match TIME_GRIDS.iter().find(|grid| grid.0 == window_s) {
        Some(&(_, columns, in_minutes)) => (columns, in_minutes),
        None => (1, false),
    };
    let mut labels: Vec<String> = (0..columns)
        .map(|column| {
            let ago = window_s * (columns - column) as f64 / columns as f64;
            if in_minutes {
                format!("-{} min", ago / 60.0)
            } else {
                format!("-{ago} s")
            }
        })
        .collect();
    labels.push("now".to_string());
    labels
}

/// The readings of the last `window_s` seconds of sample time (newest.t - t <= window_s, with 1e-9),
/// the newest at each plot's right edge; per strip the axis of deviation 11. Values that are not
/// finite are left out of the axis and the line.
pub fn scene(history: &VecDeque<Fnb58Reading>, window_s: f64, plots: [Rect; 3]) -> Scene {
    let newest = history.back().map_or(0.0, |reading| reading.t);
    let shown: Vec<&Fnb58Reading> = history
        .iter()
        .filter(|reading| newest - reading.t <= window_s + 1e-9)
        .collect();
    let enough = shown.len() >= 2;
    let strip = |series: Series, plot: Rect| {
        let mut strip = Strip {
            series,
            points: Vec::new(),
            labels: Vec::new(),
        };
        if !enough {
            return strip;
        }
        let values: Vec<(f64, f64)> = shown
            .iter()
            .map(|reading| (reading.t, series.value(reading)))
            .filter(|(_, value)| value.is_finite())
            .collect();
        let (low, high) = values.iter().fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(low, high), (_, value)| (low.min(*value), high.max(*value)),
        );
        let axis = series.axis(low, high);
        let x_of =
            |t: f64| plot.right() - ((newest - t) / window_s * f64::from(plot.width())) as f32;
        strip.points = values
            .iter()
            .map(|(t, value)| pos2(x_of(*t), axis.y(*value, plot.bottom(), plot.height())))
            .collect();
        strip.labels = axis.labels(series.unit());
        strip
    };
    Scene {
        strips: std::array::from_fn(|index| strip(Series::ALL[index], plots[index])),
        hint: (!enough).then_some(HINT),
    }
}

/// Space around the header row and the strips.
const PAD: f32 = 16.0;
const HEADER: f32 = 40.0;
/// Between the items of the header row.
const HEADER_GAP: f32 = 10.0;
const WINDOW_SEGMENT: f32 = 46.0;
const CLEAR_WIDTH: f32 = 56.0;
/// Between the plot boxes.
const STRIP_GAP: f32 = 6.0;
/// Inside a plot box around its plot: the value labels at the left, the time labels under the
/// bottom plot.
const PLOT_LEFT: f32 = 52.0;
const PLOT_RIGHT: f32 = 12.0;
const PLOT_TOP: f32 = 8.0;
const PLOT_BOTTOM: f32 = 8.0;
const TIME_ROW: f32 = 20.0;
/// The title of a strip: from the plot's left and top edges, its size and letter spacing.
const TITLE_LEFT: f32 = 8.0;
const TITLE_TOP: f32 = 6.0;
const TITLE_SIZE: f32 = 11.0;
const TITLE_SPACING: f32 = 0.44;

const WINDOW: &str = "meter.trend.window";
const CLEAR: &str = "meter.trend.clear";
const CLEAR_TIP: &str = "Clear the trend; totals and recording keep running";

/// The three plot boxes and the plots inside them for the strip area `area` ("Sizes, Trend").
pub fn strips(area: Rect) -> ([Rect; 3], [Rect; 3]) {
    let fixed = 2.0 * STRIP_GAP + 3.0 * PLOT_TOP + 2.0 * PLOT_BOTTOM + TIME_ROW;
    let height = ((area.height() - fixed) / 3.0).max(0.0);
    let pitch = PLOT_TOP + height + PLOT_BOTTOM + STRIP_GAP;
    let boxes: [Rect; 3] = std::array::from_fn(|index| {
        let top = area.top() + index as f32 * pitch;
        let below = if index == 2 { TIME_ROW } else { PLOT_BOTTOM };
        Rect::from_x_y_ranges(area.x_range(), top..=top + PLOT_TOP + height + below)
    });
    let plots = boxes.map(|plot_box| {
        let top = plot_box.top() + PLOT_TOP;
        Rect::from_min_max(
            pos2(plot_box.left() + PLOT_LEFT, top),
            pos2(plot_box.right() - PLOT_RIGHT, top + height),
        )
    });
    (boxes, plots)
}

/// The trend in `ui.max_rect()`: a header row with the label, the window and Clear, under it the
/// three strips `meter.trend.voltage`, `.current` and `.power`.
pub fn show(app: &mut BenchControlApp, ui: &mut Ui) {
    let area = ui.max_rect();
    let header = Rect::from_x_y_ranges(
        area.left() + PAD..=area.right() - PAD,
        area.top()..=area.top() + HEADER,
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt("meter.trend.header")
            .max_rect(header)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = HEADER_GAP;
    controls::section_label(&mut row, "Trend");
    let segments = WINDOWS.map(|(_, label)| (WINDOW_SEGMENT, Seg::Text(label)));
    // A window that is not one of `WINDOWS` selects no segment.
    let window = app.fnb58_trend_window_s;
    let selected = WINDOWS.iter().position(|(seconds, _)| *seconds == window);
    if let Some(index) = controls::segmented(&mut row, WINDOW, &segments, selected, true) {
        app.fnb58_trend_window_s = WINDOWS[index].0;
    }

    let mut right = ui.new_child(
        UiBuilder::new()
            .id_salt("meter.trend.header.right")
            .max_rect(header)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if controls::small_button(&mut right, CLEAR, "Clear", CLEAR_WIDTH).clicked() {
        clear_click(app);
    }
    tip(ui, &[controls::id(CLEAR)], Some(CLEAR_TIP));

    let strip_area = Rect::from_min_max(
        pos2(area.left() + PAD, header.bottom()),
        pos2(area.right() - PAD, area.bottom() - PAD),
    );
    let (boxes, plots) = strips(strip_area);
    for (series, plot_box) in Series::ALL.into_iter().zip(boxes) {
        ui.interact(plot_box, controls::id(series.name()), Sense::hover());
    }
    let window = app.fnb58_trend_window_s;
    let scene = scene(&app.fnb58_history, window, plots);
    paint(ui, boxes, plots, &scene, &time_labels(window));
}

/// Per strip the plot box, its grid, the line, the value labels and the title; the time labels
/// under the bottom plot and the hint in the middle one.
fn paint(ui: &Ui, boxes: [Rect; 3], plots: [Rect; 3], scene: &Scene, times: &[String]) {
    let p = palette();
    for ((plot_box, plot), strip) in boxes.into_iter().zip(plots).zip(&scene.strips) {
        plotting::plot_box(ui, plot_box);
        plotting::grid(ui, plot, ROWS, times.len());
        let color = strip.series.color();
        plotting::line(&plotting::line_painter(ui, plot), &strip.points, color);
        plotting::left_labels(ui, plot_box, plot, ROWS, &strip.labels, p.plot_text);
        title(ui, plot, strip.series);
    }
    plotting::time_labels(ui, boxes[2], plots[2], times);
    if let Some(hint) = scene.hint {
        plotting::hint(ui, plots[1], hint);
    }
}

/// The title of the strip of `series` in its plot's top left corner, in the series color.
fn title(ui: &Ui, plot: Rect, series: Series) {
    let color = series.color();
    let mut format = TextFormat::simple(theme::font(UI_SEMIBOLD, TITLE_SIZE), color);
    format.extra_letter_spacing = TITLE_SPACING;
    let width = (plot.width() - TITLE_LEFT).max(0.0);
    let galley = controls::fitted_format(ui, series.title(), format, width);
    let at = pos2(plot.left() + TITLE_LEFT, plot.top() + TITLE_TOP);
    ui.painter().galley(at, galley, color);
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::app::demo;
    use crate::core::types::{ConnectionState, UiMode};
    use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event};
    use crate::ui::console::meter::side;
    use crate::ui::console::testing::{
        Bench, Driver, SIZES, assert_labels_apart, assert_region_fits, meter_benches,
    };

    /// The controls of the trend region.
    const NAMES: [&str; 5] = [
        "meter.trend.window",
        "meter.trend.clear",
        "meter.trend.voltage",
        "meter.trend.current",
        "meter.trend.power",
    ];
    const BOXES: [&str; 3] = [
        "meter.trend.voltage",
        "meter.trend.current",
        "meter.trend.power",
    ];

    fn plots() -> [Rect; 3] {
        [0.0, 120.0, 240.0].map(|top| Rect::from_min_max(pos2(0.0, top), pos2(600.0, top + 100.0)))
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn the_strips_of_the_demo_minute() {
        let history: VecDeque<_> = demo::fnb58_readings().into();
        let scene = scene(&history, 60.0, plots());
        assert_eq!(scene.hint, None);
        let [volts, amps, watts] = &scene.strips;
        assert_eq!(volts.labels, ["5.00 V", "5.05 V", "5.10 V", "5.15 V"]);
        assert_eq!(amps.labels, ["0.0 A", "0.2 A", "0.4 A", "0.6 A"]);
        assert_eq!(watts.labels, ["0 W", "1 W", "2 W", "3 W"]);
        assert!(scene.strips.iter().all(|strip| strip.points.len() == 600));
        let newest = *volts.points.last().unwrap();
        assert!(close(newest.x, 600.0) && close(newest.y, 45.87));
        assert!(close(amps.points.last().unwrap().y, 120.0 + 29.78));
        assert!(close(watts.points.last().unwrap().y, 240.0 + 28.64));
        assert!(close(volts.points[0].x, 600.0 - 59.9 / 60.0 * 600.0));
    }

    #[test]
    fn the_window_cuts_older_readings_and_the_newest_is_at_the_right() {
        let history: VecDeque<_> = demo::fnb58_readings().into();
        let scene = scene(&history, 30.0, plots());
        assert!(scene.strips.iter().all(|strip| strip.points.len() == 301));
        assert!(close(scene.strips[0].points[0].x, 0.0));
        assert_eq!(
            time_labels(30.0),
            ["-30 s", "-25 s", "-20 s", "-15 s", "-10 s", "-5 s", "now"]
        );
        assert_eq!(
            time_labels(60.0),
            ["-60 s", "-50 s", "-40 s", "-30 s", "-20 s", "-10 s", "now"]
        );
        assert_eq!(
            time_labels(300.0),
            ["-5 min", "-4 min", "-3 min", "-2 min", "-1 min", "now"]
        );
        assert_eq!(
            time_labels(600.0),
            ["-10 min", "-8 min", "-6 min", "-4 min", "-2 min", "now"]
        );
        assert_eq!(time_labels(45.0), ["-45 s", "now"]);
        // Every window has a grid of its own seconds.
        for (seconds, label) in WINDOWS {
            let grids = TIME_GRIDS.iter().filter(|(grid, _, _)| *grid == seconds);
            assert_eq!(grids.count(), 1, "{label}");
        }
    }

    #[test]
    fn without_two_readings_the_strips_show_the_hint() {
        let mut history: VecDeque<_> = demo::fnb58_readings().into();
        history.drain(..599);
        for history in [VecDeque::new(), history] {
            let scene = scene(&history, 60.0, plots());
            assert_eq!(scene.hint, Some(HINT));
            assert!(
                scene
                    .strips
                    .iter()
                    .all(|strip| strip.points.is_empty() && strip.labels.is_empty())
            );
        }
    }

    #[test]
    fn the_window_is_shared_with_classic_and_sends_nothing() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        for (index, (seconds, _)) in WINDOWS.into_iter().enumerate() {
            bench.click_item("meter.trend.window", index);
            assert_eq!(bench.app.fnb58_trend_window_s, seconds);
        }
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        bench.app.set_ui_mode(UiMode::Classic);
        bench.frame();
        assert_eq!(bench.app.fnb58_trend_window_s, 600.0);
    }

    #[test]
    fn clear_empties_the_trend_and_keeps_totals_and_recording() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let totals_before = side::totals(&bench.app, 0.0);
        bench.click("meter.trend.clear"); // one click
        assert!(bench.app.fnb58_history.is_empty());
        assert!(bench.app.fnb58_recording.is_some() && bench.app.fnb58_reading.is_some());
        let totals_after = side::totals(&bench.app, 0.0);
        assert_eq!(
            (totals_after.energy, totals_after.rows),
            (totals_before.energy, totals_before.rows)
        );
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    #[test]
    fn clear_works_without_a_connection() {
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        bench.click("meter.trend.clear");
        assert!(bench.app.fnb58_history.is_empty());
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    #[test]
    fn a_reconnect_starts_an_empty_trend() {
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        let reading = bench.app.fnb58_reading.unwrap();
        let connected = Fnb58Event::ConnectionStateChanged(ConnectionState::Connected);
        bench.meter_events.send(connected).unwrap();
        bench
            .meter_events
            .send(Fnb58Event::Reading(reading))
            .unwrap();
        bench.frame();
        assert_eq!(bench.app.fnb58_history.len(), 1);
        let window = bench.app.fnb58_trend_window_s;
        assert_eq!(
            scene(&bench.app.fnb58_history, window, plots()).hint,
            Some(HINT)
        );
        assert!(bench.painted_texts().iter().any(|text| text == HINT));
    }

    /// The fit check of the trend region; with two readings or more no value label touches a time
    /// label, with fewer the hint is painted.
    fn assert_trend_fits(bench: &mut Bench, what: &str) {
        assert_region_fits(bench, "meter.region.trend", &NAMES, what);
        if bench.app.fnb58_history.len() < 2 {
            let painted = bench.painted_texts();
            assert!(painted.iter().any(|text| text == HINT), "{what}: no hint");
            return;
        }
        let times: Vec<String> = WINDOWS
            .iter()
            .flat_map(|(seconds, _)| time_labels(*seconds))
            .collect();
        let times: Vec<&str> = times.iter().map(String::as_str).collect();
        // The hint and the titles are neither value nor time labels.
        let mut skip = vec![HINT];
        skip.extend(Series::ALL.map(Series::title));
        assert_labels_apart(bench, &BOXES, &times, &skip, what);
    }

    #[test]
    fn the_meter_trend_fits_at_every_size_and_scale() {
        for states in [
            &[][..],
            &[DemoState::MeterWide][..],
            &[DemoState::MeterCleared][..],
        ] {
            for (label, mut bench) in meter_benches(states) {
                let what = format!("{label} {states:?}");
                assert_trend_fits(&mut bench, &what);
                if bench.ctx().screen_rect().width() > 1201.0 {
                    continue;
                }
                for (seconds, _) in WINDOWS {
                    bench.app.fnb58_trend_window_s = seconds;
                    bench.frame();
                    assert_trend_fits(&mut bench, &format!("{what} {seconds} s"));
                }
            }
        }
        for size in SIZES {
            let mut bench = Bench::meter_mixed(size);
            let what = format!("FNB58 mixed at {}x{}", size[0], size[1]);
            assert_trend_fits(&mut bench, &what);
        }
    }
}
