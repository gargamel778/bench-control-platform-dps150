//! The trend of a supply page: voltage and current, or power, over the last 1, 5 or 15 minutes.
//! The scene is computed from the history (pure) and painted with egui's painter (deviation 18).
//! It ends at the newest sample, not at the clock (deviation 17). Mode and window are session
//! state of the page and send nothing; they work while the supply is not connected (deviation 34).

use std::collections::VecDeque;

use eframe::egui::{
    Align, CornerRadius, Layout, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2,
};

use super::ui_of;
use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyField, SupplyKind, SupplySample};
use crate::ui::console::controls::{self, Seg};
use crate::ui::console::theme::{self, MONO, UI, palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrendMode {
    #[default]
    VoltsAmps,
    Power,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrendWindow {
    Min1,
    #[default]
    Min5,
    Min15,
}

impl TrendWindow {
    const ALL: [TrendWindow; 3] = [TrendWindow::Min1, TrendWindow::Min5, TrendWindow::Min15];

    pub fn seconds(self) -> f64 {
        match self {
            Self::Min1 => 60.0,
            Self::Min5 => 300.0,
            Self::Min15 => 900.0,
        }
    }

    /// Labels of the time grid from the left edge to "now".
    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Min1 => &["-60 s", "-50 s", "-40 s", "-30 s", "-20 s", "-10 s", "now"],
            Self::Min5 => &["-5 min", "-4 min", "-3 min", "-2 min", "-1 min", "now"],
            Self::Min15 => &["-15 min", "-12 min", "-9 min", "-6 min", "-3 min", "now"],
        }
    }
}

/// Rows of the value grid.
pub const ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub low: f64,
    pub step: f64,
}

impl Axis {
    pub fn high(&self) -> f64 {
        self.low + self.step * ROWS as f64
    }

    /// `value` as a y between `bottom` (the low end) and `bottom - height` (the high end).
    fn y(&self, value: f64, bottom: f32, height: f32) -> f32 {
        let share = (value - self.low) / (self.high() - self.low);
        bottom - (share * f64::from(height)) as f32
    }

    /// The ROWS + 1 labels from the bottom up: "11.7 V".
    fn labels(&self, unit: &str) -> Vec<String> {
        let decimals = label_decimals(self.step);
        (0..=ROWS)
            .map(|row| {
                let value = self.low + self.step * row as f64;
                // No "-0.0" where a row lies at zero up to rounding.
                let value = if value.abs() < self.step * 1e-6 {
                    0.0
                } else {
                    value
                };
                format!("{value:.decimals$} {unit}")
            })
            .collect()
    }
}

/// `mantissa` times ten to the `exponent`, as close as an `f64` gets (0.002, not 0.0020000000000000005).
fn scaled(mantissa: f64, exponent: i32) -> f64 {
    if exponent < 0 {
        mantissa / 10f64.powi(-exponent)
    } else {
        mantissa * 10f64.powi(exponent)
    }
}

/// The smallest of 1, 2, 2.5 and 5 times a power of ten with `step * ROWS >= span`. A span that
/// is not a positive finite number gives 1.
pub fn nice_step(span: f64) -> f64 {
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let rows = ROWS as f64;
    let exponent = (span / rows).log10().floor() as i32;
    for power in exponent - 1..=exponent + 1 {
        for mantissa in [1.0, 2.0, 2.5, 5.0] {
            let step = scaled(mantissa, power);
            if step * rows >= span * (1.0 - 1e-9) {
                return step;
            }
        }
    }
    scaled(1.0, exponent + 2)
}

/// From 0 to above `max`: the step is `nice_step(max * 1.1)`, for a `max` of at least 0.01.
pub fn axis_from_zero(max: f64) -> Axis {
    let max = if max.is_finite() { max.max(0.01) } else { 0.01 };
    Axis {
        low: 0.0,
        step: nice_step(max * 1.1),
    }
}

/// Around `min..=max` with at least `min_span`: the middle of the data minus three steps, on a
/// multiple of the step, never below zero for data that is not; the step grows until the six rows
/// hold the data. Bounds that are not finite or not ordered count as 0, 0.
pub fn axis_around(min: f64, max: f64, min_span: f64) -> Axis {
    let (min, max) = if min.is_finite() && max.is_finite() && min <= max {
        (min, max)
    } else {
        (0.0, 0.0)
    };
    let mut step = nice_step((max - min).max(min_span));
    // The step grows by at least 2x per round; 64 rounds end any finite span.
    for _ in 0..64 {
        let middle = (min + max) / 2.0;
        let mut low = ((middle - 3.0 * step) / step).round() * step;
        if (low < 0.0 && min >= 0.0) || low == 0.0 {
            low = 0.0;
        }
        let axis = Axis { low, step };
        if low <= min + 1e-9 && axis.high() >= max - 1e-9 {
            return axis;
        }
        step = nice_step(step * ROWS as f64 * 1.01);
    }
    Axis { low: min, step }
}

/// Decimals of an axis label: the fewest of 0 to 3 that print the step exactly (2.5: 1; 0.25: 2).
pub fn label_decimals(step: f64) -> usize {
    (0..3)
        .find(|&decimals| {
            let shifted = step * 10f64.powi(decimals as i32);
            (shifted - shifted.round()).abs() < 1e-6
        })
        .unwrap_or(3)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Series {
    Voltage,
    Current,
    Power,
}

impl Series {
    fn value(self, sample: &SupplySample) -> f64 {
        match self {
            Self::Voltage => sample.voltage,
            Self::Current => sample.current,
            Self::Power => sample.power,
        }
    }
}

/// Two neighbouring samples further apart than this are not joined by a line (deviation 33).
pub const GAP_SECS: f64 = 5.0;

const HINT: &str = "No trend data yet";

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// The pieces of each line, oldest first, inside `plot`. A series has one piece unless its
    /// samples have a hole of more than `GAP_SECS`; then one piece per run, in time order, pieces
    /// of one series next to each other. A piece of a single point is kept and paints nothing.
    pub lines: Vec<(Series, Vec<Pos2>)>,
    /// Labels of the left axis from the bottom row line to the top one (ROWS + 1 texts): "11.7 V".
    pub left: Vec<String>,
    /// The right axis in V + I; empty in Power.
    pub right: Vec<String>,
    /// y of the dashed current limit in V + I, if the supply has data.
    pub limit_y: Option<f32>,
    /// "No trend data yet" with fewer than two samples in the window.
    pub hint: Option<&'static str>,
}

/// The smallest and largest finite value of `series`; infinities if there is none.
fn range(samples: &[SupplySample], series: Series) -> (f64, f64) {
    samples
        .iter()
        .map(|sample| series.value(sample))
        .filter(|value| value.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        })
}

/// The pieces of `series` on `axis`: a new piece after a hole of more than `GAP_SECS` and around
/// a value that is not finite.
fn pieces(
    samples: &[SupplySample],
    series: Series,
    axis: Axis,
    x_of: impl Fn(f64) -> f32,
    plot: Rect,
) -> Vec<(Series, Vec<Pos2>)> {
    let mut pieces = Vec::new();
    let mut piece: Vec<Pos2> = Vec::new();
    let mut previous: Option<f64> = None;
    for sample in samples {
        let value = series.value(sample);
        let joined = previous.is_some_and(|t| sample.t - t <= GAP_SECS);
        if !joined && !piece.is_empty() {
            pieces.push((series, std::mem::take(&mut piece)));
        }
        if value.is_finite() {
            piece.push(pos2(
                x_of(sample.t),
                axis.y(value, plot.bottom(), plot.height()),
            ));
            previous = Some(sample.t);
        } else {
            previous = None;
        }
    }
    if !piece.is_empty() {
        pieces.push((series, piece));
    }
    pieces
}

/// The newest sample is at the right edge; samples older than the window are left out. The mode
/// and window controls work whether the supply is connected or not (deviation 34).
pub fn scene(
    history: &VecDeque<SupplySample>,
    mode: TrendMode,
    window: TrendWindow,
    current_limit: Option<f64>,
    plot: Rect,
) -> Scene {
    let seconds = window.seconds();
    let newest = history.back().map_or(0.0, |sample| sample.t);
    let shown: Vec<SupplySample> = history
        .iter()
        .filter(|sample| newest - sample.t <= seconds + 1e-9)
        .copied()
        .collect();
    let x_of = |t: f64| plot.right() - ((newest - t) / seconds * f64::from(plot.width())) as f32;
    let enough = shown.len() >= 2;
    let lines_of = |series: Series, axis: Axis| {
        if enough {
            pieces(&shown, series, axis, x_of, plot)
        } else {
            Vec::new()
        }
    };
    let hint = (!enough).then_some(HINT);
    match mode {
        TrendMode::VoltsAmps => {
            let (low, high) = range(&shown, Series::Voltage);
            let volts = axis_around(low, high, 0.6);
            let (_, high) = range(&shown, Series::Current);
            let limit = current_limit.filter(|limit| limit.is_finite());
            let top = high.max(limit.unwrap_or(f64::NEG_INFINITY));
            let amps = axis_from_zero(top);
            let mut lines = lines_of(Series::Voltage, volts);
            lines.extend(lines_of(Series::Current, amps));
            Scene {
                lines,
                left: volts.labels("V"),
                right: amps.labels("A"),
                limit_y: limit.map(|limit| amps.y(limit, plot.bottom(), plot.height())),
                hint,
            }
        }
        TrendMode::Power => {
            let (_, high) = range(&shown, Series::Power);
            let watts = axis_from_zero(high);
            Scene {
                lines: lines_of(Series::Power, watts),
                left: watts.labels("W"),
                right: Vec::new(),
                limit_y: None,
                hint,
            }
        }
    }
}

/// Space around the header row and the plot box.
const PAD: f32 = 16.0;
const HEADER: f32 = 40.0;
/// Between the items of the header row.
const HEADER_GAP: f32 = 10.0;
const MODE_SEGMENTS: [f32; 2] = [48.0, 54.0];
const WINDOW_SEGMENT: f32 = 46.0;
/// Inside the plot box: room for the axis labels and the time labels.
const LABELS_LEFT: f32 = 52.0;
const LABELS_RIGHT: f32 = 52.0;
const LABELS_RIGHT_POWER: f32 = 12.0;
const LABELS_TOP: f32 = 10.0;
const LABELS_BOTTOM: f32 = 20.0;
/// Between an axis label and the plot, and between it and the box edge.
const LABEL_GAP: f32 = 6.0;
const LABEL_EDGE: f32 = 2.0;
/// Between the plot and the top of a time label (13 high): it ends 2 above the box edge.
const TIME_GAP: f32 = 5.0;
/// Between the bottom of the lowest axis labels and the top of the time labels: the lowest axis
/// labels sit this much higher than centred on the bottom grid line would put them.
const TIME_CLEAR: f32 = 1.0;
/// A legend entry: swatch, gap to its text, gap to the next entry.
const SWATCH: f32 = 14.0;
const SWATCH_GAP: f32 = 6.0;
const LEGEND_GAP: f32 = 14.0;

/// The trend in `ui.max_rect()`: a header row with the label, the mode and window controls and
/// the legend, under it the plot box `supply.trend.plot`.
pub fn show(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind) {
    let area = ui.max_rect();
    let state = ui_of(app, kind);
    let (mode, window) = (state.trend, state.window);

    let header = Rect::from_x_y_ranges(
        area.left() + PAD..=area.right() - PAD,
        area.top()..=area.top() + HEADER,
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt("supply.trend.header")
            .max_rect(header)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = HEADER_GAP;
    controls::section_label(&mut row, "Trend");
    let segments = [
        (MODE_SEGMENTS[0], Seg::Text("V + I")),
        (MODE_SEGMENTS[1], Seg::Text("Power")),
    ];
    let selected = match mode {
        TrendMode::VoltsAmps => 0,
        TrendMode::Power => 1,
    };
    let picked_mode = controls::segmented(
        &mut row,
        "supply.trend.mode",
        &segments,
        Some(selected),
        true,
    );
    let segments = [
        (WINDOW_SEGMENT, Seg::Text("1 min")),
        (WINDOW_SEGMENT, Seg::Text("5 min")),
        (WINDOW_SEGMENT, Seg::Text("15 min")),
    ];
    let selected = TrendWindow::ALL.iter().position(|each| *each == window);
    let picked_window =
        controls::segmented(&mut row, "supply.trend.window", &segments, selected, true);
    let controls_right = row.min_rect().right();

    let state = ui_of(app, kind);
    match picked_mode {
        Some(0) => state.trend = TrendMode::VoltsAmps,
        Some(_) => state.trend = TrendMode::Power,
        None => {}
    }
    if let Some(index) = picked_window {
        state.window = TrendWindow::ALL[index];
    }
    let (mode, window) = (state.trend, state.window);

    paint_legend(ui, header, controls_right, mode);

    let plot_box = Rect::from_min_max(
        pos2(area.left() + PAD, header.bottom()),
        pos2(area.right() - PAD, area.bottom() - PAD),
    );
    ui.interact(plot_box, controls::id("supply.trend.plot"), Sense::hover());
    let right = match mode {
        TrendMode::VoltsAmps => LABELS_RIGHT,
        TrendMode::Power => LABELS_RIGHT_POWER,
    };
    let plot = Rect::from_min_max(
        pos2(plot_box.left() + LABELS_LEFT, plot_box.top() + LABELS_TOP),
        pos2(plot_box.right() - right, plot_box.bottom() - LABELS_BOTTOM),
    );
    let limit = app
        .supply_data(kind)
        .map(|data| data.value(SupplyField::Current));
    let scene = scene(app.supply_history(kind), mode, window, limit, plot);
    paint(ui, plot_box, plot, &scene, mode, window);
}

/// The legend at the right of the header row, right to left, never left of `left`.
fn paint_legend(ui: &Ui, header: Rect, left: f32, mode: TrendMode) {
    let p = palette();
    let entries: &[(&str, _, bool)] = match mode {
        TrendMode::VoltsAmps => &[
            ("Voltage", p.series_v, false),
            ("Current", p.series_a, false),
            ("Current limit", p.series_a, true),
        ],
        TrendMode::Power => &[("Power", p.series_w, false)],
    };
    let font = theme::font(UI, 11.0);
    let room = (header.right() - left - HEADER_GAP).max(0.0);
    let mut x = header.right();
    let y = header.center().y;
    for (text, color, dashed) in entries.iter().rev() {
        let galley = controls::fitted(ui, text, font.clone(), p.text2, room);
        x -= galley.size().x;
        let text_x = x;
        x -= SWATCH_GAP + SWATCH;
        let ends = [pos2(x, y), pos2(x + SWATCH, y)];
        let stroke = Stroke::new(2.0, *color);
        if *dashed {
            ui.painter()
                .extend(Shape::dashed_line(&ends, stroke, 4.0, 3.0));
        } else {
            ui.painter().line_segment(ends, stroke);
        }
        ui.painter()
            .galley(pos2(text_x, y - galley.size().y / 2.0), galley, p.text2);
        x -= LEGEND_GAP;
    }
}

/// The plot box, its grid, the lines, the limit, the labels and the hint.
fn paint(ui: &Ui, plot_box: Rect, plot: Rect, scene: &Scene, mode: TrendMode, window: TrendWindow) {
    let p = palette();
    let painter = ui.painter();
    painter.rect(
        plot_box,
        CornerRadius::same(8),
        p.plot_bg,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );

    // Grid. Lines sit on pixel centres to stay 1 px wide.
    let crisp = |value: f32| value.round() + 0.5;
    let grid = Stroke::new(1.0, p.plot_grid);
    let row_y = |row: usize| plot.bottom() - plot.height() * row as f32 / ROWS as f32;
    for row in 0..=ROWS {
        painter.hline(plot.x_range(), crisp(row_y(row)), grid);
    }
    let times = window.labels();
    let columns = times.len().saturating_sub(1).max(1);
    let column_x = |column: usize| plot.left() + plot.width() * column as f32 / columns as f32;
    for column in 0..times.len() {
        painter.vline(crisp(column_x(column)), plot.y_range(), grid);
    }

    // The limit under the lines.
    let lines = painter.with_clip_rect(plot.expand(1.0).intersect(ui.clip_rect()));
    if let Some(y) = scene.limit_y {
        let ends = [pos2(plot.left(), y), pos2(plot.right(), y)];
        let stroke = Stroke::new(1.0, p.series_a.gamma_multiply(0.65));
        lines.extend(Shape::dashed_line(&ends, stroke, 6.0, 4.0));
    }
    for (series, points) in &scene.lines {
        if points.len() < 2 {
            continue;
        }
        let color = match series {
            Series::Voltage => p.series_v,
            Series::Current => p.series_a,
            Series::Power => p.series_w,
        };
        lines.add(Shape::line(points.clone(), Stroke::new(1.5, color)));
    }

    // Axis labels, right-aligned in their slots on both sides.
    let font = theme::font(MONO, 10.0);
    let left_color = match mode {
        TrendMode::VoltsAmps => p.series_v,
        TrendMode::Power => p.series_w,
    };
    let left_slot = plot.left() - LABEL_GAP - (plot_box.left() + LABEL_EDGE);
    let right_end = plot_box.right() - LABEL_EDGE;
    let right_slot = right_end - (plot.right() + LABEL_GAP);
    // Centred on its grid line, but the lowest ones end above the time labels.
    let label_top = |row: usize, height: f32| {
        let above_times = plot.bottom() + TIME_GAP - TIME_CLEAR - height;
        (row_y(row) - height / 2.0).min(above_times)
    };
    for (row, text) in scene.left.iter().enumerate() {
        let galley = controls::fitted(ui, text, font.clone(), left_color, left_slot);
        let at = pos2(
            plot.left() - LABEL_GAP - galley.size().x,
            label_top(row, galley.size().y),
        );
        painter.galley(at, galley, left_color);
    }
    for (row, text) in scene.right.iter().enumerate() {
        let galley = controls::fitted(ui, text, font.clone(), p.series_a, right_slot);
        let at = pos2(right_end - galley.size().x, label_top(row, galley.size().y));
        painter.galley(at, galley, p.series_a);
    }
    // Time labels centred under their grid lines, each in what the box leaves on both sides.
    for (column, text) in times.iter().enumerate() {
        let x = column_x(column);
        let half = (x - plot_box.left()).min(plot_box.right() - x) - LABEL_EDGE;
        let galley = controls::fitted(ui, text, font.clone(), p.plot_text, 2.0 * half.max(0.0));
        let at = pos2(x - galley.size().x / 2.0, plot.bottom() + TIME_GAP);
        painter.galley(at, galley, p.plot_text);
    }

    if let Some(hint) = scene.hint {
        let galley = controls::fitted(ui, hint, theme::font(UI, 12.0), p.text3, plot.width());
        painter.galley(plot.center() - galley.size() / 2.0, galley, p.text3);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HINT: &str = "No trend data yet";

    fn plot() -> Rect {
        Rect::from_min_max(pos2(50.0, 100.0), pos2(550.0, 400.0))
    }

    fn sample(t: f64) -> SupplySample {
        SupplySample {
            t,
            voltage: 12.0,
            current: 0.5,
            power: 6.0,
        }
    }

    /// Samples every 0.5 s from `from` to `to`, both included.
    fn samples(from: f64, to: f64) -> Vec<SupplySample> {
        let count = ((to - from) / 0.5).round() as usize + 1;
        (0..count)
            .map(|index| sample(from + index as f64 * 0.5))
            .collect()
    }

    fn history(samples: &[SupplySample]) -> VecDeque<SupplySample> {
        samples.iter().copied().collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// Series and point count of each piece.
    fn shape(scene: &Scene) -> Vec<(Series, usize)> {
        scene
            .lines
            .iter()
            .map(|(series, points)| (*series, points.len()))
            .collect()
    }

    #[test]
    fn axes_have_six_rows_of_a_round_step() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        for (span, step) in [
            (0.6, 0.1),
            (0.61, 0.2),
            (1.2, 0.2),
            (1.32, 0.25),
            (2.2, 0.5),
            (3.0, 0.5),
            (3.3, 1.0),
            (11.0, 2.0),
            (13.0, 2.5),
            (33.0, 10.0),
            (330.0, 100.0),
            (0.01, 0.002),
        ] {
            assert!(near(nice_step(span), step), "{span}: {}", nice_step(span));
        }
        // Current and power: from zero to above the larger of the data and the limit.
        for (max, step, high) in [
            (2.0, 0.5, 3.0),
            (1.2, 0.25, 1.5),
            (10.0, 2.0, 12.0),
            (8.2, 2.0, 12.0),
            (300.0, 100.0, 600.0),
            (0.0, 0.002, 0.012),
        ] {
            let axis = axis_from_zero(max);
            assert!(
                near(axis.low, 0.0) && near(axis.step, step) && near(axis.high(), high),
                "{max}: {axis:?}"
            );
        }
        assert!(axis_from_zero(f64::NAN).step > 0.0);

        // Voltage: around the data, at least 0.6 V.
        for (min, max, low, step) in [
            (12.0, 12.0, 11.7, 0.1),  // the mockup's HM310T axis
            (4.862, 5.003, 4.6, 0.1), // the mockup's IPS3608 axis
            (0.0, 0.0, 0.0, 0.1),
            (0.0, 30.0, 0.0, 5.0),
            (3.3, 24.0, 0.0, 5.0),
            (11.96, 12.61, 11.6, 0.2),
            (-0.002, 0.004, -0.3, 0.1),
            (f64::NAN, 5.0, 0.0, 0.1),
        ] {
            let axis = axis_around(min, max, 0.6);
            assert!(
                near(axis.low, low) && near(axis.step, step),
                "{min}..{max}: {axis:?}"
            );
            assert!(
                axis.low.is_sign_positive() || axis.low < 0.0,
                "a zero is +0.0: {axis:?}"
            );
        }
        for (step, decimals) in [
            (100.0, 0),
            (5.0, 0),
            (2.5, 1),
            (1.0, 0),
            (0.5, 1),
            (0.25, 2),
            (0.1, 1),
            (0.05, 2),
            (0.025, 3),
            (0.002, 3),
            (0.0005, 3),
        ] {
            assert_eq!(label_decimals(step), decimals, "{step}");
        }
        // The mockup's IPS3608 current axis.
        let axis = axis_from_zero(1.2);
        let labels: Vec<String> = (0..=ROWS)
            .map(|row| {
                format!(
                    "{:.*} A",
                    label_decimals(axis.step),
                    axis.low + axis.step * row as f64
                )
            })
            .collect();
        assert_eq!(
            labels,
            [
                "0.00 A", "0.25 A", "0.50 A", "0.75 A", "1.00 A", "1.25 A", "1.50 A"
            ]
        );
    }

    #[test]
    fn the_scene_ends_at_the_newest_sample_and_covers_the_window() {
        let history = history(&samples(-899.5, 0.0));
        assert_eq!(history.len(), 1800);
        let five = scene(
            &history,
            TrendMode::VoltsAmps,
            TrendWindow::Min5,
            Some(2.0),
            plot(),
        );
        assert_eq!(
            shape(&five),
            [(Series::Voltage, 601), (Series::Current, 601)]
        );
        for (_, points) in &five.lines {
            assert!(close(points[0].x, 50.0), "{:?}", points[0]);
            assert!(close(points[points.len() - 1].x, 550.0));
        }
        assert!(five.lines[0].1.iter().all(|point| close(point.y, 250.0)));
        assert_eq!(
            five.left,
            [
                "11.7 V", "11.8 V", "11.9 V", "12.0 V", "12.1 V", "12.2 V", "12.3 V"
            ]
        );
        assert_eq!(
            five.right,
            [
                "0.0 A", "0.5 A", "1.0 A", "1.5 A", "2.0 A", "2.5 A", "3.0 A"
            ]
        );
        let limit = five.limit_y.expect("a limit line");
        assert!(close(limit, 200.0), "{limit}");
        assert_eq!(five.hint, None);

        let power = scene(
            &history,
            TrendMode::Power,
            TrendWindow::Min15,
            Some(2.0),
            plot(),
        );
        assert_eq!(shape(&power), [(Series::Power, 1800)]);
        assert!(power.right.is_empty());
        assert_eq!(power.limit_y, None);
        assert_eq!(
            power.left,
            ["0 W", "2 W", "4 W", "6 W", "8 W", "10 W", "12 W"]
        );

        let one = scene(
            &history,
            TrendMode::VoltsAmps,
            TrendWindow::Min1,
            Some(2.0),
            plot(),
        );
        assert_eq!(
            shape(&one),
            [(Series::Voltage, 121), (Series::Current, 121)]
        );

        let labels: Vec<&[&str]> = [TrendWindow::Min1, TrendWindow::Min5, TrendWindow::Min15]
            .map(TrendWindow::labels)
            .to_vec();
        assert_eq!(
            labels,
            [
                &["-60 s", "-50 s", "-40 s", "-30 s", "-20 s", "-10 s", "now"][..],
                &["-5 min", "-4 min", "-3 min", "-2 min", "-1 min", "now"][..],
                &["-15 min", "-12 min", "-9 min", "-6 min", "-3 min", "now"][..],
            ]
        );
        assert_eq!(
            [TrendWindow::Min1, TrendWindow::Min5, TrendWindow::Min15].map(TrendWindow::seconds),
            [60.0, 300.0, 900.0]
        );
    }

    #[test]
    fn an_empty_history_gives_a_hint_and_no_line() {
        for samples in [Vec::new(), vec![sample(0.0)]] {
            for mode in [TrendMode::VoltsAmps, TrendMode::Power] {
                let scene = scene(&history(&samples), mode, TrendWindow::Min5, None, plot());
                assert!(
                    scene.lines.iter().all(|(_, points)| points.is_empty()),
                    "{samples:?} {mode:?}"
                );
                assert_eq!(scene.hint, Some(HINT));
                assert_eq!(scene.limit_y, None);
            }
        }
    }

    #[test]
    fn the_line_breaks_across_a_hole() {
        let at = |times: &[f64]| times.iter().map(|t| sample(*t)).collect::<Vec<_>>();
        let of = |samples: &[SupplySample]| {
            scene(
                &history(samples),
                TrendMode::VoltsAmps,
                TrendWindow::Min5,
                Some(2.0),
                plot(),
            )
        };

        let mut holed = samples(-100.0, -60.0);
        holed.extend(samples(-20.0, 0.0));
        let scene = of(&holed);
        assert_eq!(
            shape(&scene),
            [
                (Series::Voltage, 81),
                (Series::Voltage, 41),
                (Series::Current, 81),
                (Series::Current, 41),
            ]
        );
        let first = &scene.lines[0].1;
        let second = &scene.lines[1].1;
        assert!(close(first[first.len() - 1].x, 450.0), "{:?}", first.last());
        assert!(close(second[0].x, 516.67), "{:?}", second[0]);
        assert!(close(second[second.len() - 1].x, 550.0));

        // 5 s apart is not a hole.
        let scene = of(&at(&[-10.0, -5.0, 0.0]));
        assert_eq!(shape(&scene), [(Series::Voltage, 3), (Series::Current, 3)]);

        // 5.5 s apart: three pieces of one point each, and still data.
        let scene = of(&at(&[-11.0, -5.5, 0.0]));
        assert_eq!(
            shape(&scene),
            [
                (Series::Voltage, 1),
                (Series::Voltage, 1),
                (Series::Voltage, 1),
                (Series::Current, 1),
                (Series::Current, 1),
                (Series::Current, 1),
            ]
        );
        assert_eq!(scene.hint, None);

        let mut lone = samples(-100.0, -60.0);
        lone.push(sample(0.0));
        let scene = of(&lone);
        assert_eq!(
            shape(&scene),
            [
                (Series::Voltage, 81),
                (Series::Voltage, 1),
                (Series::Current, 81),
                (Series::Current, 1),
            ]
        );
    }

    fn selection(bench: &Bench, kind: SupplyKind) -> (TrendMode, TrendWindow) {
        let ui = &bench.app.console.supplies[kind.index()];
        (ui.trend, ui.window)
    }

    fn other(kind: SupplyKind) -> SupplyKind {
        match kind {
            SupplyKind::Hanmatek => SupplyKind::Fnirsi,
            SupplyKind::Fnirsi => SupplyKind::Hanmatek,
        }
    }

    #[test]
    fn the_trend_controls_work_without_a_connection() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            assert!(!bench.app.supply_live(kind));
            bench.click_item("supply.trend.mode", 1);
            bench.click_item("supply.trend.window", 0);
            assert_eq!(
                selection(&bench, kind),
                (TrendMode::Power, TrendWindow::Min1),
                "{kind:?}"
            );
            for each in SupplyKind::ALL {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{kind:?}");
            }
            assert_eq!(bench.app.supply_history(kind).len(), 1800, "{kind:?}");
            assert!(
                !bench.painted_texts().iter().any(|text| text == HINT),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn mode_and_window_are_session_state_and_send_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            assert_eq!(
                selection(&bench, kind),
                (TrendMode::VoltsAmps, TrendWindow::Min5)
            );
            bench.click_item("supply.trend.mode", 1);
            assert_eq!(selection(&bench, kind).0, TrendMode::Power, "{kind:?}");
            bench.click_item("supply.trend.window", 2);
            assert_eq!(selection(&bench, kind).1, TrendWindow::Min15, "{kind:?}");
            assert_eq!(bench.hanmatek_sent(), Vec::new(), "{kind:?}");
            assert_eq!(bench.fnirsi_sent(), Vec::new(), "{kind:?}");
            assert_eq!(
                selection(&bench, other(kind)),
                (TrendMode::VoltsAmps, TrendWindow::Min5),
                "{kind:?}"
            );
            // A frame on the other page keeps both selections.
            bench.app.settings.selected_tab = other(kind).tab();
            bench.frames(2);
            bench.app.settings.selected_tab = kind.tab();
            bench.frames(2);
            assert_eq!(
                selection(&bench, kind),
                (TrendMode::Power, TrendWindow::Min15),
                "{kind:?}"
            );
            assert_eq!(
                selection(&bench, other(kind)),
                (TrendMode::VoltsAmps, TrendWindow::Min5),
                "{kind:?}"
            );
        }
    }

    /// No axis label of the plot box touches a time label: their galley rects do not intersect.
    fn assert_labels_apart(bench: &Bench, what: &str) {
        let plot_box = bench.rect("supply.trend.plot");
        let times: Vec<&str> = TrendWindow::ALL
            .iter()
            .flat_map(|window| window.labels().iter().copied())
            .collect();
        let inside: Vec<(String, Rect)> = bench
            .painted_rects()
            .into_iter()
            .filter(|(_, rect)| plot_box.contains_rect(*rect))
            .collect();
        let (time_labels, axis_labels): (Vec<_>, Vec<_>) = inside
            .into_iter()
            .filter(|(text, _)| text != HINT)
            .partition(|(text, _)| times.contains(&text.as_str()));
        assert!(!time_labels.is_empty() && !axis_labels.is_empty(), "{what}");
        for (axis, axis_rect) in &axis_labels {
            assert!(
                [" V", " A", " W"].iter().any(|unit| axis.ends_with(unit)),
                "{what}: {axis} is no axis label"
            );
            for (time, time_rect) in &time_labels {
                let overlap = axis_rect.intersect(*time_rect);
                assert!(
                    overlap.width() <= 0.0 || overlap.height() <= 0.0,
                    "{what}: {axis} at {axis_rect:?} touches {time} at {time_rect:?}"
                );
            }
        }
    }

    #[test]
    fn the_trend_fits_at_every_size_and_scale() {
        let region = "supply.region.trend";
        let names = [
            "supply.trend.mode",
            "supply.trend.window",
            "supply.trend.plot",
        ];
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyPower][..],
            &[DemoState::SupplyOff][..],
        ] {
            for (label, kind, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, region, &names, &what);
                for window in TrendWindow::ALL {
                    bench.app.console.supplies[kind.index()].window = window;
                    bench.frame();
                    assert_labels_apart(&bench, &format!("{what} {window:?}"));
                }
                if bench.ctx().screen_rect().width() < 1201.0 {
                    let plot = bench.rect("supply.trend.plot");
                    assert!(
                        plot.width() >= 200.0 && plot.height() >= 120.0,
                        "{what}: the plot box is {plot:?}"
                    );
                }
            }
        }
    }
}
