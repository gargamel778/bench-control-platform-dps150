//! What the oscilloscope page reads from its instrument: the scope's values as numbers, with the
//! steps and typed values it has not reported back and the read errors; the channels and
//! waveforms shown; the cursors; and the focus rule.

use std::time::Instant;

use super::{PendingStep, ScopeInstrument, SteppedSetting, WaveformCursorTarget, channel_index};
use crate::devices::rigol::model::{
    ChannelSnapshot, Field, MAX_SECONDS_PER_DIV, MAX_VOLTS_PER_DIV, MIN_SECONDS_PER_DIV,
    MIN_VOLTS_PER_DIV, RigolSnapshot, RigolWaveform, TriggerSource, step_scale_125,
    step_trigger_level,
};

impl ScopeInstrument {
    /// Live waveform fetches per second: the one of the settings, 4 for any rate the rate menu
    /// does not offer.
    pub(crate) fn waveform_rate_hz(&self) -> u8 {
        super::sanitize_waveform_rate_hz(self.settings.waveform_rate_hz)
    }

    pub(crate) fn is_channel_enabled(&self, channel: u8) -> bool {
        self.snapshot
            .as_ref()
            .map(|snapshot| self.snapshot_channel_enabled(snapshot, channel))
            .unwrap_or(false)
    }

    pub(super) fn snapshot_channel_enabled(&self, snapshot: &RigolSnapshot, channel: u8) -> bool {
        snapshot
            .channels
            .iter()
            .find(|entry| entry.channel == channel)
            .and_then(|entry| entry.enabled.value)
            .unwrap_or(false)
    }

    pub(crate) fn is_waveform_channel_visible(&self, channel: u8) -> bool {
        channel_index(channel)
            .map(|index| self.waveform_visible_channels[index])
            .unwrap_or(false)
    }

    pub(crate) fn visible_enabled_waveform_channels(&self) -> Vec<u8> {
        (1..=4)
            .filter(|channel| {
                self.is_waveform_channel_visible(*channel) && self.is_channel_enabled(*channel)
            })
            .collect()
    }

    pub(crate) fn cached_waveform(&self, channel: u8) -> Option<&RigolWaveform> {
        let index = channel_index(channel)?;
        self.waveforms[index].as_ref()
    }

    pub(crate) fn primary_waveform(&self) -> Option<&RigolWaveform> {
        self.cached_waveform(self.waveform_channel).or_else(|| {
            self.visible_enabled_waveform_channels()
                .into_iter()
                .find_map(|channel| self.cached_waveform(channel))
        })
    }

    pub(crate) fn visible_waveforms(&self) -> Vec<&RigolWaveform> {
        (1..=4)
            .filter(|channel| self.is_waveform_channel_visible(*channel))
            .filter_map(|channel| self.cached_waveform(channel))
            .collect()
    }

    /// Current value of a stepped setting, including a step that the scope
    /// does not report yet.
    pub(crate) fn stepped_value(&self, setting: SteppedSetting) -> Option<f64> {
        if let Some(pending) = self
            .pending_steps
            .iter()
            .find(|pending| pending.setting == setting)
        {
            return Some(pending.value);
        }
        let snapshot = self.snapshot.as_ref()?;
        match setting {
            SteppedSetting::ChannelScale(channel) => {
                snapshot
                    .channels
                    .iter()
                    .find(|snapshot| snapshot.channel == channel)?
                    .scale_volts
                    .value
            }
            SteppedSetting::ChannelOffset(channel) => {
                snapshot
                    .channels
                    .iter()
                    .find(|snapshot| snapshot.channel == channel)?
                    .offset_volts
                    .value
            }
            SteppedSetting::TimebaseScale => snapshot.timebase.scale_seconds.value,
            SteppedSetting::TimebaseOffset => snapshot.timebase.offset_seconds.value,
            SteppedSetting::TriggerLevel => snapshot.trigger.level_volts.value,
        }
    }

    pub(crate) fn channel_scale(&self, channel: u8) -> Option<f64> {
        self.stepped_value(SteppedSetting::ChannelScale(channel))
    }

    /// Channel the edge trigger watches, if it is an analog channel.
    pub(crate) fn trigger_channel(&self) -> Option<u8> {
        match self.snapshot.as_ref()?.trigger.source.value {
            Some(TriggerSource::Channel(channel)) => Some(channel),
            _ => None,
        }
    }

    fn channel_offset(&self, channel: u8) -> Option<f64> {
        self.snapshot
            .as_ref()?
            .channels
            .iter()
            .find(|snapshot| snapshot.channel == channel)?
            .offset_volts
            .value
    }

    /// Step the V/div of `channel` through the 1-2-5 sequence.
    pub(crate) fn step_channel_scale(&mut self, channel: u8, steps: i32) {
        let setting = SteppedSetting::ChannelScale(channel);
        let Some(current) = self.stepped_value(setting) else {
            return;
        };
        let probe = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.channels.iter().find(|c| c.channel == channel))
            .and_then(|snapshot| snapshot.probe_ratio.value)
            .filter(|ratio| *ratio > 0.0)
            .unwrap_or(1.0);
        let next = step_scale_125(
            current,
            steps,
            MIN_VOLTS_PER_DIV * probe,
            MAX_VOLTS_PER_DIV * probe,
        );
        self.set_stepped_value(setting, current, next);
    }

    /// Step the timebase (s/div) through the 1-2-5 sequence.
    pub(crate) fn step_timebase_scale(&mut self, steps: i32) {
        let setting = SteppedSetting::TimebaseScale;
        let Some(current) = self.stepped_value(setting) else {
            return;
        };
        let next = step_scale_125(current, steps, MIN_SECONDS_PER_DIV, MAX_SECONDS_PER_DIV);
        self.set_stepped_value(setting, current, next);
    }

    /// Step the trigger level in tenths of a division of the trigger channel.
    pub(crate) fn step_trigger_level(&mut self, steps: i32) {
        let setting = SteppedSetting::TriggerLevel;
        let Some(channel) = self.trigger_channel() else {
            return;
        };
        let (Some(current), Some(volts_per_div)) =
            (self.stepped_value(setting), self.channel_scale(channel))
        else {
            return;
        };
        let offset = self.channel_offset(channel).unwrap_or(0.0);
        let next = step_trigger_level(current, steps, volts_per_div, offset);
        self.set_stepped_value(setting, current, next);
    }

    /// Record a stepped value; it is sent once stepping pauses
    /// (see `STEP_SEND_DELAY`).
    fn set_stepped_value(&mut self, setting: SteppedSetting, current: f64, next: f64) {
        if !self.connection.is_connected()
            || (next - current).abs() <= current.abs().max(1e-12) * 1e-9
        {
            return;
        }
        let pending = PendingStep {
            setting,
            value: next,
            changed_at: Instant::now(),
            sent: false,
        };
        match self
            .pending_steps
            .iter_mut()
            .find(|pending| pending.setting == setting)
        {
            Some(existing) => *existing = pending,
            None => self.pending_steps.push(pending),
        }
    }

    /// Set a scope value the user typed. It is shown at once and sent after
    /// `STEP_SEND_DELAY`, exactly like a step; also when the scope did not
    /// report the current value. Ignored while the scope is not connected,
    /// if `value` is not finite, or if the setting already has that value.
    pub(crate) fn set_value(&mut self, setting: SteppedSetting, value: f64) {
        if !value.is_finite() {
            return;
        }
        // An unknown current value is NaN: no value counts as equal to it.
        let current = self.stepped_value(setting).unwrap_or(f64::NAN);
        self.set_stepped_value(setting, current, value);
    }

    /// A step or typed value of `setting` that the scope has not reported back.
    pub(crate) fn value_pending(&self, setting: SteppedSetting) -> bool {
        self.pending_steps
            .iter()
            .any(|pending| pending.setting == setting)
    }

    /// The error of the last read of `setting`, e.g. "channel disabled".
    pub(crate) fn value_error(&self, setting: SteppedSetting) -> Option<String> {
        let snapshot = self.snapshot.as_ref()?;
        let field: &Field<f64> = match setting {
            SteppedSetting::ChannelScale(channel) => &self.channel(channel)?.scale_volts,
            SteppedSetting::ChannelOffset(channel) => &self.channel(channel)?.offset_volts,
            SteppedSetting::TimebaseScale => &snapshot.timebase.scale_seconds,
            SteppedSetting::TimebaseOffset => &snapshot.timebase.offset_seconds,
            SteppedSetting::TriggerLevel => &snapshot.trigger.level_volts,
        };
        field.error.clone()
    }

    /// What the scope reports for `channel` (1 to 4).
    pub(crate) fn channel(&self, channel: u8) -> Option<&ChannelSnapshot> {
        self.snapshot
            .as_ref()?
            .channels
            .iter()
            .find(|snapshot| snapshot.channel == channel)
    }

    /// The focus rule of the page, so that the focus is a channel that is on:
    /// if the scope reports the focus channel off, the focus moves to the
    /// lowest channel that is on and shown, if any. A failed or missing read
    /// of the focus channel keeps it.
    /// Sets `waveform_channel` only; fetches nothing.
    pub(crate) fn follow_focus(&mut self) {
        let reported_off = self
            .channel(self.waveform_channel)
            .is_some_and(|channel| channel.enabled.value == Some(false));
        if !reported_off {
            return;
        }
        let on = std::array::from_fn(|index| self.is_channel_enabled(index as u8 + 1));
        self.waveform_channel =
            focus_after(self.waveform_channel, on, self.waveform_visible_channels);
    }

    /// The scope connection ended: a view the user dragged the plot of the
    /// new page to, and a drag in progress, are over, also while another tab
    /// is shown.
    pub(crate) fn forget_moved_view(&mut self) {
        self.ui.moved = None;
        self.ui.drag_from = None;
    }

    /// Choose the Screen view (`true`) or the Fit view.
    pub(crate) fn set_screen_view(&mut self, screen: bool) {
        self.screen_view = screen;
    }

    /// Arms `target`; arming the armed one again disarms it, `None` disarms.
    pub(crate) fn set_waveform_cursor_target(&mut self, target: Option<WaveformCursorTarget>) {
        self.waveform_cursor_target = match (self.waveform_cursor_target, target) {
            (Some(current), Some(next)) if current == next => None,
            (_, next) => next,
        };
    }

    pub(crate) fn reset_waveform_cursors(&mut self) {
        if let Some((time_cursors, voltage_cursors)) =
            default_waveform_cursor_values(self.primary_waveform())
        {
            self.waveform_time_cursors = time_cursors.map(Some);
            self.waveform_voltage_cursors = voltage_cursors.map(Some);
        } else {
            self.waveform_time_cursors = [None, None];
            self.waveform_voltage_cursors = [None, None];
        }
    }

    pub(crate) fn place_waveform_cursor(&mut self, target: WaveformCursorTarget, x: f64, y: f64) {
        match target {
            WaveformCursorTarget::TimeA => self.waveform_time_cursors[0] = Some(x),
            WaveformCursorTarget::TimeB => self.waveform_time_cursors[1] = Some(x),
            WaveformCursorTarget::VoltageA => self.waveform_voltage_cursors[0] = Some(y),
            WaveformCursorTarget::VoltageB => self.waveform_voltage_cursors[1] = Some(y),
        }
    }

    pub(super) fn sync_waveform_cursors(&mut self) {
        let Some((default_time, default_voltage)) =
            default_waveform_cursor_values(self.primary_waveform())
        else {
            return;
        };

        let Some((time_range, voltage_range)) = self
            .primary_waveform()
            .map(|waveform| (waveform.time_range(), waveform.voltage_range()))
        else {
            return;
        };

        if let Some((start, end)) = time_range {
            for (cursor, fallback) in self
                .waveform_time_cursors
                .iter_mut()
                .zip(default_time.into_iter())
            {
                // Preserve an existing cursor when it still fits inside the
                // latest waveform bounds, otherwise snap it back into range.
                if cursor
                    .map(|value| value < start || value > end)
                    .unwrap_or(true)
                {
                    *cursor = Some(fallback);
                }
            }
        }

        if let Some((min, max)) = voltage_range {
            for (cursor, fallback) in self
                .waveform_voltage_cursors
                .iter_mut()
                .zip(default_voltage.into_iter())
            {
                if cursor
                    .map(|value| value < min || value > max)
                    .unwrap_or(true)
                {
                    *cursor = Some(fallback);
                }
            }
        }
    }
}

/// The focus channel for what the scope reports: `on` and `shown` per channel 1 to 4.
fn focus_after(focus: u8, on: [bool; 4], shown: [bool; 4]) -> u8 {
    let focus_on = (1..=4).contains(&focus) && on[usize::from(focus - 1)];
    if focus_on {
        return focus;
    }
    (0..4)
        .find(|&index| on[index] && shown[index])
        .map_or(focus, |index| index as u8 + 1)
}

/// Picks default cursor positions well inside the current waveform bounds.
///
/// The defaults intentionally avoid the exact plot edges so the initial deltas
/// are immediately useful when the user enables cursor mode.
fn default_waveform_cursor_values(
    waveform: Option<&RigolWaveform>,
) -> Option<([f64; 2], [f64; 2])> {
    let waveform = waveform?;
    let (time_start, time_end) = waveform.time_range()?;
    let (voltage_min, voltage_max) = waveform.voltage_range()?;

    let time_span = time_end - time_start;
    let voltage_span = voltage_max - voltage_min;

    Some((
        [time_start + time_span * 0.30, time_start + time_span * 0.70],
        [
            voltage_min + voltage_span * 0.35,
            voltage_min + voltage_span * 0.65,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{default_waveform_cursor_values, focus_after};
    use crate::app::capture::DemoState;
    use crate::devices::rigol::model::{Field, RigolWaveform};
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::scope::instrument::SteppedSetting;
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
            assert!(!bench.scope_inst().value_pending(*setting));
            bench.scope_inst_mut().set_value(*setting, *value);
            assert_eq!(bench.scope_inst().stepped_value(*setting), Some(*value));
            assert!(bench.scope_inst().value_pending(*setting));
        }
        bench.frame();
        assert!(bench.sent().is_empty(), "sent before the pause");

        std::thread::sleep(Duration::from_millis(300)); // STEP_SEND_DELAY: 250 ms of real time
        bench.frame();
        let sent = bench.sent();
        for (_, _, command) in &values {
            assert!(sent.contains(command), "{command:?} is missing in {sent:?}");
        }
    }

    #[test]
    fn a_step_not_sent_before_a_disconnect_is_dropped() {
        use std::time::Instant;

        use crate::core::types::ConnectionState;
        use crate::devices::rigol::runtime::RigolEvent;

        for state in [
            ConnectionState::Disconnected,
            ConnectionState::Error("connection failed".to_string()),
        ] {
            let mut bench = bench();
            let setting = SteppedSetting::TimebaseScale;
            bench.scope_inst_mut().set_value(setting, 1e-3);
            // The pause after the step is over, but the scope went away before the frame.
            bench.scope_inst_mut().pending_steps[0].changed_at =
                Instant::now() - Duration::from_secs(1);
            let event = RigolEvent::ConnectionStateChanged(state.clone());
            bench.scope_events.send(event).unwrap();
            bench.frames(2);
            assert_eq!(bench.sent(), [], "{state:?}");
            assert!(bench.scope_inst().pending_steps.is_empty(), "{state:?}");
        }
    }

    #[test]
    fn a_sent_step_without_readback_is_forgotten_after_3_s() {
        use std::time::Instant;

        let mut bench = bench();
        let setting = SteppedSetting::TimebaseScale;
        // An instant `seconds` before now: the bench's clock does not drive `Instant`.
        let ago = |seconds: f64| Instant::now() - Duration::from_secs_f64(seconds);
        bench.scope_inst_mut().set_value(setting, 1e-3);
        assert_eq!(bench.scope_inst().pending_steps.len(), 1);
        // The pause after the step is over: it goes out once and is shown until the readback.
        bench.scope_inst_mut().pending_steps[0].changed_at = ago(0.25);
        bench.frame();
        assert_eq!(bench.sent(), [RigolCommand::SetTimebaseScale(1e-3)]);
        assert!(bench.scope_inst().value_pending(setting));
        // No readback 2 s after the send: still shown, nothing sent again.
        bench.scope_inst_mut().pending_steps[0].changed_at = ago(2.0);
        bench.frames(2);
        assert!(bench.scope_inst().value_pending(setting));
        assert_eq!(bench.scope_inst().stepped_value(setting), Some(1e-3));
        assert!(bench.sent().is_empty());
        // 3 s after the send the next frame drops it: the reported value is back.
        bench.scope_inst_mut().pending_steps[0].changed_at = ago(3.0);
        bench.frame();
        assert!(bench.scope_inst().pending_steps.is_empty());
        assert!(!bench.scope_inst().value_pending(setting));
        assert_eq!(bench.scope_inst().stepped_value(setting), Some(200e-6));
        assert!(bench.sent().is_empty());
    }

    #[test]
    fn a_typed_value_needs_a_connection_and_a_finite_number() {
        let mut bench = bench();
        let scope = bench.scope_inst_mut();
        scope.set_value(SteppedSetting::TriggerLevel, f64::NAN);
        scope.set_value(SteppedSetting::TriggerLevel, f64::INFINITY);
        assert!(!scope.value_pending(SteppedSetting::TriggerLevel));

        // A value the scope did not report can still be set.
        scope.snapshot.as_mut().unwrap().timebase.offset_seconds = Field::err("timeout");
        scope.set_value(SteppedSetting::TimebaseOffset, 1e-3);
        assert_eq!(
            scope.stepped_value(SteppedSetting::TimebaseOffset),
            Some(1e-3)
        );

        let mut offline = Bench::scope([1440.0, 900.0], &[DemoState::ScopeOff]);
        let offline = offline.scope_inst_mut();
        offline.set_value(SteppedSetting::TimebaseScale, 1e-3);
        assert!(!offline.value_pending(SteppedSetting::TimebaseScale));
    }

    #[test]
    fn a_failed_read_is_reported_for_its_setting() {
        let mut bench = bench();
        let scope = bench.scope_inst_mut();
        assert_eq!(scope.value_error(SteppedSetting::TimebaseScale), None);
        // CH3 is off: the status poll skips its values.
        assert_eq!(
            scope
                .value_error(SteppedSetting::ChannelScale(3))
                .as_deref(),
            Some("channel disabled")
        );
        scope.snapshot.as_mut().unwrap().trigger.level_volts = Field::err("timeout");
        assert_eq!(
            scope.value_error(SteppedSetting::TriggerLevel).as_deref(),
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
            let snapshot = bench.scope_inst_mut().snapshot.as_mut().unwrap();
            snapshot.channels[channel - 1].enabled = Field::ok(on);
        };
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 1);

        set_on(&mut bench, 1, false);
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 2);

        // CH2 goes off as well. CH3 is on but not shown in the plot: the focus stays.
        set_on(&mut bench, 2, false);
        set_on(&mut bench, 3, true);
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 2);

        // Once CH3 is shown, it takes the focus.
        bench.scope_inst_mut().waveform_visible_channels[2] = true;
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 3);

        // Without a snapshot there is nothing to follow.
        bench.scope_inst_mut().snapshot = None;
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 3);
        assert!(bench.sent().is_empty());
    }

    #[test]
    fn a_failed_read_of_the_focus_channel_keeps_the_focus() {
        let mut bench = bench(); // CH1 and CH2 on and shown, focus on CH1
        let set_enabled = |bench: &mut Bench, channel: usize, enabled: Field<bool>| {
            let snapshot = bench.scope_inst_mut().snapshot.as_mut().unwrap();
            snapshot.channels[channel - 1].enabled = enabled;
        };
        set_enabled(&mut bench, 1, Field::err("timeout"));
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 1);

        // The next good read says CH1 is on: the focus never left.
        set_enabled(&mut bench, 1, Field::ok(true));
        bench.scope_inst_mut().follow_focus();
        assert_eq!(bench.scope_inst().waveform_channel, 1);

        // A missing channel entry is no report either.
        let scope = bench.scope_inst_mut();
        scope
            .snapshot
            .as_mut()
            .unwrap()
            .channels
            .retain(|c| c.channel != 1);
        scope.follow_focus();
        assert_eq!(scope.waveform_channel, 1);
    }

    #[test]
    fn default_waveform_cursor_values_land_inside_ranges() {
        let waveform = RigolWaveform {
            channel: 1,
            points: vec![[-0.5, -2.0], [0.0, 0.0], [0.5, 4.0]],
            sample_count: 3,
            x_increment: 0.5,
            y_increment: 2.0,
            x_origin: -0.5,
            y_origin: -2.0,
            fetched_at: SystemTime::UNIX_EPOCH,
        };

        let Some((time_cursors, voltage_cursors)) = default_waveform_cursor_values(Some(&waveform))
        else {
            panic!("expected default cursor values");
        };

        assert!(time_cursors[0] > -0.5 && time_cursors[0] < 0.5);
        assert!(time_cursors[1] > time_cursors[0] && time_cursors[1] < 0.5);
        assert!(voltage_cursors[0] > -2.0 && voltage_cursors[0] < 4.0);
        assert!(voltage_cursors[1] > voltage_cursors[0] && voltage_cursors[1] < 4.0);
    }
}
