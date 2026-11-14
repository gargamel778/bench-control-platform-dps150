//! What the consoles of the new interface need from the app: scope values as
//! numbers, their pending state and read errors, and the focus rule.

use eframe::egui::Vec2;

use super::{BenchControlApp, SteppedSetting};
use crate::core::types::UiMode;
use crate::devices::rigol::model::{ChannelSnapshot, Field};

impl BenchControlApp {
    /// Set a scope value the user typed. It is shown at once and sent after
    /// `STEP_SEND_DELAY`, exactly like a step; also when the scope did not
    /// report the current value. Ignored while the scope is not connected,
    /// if `value` is not finite, or if the setting already has that value.
    pub(crate) fn set_rigol_value(&mut self, setting: SteppedSetting, value: f64) {
        if !value.is_finite() {
            return;
        }
        // An unknown current value is NaN: no value counts as equal to it.
        let current = self.rigol_stepped_value(setting).unwrap_or(f64::NAN);
        self.set_rigol_stepped_value(setting, current, value);
    }

    /// A step or typed value of `setting` that the scope has not reported back.
    pub(crate) fn rigol_value_pending(&self, setting: SteppedSetting) -> bool {
        self.rigol_pending_steps
            .iter()
            .any(|pending| pending.setting == setting)
    }

    /// The error of the last read of `setting`, e.g. "channel disabled".
    pub(crate) fn rigol_value_error(&self, setting: SteppedSetting) -> Option<String> {
        let snapshot = self.rigol_snapshot.as_ref()?;
        let field: &Field<f64> = match setting {
            SteppedSetting::ChannelScale(channel) => &self.rigol_channel(channel)?.scale_volts,
            SteppedSetting::ChannelOffset(channel) => &self.rigol_channel(channel)?.offset_volts,
            SteppedSetting::TimebaseScale => &snapshot.timebase.scale_seconds,
            SteppedSetting::TimebaseOffset => &snapshot.timebase.offset_seconds,
            SteppedSetting::TriggerLevel => &snapshot.trigger.level_volts,
        };
        field.error.clone()
    }

    /// What the scope reports for `channel` (1 to 4).
    pub(crate) fn rigol_channel(&self, channel: u8) -> Option<&ChannelSnapshot> {
        self.rigol_snapshot
            .as_ref()?
            .channels
            .iter()
            .find(|snapshot| snapshot.channel == channel)
    }

    /// The focus rule of the new page (spec 7.4): if the scope reports the
    /// focus channel off, the focus moves to the lowest channel that is on and
    /// shown, if any. A failed or missing read of the focus channel keeps it.
    /// Sets `rigol_waveform_channel` only; fetches nothing.
    pub(crate) fn follow_rigol_focus(&mut self) {
        let reported_off = self
            .rigol_channel(self.rigol_waveform_channel)
            .is_some_and(|channel| channel.enabled.value == Some(false));
        if !reported_off {
            return;
        }
        let on = std::array::from_fn(|index| self.is_rigol_channel_enabled(index as u8 + 1));
        self.rigol_waveform_channel = focus_after(
            self.rigol_waveform_channel,
            on,
            self.rigol_waveform_visible_channels,
        );
    }

    /// The scope connection ended: a view the user dragged the plot of the
    /// new page to, and a drag in progress, are over, also while another tab
    /// is shown.
    pub(crate) fn forget_moved_scope_view(&mut self) {
        self.console.scope.moved = None;
        self.console.scope.drag_from = None;
    }

    /// Choose the Screen view (`true`) or the Fit view; a moved Classic plot
    /// is put back, as its own "Screen" button does.
    pub(crate) fn set_rigol_screen_view(&mut self, screen: bool) {
        self.rigol_waveform_screen_view = screen;
        self.rigol_waveform_user_panned = false;
        self.rigol_waveform_auto_fit = true;
    }
}

/// The smallest inner size of the window, in egui points at zoom factor
/// `zoom`. The fixed pages of the new interface need 1200 x 740 points at any
/// zoom; Classic keeps the minimum the window was opened with, 1200 x 740
/// at zoom 1.
pub(crate) fn min_window_size(mode: UiMode, zoom: f32) -> Vec2 {
    let size = Vec2::new(1200.0, 740.0);
    match mode {
        UiMode::New => size,
        UiMode::Classic => size / zoom,
    }
}

/// The focus channel for what the scope reports: `on` and `shown` per channel 1 to 4.
pub(crate) fn focus_after(focus: u8, on: [bool; 4], shown: [bool; 4]) -> u8 {
    let focus_on = (1..=4).contains(&focus) && on[usize::from(focus - 1)];
    if focus_on {
        return focus;
    }
    (0..4)
        .find(|&index| on[index] && shown[index])
        .map_or(focus, |index| index as u8 + 1)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use eframe::egui::{Vec2, ViewportCommand};

    use super::{focus_after, min_window_size};
    use crate::app::SteppedSetting;
    use crate::app::capture::DemoState;
    use crate::core::types::UiMode;
    use crate::devices::rigol::model::Field;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::testing::{Bench, Driver};

    fn bench() -> Bench {
        Bench::scope([1440.0, 900.0], &[])
    }

    #[test]
    fn a_typed_value_shows_at_once_and_goes_out_after_the_pause() {
        let mut bench = bench();
        let values = [
            (
                SteppedSetting::ChannelScale(2),
                0.25,
                RigolCommand::SetChannelScale {
                    channel: 2,
                    value: 0.25,
                },
            ),
            (
                SteppedSetting::ChannelOffset(2),
                -1.5,
                RigolCommand::SetChannelOffset {
                    channel: 2,
                    value: -1.5,
                },
            ),
            (
                SteppedSetting::TimebaseScale,
                1e-3,
                RigolCommand::SetTimebaseScale(1e-3),
            ),
            (
                SteppedSetting::TimebaseOffset,
                250e-6,
                RigolCommand::SetTimebaseOffset(250e-6),
            ),
            (
                SteppedSetting::TriggerLevel,
                -0.5,
                RigolCommand::SetTriggerLevel(-0.5),
            ),
        ];
        for (setting, value, _) in &values {
            assert!(!bench.app.rigol_value_pending(*setting));
            bench.app.set_rigol_value(*setting, *value);
            assert_eq!(bench.app.rigol_stepped_value(*setting), Some(*value));
            assert!(bench.app.rigol_value_pending(*setting));
        }
        bench.frame();
        assert!(bench.sent().is_empty(), "sent before the pause");

        std::thread::sleep(Duration::from_millis(300)); // STEP_SEND_DELAY: 250 ms of real time
        bench.frame();
        let sent = bench.sent();
        for (_, _, command) in &values {
            assert!(sent.contains(command), "{command:?} is missing in {sent:?}");
        }
        // The Classic text fields follow, as they do for a step.
        assert_eq!(bench.app.rigol_timebase_offset_input, "0.00025");
        assert_eq!(bench.app.rigol_channel_offset_inputs[1], "-1.5");
    }

    #[test]
    fn a_typed_value_needs_a_connection_and_a_finite_number() {
        let mut bench = bench();
        bench
            .app
            .set_rigol_value(SteppedSetting::TriggerLevel, f64::NAN);
        bench
            .app
            .set_rigol_value(SteppedSetting::TriggerLevel, f64::INFINITY);
        assert!(!bench.app.rigol_value_pending(SteppedSetting::TriggerLevel));

        // A value the scope did not report can still be set.
        bench
            .app
            .rigol_snapshot
            .as_mut()
            .unwrap()
            .timebase
            .offset_seconds = Field::err("timeout");
        bench
            .app
            .set_rigol_value(SteppedSetting::TimebaseOffset, 1e-3);
        assert_eq!(
            bench
                .app
                .rigol_stepped_value(SteppedSetting::TimebaseOffset),
            Some(1e-3)
        );

        let mut offline = Bench::scope([1440.0, 900.0], &[DemoState::ScopeOff]);
        offline
            .app
            .set_rigol_value(SteppedSetting::TimebaseScale, 1e-3);
        assert!(
            !offline
                .app
                .rigol_value_pending(SteppedSetting::TimebaseScale)
        );
    }

    #[test]
    fn a_failed_read_is_reported_for_its_setting() {
        let mut bench = bench();
        assert_eq!(
            bench.app.rigol_value_error(SteppedSetting::TimebaseScale),
            None
        );
        // CH3 is off: the status poll skips its values.
        assert_eq!(
            bench
                .app
                .rigol_value_error(SteppedSetting::ChannelScale(3))
                .as_deref(),
            Some("channel disabled")
        );
        bench
            .app
            .rigol_snapshot
            .as_mut()
            .unwrap()
            .trigger
            .level_volts = Field::err("timeout");
        assert_eq!(
            bench
                .app
                .rigol_value_error(SteppedSetting::TriggerLevel)
                .as_deref(),
            Some("timeout")
        );
    }

    #[test]
    fn the_focus_moves_off_a_channel_that_is_switched_off() {
        let shown = [true, true, false, true];
        // The focus channel is on: it stays.
        assert_eq!(focus_after(1, [true, true, false, false], shown), 1);
        // CH1 goes off: the lowest channel that is on and shown takes over.
        assert_eq!(focus_after(1, [false, true, false, true], shown), 2);
        // CH3 is on but hidden; CH4 is on and shown.
        assert_eq!(focus_after(1, [false, false, true, true], shown), 4);
        // Nothing is on and shown: the focus stays where it is.
        assert_eq!(focus_after(2, [false, false, true, false], shown), 2);
        assert_eq!(focus_after(2, [false; 4], shown), 2);
    }

    #[test]
    fn the_app_follows_the_focus_rule_with_what_the_scope_reports() {
        let mut bench = bench(); // CH1 and CH2 on and shown, focus on CH1
        let set_on = |bench: &mut Bench, channel: usize, on: bool| {
            bench.app.rigol_snapshot.as_mut().unwrap().channels[channel - 1].enabled =
                Field::ok(on);
        };
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 1);

        set_on(&mut bench, 1, false);
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 2);

        // CH2 goes off as well. CH3 is on but not shown in the plot: the focus stays.
        set_on(&mut bench, 2, false);
        set_on(&mut bench, 3, true);
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 2);

        // Once CH3 is shown, it takes the focus.
        bench.app.rigol_waveform_visible_channels[2] = true;
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 3);

        // Without a snapshot there is nothing to follow.
        bench.app.rigol_snapshot = None;
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 3);
        assert!(bench.sent().is_empty());
    }

    #[test]
    fn the_new_interface_keeps_its_minimum_in_points_at_any_zoom() {
        for zoom in [0.5, 1.0, 1.1, 1.3, 2.0, 3.0] {
            assert_eq!(min_window_size(UiMode::New, zoom), Vec2::new(1200.0, 740.0));
            // Classic: the same pixels as at zoom 1, fewer points when zoomed in.
            assert_eq!(
                min_window_size(UiMode::Classic, zoom) * zoom,
                Vec2::new(1200.0, 740.0)
            );
        }
    }

    /// The minimum sizes the frames since the last call sent to the window.
    fn min_sizes_sent(bench: &mut Bench) -> Vec<Vec2> {
        bench
            .viewport_commands()
            .into_iter()
            .filter_map(|command| match command {
                ViewportCommand::MinInnerSize(size) => Some(size),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_app_sends_the_minimum_when_zoom_or_interface_change() {
        // The window gets the minimum in egui points at the zoom of the frame
        // and turns it into pixels with that zoom: every zoom change needs
        // the command again, even when the points stay the same.
        let mut bench = bench();
        let start = vec![Vec2::new(1200.0, 740.0)];
        assert_eq!(min_sizes_sent(&mut bench), start);
        bench.frames(2);
        assert_eq!(min_sizes_sent(&mut bench), Vec::<Vec2>::new());
        for zoom in [1.1, 1.5, 2.0, 1.0] {
            bench.ctx().set_zoom_factor(zoom);
            bench.frames(2);
            assert_eq!(min_sizes_sent(&mut bench), start, "zoom {zoom}");
        }

        // Classic keeps the pixels of zoom 1.
        bench.ctx().set_zoom_factor(2.0);
        bench.frames(2);
        let _ = min_sizes_sent(&mut bench);
        bench.app.set_ui_mode(UiMode::Classic);
        bench.frames(2);
        assert_eq!(min_sizes_sent(&mut bench), vec![Vec2::new(600.0, 370.0)]);
        bench.ctx().set_zoom_factor(1.25);
        bench.frames(2);
        assert_eq!(min_sizes_sent(&mut bench), vec![Vec2::new(960.0, 592.0)]);
    }

    #[test]
    fn a_failed_read_of_the_focus_channel_keeps_the_focus() {
        let mut bench = bench(); // CH1 and CH2 on and shown, focus on CH1
        let set_enabled = |bench: &mut Bench, channel: usize, enabled: Field<bool>| {
            bench.app.rigol_snapshot.as_mut().unwrap().channels[channel - 1].enabled = enabled;
        };
        set_enabled(&mut bench, 1, Field::err("timeout"));
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 1);

        // The next good read says CH1 is on: the focus never left.
        set_enabled(&mut bench, 1, Field::ok(true));
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 1);

        // A missing channel entry is no report either.
        bench
            .app
            .rigol_snapshot
            .as_mut()
            .unwrap()
            .channels
            .retain(|c| c.channel != 1);
        bench.app.follow_rigol_focus();
        assert_eq!(bench.app.rigol_waveform_channel, 1);
    }

    #[test]
    fn choosing_a_view_puts_a_moved_classic_plot_back() {
        let mut bench = bench();
        bench.app.rigol_waveform_user_panned = true;
        bench.app.rigol_waveform_auto_fit = false;
        bench.app.set_rigol_screen_view(false);
        assert!(!bench.app.rigol_waveform_screen_view);
        assert!(!bench.app.rigol_waveform_user_panned && bench.app.rigol_waveform_auto_fit);
    }
}
