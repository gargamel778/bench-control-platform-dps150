//! The plot of the oscilloscope page: a pure scene of everything it paints
//! for the current state of the scope's instrument, the painting, and the empty states.

use eframe::egui::{
    self, Align, Color32, CornerRadius, Galley, Layout, PointerButton, Pos2, Rect, Response, Sense,
    Shape, Stroke, Ui, UiBuilder, pos2, vec2,
};
use std::sync::Arc;

use super::instrument::{ScopeInstrument, SteppedSetting, WaveformCursorTarget, WaveformStatus};
use super::screen::{PlotState, Vertical, View, grid_lines, nice_step, plot_state};
use super::{Moved, connection_fields, same_time_axis};
use crate::app::instrument::{Instrument, Shell};
use crate::core::types::ConnectionState;
use crate::devices::rigol::model::format_time;
use crate::ui::console::controls::{self, Look};
use crate::ui::console::format::{si, si_short};
use crate::ui::console::theme::{
    self, MONO, MONO_SEMIBOLD, UI, UI_SEMIBOLD, channel_color, palette,
};
use crate::ui::console::widgets::Dot;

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

/// Scroll distance over the plot for one V/div or timebase step (a mouse
/// wheel notch is several times this on macOS; trackpads deliver many small
/// deltas).
const SCROLL_PER_SCALE_STEP: f32 = 40.0;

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

/// A placed cursor in view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorLine {
    pub target: WaveformCursorTarget,
    /// x of T1 and T2, y of V1 and V2.
    pub at: f32,
    pub armed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub dot: Dot,
    pub text: String,
    pub hover: Option<String>,
}

/// Everything the plot paints for the current state of the instrument, in pixels of `rect`.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub state: PlotState,
    /// Screen view; false: Fit view.
    pub screen: bool,
    /// Only in the Traces state.
    pub view: Option<View>,
    /// The view without a moved one: the scope screen or the fitted data.
    /// Only in the Traces state.
    pub base: Option<View>,
    /// The focus channel's mapping; Screen view only.
    pub focus: Option<Vertical>,
    /// In drawing order: the focus channel last.
    pub traces: Vec<Trace>,
    /// The last waveform fetch failed: the traces are those of an earlier one.
    pub dimmed: bool,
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
    /// The placed cursors that lie in view: T1, T2, V1, V2.
    pub cursors: Vec<CursorLine>,
    pub status: Status,
}

/// The mapping of `channel` in the Screen view, from what the page shows.
fn vertical(inst: &ScopeInstrument, channel: u8) -> Option<Vertical> {
    Vertical::new(
        inst.stepped_value(SteppedSetting::ChannelScale(channel)),
        inst.stepped_value(SteppedSetting::ChannelOffset(channel)),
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
    (first..=last.min(first.saturating_add(200)))
        .map(|index| (index, origin + index as f64 * step))
        .collect()
}

/// Acquisition details of the focused waveform, shown on hover over the
/// waveform status.
pub(crate) fn waveform_meta_text(inst: &ScopeInstrument) -> Option<String> {
    let waveform = inst.primary_waveform()?;
    let channels = inst
        .visible_waveforms()
        .iter()
        .map(|trace| format!("CH{}", trace.channel))
        .collect::<Vec<_>>()
        .join(", ");
    let mut lines = vec![
        format!("Visible: {channels}"),
        format!("Samples: {}", waveform.sample_count),
        format!(
            "dt: {}   dv: {:.4} V",
            format_time(waveform.x_increment),
            waveform.y_increment
        ),
        format!(
            "Origin: {}, {:.3} V",
            format_time(waveform.x_origin),
            waveform.y_origin
        ),
    ];
    if let Some((start, end)) = waveform.time_range() {
        lines.push(format!(
            "Range: {} to {}",
            format_time(start),
            format_time(end)
        ));
    }
    if let Some((min, max)) = waveform.voltage_range() {
        lines.push(format!("Voltage: {min:.3} V to {max:.3} V"));
    }
    Some(lines.join("\n"))
}

fn status(inst: &ScopeInstrument) -> Status {
    match inst.waveform_status {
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
            let age = inst.waveform_last_fetch.map(|last| {
                let elapsed = last.elapsed();
                if elapsed.as_secs() >= 1 {
                    format!("{} s", elapsed.as_secs())
                } else {
                    format!("{} ms", elapsed.as_millis())
                }
            });
            let text = match (age, inst.waveform_live) {
                (Some(age), true) => format!("Live, updated {age} ago"),
                (Some(age), false) => format!("Updated {age} ago"),
                (None, _) => "Waveform ready".to_string(),
            };
            Status {
                dot: Dot::Ok,
                text,
                hover: waveform_meta_text(inst),
            }
        }
        WaveformStatus::Error => {
            let error = inst
                .waveform_error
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

pub(crate) fn scene(inst: &ScopeInstrument, rect: Rect) -> Scene {
    let connected = inst.connection.is_connected();
    let waveforms = inst.visible_waveforms();
    let state = plot_state(
        connected,
        inst.snapshot.is_some(),
        inst.visible_enabled_waveform_channels().len(),
        waveforms.len(),
    );
    let screen = inst.screen_view;
    let mut scene = Scene {
        state,
        screen,
        view: None,
        base: None,
        focus: None,
        traces: Vec::new(),
        dimmed: false,
        ground: Vec::new(),
        trigger: None,
        trigger_x: None,
        x_lines: Vec::new(),
        y_lines: Vec::new(),
        x_center: None,
        y_center: None,
        x_labels: Vec::new(),
        y_labels: Vec::new(),
        cursors: Vec::new(),
        status: status(inst),
    };
    if state != PlotState::Traces {
        return scene;
    }
    scene.dimmed = inst.waveform_status == WaveformStatus::Error;

    let focus_channel = inst.waveform_channel;
    // The plot coordinates: the base screen of the time axis, and how each
    // drawn channel maps volts to y.
    type ChannelMappings = Vec<(u8, Option<Vertical>)>;
    let (view, base, mapping): (Option<View>, Option<View>, ChannelMappings) = if screen {
        let base = inst.primary_waveform().and_then(View::screen);
        let mapping = waveforms
            .iter()
            .map(|waveform| (waveform.channel, vertical(inst, waveform.channel)))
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
    let Some(base_view) = view else {
        return scene;
    };
    // A view the user dragged belongs to the view kind and the time axis it
    // was dragged on.
    let view = inst
        .ui
        .moved
        .filter(|moved| moved.belongs_to(screen, base_view))
        .map_or(base_view, |moved| moved.view);
    scene.view = Some(view);
    scene.base = Some(base_view);
    if screen {
        scene.focus = vertical(inst, focus_channel);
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
    let trigger_channel = inst.trigger_channel();
    let level = inst.stepped_value(SteppedSetting::TriggerLevel);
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

    // Cursors: volts through the focus channel in the Screen view.
    let armed = inst.waveform_cursor_target;
    let focus = scene.focus;
    let [t1, t2] = inst.waveform_time_cursors;
    let [v1, v2] = inst.waveform_voltage_cursors;
    let times = [
        (WaveformCursorTarget::TimeA, t1),
        (WaveformCursorTarget::TimeB, t2),
    ];
    for (target, time) in times {
        let Some(x) = time.map(|time| pos([time, 0.0]).x).filter(|x| x_in(*x)) else {
            continue;
        };
        scene.cursors.push(CursorLine {
            target,
            at: x,
            armed: armed == Some(target),
        });
    }
    let volts = [
        (WaveformCursorTarget::VoltageA, v1),
        (WaveformCursorTarget::VoltageB, v2),
    ];
    for (target, volts) in volts {
        let y = volts
            .and_then(|volts| {
                if screen {
                    focus.map(|focus| focus.div(volts))
                } else {
                    Some(volts)
                }
            })
            .map(|y| pos([0.0, y]).y)
            .filter(|y| y_in(*y));
        if let Some(y) = y {
            scene.cursors.push(CursorLine {
                target,
                at: y,
                armed: armed == Some(target),
            });
        }
    }
    scene
}

/// Time and volts under `pos`: "500.0 us  2.000 V". Volts of the focus
/// channel in the Screen view; only the time without its mapping.
pub fn readout(scene: &Scene, rect: Rect, pos: Pos2) -> Option<String> {
    let view = scene.view?;
    if !rect.contains(pos) {
        return None;
    }
    let [time, y] = view.point(rect, pos);
    let volts = if scene.screen {
        scene.focus.map(|focus| focus.volts(y))
    } else {
        Some(y)
    };
    let time = si(time, "s");
    Some(match volts {
        Some(volts) => format!("{time}  {}", si(volts, "V")),
        None => time,
    })
}

pub(crate) fn show(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let rect = ui.max_rect();
    let mut drawn = scene(inst, rect);
    ui.painter().rect_filled(rect, 0.0, palette().plot_bg);
    if drawn.state != PlotState::Traces {
        inst.ui.moved = None;
        inst.ui.drag_from = None;
    }
    // A moved view of another view kind or another time axis is over.
    let scope = &mut inst.ui;
    if let Some(moved) = scope.moved
        && !drawn
            .base
            .is_some_and(|base| moved.belongs_to(drawn.screen, base))
    {
        scope.moved = None;
    }
    match drawn.state {
        PlotState::Traces => {
            let placed = |inst: &ScopeInstrument| {
                (
                    inst.ui.moved,
                    inst.waveform_time_cursors,
                    inst.waveform_voltage_cursors,
                )
            };
            let before = placed(inst);
            let response = pointer(inst, ui, rect, &drawn);
            if placed(inst) != before {
                drawn = scene(inst, rect);
            }
            paint(inst, ui, rect, &drawn);
            status_box(ui, rect, &drawn.status);
            paint_cursor_tags(ui, rect, &drawn);
            if response.contains_pointer()
                && let Some(pos) = ui.input(|input| input.pointer.hover_pos())
            {
                readout_box(ui, rect, &drawn, pos);
            }
        }
        PlotState::NoWaveform => {
            empty(inst, shell, ui, drawn.state);
            status_box(ui, rect, &drawn.status);
        }
        _ => empty(inst, shell, ui, drawn.state),
    }
}

/// Turn scroll over the plot into steps: vertical scroll steps the focused
/// channel's V/div, horizontal scroll (or Shift+wheel) the timebase.
/// Scrolling up or left zooms in (smaller V/div or s/div).
pub(crate) fn scroll_plot_scales(inst: &mut ScopeInstrument, ui: &Ui, hovered: bool) {
    if !hovered {
        inst.plot_scroll = egui::Vec2::ZERO;
        return;
    }
    let scroll = ui.input(|input| input.raw_scroll_delta);
    if scroll == egui::Vec2::ZERO {
        return;
    }
    inst.plot_scroll += scroll;
    let steps = inst.plot_scroll / SCROLL_PER_SCALE_STEP;
    let steps = egui::vec2(steps.x.trunc(), steps.y.trunc());
    inst.plot_scroll -= steps * SCROLL_PER_SCALE_STEP;
    if steps.y != 0.0 {
        inst.step_channel_scale(inst.waveform_channel, -(steps.y as i32));
    }
    if steps.x != 0.0 {
        inst.step_timebase_scale(-(steps.x as i32));
    }
}

/// What the pointer does on the plot: the wheel steps scales, a primary
/// click or drag places the armed cursor or else drags the view, a middle
/// click puts the view back.
fn pointer(inst: &mut ScopeInstrument, ui: &Ui, rect: Rect, drawn: &Scene) -> Response {
    let response = ui.interact(rect, controls::id("scope.plot"), Sense::CLICK | Sense::DRAG);
    inst.waveform_plot_hovered = response.contains_pointer();
    scroll_plot_scales(inst, ui, inst.waveform_plot_hovered);
    let Some(view) = drawn.view else {
        inst.ui.drag_from = None;
        return response;
    };
    if response.clicked_by(PointerButton::Middle) {
        inst.ui.moved = None;
    }

    let primary =
        response.clicked_by(PointerButton::Primary) || response.dragged_by(PointerButton::Primary);
    if let Some(target) = inst.waveform_cursor_target {
        if primary && let Some(pos) = response.interact_pointer_pos() {
            let [time, y] = view.point(rect, pos);
            let volts = if drawn.screen {
                drawn.focus.map(|focus| focus.volts(y))
            } else {
                Some(y)
            };
            let time_cursor = matches!(
                target,
                WaveformCursorTarget::TimeA | WaveformCursorTarget::TimeB
            );
            // Without the focus channel's mapping there are no volts to place.
            if let Some(volts) = volts.or(time_cursor.then_some(0.0)) {
                inst.place_waveform_cursor(target, time, volts);
            }
        }
    } else if response.drag_started_by(PointerButton::Primary)
        && let Some(base) = drawn.base
    {
        inst.ui.drag_from = Some((view, base.x));
    }

    let scope = &mut inst.ui;
    // A drag that began on another time axis is over: its view belongs to
    // that axis.
    if let Some((_, from_x)) = scope.drag_from
        && !drawn.base.is_some_and(|base| same_time_axis(from_x, base))
    {
        scope.drag_from = None;
    }
    if response.dragged_by(PointerButton::Primary) {
        let origin = ui.input(|input| input.pointer.press_origin());
        if let (Some((from, _)), Some(origin), Some(pos), Some(base)) = (
            scope.drag_from,
            origin,
            response.interact_pointer_pos(),
            drawn.base,
        ) {
            // A view that sits where the base view is, is not moved; a press
            // without movement changes nothing.
            let view = from.dragged(rect, pos - origin);
            scope.moved = (view != base).then_some(Moved {
                screen: drawn.screen,
                base_x: base.x,
                view,
            });
        }
    } else {
        scope.drag_from = None;
    }
    response
}

/// The time and volts under the pointer, beside it and inside the plot.
fn readout_box(ui: &Ui, rect: Rect, drawn: &Scene, pos: Pos2) {
    const GAP: f32 = 12.0;
    let pad = vec2(6.0, 3.0);
    let Some(text) = readout(drawn, rect, pos) else {
        return;
    };
    let p = palette();
    let label = galley(ui, &text, MONO, 10.5, p.text);
    let size = label.size() + pad * 2.0;
    let mut min = pos + vec2(GAP, GAP);
    if min.x + size.x > rect.right() {
        min.x = pos.x - GAP - size.x;
    }
    if min.y + size.y > rect.bottom() {
        min.y = pos.y - GAP - size.y;
    }
    let area = Rect::from_min_size(min, size);
    let painter = ui.painter();
    painter.rect_filled(area, CornerRadius::same(4), p.bg0.gamma_multiply(0.85));
    painter.galley(area.min + pad, label, p.text);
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
fn paint(inst: &ScopeInstrument, ui: &Ui, rect: Rect, scene: &Scene) {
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
        let color = channel_color(trace.channel);
        // After a failed fetch, as faint as the trigger level line.
        let color = if scene.dimmed {
            color.gamma_multiply(0.45)
        } else {
            color
        };
        let stroke = Stroke::new(width, color);
        painter.add(Shape::line(trace.points.clone(), stroke));
    }

    // Cursors: dashed lines; their tags come after the status box
    // (`paint_cursor_tags`).
    let cursor_color = p.plot_cursor.gamma_multiply(0.75);
    for cursor in &scene.cursors {
        let width = if cursor.armed { 2.0 } else { 1.25 };
        let stroke = Stroke::new(width, cursor_color);
        let ends = if is_time_cursor(cursor) {
            [pos2(cursor.at, rect.top()), pos2(cursor.at, rect.bottom())]
        } else {
            [pos2(rect.left(), cursor.at), pos2(rect.right(), cursor.at)]
        };
        painter.extend(Shape::dashed_line(&ends, stroke, 6.0, 4.0));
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
        let color = inst.trigger_channel().map_or(p.plot_text, channel_color);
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
        channel_color(inst.waveform_channel).gamma_multiply(0.6)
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
fn is_time_cursor(cursor: &CursorLine) -> bool {
    matches!(
        cursor.target,
        WaveformCursorTarget::TimeA | WaveformCursorTarget::TimeB
    )
}

/// The tags of the cursors, T1 and T2 at the top edge, V1 and V2 clear of
/// the trigger tag at the right edge. Painted over the status box, so a tag
/// under it stays readable.
fn paint_cursor_tags(ui: &Ui, rect: Rect, scene: &Scene) {
    let p = palette();
    let painter = ui.painter();
    for cursor in &scene.cursors {
        let center = if is_time_cursor(cursor) {
            pos2(cursor.at, rect.top() + 7.5)
        } else {
            pos2(rect.right() - 26.0 - 13.0, cursor.at)
        };
        let area = Rect::from_center_size(center, vec2(26.0, 15.0));
        painter.rect_filled(area, CornerRadius::same(3), p.plot_cursor);
        let label = galley(ui, cursor.target.short_label(), MONO_SEMIBOLD, 10.0, p.bg0);
        painter.galley(area.center() - label.size() / 2.0, label, p.bg0);
    }
}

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
fn empty(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui, state: PlotState) {
    let p = palette();
    let note = |ui: &Ui, text: &str| galley(ui, text, UI, 13.0, p.text3);
    match state {
        PlotState::Offline => {
            let heading = galley(ui, "Not connected", UI_SEMIBOLD, 15.0, p.text2);
            let error = match &inst.connection {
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
                connection_fields(inst, shell, ui, "scope.empty");
                let connecting = matches!(inst.connection, ConnectionState::Connecting);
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
                    inst.connect(shell);
                }
            });
        }
        PlotState::Waiting => {
            let text = note(ui, "Reading the scope state...");
            centered(ui, &[text.size().y], |ui| text_row(ui, text));
        }
        PlotState::NoChannel => {
            let text = note(ui, &no_channel_note(inst));
            centered(ui, &[text.size().y], |ui| text_row(ui, text));
        }
        PlotState::NoWaveform => {
            let text = note(ui, "Refresh or switch Live on");
            centered(ui, &[text.size().y, BUTTON_HEIGHT], |ui| {
                text_row(ui, text);
                if controls::button(ui, "scope.empty.refresh", "Refresh", 76.0, Look::Plain)
                    .clicked()
                {
                    inst.refresh_waveform();
                }
            });
        }
        PlotState::Traces => {}
    }
}

/// What the plot says when it shows no channel: how to show the trace of a channel that is on
/// but hidden, else to switch one on.
fn no_channel_note(inst: &ScopeInstrument) -> String {
    let hidden: Vec<String> = (1..=4)
        .filter(|channel| inst.is_channel_enabled(*channel))
        .map(|channel| format!("CH{channel}"))
        .collect();
    match hidden.as_slice() {
        [] => "Switch a channel on and show it in the plot".to_string(),
        [one] => format!("Click the {one} chip to show its trace"),
        [first @ .., last] => format!(
            "Click the {} or {last} chip to show its trace",
            first.join(", ")
        ),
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
    use eframe::egui::{Modifiers, PointerButton, Pos2, Rect, Vec2, pos2};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol::model::Field;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::scope::instrument::{
        SteppedSetting, WaveformCursorTarget, WaveformStatus,
    };
    use crate::ui::console::testing::{Bench, Driver};
    use crate::ui::console::widgets::Dot;

    /// One division of the screen is 100 x 50 px.
    const RECT: Rect = Rect {
        min: Pos2::ZERO,
        max: pos2(1000.0, 400.0),
    };

    fn demo(states: &[DemoState]) -> Bench {
        Bench::scope([1440.0, 900.0], states)
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.05, "{a} is not {b}");
    }
    fn texts(labels: &[(f32, String)]) -> Vec<&str> {
        labels.iter().map(|(_, text)| text.as_str()).collect()
    }

    #[test]
    fn the_screen_view_draws_each_channel_in_its_own_divisions() {
        let drawn = scene(demo(&[]).scope_inst(), RECT);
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
        let bench = demo(&[DemoState::Fit]);
        let inst = bench.scope_inst();
        let drawn = scene(inst, RECT);
        assert!(!drawn.screen && drawn.ground.is_empty() && drawn.focus.is_none());
        let view = drawn.view.unwrap();
        assert_eq!(view, View::fit(&inst.visible_waveforms()).unwrap());
        // The trigger level sits at its voltage; CH2 starts at its 0.139 V.
        near(drawn.trigger.unwrap().y, view.pos(RECT, [0.0, 1.65]).y);
        near(
            drawn.traces[0].points[0].y,
            view.pos(RECT, [0.0, 0.13889]).y,
        );
        assert!(!drawn.x_labels.is_empty() && !drawn.y_labels.is_empty());
    }

    /// The painted texts that read as a time: a number, a space and a unit
    /// of seconds, as the plot's time axis labels its ticks.
    fn time_labels(texts: &[String]) -> Vec<String> {
        texts
            .iter()
            .filter(|text| {
                text.rsplit_once(' ').is_some_and(|(number, unit)| {
                    number.parse::<f64>().is_ok() && ["s", "ms", "us", "ns"].contains(&unit)
                })
            })
            .cloned()
            .collect()
    }

    #[test]
    fn the_fit_view_keeps_its_time_axis_and_draws_the_trigger_label() {
        // Fit view, the trigger channel CH1 shown: the "T" label is drawn.
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Fit]);
        bench.frames(18);
        let early = time_labels(&bench.painted_texts());
        assert!(!early.is_empty());
        bench.frames(40);
        assert_eq!(time_labels(&bench.painted_texts()), early);
        assert!(bench.painted_texts().iter().any(|text| text == "T"));
    }

    #[test]
    fn a_channel_without_a_known_scale_is_left_out_of_the_screen_view() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        inst.snapshot.as_mut().unwrap().channels[1].scale_volts = Field::err("timeout");
        let drawn = scene(inst, RECT);
        assert_eq!(
            drawn.traces.iter().map(|t| t.channel).collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(drawn.ground.len(), 1);

        // Without the focus channel's scale there are no volt labels; the other trace stays.
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        inst.snapshot.as_mut().unwrap().channels[0].scale_volts = Field::err("timeout");
        let drawn = scene(inst, RECT);
        assert_eq!(
            drawn.traces.iter().map(|t| t.channel).collect::<Vec<_>>(),
            [2]
        );
        assert!(drawn.y_labels.is_empty() && drawn.focus.is_none());
        assert_eq!(drawn.x_labels.len(), 5);
    }

    #[test]
    fn an_older_waveform_keeps_its_own_time_axis() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        // The scope reports a new timebase; the waveform on screen was fetched at 200 us/div.
        inst.snapshot.as_mut().unwrap().timebase.scale_seconds = Field::ok(1e-3);
        let drawn = scene(inst, RECT);
        assert_eq!(
            texts(&drawn.x_labels),
            ["-800 us", "-400 us", "0 s", "400 us", "800 us"]
        );
        near(drawn.traces[1].points[999].x, 999.0);
    }

    #[test]
    fn markers_outside_the_screen_stick_to_its_edge() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        let snapshot = inst.snapshot.as_mut().unwrap();
        snapshot.channels[1].offset_volts = Field::ok(6.0); // 0 V six divisions above the centre
        snapshot.trigger.level_volts = Field::ok(-20.0); // far below the screen
        let drawn = scene(inst, RECT);
        assert!(drawn.ground[1].clamped);
        near(drawn.ground[1].y, 8.0);
        let trigger = drawn.trigger.unwrap();
        assert!(trigger.clamped);
        near(trigger.y, 392.0);
        // The wide data lies 123 ms before the trigger: no position marker.
        assert_eq!(
            scene(demo(&[DemoState::Wide]).scope_inst(), RECT).trigger_x,
            None
        );
    }

    #[test]
    fn the_status_says_what_the_waveform_fetch_is_doing() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        let status = scene(inst, RECT).status;
        assert_eq!(status.dot, Dot::Ok);
        assert!(
            status.text.starts_with("Updated ") && status.text.ends_with(" ms ago"),
            "{}",
            status.text
        );
        assert!(status.hover.unwrap().contains("Samples: 1000"));

        inst.waveform_live = true;
        assert!(scene(inst, RECT).status.text.starts_with("Live, updated "));
        inst.waveform_status = WaveformStatus::Fetching;
        let status = scene(inst, RECT).status;
        assert_eq!(
            (status.dot, status.text.as_str()),
            (Dot::Busy, "Fetching waveform...")
        );

        let status = scene(demo(&[DemoState::WaveError]).scope_inst(), RECT).status;
        assert_eq!(status.dot, Dot::Error);
        assert!(status.text.starts_with("Waveform refresh failed"));
        let status = scene(demo(&[DemoState::NoWaveform]).scope_inst(), RECT).status;
        assert_eq!(
            (status.dot, status.text.as_str()),
            (Dot::Off, "No waveform yet")
        );
    }

    #[test]
    fn the_age_of_the_last_waveform_reads_in_seconds_from_one_second_on() {
        use std::time::{Duration, Instant};

        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        for (ago_ms, text) in [(1500, "Updated 1 s ago"), (65_000, "Updated 65 s ago")] {
            inst.waveform_last_fetch = Some(Instant::now() - Duration::from_millis(ago_ms));
            assert_eq!(scene(inst, RECT).status.text, text);
        }
        inst.waveform_last_fetch = Some(Instant::now() - Duration::from_millis(300));
        let text = scene(inst, RECT).status.text;
        assert!(text.ends_with(" ms ago"), "{text}");
    }

    #[test]
    fn the_traces_are_dimmed_after_a_failed_fetch_until_the_next_good_one() {
        let drawn = scene(demo(&[]).scope_inst(), RECT);
        assert!(!drawn.traces.is_empty() && !drawn.dimmed);
        let mut bench = demo(&[DemoState::WaveError]);
        let drawn = scene(bench.scope_inst(), RECT);
        assert!(!drawn.traces.is_empty() && drawn.dimmed);
        bench.scope_inst_mut().waveform_status = WaveformStatus::Ready;
        assert!(!scene(bench.scope_inst(), RECT).dimmed);
    }

    #[test]
    fn a_plot_without_a_shown_channel_says_how_to_show_one() {
        let mut bench = demo(&[DemoState::NoChannel]);
        let note = "Click the CH1 or CH2 chip to show its trace";
        assert_eq!(no_channel_note(bench.scope_inst()), note);
        bench.frame();
        assert!(bench.painted_texts().iter().any(|text| text == note));

        let inst = bench.scope_inst_mut();
        let snapshot = inst.snapshot.as_mut().unwrap();
        snapshot.channels[1].enabled = Field::ok(false);
        assert_eq!(
            no_channel_note(bench.scope_inst()),
            "Click the CH1 chip to show its trace"
        );
        let inst = bench.scope_inst_mut();
        let snapshot = inst.snapshot.as_mut().unwrap();
        snapshot.channels[0].enabled = Field::ok(false);
        assert_eq!(
            no_channel_note(bench.scope_inst()),
            "Switch a channel on and show it in the plot"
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
            let drawn = scene(demo(states).scope_inst(), RECT);
            assert_eq!(drawn.state, expected, "{states:?}");
            assert!(drawn.view.is_none() && drawn.traces.is_empty() && drawn.x_labels.is_empty());
        }
        // Connected, but the scope has not reported yet.
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        inst.snapshot = None;
        assert_eq!(scene(inst, RECT).state, PlotState::Waiting);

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
        let drawn = scene(demo(&[]).scope_inst(), RECT);
        let trigger = drawn.trigger.unwrap();
        assert!(!trigger.clamped);
        assert_eq!(trigger_line(&drawn), Some((1, trigger.y)));

        // Wide: CH4 at -150.3 mV is 7.5 divisions below the centre. The tag stays
        // at the edge, but no line claims a level that is not there.
        let drawn = scene(demo(&[DemoState::Wide]).scope_inst(), RECT);
        let trigger = drawn.trigger.unwrap();
        assert_eq!(trigger.channel, 4);
        assert!(trigger.clamped);
        assert_eq!(trigger_line(&drawn), None);
    }

    #[test]
    fn cursors_are_lines_and_the_armed_one_is_marked() {
        let drawn = scene(demo(&[DemoState::Armed]).scope_inst(), RECT);
        let line = |target| {
            *drawn
                .cursors
                .iter()
                .find(|line| line.target == target)
                .unwrap()
        };
        // "Reset" puts the time cursors at 30 % and 70 % of the waveform.
        near(line(WaveformCursorTarget::TimeA).at, 299.7);
        near(line(WaveformCursorTarget::TimeB).at, 699.3);
        assert!(
            line(WaveformCursorTarget::TimeB).armed && !line(WaveformCursorTarget::TimeA).armed
        );
        // V1 is the lower voltage: further down on the screen.
        assert!(line(WaveformCursorTarget::VoltageA).at > line(WaveformCursorTarget::VoltageB).at);
        // The demo data has time cursors only.
        assert_eq!(scene(demo(&[]).scope_inst(), RECT).cursors.len(), 2);
    }

    #[test]
    fn an_armed_cursor_is_placed_by_a_click_and_moved_by_a_drag() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let rect = bench.rect("scope.plot");
        let view = View::screen(bench.scope_inst().primary_waveform().unwrap()).unwrap();
        bench
            .scope_inst_mut()
            .set_waveform_cursor_target(Some(WaveformCursorTarget::TimeB));

        let pos = rect.lerp_inside(Vec2::new(0.25, 0.5));
        bench.click_at(pos);
        let placed = bench.scope_inst().waveform_time_cursors[1].unwrap();
        assert!((placed - view.point(rect, pos)[0]).abs() < 1e-9);
        assert!((placed + 500e-6).abs() < 2e-6, "{placed}"); // a quarter of the screen
        // It stays armed, and a drag moves the cursor, not the view.
        let to = pos + Vec2::new(rect.width() / 10.0, 0.0);
        bench.drag(pos, to, PointerButton::Primary);
        let dragged = bench.scope_inst().waveform_time_cursors[1].unwrap();
        assert!((dragged - view.point(rect, to)[0]).abs() < 1e-9);
        assert_eq!(
            bench.scope_inst().waveform_cursor_target,
            Some(WaveformCursorTarget::TimeB)
        );
        assert!(bench.scope_inst().ui.moved.is_none());

        // Voltage cursors are volts of the focus channel: CH2, 1 V/div, offset -3.7 V.
        bench.scope_inst_mut().waveform_channel = 2;
        bench
            .scope_inst_mut()
            .set_waveform_cursor_target(Some(WaveformCursorTarget::VoltageA));
        bench.click_at(rect.lerp_inside(Vec2::new(0.5, 0.75))); // two divisions below the centre
        let volts = bench.scope_inst().waveform_voltage_cursors[0].unwrap();
        assert!((volts - 1.7).abs() < 0.02, "{volts}");
    }

    #[test]
    fn a_drag_moves_the_view_and_a_middle_click_or_the_view_control_puts_it_back() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let rect = bench.rect("scope.plot");
        let from = rect.center();
        let one_division = Vec2::new(rect.width() / 10.0, 0.0);
        bench.drag(from, from + one_division, PointerButton::Primary);
        let moved = bench
            .scope_inst()
            .ui
            .moved
            .expect("the drag moved the view");
        assert!(moved.screen);
        // The content went one division to the right: the view starts 200 us earlier.
        assert!((moved.view.x[0] + 1.2e-3).abs() < 1e-9 && (moved.view.x[1] - 0.8e-3).abs() < 1e-9);
        assert_eq!(moved.view.y, [-4.0, 4.0]);
        assert_eq!(scene(bench.scope_inst(), RECT).view, Some(moved.view));

        bench.click_button(from, PointerButton::Middle);
        assert!(bench.scope_inst().ui.moved.is_none());

        // A trackpad has no middle button: a click on "Screen / Fit" does the same.
        bench.drag(from, from + one_division, PointerButton::Primary);
        assert!(bench.scope_inst().ui.moved.is_some());
        bench.click_item("scope.view", 0);
        assert!(bench.scope_inst().ui.moved.is_none() && bench.scope_inst().screen_view);

        // The grid moves with the content: after a third of a division its lines
        // sit on the plot's divisions, not where they were on the screen.
        bench.drag(from, from + one_division / 3.0, PointerButton::Primary);
        let moved = bench.scope_inst().ui.moved.unwrap();
        assert!((moved.view.x[1] - moved.view.x[0] - 2e-3).abs() < 1e-12);
        let drawn = scene(bench.scope_inst(), RECT);
        near(drawn.x_lines[0], 100.0 / 3.0);
        for x in &drawn.x_lines {
            let divisions = (moved.view.point(RECT, pos2(*x, 0.0))[0] + 1e-3) / 200e-6;
            assert!((divisions - divisions.round()).abs() < 1e-3, "{x}");
        }
    }

    #[test]
    fn the_wheel_steps_only_over_the_plot() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let plot = bench.rect("scope.plot").center();
        bench.wheel(plot, Vec2::new(0.0, 40.0), Modifiers::NONE);
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelScale(1)),
            Some(0.5)
        );
        bench.wheel(plot, Vec2::new(0.0, 40.0), Modifiers::SHIFT);
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TimebaseScale),
            Some(0.0001)
        );

        for name in [
            "scope.timebase",
            "scope.level",
            "scope.region.strip",
            "scope.region.inspector",
        ] {
            let pos = bench.rect(name).center();
            bench.wheel(pos, Vec2::new(0.0, 120.0), Modifiers::NONE);
            bench.wheel(pos, Vec2::new(0.0, 120.0), Modifiers::SHIFT);
        }
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelScale(1)),
            Some(0.5)
        );
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TimebaseScale),
            Some(0.0001)
        );
    }

    #[test]
    fn the_pointer_readout_gives_time_and_volts() {
        let drawn = scene(demo(&[]).scope_inst(), RECT);
        // Three quarters across, a quarter down: +500 us, two divisions up on CH1.
        assert_eq!(
            readout(&drawn, RECT, pos2(750.0, 100.0)).as_deref(),
            Some("500.0 us  2.000 V")
        );
        let fit = scene(demo(&[DemoState::Fit]).scope_inst(), RECT);
        assert!(
            readout(&fit, RECT, pos2(750.0, 100.0))
                .unwrap()
                .ends_with(" V")
        );
        let off = scene(demo(&[DemoState::ScopeOff]).scope_inst(), RECT);
        assert_eq!(readout(&off, RECT, pos2(750.0, 100.0)), None);
    }

    /// Every cached waveform with `change` applied to it.
    fn refresh(
        bench: &mut Bench,
        change: impl Fn(&mut crate::devices::rigol::model::RigolWaveform),
    ) {
        for waveform in bench.scope_inst_mut().waveforms.iter_mut().flatten() {
            change(waveform);
        }
        bench.frame();
    }

    fn drag_one_division(bench: &mut Bench) -> Moved {
        let rect = bench.rect("scope.plot");
        let from = rect.center();
        bench.drag(
            from,
            from + Vec2::new(rect.width() / 10.0, 0.0),
            PointerButton::Primary,
        );
        bench
            .scope_inst()
            .ui
            .moved
            .expect("the drag moved the view")
    }

    #[test]
    fn a_new_time_axis_ends_a_moved_view() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        drag_one_division(&mut bench);
        // 200 us/div -> 2 ms/div: the next waveform spans ten times as long.
        refresh(&mut bench, |waveform| {
            waveform.x_increment *= 10.0;
            waveform.x_origin *= 10.0;
            for point in &mut waveform.points {
                point[0] *= 10.0;
            }
        });
        assert_eq!(bench.scope_inst().ui.moved, None);
        let base = View::screen(bench.scope_inst().primary_waveform().unwrap());
        assert_eq!(scene(bench.scope_inst(), RECT).view, base);
    }

    #[test]
    fn a_new_time_axis_during_a_drag_ends_the_drag() {
        use eframe::egui::Event;
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let rect = bench.rect("scope.plot");
        let from = rect.center();
        let press = |pressed| Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let step = Vec2::new(rect.width() / 20.0, 0.0);
        bench.step(vec![Event::PointerMoved(from), press(true)], 1.0 / 60.0);
        bench.step(vec![Event::PointerMoved(from + step)], 1.0 / 60.0);
        assert!(bench.scope_inst().ui.moved.is_some());
        // The button is still down when a waveform ten times as long arrives.
        refresh(&mut bench, |waveform| {
            waveform.x_increment *= 10.0;
            waveform.x_origin *= 10.0;
            for point in &mut waveform.points {
                point[0] *= 10.0;
            }
        });
        bench.step(vec![Event::PointerMoved(from + step * 2.0)], 1.0 / 60.0);
        bench.step(vec![press(false)], 1.0 / 60.0);
        bench.frame();
        assert_eq!(bench.scope_inst().ui.moved, None);
        let base = View::screen(bench.scope_inst().primary_waveform().unwrap());
        assert_eq!(scene(bench.scope_inst(), RECT).view, base);
    }

    #[test]
    fn a_refresh_on_the_same_time_axis_keeps_a_moved_view() {
        for screen in [true, false] {
            let mut bench = Bench::scope([1440.0, 900.0], &[]);
            bench.scope_inst_mut().set_screen_view(screen);
            bench.frame();
            let moved = drag_one_division(&mut bench);
            assert_eq!(moved.screen, screen);
            // New samples, same time axis: in the Fit view the fitted y range changes.
            refresh(&mut bench, |waveform| {
                for point in &mut waveform.points {
                    point[1] += 0.5;
                }
            });
            assert_eq!(bench.scope_inst().ui.moved, Some(moved), "screen {screen}");
            assert_eq!(
                scene(bench.scope_inst(), RECT).view,
                Some(moved.view),
                "screen {screen}"
            );
        }
    }

    #[test]
    fn a_long_press_without_movement_moves_nothing() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let center = bench.rect("scope.plot").center();
        bench.hold(center, 1.2);
        bench.frame();
        assert_eq!(bench.scope_inst().ui.moved, None);
        assert_eq!(bench.scope_inst().ui.drag_from, None);
    }

    #[test]
    fn losing_the_connection_on_another_tab_ends_a_moved_view() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        drag_one_division(&mut bench);
        bench.app.selected = crate::core::types::AppTab::Logs;
        bench.frame();
        crate::app::demo::apply_states(&mut bench.app, &[DemoState::ScopeOff]);
        bench.frame();
        assert_eq!(bench.scope_inst().ui.moved, None);
        assert_eq!(bench.scope_inst().ui.drag_from, None);
    }

    #[test]
    fn losing_the_connection_ends_a_moved_view_and_an_open_field() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let from = bench.rect("scope.plot").center();
        bench.drag(from, from + Vec2::new(80.0, 20.0), PointerButton::Primary);
        bench.click("scope.timebase");
        bench.frame();
        assert!(bench.scope_inst().ui.moved.is_some() && bench.scope_inst().ui.edit.is_some());

        crate::app::demo::apply_states(&mut bench.app, &[DemoState::ScopeOff]);
        bench.frames(2);
        assert!(bench.scope_inst().ui.moved.is_none() && bench.scope_inst().ui.edit.is_none());
        assert!(bench.scope_inst().ui.drag_from.is_none());
    }
}
