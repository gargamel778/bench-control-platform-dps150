//! Painting pieces of the trend plots of the new interface, shared by the supply trend and the
//! meter's strips: the plot box, its grid, the lines, the value and time labels and the hint.

use eframe::egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2,
};

use super::controls;
use super::theme::{self, MONO, UI, palette};

/// Between a value label and the plot.
const LABEL_GAP: f32 = 6.0;
/// Between a label and the edge of the plot box.
const LABEL_EDGE: f32 = 2.0;
/// Between the plot and the top of a time label (13 high): it ends 2 above the box edge.
const TIME_GAP: f32 = 5.0;
/// Between the bottom of the lowest value labels and the top of the time labels: the lowest value
/// labels sit this much higher than centred on the bottom grid line would put them.
const TIME_CLEAR: f32 = 1.0;
const LINE_WIDTH: f32 = 1.5;

/// The plot box `rect`: filled `plot_bg`, a 1 px `line` border, radius 8.
pub fn plot_box(ui: &Ui, rect: Rect) {
    let p = palette();
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        p.plot_bg,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
}

/// The y of the grid line `row` of `rows` in `plot`, from the bottom one (0) up.
fn row_y(plot: Rect, rows: usize, row: usize) -> f32 {
    plot.bottom() - plot.height() * row as f32 / rows as f32
}

/// The x of the grid line of the time label `column` of `times` labels in `plot`, from the left.
fn column_x(plot: Rect, times: usize, column: usize) -> f32 {
    let columns = times.saturating_sub(1).max(1);
    plot.left() + plot.width() * column as f32 / columns as f32
}

/// The grid of `plot`: `rows + 1` horizontal lines and a vertical line under each of `times` time
/// labels. Lines sit on pixel centres to stay 1 px wide.
pub fn grid(ui: &Ui, plot: Rect, rows: usize, times: usize) {
    let painter = ui.painter();
    let crisp = |value: f32| value.round() + 0.5;
    let grid = Stroke::new(1.0, palette().plot_grid);
    for row in 0..=rows {
        painter.hline(plot.x_range(), crisp(row_y(plot, rows, row)), grid);
    }
    for column in 0..times {
        painter.vline(crisp(column_x(plot, times, column)), plot.y_range(), grid);
    }
}

/// A painter for what is drawn inside `plot`: clipped to it, 1 px wider for the line width.
pub fn line_painter(ui: &Ui, plot: Rect) -> Painter {
    ui.painter()
        .with_clip_rect(plot.expand(1.0).intersect(ui.clip_rect()))
}

/// `points` as a line 1.5 px wide in `color`; fewer than two points paint nothing.
pub fn line(painter: &Painter, points: &[Pos2], color: Color32) {
    if points.len() < 2 {
        return;
    }
    painter.add(Shape::line(points.to_vec(), Stroke::new(LINE_WIDTH, color)));
}

/// Value labels left of `plot`, from its bottom grid line up, right-aligned `LABEL_GAP` before it
/// in what `plot_box` leaves.
pub fn left_labels(
    ui: &Ui,
    plot_box: Rect,
    plot: Rect,
    rows: usize,
    labels: &[String],
    color: Color32,
) {
    let end = plot.left() - LABEL_GAP;
    let slot = end - (plot_box.left() + LABEL_EDGE);
    value_labels(ui, plot, rows, labels, color, end, slot);
}

/// Value labels right of `plot`, from its bottom grid line up, right-aligned `LABEL_EDGE` before
/// the edge of `plot_box`.
pub fn right_labels(
    ui: &Ui,
    plot_box: Rect,
    plot: Rect,
    rows: usize,
    labels: &[String],
    color: Color32,
) {
    let end = plot_box.right() - LABEL_EDGE;
    let slot = end - (plot.right() + LABEL_GAP);
    value_labels(ui, plot, rows, labels, color, end, slot);
}

/// `labels` (`MONO` 10) of the grid lines of `plot` from the bottom up, each ending at `end` in
/// `slot`: centred on its grid line, but the lowest ones end above the time labels.
fn value_labels(
    ui: &Ui,
    plot: Rect,
    rows: usize,
    labels: &[String],
    color: Color32,
    end: f32,
    slot: f32,
) {
    let font = theme::font(MONO, 10.0);
    let label_top = |row: usize, height: f32| {
        let above_times = plot.bottom() + TIME_GAP - TIME_CLEAR - height;
        (row_y(plot, rows, row) - height / 2.0).min(above_times)
    };
    for (row, text) in labels.iter().enumerate() {
        let galley = controls::fitted(ui, text, font.clone(), color, slot);
        let at = pos2(end - galley.size().x, label_top(row, galley.size().y));
        ui.painter().galley(at, galley, color);
    }
}

/// `labels` (`MONO` 10, `plot_text`) centred under their grid lines, `TIME_GAP` below `plot`, each
/// in what `plot_box` leaves on both sides.
pub fn time_labels(ui: &Ui, plot_box: Rect, plot: Rect, labels: &[impl AsRef<str>]) {
    let p = palette();
    let font = theme::font(MONO, 10.0);
    for (column, text) in labels.iter().enumerate() {
        let x = column_x(plot, labels.len(), column);
        let half = (x - plot_box.left()).min(plot_box.right() - x) - LABEL_EDGE;
        let galley = controls::fitted(
            ui,
            text.as_ref(),
            font.clone(),
            p.plot_text,
            2.0 * half.max(0.0),
        );
        let at = pos2(x - galley.size().x / 2.0, plot.bottom() + TIME_GAP);
        ui.painter().galley(at, galley, p.plot_text);
    }
}

/// `text` (`UI` 12, `text3`) centred in `plot`.
pub fn hint(ui: &Ui, plot: Rect, text: &str) {
    let p = palette();
    let galley = controls::fitted(ui, text, theme::font(UI, 12.0), p.text3, plot.width());
    ui.painter()
        .galley(plot.center() - galley.size() / 2.0, galley, p.text3);
}
