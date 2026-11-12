//! The plot of the oscilloscope page: a pure scene of everything it paints
//! for the current app state, the painting, and the empty states.

use eframe::egui::{
    Align, Color32, CornerRadius, Galley, Layout, Pos2, Rect, Sense, Shape, Stroke, Ui, UiBuilder,
    pos2, vec2,
};
use std::sync::Arc;

use super::connection_fields;
use super::screen::{PlotState, Vertical, View, grid_lines, nice_step, plot_state};
use crate::app::{HomeControlApp, SteppedSetting, WaveformStatus};
use crate::core::types::ConnectionState;
use crate::ui::console::controls::{self, Look};
use crate::ui::console::format::si_short;
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::Dot;
use crate::ui::rigol::waveform_meta_text;
use crate::ui::theme::channel_color;

/// A marker outside the view sits this far inside the top or bottom edge.
const CLAMP_INSET: f32 = 8.0;
/// The status box is as wide as this text needs.
const STATUS_WIDEST: &str = "Live, updated 99999 ms ago";
/// An error text in the status box is cut at this width.
const STATUS_TEXT_MAX: f32 = 420.0;
/// Height of a `controls::button`.
const BUTTON_HEIGHT: f32 = 26.0;
/// Space between the parts of an empty state.
const EMPTY_GAP: f32 = 10.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub channel: u8,
    pub focus: bool,
    pub points: Vec<Pos2>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub channel: u8,
    pub y: f32,
    /// Outside the view: drawn `CLAMP_INSET` inside the nearer edge.
    pub clamped: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub dot: Dot,
    pub text: String,
    pub hover: Option<String>,
}

/// Everything the plot paints for the current app state, in pixels of `rect`.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub state: PlotState,
    /// Screen view; false: Fit view.
    pub screen: bool,
    /// Only in the Traces state.
    pub view: Option<View>,
    /// The focus channel's mapping; Screen view only.
    pub focus: Option<Vertical>,
    /// In drawing order: the focus channel last.
    pub traces: Vec<Trace>,
    /// 0 V of each drawn channel; Screen view only.
    pub ground: Vec<Marker>,
    /// The trigger level, if its channel is drawn.
    pub trigger: Option<Marker>,
    /// t = 0, if it is in view.
    pub trigger_x: Option<f32>,
    /// Vertical grid lines, left to right.
    pub x_lines: Vec<f32>,
    /// Horizontal grid lines, bottom to top.
    pub y_lines: Vec<f32>,
    /// Centre line (Screen) or the t = 0 line (Fit), if in view.
    pub x_center: Option<f32>,
    /// Centre line (Screen) or the 0 V line (Fit), if in view.
    pub y_center: Option<f32>,
    /// On every second x line.
    pub x_labels: Vec<(f32, String)>,
    /// On every y line.
    pub y_labels: Vec<(f32, String)>,
    pub status: Status,
}

/// The mapping of `channel` in the Screen view, from what the page shows.
fn vertical(app: &HomeControlApp, channel: u8) -> Option<Vertical> {
    Vertical::new(
        app.rigol_stepped_value(SteppedSetting::ChannelScale(channel)),
        app.rigol_stepped_value(SteppedSetting::ChannelOffset(channel)),
    )
}

/// `value`, but zero if it is closer to zero than a billionth of `step`.
fn snap_zero(value: f64, step: f64) -> f64 {
    if value.abs() < step.abs() * 1e-9 {
        0.0
    } else {
        value
    }
}

/// A marker at `y`, kept inside `rect`.
fn marker(channel: u8, y: f32, rect: Rect) -> Marker {
    if y < rect.top() {
        Marker {
            channel,
            y: rect.top() + CLAMP_INSET,
            clamped: true,
        }
    } else if y > rect.bottom() {
        Marker {
            channel,
            y: rect.bottom() - CLAMP_INSET,
            clamped: true,
        }
    } else {
        Marker {
            channel,
            y,
            clamped: false,
        }
    }
}

fn inside(value: f32, low: f32, high: f32) -> bool {
    (low..=high).contains(&value)
}

/// The integer multiples of `step` from `origin` strictly inside `range`,
/// with their index from `origin`.
fn divisions(origin: f64, step: f64, range: [f64; 2]) -> Vec<(i64, f64)> {
    // Lines this close to an edge count as the edge.
    let margin = 1e-6;
    let first = ((range[0] - origin) / step + margin).ceil() as i64;
    let last = ((range[1] - origin) / step - margin).floor() as i64;
    (first..=last.min(first + 200))
        .map(|index| (index, origin + index as f64 * step))
        .collect()
}

fn status(app: &HomeControlApp) -> Status {
    match app.rigol_waveform_status {
        WaveformStatus::Idle => Status {
            dot: Dot::Off,
            text: "No waveform yet".to_string(),
            hover: None,
        },
        WaveformStatus::Fetching => Status {
            dot: Dot::Busy,
            text: "Fetching waveform...".to_string(),
            hover: None,
        },
        WaveformStatus::Ready => {
            let age = app.rigol_waveform_last_fetch.map(|last| {
                let elapsed = last.elapsed();
                if elapsed.as_secs() >= 100 {
                    format!("{} s", elapsed.as_secs())
                } else {
                    format!("{} ms", elapsed.as_millis())
                }
            });
            let text = match (age, app.rigol_waveform_live) {
                (Some(age), true) => format!("Live, updated {age} ago"),
                (Some(age), false) => format!("Updated {age} ago"),
                (None, _) => "Waveform ready".to_string(),
            };
            Status {
                dot: Dot::Ok,
                text,
                hover: waveform_meta_text(app),
            }
        }
        WaveformStatus::Error => {
            let error = app
                .rigol_waveform_error
                .clone()
                .unwrap_or_else(|| "Waveform failed".to_string());
            Status {
                dot: Dot::Error,
                text: error.clone(),
                hover: Some(error),
            }
        }
    }
}

pub fn scene(app: &HomeControlApp, rect: Rect) -> Scene {
    let connected = app.rigol_connection.is_connected();
    let waveforms = app.visible_rigol_waveforms();
    let state = plot_state(
        connected,
        app.rigol_snapshot.is_some(),
        app.visible_enabled_rigol_waveform_channels().len(),
        waveforms.len(),
    );
    let screen = app.rigol_waveform_screen_view;
    let mut scene = Scene {
        state,
        screen,
        view: None,
        focus: None,
        traces: Vec::new(),
        ground: Vec::new(),
        trigger: None,
        trigger_x: None,
        x_lines: Vec::new(),
        y_lines: Vec::new(),
        x_center: None,
        y_center: None,
        x_labels: Vec::new(),
        y_labels: Vec::new(),
        status: status(app),
    };
    if state != PlotState::Traces {
        return scene;
    }

    let focus_channel = app.rigol_waveform_channel;
    // The plot coordinates: the base screen of the time axis, and how each
    // drawn channel maps volts to y.
    let (view, base, mapping): (Option<View>, Option<View>, Vec<(u8, Option<Vertical>)>) = if screen
    {
        let base = app.primary_rigol_waveform().and_then(View::screen);
        let mapping = waveforms
            .iter()
            .map(|waveform| (waveform.channel, vertical(app, waveform.channel)))
            .filter(|(_, mapping)| mapping.is_some())
            .collect();
        (base, base, mapping)
    } else {
        let mapping = waveforms
            .iter()
            .map(|waveform| (waveform.channel, None))
            .collect();
        (View::fit(&waveforms), None, mapping)
    };
    let Some(view) = view else {
        return scene;
    };
    scene.view = Some(view);
    if screen {
        scene.focus = vertical(app, focus_channel);
    }
    // y of `volts` of a channel drawn with `mapping`.
    let y_of = |mapping: Option<Vertical>, volts: f64| match mapping {
        Some(mapping) => mapping.div(volts),
        None => volts,
    };
    let pos = |point: [f64; 2]| view.pos(rect, point);

    // Traces, the focus channel last.
    let mut order: Vec<&(u8, Option<Vertical>)> = mapping.iter().collect();
    order.sort_by_key(|(channel, _)| *channel == focus_channel);
    for (channel, map) in order {
        let Some(waveform) = waveforms
            .iter()
            .find(|waveform| waveform.channel == *channel)
        else {
            continue;
        };
        scene.traces.push(Trace {
            channel: *channel,
            focus: *channel == focus_channel,
            points: waveform
                .points
                .iter()
                .map(|[t, volts]| pos([*t, y_of(*map, *volts)]))
                .collect(),
        });
    }

    // Ground and trigger markers.
    if screen {
        scene.ground = mapping
            .iter()
            .map(|(channel, map)| marker(*channel, pos([0.0, y_of(*map, 0.0)]).y, rect))
            .collect();
    }
    let trigger_channel = app.rigol_trigger_channel();
    let level = app.rigol_stepped_value(SteppedSetting::TriggerLevel);
    if let (Some(channel), Some(level)) = (trigger_channel, level)
        && let Some((_, map)) = mapping.iter().find(|(drawn, _)| *drawn == channel)
    {
        scene.trigger = Some(marker(channel, pos([0.0, y_of(*map, level)]).y, rect));
    }
    let zero = pos([0.0, 0.0]);
    if inside(zero.x, rect.left(), rect.right()) && view.x[0] <= 0.0 && 0.0 <= view.x[1] {
        scene.trigger_x = Some(zero.x);
    }

    // Grid lines and labels.
    let x_in = |x: f32| inside(x, rect.left(), rect.right());
    let y_in = |y: f32| inside(y, rect.top(), rect.bottom());
    if let Some(base) = base {
        let div_seconds = (base.x[1] - base.x[0]) / super::screen::DIVS_X;
        for (index, t) in divisions(base.x[0], div_seconds, view.x) {
            let x = pos([t, 0.0]).x;
            if index == 5 {
                scene.x_center = Some(x).filter(|x| x_in(*x));
            }
            scene.x_lines.push(x);
            if index.rem_euclid(2) == 1 {
                scene
                    .x_labels
                    .push((x, si_short(snap_zero(t, div_seconds), "s")));
            }
        }
        for (index, div) in divisions(0.0, 1.0, view.y) {
            let y = pos([0.0, div]).y;
            if index == 0 {
                scene.y_center = Some(y).filter(|y| y_in(*y));
            }
            scene.y_lines.push(y);
            if let Some(focus) = scene.focus {
                let volts = snap_zero(focus.volts(div), focus.volts_per_div);
                scene.y_labels.push((y, si_short(volts, "V")));
            }
        }
    } else {
        let x_step = nice_step(view.x[1] - view.x[0], 10);
        for t in grid_lines(view.x, x_step) {
            let x = pos([t, 0.0]).x;
            scene.x_lines.push(x);
            if ((t / x_step).round() as i64).rem_euclid(2) == 0 {
                scene
                    .x_labels
                    .push((x, si_short(snap_zero(t, x_step), "s")));
            }
        }
        let y_step = nice_step(view.y[1] - view.y[0], 8);
        for volts in grid_lines(view.y, y_step) {
            let y = pos([0.0, volts]).y;
            scene.y_lines.push(y);
            scene
                .y_labels
                .push((y, si_short(snap_zero(volts, y_step), "V")));
        }
        scene.x_center = Some(zero.x).filter(|x| x_in(*x) && view.x[0] <= 0.0 && 0.0 <= view.x[1]);
        scene.y_center = Some(zero.y).filter(|y| y_in(*y) && view.y[0] <= 0.0 && 0.0 <= view.y[1]);
    }
    scene
}

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    let rect = ui.max_rect();
    let scene = scene(app, rect);
    ui.painter().rect_filled(rect, 0.0, palette().plot_bg);
    match scene.state {
        PlotState::Traces => {
            paint(app, ui, rect, &scene);
            status_box(ui, rect, &scene.status);
        }
        PlotState::NoWaveform => {
            empty(app, ui, scene.state);
            status_box(ui, rect, &scene.status);
        }
        _ => empty(app, ui, scene.state),
    }
}

fn galley(ui: &Ui, text: &str, family: &str, size: f32, color: Color32) -> Arc<Galley> {
    ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), theme::font(family, size), color))
}

/// The channel and y of the dotted trigger level line, if one is drawn: only
/// for a level on screen. A clamped marker keeps its tag at the edge, but a
/// line there would claim a level that is not there.
fn trigger_line(scene: &Scene) -> Option<(u8, f32)> {
    scene
        .trigger
        .filter(|trigger| !trigger.clamped)
        .map(|trigger| (trigger.channel, trigger.y))
}

/// Grid, trigger line, traces, tags, trigger position and labels.
fn paint(app: &HomeControlApp, ui: &Ui, rect: Rect, scene: &Scene) {
    let p = palette();
    let painter = ui.painter();
    let line = Stroke::new(1.0, p.plot_grid);
    let center = Stroke::new(1.0, p.plot_grid_center);

    // Grid. Lines sit on pixel centres to stay 1 px wide.
    let crisp = |value: f32| value.round() + 0.5;
    for x in &scene.x_lines {
        painter.vline(crisp(*x), rect.y_range(), line);
    }
    for y in &scene.y_lines {
        painter.hline(rect.x_range(), crisp(*y), line);
    }
    if let Some(x) = scene.x_center {
        painter.vline(crisp(x), rect.y_range(), center);
    }
    if let Some(y) = scene.y_center {
        painter.hline(rect.x_range(), crisp(y), center);
    }
    if scene.screen {
        // Ticks every 0.2 division on both centre lines.
        let spacing = |lines: &[f32]| match lines {
            [a, b, ..] => Some((b - a) / 5.0),
            _ => None,
        };
        if let (Some(y), Some(step)) = (scene.y_center, spacing(&scene.x_lines)) {
            let first = scene.x_lines[0];
            let start = first - ((first - rect.left()) / step).floor() * step;
            let mut x = start;
            while x <= rect.right() {
                painter.vline(crisp(x), (crisp(y) - 3.0)..=(crisp(y) + 3.0), center);
                x += step;
            }
        }
        if let (Some(x), Some(step)) = (scene.x_center, spacing(&scene.y_lines)) {
            // y_lines run bottom to top: the step is negative.
            let step = step.abs();
            let first = scene.y_lines[0];
            let start = first - ((first - rect.top()) / step).floor() * step;
            let mut y = start;
            while y <= rect.bottom() {
                painter.hline((crisp(x) - 3.0)..=(crisp(x) + 3.0), crisp(y), center);
                y += step;
            }
        }
    }

    // The trigger level across the plot.
    if let Some((channel, y)) = trigger_line(scene) {
        let color = channel_color(channel).gamma_multiply(0.45);
        let dots = [pos2(rect.left(), y), pos2(rect.right(), y)];
        painter.extend(Shape::dotted_line(&dots, color, 8.0, 1.0));
    }

    // Traces.
    for trace in &scene.traces {
        let width = if trace.focus { 2.0 } else { 1.5 };
        let stroke = Stroke::new(width, channel_color(trace.channel));
        painter.add(Shape::line(trace.points.clone(), stroke));
    }

    // Ground tags at the left edge, the trigger tag at the right edge.
    let tag = |anchor: Pos2, outline: [(f32, f32); 5], text: &str, channel: u8, text_x: f32| {
        let points = outline.iter().map(|(x, y)| anchor + vec2(*x, *y)).collect();
        painter.add(Shape::convex_polygon(
            points,
            channel_color(channel),
            Stroke::NONE,
        ));
        let label = galley(ui, text, MONO_SEMIBOLD, 10.0, p.bg0);
        let at = pos2(anchor.x + text_x, anchor.y) - label.size() / 2.0;
        painter.galley(at, label, p.bg0);
    };
    for ground in &scene.ground {
        let outline = [
            (0.0, -8.0),
            (13.0, -8.0),
            (19.0, 0.0),
            (13.0, 8.0),
            (0.0, 8.0),
        ];
        let text = ground.channel.to_string();
        tag(
            pos2(rect.left(), ground.y),
            outline,
            &text,
            ground.channel,
            7.0,
        );
    }
    if let Some(trigger) = scene.trigger {
        let outline = [
            (0.0, -8.0),
            (-15.0, -8.0),
            (-21.0, 0.0),
            (-15.0, 8.0),
            (0.0, 8.0),
        ];
        tag(
            pos2(rect.right(), trigger.y),
            outline,
            "T",
            trigger.channel,
            -8.0,
        );
    }

    // The trigger position at the top edge.
    if let Some(x) = scene.trigger_x {
        let color = app
            .rigol_trigger_channel()
            .map_or(p.plot_text, channel_color);
        let top = rect.top();
        painter.add(Shape::convex_polygon(
            vec![pos2(x - 6.0, top), pos2(x + 6.0, top), pos2(x, top + 8.0)],
            color,
            Stroke::NONE,
        ));
    }

    // Labels.
    for (x, text) in &scene.x_labels {
        let label = galley(ui, text, MONO, 10.0, p.plot_text);
        let at = pos2(x + 5.0, rect.bottom() - 7.0 - label.size().y);
        painter.galley(at, label, p.plot_text);
    }
    let volt_color = if scene.screen {
        channel_color(app.rigol_waveform_channel).gamma_multiply(0.6)
    } else {
        p.plot_text
    };
    for (y, text) in &scene.y_labels {
        let label = galley(ui, text, MONO, 10.0, volt_color);
        let at = pos2(rect.left() + 25.0, y - 5.0 - label.size().y);
        painter.galley(at, label, volt_color);
    }
}

/// The waveform status at the top right, with the acquisition details on hover.
fn status_box(ui: &mut Ui, rect: Rect, status: &Status) {
    const PAD: f32 = 8.0;
    const DOT: f32 = 7.0;
    const DOT_GAP: f32 = 6.0;
    const HEIGHT: f32 = 22.0;
    let p = palette();
    let font = theme::font(MONO, 10.5);
    let widest = galley(ui, STATUS_WIDEST, MONO, 10.5, p.text2)
        .size()
        .x
        .ceil();
    let text = controls::cut(ui, &status.text, font, p.text2, STATUS_TEXT_MAX);
    let text_width = widest.max(text.size().x.ceil());
    let width = PAD + DOT + DOT_GAP + text_width + PAD;
    let right = rect.right() - 34.0;
    let area = Rect::from_min_max(
        pos2(right - width, rect.top() + 8.0),
        pos2(right, rect.top() + 8.0 + HEIGHT),
    );

    let painter = ui.painter();
    painter.rect_filled(area, CornerRadius::same(5), p.bg0.gamma_multiply(0.75));
    let dot_color = match status.dot {
        Dot::Off => p.text3,
        Dot::Busy => p.warn,
        Dot::Ok => p.ok,
        Dot::Error => p.bad,
    };
    let center_y = area.center().y;
    painter.circle_filled(
        pos2(area.left() + PAD + DOT / 2.0, center_y),
        DOT / 2.0,
        dot_color,
    );
    let at = pos2(
        area.left() + PAD + DOT + DOT_GAP,
        center_y - text.size().y / 2.0,
    );
    painter.galley(at, text, p.text2);

    let response = ui.interact(area, controls::id("scope.plot.status"), Sense::hover());
    if let Some(hover) = &status.hover {
        response.on_hover_text(hover);
    }
}

/// The content of a plot without traces, centred in the region.
fn empty(app: &mut HomeControlApp, ui: &mut Ui, state: PlotState) {
    let p = palette();
    let note = |ui: &Ui, text: &str| galley(ui, text, UI, 13.0, p.text3);
    match state {
        PlotState::Offline => {
            let heading = galley(ui, "Not connected", UI_SEMIBOLD, 15.0, p.text2);
            let error = match &app.rigol_connection {
                ConnectionState::Error(error) => Some(ui.fonts(|fonts| {
                    fonts.layout(error.clone(), theme::font(UI, 13.0), p.bad, 420.0)
                })),
                _ => None,
            };
            let mut heights = vec![heading.size().y];
            if let Some(error) = &error {
                heights.push(error.size().y);
            }
            heights.extend([super::CONNECTION_FIELDS_HEIGHT, BUTTON_HEIGHT]);
            centered(ui, &heights, |ui| {
                text_row(ui, heading);
                if let Some(error) = error {
                    text_row(ui, error);
                }
                connection_fields(app, ui, "scope.empty");
                let connecting = matches!(app.rigol_connection, ConnectionState::Connecting);
                let label = if connecting {
                    "Connecting..."
                } else {
                    "Connect"
                };
                let clicked = ui
                    .add_enabled_ui(!connecting, |ui| {
                        controls::button(ui, "scope.empty.connect", label, 110.0, Look::Plain)
                            .clicked()
                    })
                    .inner;
                if clicked {
                    app.connect_rigol();
                }
            });
        }
        PlotState::Waiting => {
            let text = note(ui, "Reading the scope state...");
            centered(ui, &[text.size().y], |ui| text_row(ui, text));
        }
        PlotState::NoChannel => {
            let text = note(ui, "Switch a channel on and show it in the plot");
            centered(ui, &[text.size().y], |ui| text_row(ui, text));
        }
        PlotState::NoWaveform => {
            let text = note(ui, "Refresh or switch Live on");
            centered(ui, &[text.size().y, BUTTON_HEIGHT], |ui| {
                text_row(ui, text);
                if controls::button(ui, "scope.empty.refresh", "Refresh", 76.0, Look::Plain)
                    .clicked()
                {
                    app.refresh_rigol_waveform();
                }
            });
        }
        PlotState::Traces => {}
    }
}

/// `add_contents` top down and horizontally centred in a child `Ui` whose
/// rows of `heights` are centred vertically in the region.
fn centered(ui: &mut Ui, heights: &[f32], add_contents: impl FnOnce(&mut Ui)) {
    let rect = ui.max_rect();
    let total = heights.iter().sum::<f32>() + EMPTY_GAP * heights.len().saturating_sub(1) as f32;
    let area = Rect::from_center_size(rect.center(), vec2(rect.width(), total));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("scope.empty")
            .max_rect(area)
            .layout(Layout::top_down(Align::Center)),
    );
    child.spacing_mut().item_spacing = vec2(8.0, EMPTY_GAP);
    add_contents(&mut child);
}

/// A painted text in the next row.
fn text_row(ui: &mut Ui, text: Arc<Galley>) {
    let (rect, _) = ui.allocate_exact_size(text.size(), Sense::hover());
    ui.painter().galley(rect.min, text, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect, pos2};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::app::{HomeControlApp, WaveformStatus};
    use crate::devices::rigol::model::Field;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::testing::{Bench, Driver};
    use crate::ui::console::widgets::Dot;

    /// One division of the screen is 100 x 50 px.
    const RECT: Rect = Rect {
        min: Pos2::ZERO,
        max: pos2(1000.0, 400.0),
    };

    fn demo(states: &[DemoState]) -> HomeControlApp {
        Bench::scope([1440.0, 900.0], states).app
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.05, "{a} is not {b}");
    }
    fn texts(labels: &[(f32, String)]) -> Vec<&str> {
        labels.iter().map(|(_, text)| text.as_str()).collect()
    }

    #[test]
    fn the_screen_view_draws_each_channel_in_its_own_divisions() {
        let drawn = scene(&demo(&[]), RECT);
        assert_eq!((drawn.state, drawn.screen), (PlotState::Traces, true));
        // The focus channel is drawn last, on top.
        let order: Vec<(u8, bool)> = drawn.traces.iter().map(|t| (t.channel, t.focus)).collect();
        assert_eq!(order, [(2, false), (1, true)]);
        assert_eq!(drawn.traces[1].points.len(), 1000);
        // CH1 starts at 0 V on the centre line; CH2 (offset -3.7 V) 3.56 divisions below it.
        near(drawn.traces[1].points[0].x, 0.0);
        near(drawn.traces[1].points[0].y, 200.0);
        near(drawn.traces[0].points[0].y, 378.06);
        // Ground tags at each channel's 0 V.
        let tags: Vec<(u8, bool)> = drawn
            .ground
            .iter()
            .map(|m| (m.channel, m.clamped))
            .collect();
        assert_eq!(tags, [(1, false), (2, false)]);
        near(drawn.ground[0].y, 200.0);
        near(drawn.ground[1].y, 385.0);
        // Trigger: CH1 at 1.65 V; its position, t = 0, in the middle.
        let trigger = drawn.trigger.unwrap();
        assert_eq!(trigger.channel, 1);
        near(trigger.y, 117.5);
        near(drawn.trigger_x.unwrap(), 500.0);
        // Nine and seven grid lines; times on every second one, volts of CH1 on every one.
        assert_eq!((drawn.x_lines.len(), drawn.y_lines.len()), (9, 7));
        near(drawn.x_lines[0], 100.0);
        near(drawn.y_lines[0], 350.0);
        near(drawn.x_center.unwrap(), 500.0);
        near(drawn.y_center.unwrap(), 200.0);
        assert_eq!(
            texts(&drawn.x_labels),
            ["-800 us", "-400 us", "0 s", "400 us", "800 us"]
        );
        assert_eq!(
            texts(&drawn.y_labels),
            ["-3 V", "-2 V", "-1 V", "0 V", "1 V", "2 V", "3 V"]
        );
    }

    #[test]
    fn the_fit_view_puts_all_traces_on_one_volt_axis() {
        let app = demo(&[DemoState::Fit]);
        let drawn = scene(&app, RECT);
        assert!(!drawn.screen && drawn.ground.is_empty() && drawn.focus.is_none());
        let view = drawn.view.unwrap();
        assert_eq!(view, View::fit(&app.visible_rigol_waveforms()).unwrap());
        // The trigger level sits at its voltage; CH2 starts at its 0.139 V.
        near(drawn.trigger.unwrap().y, view.pos(RECT, [0.0, 1.65]).y);
        near(
            drawn.traces[0].points[0].y,
            view.pos(RECT, [0.0, 0.13889]).y,
        );
        assert!(!drawn.x_labels.is_empty() && !drawn.y_labels.is_empty());
    }

    #[test]
    fn a_channel_without_a_known_scale_is_left_out_of_the_screen_view() {
        let mut app = demo(&[]);
        app.rigol_snapshot.as_mut().unwrap().channels[1].scale_volts = Field::err("timeout");
        let drawn = scene(&app, RECT);
        assert_eq!(
            drawn.traces.iter().map(|t| t.channel).collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(drawn.ground.len(), 1);

        // Without the focus channel's scale there are no volt labels; the other trace stays.
        let mut app = demo(&[]);
        app.rigol_snapshot.as_mut().unwrap().channels[0].scale_volts = Field::err("timeout");
        let drawn = scene(&app, RECT);
        assert_eq!(
            drawn.traces.iter().map(|t| t.channel).collect::<Vec<_>>(),
            [2]
        );
        assert!(drawn.y_labels.is_empty() && drawn.focus.is_none());
        assert_eq!(drawn.x_labels.len(), 5);
    }

    #[test]
    fn an_older_waveform_keeps_its_own_time_axis() {
        let mut app = demo(&[]);
        // The scope reports a new timebase; the waveform on screen was fetched at 200 us/div.
        app.rigol_snapshot.as_mut().unwrap().timebase.scale_seconds = Field::ok(1e-3);
        let drawn = scene(&app, RECT);
        assert_eq!(
            texts(&drawn.x_labels),
            ["-800 us", "-400 us", "0 s", "400 us", "800 us"]
        );
        near(drawn.traces[1].points[999].x, 999.0);
    }

    #[test]
    fn markers_outside_the_screen_stick_to_its_edge() {
        let mut app = demo(&[]);
        let snapshot = app.rigol_snapshot.as_mut().unwrap();
        snapshot.channels[1].offset_volts = Field::ok(6.0); // 0 V six divisions above the centre
        snapshot.trigger.level_volts = Field::ok(-20.0); // far below the screen
        let drawn = scene(&app, RECT);
        assert!(drawn.ground[1].clamped);
        near(drawn.ground[1].y, 8.0);
        let trigger = drawn.trigger.unwrap();
        assert!(trigger.clamped);
        near(trigger.y, 392.0);
        // The wide data lies 123 ms before the trigger: no position marker.
        assert_eq!(scene(&demo(&[DemoState::Wide]), RECT).trigger_x, None);
    }

    #[test]
    fn the_status_says_what_the_waveform_fetch_is_doing() {
        let mut app = demo(&[]);
        let status = scene(&app, RECT).status;
        assert_eq!(status.dot, Dot::Ok);
        assert!(
            status.text.starts_with("Updated ") && status.text.ends_with(" ms ago"),
            "{}",
            status.text
        );
        assert!(status.hover.unwrap().contains("Samples: 1000"));

        app.rigol_waveform_live = true;
        assert!(scene(&app, RECT).status.text.starts_with("Live, updated "));
        app.rigol_waveform_status = WaveformStatus::Fetching;
        let status = scene(&app, RECT).status;
        assert_eq!(
            (status.dot, status.text.as_str()),
            (Dot::Busy, "Fetching waveform...")
        );

        let status = scene(&demo(&[DemoState::WaveError]), RECT).status;
        assert_eq!(status.dot, Dot::Error);
        assert!(status.text.starts_with("Waveform refresh failed"));
        let status = scene(&demo(&[DemoState::NoWaveform]), RECT).status;
        assert_eq!(
            (status.dot, status.text.as_str()),
            (Dot::Off, "No waveform yet")
        );
    }

    #[test]
    fn a_plot_without_traces_says_what_is_missing_and_offers_the_next_step() {
        for (states, expected) in [
            (&[DemoState::ScopeOff][..], PlotState::Offline),
            (&[DemoState::ScopeFailed][..], PlotState::Offline),
            (&[DemoState::NoChannel][..], PlotState::NoChannel),
            (&[DemoState::NoWaveform][..], PlotState::NoWaveform),
        ] {
            let drawn = scene(&demo(states), RECT);
            assert_eq!(drawn.state, expected, "{states:?}");
            assert!(drawn.view.is_none() && drawn.traces.is_empty() && drawn.x_labels.is_empty());
        }
        // Connected, but the scope has not reported yet.
        let mut app = demo(&[]);
        app.rigol_snapshot = None;
        assert_eq!(scene(&app, RECT).state, PlotState::Waiting);

        // The form fits above an open drawer in the smallest window. A click on Connect
        // is safe here: the bench has no worker behind its handle.
        let mut bench = Bench::scope([1200.0, 740.0], &[DemoState::ScopeOff, DemoState::Drawer]);
        let plot = bench.rect("scope.region.plot");
        assert!(plot.contains_rect(bench.rect("scope.empty.host")));
        assert!(plot.contains_rect(bench.rect("scope.empty.connect")));
        bench.click("scope.empty.connect");
        assert!(matches!(
            bench.sent().as_slice(),
            [RigolCommand::Connect(config)] if config.host == "192.168.1.50"
        ));

        let mut bench = Bench::scope([1200.0, 740.0], &[DemoState::NoWaveform]);
        assert!(!bench.shown("scope.empty.connect"));
        bench.click("scope.empty.refresh");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::RefreshWaveforms {
                channels: vec![1, 2]
            }]
        );
    }

    #[test]
    fn the_trigger_level_line_is_drawn_only_where_the_level_is_on_screen() {
        // Default demo: CH1 at 1.65 V, on screen: the line runs at the marker.
        let drawn = scene(&demo(&[]), RECT);
        let trigger = drawn.trigger.unwrap();
        assert!(!trigger.clamped);
        assert_eq!(trigger_line(&drawn), Some((1, trigger.y)));

        // Wide: CH4 at -150.3 mV is 7.5 divisions below the centre. The tag stays
        // at the edge, but no line claims a level that is not there.
        let drawn = scene(&demo(&[DemoState::Wide]), RECT);
        let trigger = drawn.trigger.unwrap();
        assert_eq!(trigger.channel, 4);
        assert!(trigger.clamped);
        assert_eq!(trigger_line(&drawn), None);
    }
}
