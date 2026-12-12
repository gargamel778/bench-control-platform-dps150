//! The trend of a supply page: voltage and current, or power, over the last 1, 5 or 15 minutes.
//! The scene is computed from the history (pure) and painted with egui's painter: `egui_plot` has
//! one transform for both value axes, and a pure scene is tested without a window. It ends at the
//! newest sample, not at the clock, so that after a disconnect it keeps the last values and the
//! plot needs no repaint timer. Mode and window are session state of the page and send nothing,
//! so they work while the supply is not connected; so does the toggle of the sequence drawer
//! (`sequence.rs`) at the right of the header. Export CSV and Record write the readings to a file
//! (`csv.rs`) and send nothing either.

use std::collections::VecDeque;
use std::sync::Arc;

use eframe::egui::{Align, Galley, Layout, Pos2, Rect, Sense, Shape, Stroke, Ui, UiBuilder, pos2};

use super::NOT_CONNECTED;
use super::csv;
use super::instrument::SupplyInstrument;
use crate::app::instrument::Shell;
use crate::kinds::supply::sequence::RunState;
use crate::kinds::supply::{SupplyField, SupplySample};
use crate::ui::console::arming;
use crate::ui::console::axis;
pub use crate::ui::console::axis::Axis;
/// Only the tests of this file use it.
#[cfg(test)]
pub use crate::ui::console::axis::label_decimals;
use crate::ui::console::controls::{self, Look, Seg, tip};
use crate::ui::console::plotting;
use crate::ui::console::theme::{self, UI, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind, slot};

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

/// `axis::nice_step` with `ROWS`. Only the tests of this file use it.
#[cfg(test)]
pub fn nice_step(span: f64) -> f64 {
    axis::nice_step(span, ROWS)
}

/// `axis::axis_from_zero` with `ROWS`.
pub fn axis_from_zero(max: f64) -> Axis {
    axis::axis_from_zero(max, ROWS)
}

/// `axis::axis_around` with `ROWS`: the middle of the data minus three steps.
pub fn axis_around(min: f64, max: f64, min_span: f64) -> Axis {
    axis::axis_around(min, max, min_span, ROWS)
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

/// Two neighbouring samples further apart than this are not joined by a line: a sample gets the
/// time of the frame that reads it, so while no frame runs nothing is recorded, and a line would
/// cross the hole. 5 s is ten polling periods.
pub const GAP_SECS: f64 = 5.0;

const HINT: &str = "No readings yet";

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
    /// "No readings yet" with fewer than two samples in the window.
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
/// and window controls work whether the supply is connected or not: they change only how the last
/// data is shown.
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
        .cloned()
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
/// A legend entry: swatch, gap to its text, gap to the next entry.
const SWATCH: f32 = 14.0;
const SWATCH_GAP: f32 = 6.0;
const LEGEND_GAP: f32 = 14.0;
/// The toggle of the sequence drawer at the right of the header row.
const SEQUENCE_WIDTH: f32 = 76.0;
const TOGGLE_HEIGHT: f32 = 18.0;
const SEQUENCE: &str = "supply.trend.sequence";
const SEQUENCE_TIP: &str = "A list of steps or a sweep of the voltage or the current";

/// The chip of a sequence on its way: running (green), paused or waiting for Next (grey).
fn sequence_chip(inst: &SupplyInstrument) -> Option<Chip> {
    let reported = inst.sequence.as_ref()?;
    let (text, kind) = match reported.progress.state {
        RunState::Running => ("Sequence running", ChipKind::Ok),
        RunState::Paused => ("Sequence paused", ChipKind::Neutral),
        RunState::Waiting => ("Sequence waits for Next", ChipKind::Neutral),
        RunState::Ended(_) => return None,
    };
    Some(Chip {
        text: text.to_string(),
        kind,
    })
}

const EXPORT_WIDTH: f32 = 80.0;
/// As wide as "Stop recording".
const RECORD_WIDTH: f32 = 100.0;

const EXPORT: &str = "supply.trend.export";
const RECORD: &str = "supply.trend.record";
/// The hover text of Export CSV and Record in demo mode, which opens no save dialog.
const DEMO_TIP: &str = "Demo mode saves no file";
const EXPORT_TIP: &str = "Save the readings of the trend, up to the last 15 minutes, to a CSV file";
const RECORD_TIP: &str = "Record every reading to a CSV file until you stop or the connection ends";

/// What Export CSV and Record show and whether they work.
#[derive(Debug, Clone, PartialEq)]
pub struct FileButtons {
    /// With readings in the trend, outside demo mode.
    pub export_enabled: bool,
    pub export_tip: &'static str,
    /// "Stop recording" with `Look::Danger` while a recording runs, else "Record" with
    /// `Look::Plain`.
    pub record_label: &'static str,
    pub record_look: Look,
    /// Stop recording: always. Record: live, outside demo mode.
    pub record_enabled: bool,
    /// While a recording runs: its file and its rows, and how to stop it.
    pub record_tip: String,
}

/// Export CSV and Record of the supply `inst`, in demo mode or not (`Shell::demo`).
pub(crate) fn file_buttons(inst: &SupplyInstrument, demo: bool) -> FileButtons {
    let (export_enabled, export_tip) = if demo {
        (false, DEMO_TIP)
    } else if inst.history.is_empty() {
        (false, HINT)
    } else {
        (true, EXPORT_TIP)
    };
    let (record_label, record_look, record_enabled, record_tip) = match &inst.recording {
        Some(recording) => {
            let tip = format!(
                "Recording to {}: {}\nClick to stop the recording and close the file",
                recording.path().display(),
                csv::readings(recording.rows())
            );
            ("Stop recording", Look::Danger, true, tip)
        }
        None if demo => ("Record", Look::Plain, false, DEMO_TIP.to_string()),
        None if !inst.live() => ("Record", Look::Plain, false, NOT_CONNECTED.to_string()),
        None => ("Record", Look::Plain, true, RECORD_TIP.to_string()),
    };
    FileButtons {
        export_enabled,
        export_tip,
        record_label,
        record_look,
        record_enabled,
        record_tip,
    }
}

/// A click on Record / Stop recording at `now`: nothing if `arming::too_soon`; else
/// `stop_recording` while a recording runs, `start_recording` while the supply is live, else
/// nothing. `record_clicked = Some(now)` in every case. Sends nothing to the supply.
pub(crate) fn record_click(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, now: f64) {
    let last = inst.ui.record_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    if inst.recording.is_some() {
        inst.stop_recording(shell);
    } else if inst.live() {
        inst.start_recording(shell);
    }
}

/// The trend in `ui.max_rect()`: a header row with the label, the mode and window controls,
/// Export CSV, Record, the legend, the chip of a sequence on its way and the drawer's toggle
/// `supply.trend.sequence`, under it the plot box `supply.trend.plot`.
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let state = &inst.ui;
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
    file_buttons_row(inst, shell, &mut row);
    let controls_right = row.min_rect().right();

    // The sequence drawer's toggle at the right; left of it, while a sequence is on its way, a
    // chip with where it stands, so that it shows with the drawer closed too.
    let toggle = Rect::from_min_max(
        pos2(
            header.right() - SEQUENCE_WIDTH,
            header.center().y - TOGGLE_HEIGHT / 2.0,
        ),
        pos2(header.right(), header.center().y + TOGGLE_HEIGHT / 2.0),
    );
    slot(ui, toggle, "supply.trend.toggle", true, |ui| {
        let open = inst.ui.sequence_open;
        if controls::toggle(ui, SEQUENCE, "Sequence", SEQUENCE_WIDTH, open).clicked() {
            inst.ui.sequence_open = !open;
        }
    });
    tip(ui, &[controls::id(SEQUENCE)], Some(SEQUENCE_TIP));
    let mut legend_right = toggle.left() - HEADER_GAP;
    if let Some(chip) = sequence_chip(inst) {
        let width = widgets::chip_width(ui, &chip);
        let rect = Rect::from_x_y_ranges(legend_right - width..=legend_right, header.y_range());
        slot(ui, rect, "supply.trend.run", true, |ui| {
            widgets::chip(ui, &chip)
        });
        legend_right = rect.left() - HEADER_GAP;
    }

    let state = &mut inst.ui;
    match picked_mode {
        Some(0) => state.trend = TrendMode::VoltsAmps,
        Some(_) => state.trend = TrendMode::Power,
        None => {}
    }
    if let Some(index) = picked_window {
        state.window = TrendWindow::ALL[index];
    }
    let (mode, window) = (state.trend, state.window);

    let legend = Rect::from_x_y_ranges(header.left()..=legend_right, header.y_range());
    paint_legend(ui, legend, controls_right, mode);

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
    let limit = inst
        .data
        .as_ref()
        .map(|data| data.value(SupplyField::Current));
    let scene = scene(&inst.history, mode, window, limit, plot);
    paint(ui, plot_box, plot, &scene, mode, window);
}

/// Export CSV and Record / Stop recording in the header row `row`, each with its hover text: what
/// it does, or why it does nothing now.
fn file_buttons_row(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, row: &mut Ui) {
    let model = file_buttons(inst, shell.demo);
    let now = row.input(|input| input.time);
    let export = row.add_enabled_ui(model.export_enabled, |ui| {
        controls::small_button(ui, EXPORT, "Export CSV", EXPORT_WIDTH).clicked()
    });
    if export.inner && model.export_enabled {
        inst.export_csv(shell, csv::now(), now);
    }
    tip(row, &[controls::id(EXPORT)], Some(model.export_tip));
    let (label, look) = (model.record_label, model.record_look);
    let record = row.add_enabled_ui(model.record_enabled, |ui| {
        controls::small_button_look(ui, RECORD, label, RECORD_WIDTH, look).clicked()
    });
    if record.inner && model.record_enabled {
        record_click(inst, shell, now);
    }
    tip(row, &[controls::id(RECORD)], Some(&model.record_tip));
}

/// The legend at the right of the header row, right to left, never left of `left`. Where the
/// room is short, as at the smallest window with the chip of a sequence beside it, it leaves out
/// entries from the end of its list, the current limit first; an entry it keeps is never cut.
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
    let galleys: Vec<_> = entries
        .iter()
        .map(|(text, _, _)| {
            ui.painter()
                .layout_no_wrap((*text).to_string(), font.clone(), p.text2)
        })
        .collect();
    let mut shown = entries.len();
    while shown > 0 && legend_width(&galleys[..shown]) > room {
        shown -= 1;
    }
    let mut x = header.right();
    let y = header.center().y;
    for ((_, color, dashed), galley) in entries[..shown].iter().zip(galleys).rev() {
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

/// The width of legend entries with these texts: a swatch, its gap and the text each, a gap
/// between two.
fn legend_width(texts: &[Arc<Galley>]) -> f32 {
    let entries = texts.iter().map(|text| SWATCH + SWATCH_GAP + text.size().x);
    let gaps = texts.len().saturating_sub(1) as f32 * LEGEND_GAP;
    entries.sum::<f32>() + gaps
}

/// The plot box, its grid, the lines, the limit, the labels and the hint.
fn paint(ui: &Ui, plot_box: Rect, plot: Rect, scene: &Scene, mode: TrendMode, window: TrendWindow) {
    let p = palette();
    plotting::plot_box(ui, plot_box);
    let times = window.labels();
    plotting::grid(ui, plot, ROWS, times.len());

    // The limit under the lines.
    let lines = plotting::line_painter(ui, plot);
    if let Some(y) = scene.limit_y {
        let ends = [pos2(plot.left(), y), pos2(plot.right(), y)];
        let stroke = Stroke::new(1.0, p.series_a.gamma_multiply(0.65));
        lines.extend(Shape::dashed_line(&ends, stroke, 6.0, 4.0));
    }
    for (series, points) in &scene.lines {
        let color = match series {
            Series::Voltage => p.series_v,
            Series::Current => p.series_a,
            Series::Power => p.series_w,
        };
        plotting::line(&lines, points, color);
    }

    // Axis labels, right-aligned in their slots on both sides.
    let left_color = match mode {
        TrendMode::VoltsAmps => p.series_v,
        TrendMode::Power => p.series_w,
    };
    plotting::left_labels(ui, plot_box, plot, ROWS, &scene.left, left_color);
    plotting::right_labels(ui, plot_box, plot, ROWS, &scene.right, p.series_a);
    plotting::time_labels(ui, plot_box, plot, times);

    if let Some(hint) = scene.hint {
        plotting::hint(ui, plot, hint);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::app::instrument::Instrument;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::ui::console::supply::csv::Recording;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, TempDir, assert_labels_apart, assert_region_fits, others,
        supply_benches, supply_ids,
    };

    const HINT: &str = "No readings yet";

    fn plot() -> Rect {
        Rect::from_min_max(pos2(50.0, 100.0), pos2(550.0, 400.0))
    }

    fn sample(t: f64) -> SupplySample {
        SupplySample {
            t,
            voltage: 12.0,
            current: 0.5,
            power: 6.0,
            output_on: true,
            regulation: None,
            trips: Vec::new(),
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
        samples.iter().cloned().collect()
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
            (12.0, 12.0, 11.7, 0.1),  // an HM310T held at 12 V
            (4.862, 5.003, 4.6, 0.1), // an IPS3608 sagging below 5 V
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
        // The current axis for at most 1.2 A, an IPS3608 in constant current.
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

    fn selection(bench: &Bench, id: &str) -> (TrendMode, TrendWindow) {
        let ui = &bench.inst(id).ui;
        (ui.trend, ui.window)
    }

    #[test]
    fn the_trend_controls_work_without_a_connection() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            assert!(!bench.inst(id).live());
            bench.click_item("supply.trend.mode", 1);
            bench.click_item("supply.trend.window", 0);
            assert_eq!(
                selection(&bench, id),
                (TrendMode::Power, TrendWindow::Min1),
                "{id}"
            );
            for each in supply_ids() {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{id}");
            }
            assert_eq!(bench.inst(id).history.len(), 1800, "{id}");
            assert!(
                !bench.painted_texts().iter().any(|text| text == HINT),
                "{id}"
            );
        }
    }

    #[test]
    fn mode_and_window_are_session_state_and_send_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert_eq!(
                selection(&bench, id),
                (TrendMode::VoltsAmps, TrendWindow::Min5)
            );
            bench.click_item("supply.trend.mode", 1);
            assert_eq!(selection(&bench, id).0, TrendMode::Power, "{id}");
            bench.click_item("supply.trend.window", 2);
            assert_eq!(selection(&bench, id).1, TrendWindow::Min15, "{id}");
            for each in supply_ids() {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{id}");
            }
            for other in others(id) {
                assert_eq!(
                    selection(&bench, other),
                    (TrendMode::VoltsAmps, TrendWindow::Min5),
                    "{id}: {other}"
                );
            }
            // A frame on another supply's page keeps every selection.
            for other in others(id) {
                bench.app.selected = AppTab::Device(other);
                bench.frames(2);
            }
            bench.app.selected = AppTab::Device(id);
            bench.frames(2);
            assert_eq!(
                selection(&bench, id),
                (TrendMode::Power, TrendWindow::Min15),
                "{id}"
            );
            for other in others(id) {
                assert_eq!(
                    selection(&bench, other),
                    (TrendMode::VoltsAmps, TrendWindow::Min5),
                    "{id}: {other}"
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
            EXPORT,
            RECORD,
            SEQUENCE,
            "supply.trend.plot",
        ];
        let times: Vec<&str> = TrendWindow::ALL
            .iter()
            .flat_map(|window| window.labels().iter().copied())
            .collect();
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyPower][..],
            &[DemoState::SupplyOff][..],
            &[DemoState::SupplySequence, DemoState::SupplyWide][..],
        ] {
            for (label, id, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, region, &names, &what);
                for window in TrendWindow::ALL {
                    bench.inst_mut(id).ui.window = window;
                    bench.frame();
                    let at = format!("{what} {window:?}");
                    assert_labels_apart(&bench, &["supply.trend.plot"], &times, &[HINT], &at);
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
        // Stop recording, the widest label, in both modes.
        let dir = TempDir::new("supply-trend-fit");
        for states in [&[][..], &[DemoState::SupplyPower][..]] {
            for (number, (label, id, mut bench)) in supply_benches(states).into_iter().enumerate() {
                let path = dir.path().join(format!("{number}.csv"));
                bench.inst_mut(id).recording = Some(Recording::create(path).unwrap());
                bench.frame();
                let what = format!("{label} {states:?}, recording");
                assert_eq!(
                    file_buttons(bench.inst(id), true).record_label,
                    "Stop recording"
                );
                assert_region_fits(&mut bench, region, &names, &what);
            }
        }
    }

    /// Every legend entry painted in the header lies between Record and the chip of a sequence or
    /// the drawer's toggle, at every size and scale, with a sequence running and without; where
    /// the room is short the current limit goes first, and the voltage stays.
    #[test]
    fn the_legend_leaves_out_entries_rather_than_reach_over_the_buttons() {
        let texts = ["Voltage", "Current", "Current limit", "Power"];
        for states in [
            &[][..],
            &[DemoState::SupplySequence][..],
            &[DemoState::SupplySequence, DemoState::SupplyWide][..],
            &[DemoState::SupplySequence, DemoState::SupplyPower][..],
        ] {
            for (label, _, bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                let trend = bench.rect("supply.region.trend");
                let header = trend.top()..=trend.top() + HEADER;
                let mut right = bench.rect(SEQUENCE).left();
                let chip = bench.painted_rects().into_iter().find(|(text, rect)| {
                    text.starts_with("Sequence ") && header.contains(&rect.center().y)
                });
                if let Some((_, rect)) = chip {
                    right = right.min(rect.left());
                }
                let left = bench.rect(RECORD).right();
                // Right of the window's segments, where "Power" is the mode's.
                let segments = bench.rect("supply.trend.window").right();
                let legend: Vec<(String, Rect)> = bench
                    .painted_rects()
                    .into_iter()
                    .filter(|(text, rect)| {
                        let center = rect.center();
                        texts.contains(&text.as_str())
                            && header.contains(&center.y)
                            && center.x > segments
                    })
                    .collect();
                for (text, rect) in &legend {
                    assert!(
                        rect.left() > left && rect.right() < right,
                        "{what}: {text} at {rect:?}, room {left} to {right}"
                    );
                }
                let shown: Vec<&str> = legend.iter().map(|(text, _)| text.as_str()).collect();
                let first = if states.contains(&DemoState::SupplyPower) {
                    "Power"
                } else {
                    "Voltage"
                };
                assert!(shown.contains(&first), "{what}: {shown:?}");
                if !shown.contains(&"Current") {
                    assert!(!shown.contains(&"Current limit"), "{what}: {shown:?}");
                }
            }
        }
        // With room, as at 1440 x 900 without a sequence, all three.
        let bench = Bench::supply("sim-psu", [1440.0, 900.0], &[]);
        let painted = bench.painted_rects();
        for text in ["Voltage", "Current", "Current limit"] {
            assert!(painted.iter().any(|(each, _)| each == text), "{text}");
        }
    }

    /// Whether the control `name` took clicks in the last frame. Read from the pass egui keeps as
    /// the previous one once a frame ended, as `Driver::rect` does.
    fn enabled(bench: &Bench, name: &str) -> bool {
        let id = controls::id(name);
        let widget = bench.ctx().viewport(|viewport| {
            let widget = viewport.prev_pass.widgets.get(id);
            widget.map(|widget| widget.enabled)
        });
        widget.unwrap_or_else(|| panic!("{name} was not drawn"))
    }

    #[test]
    fn export_and_record_say_when_they_work() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let buttons = |bench: &Bench, demo: bool| file_buttons(bench.inst(HM), demo);

        // Demo mode opens no save dialog: both are off.
        let demo = buttons(&bench, true);
        assert_eq!((demo.export_enabled, demo.export_tip), (false, DEMO_TIP));
        assert_eq!(
            (
                demo.record_label,
                demo.record_enabled,
                demo.record_tip.as_str()
            ),
            ("Record", false, DEMO_TIP)
        );

        // Outside demo mode, live and with readings: both work.
        let live = buttons(&bench, false);
        assert_eq!((live.export_enabled, live.export_tip), (true, EXPORT_TIP));
        assert_eq!(
            (
                live.record_label,
                live.record_look,
                live.record_enabled,
                live.record_tip.as_str()
            ),
            ("Record", Look::Plain, true, RECORD_TIP)
        );

        // Not connected: the readings of the trend still export; Record needs the supply.
        bench.deliver_connection(HM, ConnectionState::Disconnected);
        bench.frame();
        let off = buttons(&bench, false);
        assert!(off.export_enabled);
        assert_eq!(
            (off.record_enabled, off.record_tip.as_str()),
            (false, NOT_CONNECTED)
        );
        bench.inst_mut(HM).history.clear();
        let empty = buttons(&bench, false);
        assert_eq!((empty.export_enabled, empty.export_tip), (false, HINT));

        // Readings only: both work, since neither writes to the supply.
        let locked = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyLocked]);
        assert!(locked.inst(HM).readings_only());
        let locked = file_buttons(locked.inst(HM), false);
        assert!(locked.export_enabled && locked.record_enabled);

        // A recording runs: Stop recording, red, also in demo mode, with its file on hover.
        let dir = TempDir::new("supply-trend-buttons");
        let path = dir.path().join("record.csv");
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.inst_mut(HM).recording = Some(Recording::create(path.clone()).unwrap());
        bench.deliver_same_data(HM);
        bench.frame();
        for demo in [true, false] {
            let running = buttons(&bench, demo);
            assert_eq!(
                (
                    running.record_label,
                    running.record_look,
                    running.record_enabled
                ),
                ("Stop recording", Look::Danger, true)
            );
            let tip = format!(
                "Recording to {}: 1 reading\nClick to stop the recording and close the file",
                path.display()
            );
            assert_eq!(running.record_tip, tip);
        }
    }

    #[test]
    fn demo_mode_shows_export_and_record_off_and_says_why() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let logged = bench.app.logs.entries().len();
            for name in [EXPORT, RECORD] {
                assert!(!enabled(&bench, name), "{id}: {name}");
                let texts = bench.hover_texts(bench.rect(name).center());
                assert!(texts.iter().any(|text| text == DEMO_TIP), "{id}: {texts:?}");
                bench.click(name);
                bench.frames(2);
            }
            // Neither asked for a file: demo mode would have logged that it saves none.
            assert_eq!(bench.app.logs.entries().len(), logged, "{id}");
            assert!(bench.inst(id).recording.is_none(), "{id}");
            for each in supply_ids() {
                assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{id}: {each}");
            }
        }
    }

    #[test]
    fn record_and_stop_recording_hold_a_click_and_send_nothing() {
        let dir = TempDir::new("supply-record-click");
        let path = dir.path().join("record.csv");
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let now = bench.ctx().input(|input| input.time);
        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.with_supply(IPS, |inst, shell| record_click(inst, shell, now));
        assert!(bench.inst(IPS).recording.is_some());
        // A second click 0.3 s later, as of a double click, does not stop it.
        bench.with_supply(IPS, |inst, shell| record_click(inst, shell, now + 0.3));
        assert!(bench.inst(IPS).recording.is_some());

        // Stop recording works in demo mode: a click on it more than 0.5 s later stops it.
        bench.wait(1.0);
        assert!(enabled(&bench, RECORD));
        bench.click(RECORD);
        assert!(bench.inst(IPS).recording.is_none());
        let last = &bench.app.logs.entries().back().unwrap().message;
        assert_eq!(*last, format!("Recorded 0 readings to {}", path.display()));

        // Record is off again in demo mode: a click asks for no file.
        let again = Some(Some(dir.path().join("again.csv")));
        bench.app.save_file_answer = again.clone();
        bench.wait(1.0);
        assert!(!enabled(&bench, RECORD));
        bench.click(RECORD);
        assert_eq!(bench.app.save_file_answer, again, "no dialog");
        assert!(bench.inst(IPS).recording.is_none());

        // A supply that is not live starts no recording, and asks for no file.
        bench.deliver_connection(IPS, ConnectionState::Disconnected);
        bench.frame();
        bench.with_supply(IPS, |inst, shell| record_click(inst, shell, now + 9.0));
        assert_eq!(bench.app.save_file_answer, again, "no dialog");
        assert!(bench.inst(IPS).recording.is_none());
        for each in supply_ids() {
            assert_eq!(bench.sent_to(each), Vec::<String>::new(), "{each}");
        }
    }
}
