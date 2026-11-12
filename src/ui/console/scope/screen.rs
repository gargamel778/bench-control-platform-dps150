//! Plot geometry of the oscilloscope page: the views, the mapping of each
//! channel's volts to screen divisions, grid steps and the plot states. Pure.

use eframe::egui::{Pos2, Rect, Vec2, pos2};

use crate::devices::rigol::model::RigolWaveform;

pub const DIVS_X: f64 = 10.0;
pub const DIVS_Y: f64 = 8.0;

/// At most this many grid lines in one direction.
const MAX_GRID_LINES: usize = 200;

/// How a channel's volts map to screen divisions, as on the scope: a positive
/// offset moves the trace up. div = (volts + offset) / volts_per_div.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertical {
    pub volts_per_div: f64,
    pub offset_volts: f64,
}

impl Vertical {
    /// `None` without a finite V/div above zero. A missing offset counts as 0.
    pub fn new(volts_per_div: Option<f64>, offset_volts: Option<f64>) -> Option<Self> {
        let volts_per_div = volts_per_div.filter(|scale| scale.is_finite() && *scale > 0.0)?;
        let offset_volts = offset_volts
            .filter(|offset| offset.is_finite())
            .unwrap_or(0.0);
        Some(Self {
            volts_per_div,
            offset_volts,
        })
    }

    pub fn div(&self, volts: f64) -> f64 {
        (volts + self.offset_volts) / self.volts_per_div
    }

    pub fn volts(&self, div: f64) -> f64 {
        div * self.volts_per_div - self.offset_volts
    }
}

/// The part of the plot's coordinates that is shown: x in seconds, y in
/// divisions (Screen view) or volts (Fit view).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x: [f64; 2],
    pub y: [f64; 2],
}

impl View {
    /// The scope screen of `waveform`: ten divisions from its first sample
    /// (`sample_count * x_increment` wide), y from -4 to 4.
    pub fn screen(waveform: &RigolWaveform) -> Option<Self> {
        let start = waveform.points.first()?[0];
        let width = waveform.sample_count as f64 * waveform.x_increment;
        if !start.is_finite() || !width.is_finite() || width <= 0.0 {
            return None;
        }
        Some(Self {
            x: [start, start + width],
            y: [-DIVS_Y / 2.0, DIVS_Y / 2.0],
        })
    }

    /// All of `waveforms` with 5 % room above and below; 0.5 V around a flat trace.
    pub fn fit(waveforms: &[&RigolWaveform]) -> Option<Self> {
        let mut x: Option<[f64; 2]> = None;
        let mut y: Option<[f64; 2]> = None;
        for waveform in waveforms {
            if let Some((start, end)) = waveform.time_range() {
                x = Some(x.map_or([start, end], |[low, high]| [low.min(start), high.max(end)]));
            }
            if let Some((min, max)) = waveform.voltage_range() {
                y = Some(y.map_or([min, max], |[low, high]| [low.min(min), high.max(max)]));
            }
        }
        let (x, [low, high]) = (x?, y?);
        if !(x[0].is_finite() && x[1].is_finite() && x[1] > x[0]) {
            return None;
        }
        if !(low.is_finite() && high.is_finite()) {
            return None;
        }
        let span = high - low;
        let y = if span > 0.0 {
            [low - span * 0.05, high + span * 0.05]
        } else {
            [low - 0.5, high + 0.5]
        };
        Some(Self { x, y })
    }

    /// Where `point` is drawn in `rect`; y grows upwards.
    pub fn pos(&self, rect: Rect, point: [f64; 2]) -> Pos2 {
        let fx = (point[0] - self.x[0]) / (self.x[1] - self.x[0]);
        let fy = (point[1] - self.y[0]) / (self.y[1] - self.y[0]);
        pos2(
            (f64::from(rect.left()) + fx * f64::from(rect.width())) as f32,
            (f64::from(rect.bottom()) - fy * f64::from(rect.height())) as f32,
        )
    }

    /// The plot coordinates under `pos` in `rect`.
    pub fn point(&self, rect: Rect, pos: Pos2) -> [f64; 2] {
        let fx = f64::from(pos.x - rect.left()) / f64::from(rect.width());
        let fy = f64::from(rect.bottom() - pos.y) / f64::from(rect.height());
        [
            self.x[0] + fx * (self.x[1] - self.x[0]),
            self.y[0] + fy * (self.y[1] - self.y[0]),
        ]
    }

    /// The view after its content was dragged by `delta` pixels; unchanged
    /// on a plot without area.
    pub fn dragged(&self, rect: Rect, delta: Vec2) -> Self {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return *self;
        }
        let dx = -f64::from(delta.x) / f64::from(rect.width()) * (self.x[1] - self.x[0]);
        let dy = f64::from(delta.y) / f64::from(rect.height()) * (self.y[1] - self.y[0]);
        Self {
            x: [self.x[0] + dx, self.x[1] + dx],
            y: [self.y[0] + dy, self.y[1] + dy],
        }
    }
}

/// Distance of grid lines for `span`: the smallest of 1, 2, 5 x 10^n that gives at most `max_lines`.
pub fn nice_step(span: f64, max_lines: usize) -> f64 {
    if !span.is_finite() || span <= 0.0 {
        return 1.0;
    }
    let max_lines = max_lines.max(1) as f64;
    // The tolerance keeps 2e-3 / 200e-6 at ten lines despite the float division.
    let fits = |step: f64| span / step <= max_lines * (1.0 + 1e-9);
    let exponent = (span / max_lines).log10().floor() as i32;
    for power in exponent - 1..=exponent + 1 {
        for mantissa in [1.0, 2.0, 5.0] {
            let step = mantissa * 10f64.powi(power);
            if fits(step) {
                return step;
            }
        }
    }
    10f64.powi(exponent + 2)
}

/// The multiples of `step` inside `range`, at most 200.
pub fn grid_lines(range: [f64; 2], step: f64) -> Vec<f64> {
    if !step.is_finite() || step <= 0.0 || !range[0].is_finite() || !range[1].is_finite() {
        return Vec::new();
    }
    let first = (range[0] / step).ceil();
    let last = (range[1] / step).floor();
    if last < first {
        return Vec::new();
    }
    let count = ((last - first) as usize)
        .saturating_add(1)
        .min(MAX_GRID_LINES);
    (0..count)
        .map(|index| (first + index as f64) * step)
        .collect()
}

/// What the plot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotState {
    Offline,
    /// Connected, but the scope has not reported its state yet.
    Waiting,
    NoChannel,
    NoWaveform,
    Traces,
}

/// `shown_on`: channels that are on and shown; `traces`: shown channels with a waveform.
pub fn plot_state(
    connected: bool,
    has_snapshot: bool,
    shown_on: usize,
    traces: usize,
) -> PlotState {
    if !connected {
        PlotState::Offline
    } else if !has_snapshot {
        PlotState::Waiting
    } else if shown_on == 0 {
        PlotState::NoChannel
    } else if traces == 0 {
        PlotState::NoWaveform
    } else {
        PlotState::Traces
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect, Vec2};

    use super::*;
    use crate::app::demo;
    use crate::devices::rigol::model::RigolWaveform;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn a_plot_without_area_is_never_moved_and_grids_stay_bounded() {
        let view = View {
            x: [-1e-3, 1e-3],
            y: [-4.0, 4.0],
        };
        for size in [Vec2::ZERO, Vec2::new(0.0, 100.0), Vec2::new(100.0, -5.0)] {
            let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), size);
            assert_eq!(view.dragged(rect, Vec2::new(30.0, 20.0)), view, "{size:?}");
        }
        assert_eq!(grid_lines([-1e300, 1e300], 1e-300).len(), MAX_GRID_LINES);
    }

    #[test]
    fn each_channel_maps_volts_to_its_own_divisions() {
        // Demo CH2: 1 V/div, offset -3.7 V. Its 0 V is 3.7 divisions below the centre.
        let ch2 = Vertical::new(Some(1.0), Some(-3.7)).unwrap();
        close(ch2.div(0.0), -3.7);
        close(ch2.div(3.3), -0.4);
        // 500 mV/div with +1 V offset: 0 V is two divisions above the centre.
        let v = Vertical::new(Some(0.5), Some(1.0)).unwrap();
        close(v.div(0.0), 2.0);
        close(v.div(-1.0), 0.0);
        close(v.volts(v.div(0.123)), 0.123);
        close(v.volts(-4.0), -3.0);
        // A missing offset counts as 0; without a usable scale there is no mapping.
        close(Vertical::new(Some(2.0), None).unwrap().div(3.0), 1.5);
        assert_eq!(Vertical::new(None, Some(0.0)), None);
        assert_eq!(Vertical::new(Some(0.0), Some(0.0)), None);
        assert_eq!(Vertical::new(Some(f64::NAN), Some(0.0)), None);
    }

    #[test]
    fn the_screen_view_is_ten_by_eight_divisions_of_the_waveform() {
        let waves = demo::rigol_waveforms();
        let view = View::screen(&waves[0]).unwrap();
        close(view.x[0], -1e-3);
        close(view.x[1], 1e-3);
        assert_eq!(view.y, [-4.0, 4.0]);

        // One division is 100 x 50 px here.
        let rect = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(1000.0, 400.0));
        assert_eq!(view.pos(rect, [0.0, 0.0]), Pos2::new(600.0, 250.0));
        assert_eq!(view.pos(rect, [200e-6, 1.0]), Pos2::new(700.0, 200.0));
        assert_eq!(view.pos(rect, [-1e-3, -4.0]), Pos2::new(100.0, 450.0));
        let point = view.point(rect, Pos2::new(700.0, 200.0));
        close(point[0], 200e-6);
        close(point[1], 1.0);
    }

    #[test]
    fn dragging_moves_the_view_against_the_pointer() {
        let view = View {
            x: [-1e-3, 1e-3],
            y: [-4.0, 4.0],
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 400.0));
        // 100 px to the right and 50 px down: one division each.
        let moved = view.dragged(rect, Vec2::new(100.0, 50.0));
        close(moved.x[0], -1.2e-3);
        close(moved.x[1], 0.8e-3);
        close(moved.y[0], -3.0);
        close(moved.y[1], 5.0);
        // What was under the pointer stays under it.
        let before = view.point(rect, Pos2::new(300.0, 100.0));
        let after = moved.point(rect, Pos2::new(400.0, 150.0));
        close(before[0], after[0]);
        close(before[1], after[1]);
    }

    #[test]
    fn the_fit_view_covers_all_traces_with_a_margin() {
        let waves = demo::rigol_waveforms();
        let both: Vec<&RigolWaveform> = waves.iter().collect();
        let view = View::fit(&both).unwrap();
        close(view.x[0], -1e-3);
        close(view.x[1], 0.998e-3);
        let (low, high) = waves[0].voltage_range().unwrap();
        close(view.y[0], low - (high - low) * 0.05);
        close(view.y[1], high + (high - low) * 0.05);

        // A flat trace still gets a visible range; no trace, no view.
        let mut flat = waves[0].clone();
        flat.points = vec![[0.0, 1.0], [1e-3, 1.0]];
        assert_eq!(View::fit(&[&flat]).unwrap().y, [0.5, 1.5]);
        assert_eq!(View::fit(&[]), None);
        flat.points.clear();
        assert_eq!(View::fit(&[&flat]), None);
        assert_eq!(View::screen(&flat), None);
    }

    #[test]
    fn fit_grid_steps_are_1_2_5() {
        close(nice_step(4.0, 8), 0.5);
        close(nice_step(3.9, 8), 0.5);
        close(nice_step(2e-3, 10), 200e-6);
        close(nice_step(0.9, 8), 0.2);
        close(nice_step(80.0, 8), 10.0);
        close(nice_step(0.0, 8), 1.0);
        let lines = grid_lines([-0.3, 3.6], 0.5);
        assert_eq!(lines.len(), 8);
        close(lines[0], 0.0);
        close(lines[7], 3.5);
        assert!(grid_lines([0.0, 1.0], 0.0).is_empty());
    }

    #[test]
    fn the_plot_state_follows_connection_channels_and_data() {
        assert_eq!(plot_state(false, true, 2, 2), PlotState::Offline);
        assert_eq!(plot_state(true, false, 0, 0), PlotState::Waiting);
        assert_eq!(plot_state(true, true, 0, 0), PlotState::NoChannel);
        assert_eq!(plot_state(true, true, 2, 0), PlotState::NoWaveform);
        assert_eq!(plot_state(true, true, 2, 1), PlotState::Traces);
    }
}
