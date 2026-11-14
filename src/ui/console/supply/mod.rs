//! The supply pages of the new interface: the HM310T and the IPS3608.

pub mod header;
pub mod layout;
pub mod memory;
pub mod pending;
pub mod readouts;
pub mod setpoint;
pub mod side;
pub mod trend;
pub mod values;

use eframe::egui::{self, Context, Event, Frame, Key};

use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyAction, SupplyField, SupplyKind, supply_limits};
use crate::ui::console::controls::Edit;
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{Edges, region};
use pending::Pending;
use values::{FieldSpec, StepSize, field_spec};

/// Session state of one supply page. Not saved. Later tasks add fields.
#[derive(Debug, Default)]
pub struct SupplyUi {
    /// The value being typed, if any.
    pub edit: Option<Edit>,
    /// Values the supply has not confirmed, by `SupplyField::index`.
    pub pending: [Option<Pending>; 5],
    /// The field Enter and Esc act on: the one stepped or opened last.
    pub active: Option<SupplyField>,
    /// The pass in which the page was drawn last (`Context::cumulative_pass_nr`).
    pub shown_in: Option<u64>,
    /// The egui time of the last click on the output switch, also of one that sent nothing.
    pub output_clicked: Option<f64>,
    /// The egui time at which the page last sent `SetOutput(true)`.
    pub switched_on: Option<f64>,
    /// The memory tile (0 to 5) armed by a first click, and the egui time of that click.
    pub armed: Option<(usize, f64)>,
    /// What the trend shows: V + I or power. Kept by `leave` and `reset`.
    pub trend: trend::TrendMode,
    /// How far back the trend reaches. Kept by `leave` and `reset`.
    pub window: trend::TrendWindow,
}

impl SupplyUi {
    /// The page was not shown: drop what is not sent (text, `Edited` values, the active field) and
    /// disarm the memory tile. The times of the output switch stay: they are no pending input.
    pub fn leave(&mut self) {
        self.edit = None;
        self.armed = None;
        for pending in &mut self.pending {
            if matches!(pending, Some(Pending::Edited(_))) {
                *pending = None;
            }
        }
        self.active = None;
    }

    /// The page is drawn in the pass `pass`. If it was not drawn in the pass before, it was left:
    /// `leave`. The first show drops nothing: the demo states put pending values and an armed tile
    /// into the state before any frame ran.
    pub fn begin_show(&mut self, pass: u64) {
        let shown_before = self
            .shown_in
            .is_none_or(|last| last.checked_add(1) == Some(pass));
        if !shown_before {
            self.leave();
        }
        self.shown_in = Some(pass);
    }

    /// The connection ended: drop the text, every pending value, the active field, the times of
    /// the output switch and the armed tile. `shown_in` and the trend's mode and window stay.
    pub fn reset(&mut self) {
        self.armed = None;
        self.edit = None;
        self.pending = [None; 5];
        self.active = None;
        self.output_clicked = None;
        self.switched_on = None;
    }
}

/// The page of `kind`: fixed regions, each in its own child `Ui`. Later tasks fill them.
pub fn show(app: &mut HomeControlApp, ctx: &Context, kind: SupplyKind) {
    ui_of(app, kind).begin_show(ctx.cumulative_pass_nr());
    keys(app, ctx, kind);
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect());
            let bottom = Edges {
                bottom: true,
                ..Edges::default()
            };
            let top_and_bottom = Edges {
                top: true,
                bottom: true,
                ..Edges::default()
            };
            let left = Edges {
                left: true,
                ..Edges::default()
            };
            let none = Edges::default();
            region(ui, r.header, "supply.region.header", p.bg1, bottom, |ui| {
                header::show(app, ui, kind)
            });
            region(
                ui,
                r.readouts,
                "supply.region.readouts",
                p.bg1,
                none,
                |ui| readouts::show(app, ui, kind),
            );
            let memory = "supply.region.memory";
            region(ui, r.memory, memory, p.bg1, top_and_bottom, |ui| {
                memory::show(app, ui, kind)
            });
            region(ui, r.trend, "supply.region.trend", p.bg1, none, |ui| {
                trend::show(app, ui, kind)
            });
            region(ui, r.side, "supply.region.side", p.bg1, left, |ui| {
                side::show(app, ui, kind)
            });
        });
}

/// Enter and Esc of the page: apply and discard of the active field (table "The confirm step").
/// An open list, or the keyboard with anything but a text field of the page's steppers, ends the
/// active field (deviation 28). The keys do nothing while a list is open, in the frame of a Tab
/// press and the frame after it (deviation 30), while anything has the keyboard or a text field
/// of the page is open, and for repeats and presses with a modifier.
fn keys(app: &mut HomeControlApp, ctx: &Context, kind: SupplyKind) {
    let list_open = ctx.memory(|memory| memory.any_popup_open());
    let focused = ctx.memory(|memory| memory.focused()).is_some();
    let paused = app.console.keys_paused;
    let state = ui_of(app, kind);
    let typing = state.edit.is_some();
    if list_open || (focused && !typing) {
        state.active = None;
    }
    if list_open || paused || focused || typing {
        return;
    }
    let Some(field) = state.active else {
        return;
    };
    let (now, pressed) = ctx.input(|input| {
        let pressed: Vec<Key> = input
            .events
            .iter()
            .filter_map(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() => Some(*key),
                _ => None,
            })
            .collect();
        (input.time, pressed)
    });
    for key in pressed {
        match key {
            Key::Enter => apply_field(app, kind, field, now),
            Key::Escape => discard_field(app, kind, field),
            _ => {}
        }
    }
}

/// The spec of `field` with the limits the supply reports, or the driver's before the first snapshot.
pub(crate) fn spec_of(app: &HomeControlApp, kind: SupplyKind, field: SupplyField) -> FieldSpec {
    let limits = app
        .supply_data(kind)
        .map_or_else(|| supply_limits(kind, None), |data| data.limits);
    field_spec(kind, field, limits)
}

fn ui_of(app: &mut HomeControlApp, kind: SupplyKind) -> &mut SupplyUi {
    &mut app.console.supplies[kind.index()]
}

/// `value` as it may go out: finite, not below zero and at most half a resolution step above the
/// limit (then the limit); `None` if not (deviation 32). A zero is `+0.0`.
fn sendable(value: f64, spec: &FieldSpec) -> Option<f64> {
    if !value.is_finite() || value < 0.0 || (value - spec.max) / spec.resolution > 0.5 {
        return None;
    }
    let kept = value.min(spec.max);
    Some(if kept == 0.0 { 0.0 } else { kept })
}

/// Sends `value` as `field` if it passes `sendable`: then `Sent`, else nothing is pending.
fn send_checked(
    app: &mut HomeControlApp,
    kind: SupplyKind,
    field: SupplyField,
    value: f64,
    now: f64,
) {
    let spec = spec_of(app, kind, field);
    let state = sendable(value, &spec).map(|value| {
        app.supply_act(kind, SupplyAction::Set(field, value));
        Pending::Sent { value, at: now }
    });
    ui_of(app, kind).pending[field.index()] = state;
}

// The four operations on a field. Each does nothing unless the supply is live.

/// Steps the shown value of `field` (`pending::step`) and makes it the active field. Sends nothing.
pub(crate) fn step_field(
    app: &mut HomeControlApp,
    kind: SupplyKind,
    field: SupplyField,
    steps: i32,
    size: StepSize,
) {
    if !app.supply_live(kind) {
        return;
    }
    let Some(data) = app.supply_data(kind) else {
        return;
    };
    let spec = field_spec(kind, field, data.limits);
    let ui = ui_of(app, kind);
    let slot = &mut ui.pending[field.index()];
    *slot = pending::step(*slot, data.value(field), steps, size, &spec);
    ui.active = Some(field);
}

/// `Edited` becomes `Sent` and its command goes out. Nothing in any other state. A value that is
/// not finite, below zero or more than half a resolution step above `spec_of(..).max` is not sent:
/// the pending value is dropped (deviation 32).
pub(crate) fn apply_field(
    app: &mut HomeControlApp,
    kind: SupplyKind,
    field: SupplyField,
    now: f64,
) {
    if !app.supply_live(kind) {
        return;
    }
    if let Some(Pending::Edited(value)) = ui_of(app, kind).pending[field.index()] {
        send_checked(app, kind, field, value, now);
    }
}

/// A typed value: sent at once, state `Sent`. The caller has it from `values::typed`; a value that
/// fails the check of `apply_field` all the same is not sent and nothing becomes pending.
pub(crate) fn send_typed(
    app: &mut HomeControlApp,
    kind: SupplyKind,
    field: SupplyField,
    value: f64,
    now: f64,
) {
    if !app.supply_live(kind) {
        return;
    }
    send_checked(app, kind, field, value, now);
}

/// Drops an `Edited` value; a `Sent` one stays.
pub(crate) fn discard_field(app: &mut HomeControlApp, kind: SupplyKind, field: SupplyField) {
    if !app.supply_live(kind) {
        return;
    }
    let slot = &mut ui_of(app, kind).pending[field.index()];
    if matches!(slot, Some(Pending::Edited(_))) {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::pending::Pending;
    use super::values::StepSize;
    use super::*;
    use crate::app::capture::DemoState;
    use crate::app::supplies::{SupplyField, SupplyKind};
    use crate::core::logging::LogLevel;
    use crate::core::types::{AppTab, ConnectionState, UiMode};
    use crate::ui::console::testing::{Bench, Driver, supply_benches};
    use eframe::egui::{Pos2, Rect};

    /// The demo setpoint of `kind`, the text and the command after one step up of the voltage.
    pub(super) fn up(kind: SupplyKind) -> (f64, &'static str, &'static str) {
        match kind {
            SupplyKind::Hanmatek => (12.0, "12.10 V", "SetVoltage(12.1)"),
            SupplyKind::Fnirsi => (5.0, "5.10 V", "SetVoltage(5.1)"),
        }
    }

    pub(super) fn pending(bench: &Bench, kind: SupplyKind, field: SupplyField) -> Option<Pending> {
        bench.app.console.supplies[kind.index()].pending[field.index()]
    }

    /// The messages of the log entries at `LogLevel::Warn`.
    pub(super) fn warnings(bench: &Bench) -> Vec<String> {
        let entries = bench.app.logs.entries().iter();
        let warned = entries.filter(|entry| entry.level == LogLevel::Warn);
        warned.map(|entry| entry.message.clone()).collect()
    }

    #[test]
    fn a_step_sends_nothing_apply_sends_it_and_the_report_confirms_it() {
        for kind in SupplyKind::ALL {
            let (set, _, command) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_field(
                &mut bench.app,
                kind,
                SupplyField::Voltage,
                1,
                StepSize::Normal,
            );
            bench.frames(3);
            assert!(matches!(
                pending(&bench, kind, SupplyField::Voltage),
                Some(Pending::Edited(_))
            ));
            assert_eq!(
                bench.app.console.supplies[kind.index()].active,
                Some(SupplyField::Voltage)
            );
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());

            let now = bench.ctx().input(|input| input.time);
            apply_field(&mut bench.app, kind, SupplyField::Voltage, now);
            apply_field(&mut bench.app, kind, SupplyField::Voltage, now); // a second apply sends nothing
            assert_eq!(bench.sent_to(kind), [command]);
            assert!(matches!(
                pending(&bench, kind, SupplyField::Voltage),
                Some(Pending::Sent { .. })
            ));
            bench.frame();
            assert!(pending(&bench, kind, SupplyField::Voltage).is_some());

            bench.report(kind, SupplyField::Voltage, set + 0.1);
            bench.frame();
            assert_eq!(pending(&bench, kind, SupplyField::Voltage), None);
            assert_eq!(warnings(&bench), Vec::<String>::new());
        }
    }

    #[test]
    fn a_sent_value_the_supply_does_not_report_falls_back_after_3_s_with_one_warning() {
        for kind in SupplyKind::ALL {
            let (_, text, _) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_field(
                &mut bench.app,
                kind,
                SupplyField::Voltage,
                1,
                StepSize::Normal,
            );
            let now = bench.ctx().input(|input| input.time);
            apply_field(&mut bench.app, kind, SupplyField::Voltage, now);
            let _ = bench.sent_to(kind);
            bench.wait(2.9);
            assert!(pending(&bench, kind, SupplyField::Voltage).is_some());
            bench.wait(0.2);
            bench.frames(3);
            assert_eq!(pending(&bench, kind, SupplyField::Voltage), None);
            let expected = format!(
                "{} did not confirm the voltage setpoint {text} within 3 s",
                kind.name()
            );
            assert_eq!(warnings(&bench), [expected]);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
        }
    }

    #[test]
    fn losing_the_connection_drops_all_pending_values() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_field(
                &mut bench.app,
                kind,
                SupplyField::Voltage,
                1,
                StepSize::Normal,
            );
            step_field(&mut bench.app, kind, SupplyField::Ocp, 1, StepSize::Normal);
            let now = bench.ctx().input(|input| input.time);
            apply_field(&mut bench.app, kind, SupplyField::Ocp, now);
            let _ = bench.sent_to(kind);
            match kind {
                SupplyKind::Hanmatek => {
                    bench.app.hanmatek_connection = ConnectionState::Error("gone".into())
                }
                SupplyKind::Fnirsi => bench.app.fnirsi_connection = ConnectionState::Disconnected,
            }
            bench.frame();
            let ui = &bench.app.console.supplies[kind.index()];
            assert!(
                ui.pending.iter().all(Option::is_none) && ui.active.is_none() && ui.edit.is_none()
            );
            bench.wait(3.5);
            assert_eq!(warnings(&bench), Vec::<String>::new());
            // Nothing works on a supply that is not live.
            step_field(
                &mut bench.app,
                kind,
                SupplyField::Voltage,
                1,
                StepSize::Normal,
            );
            send_typed(&mut bench.app, kind, SupplyField::Voltage, 3.3, 0.0);
            assert!(
                bench.app.console.supplies[kind.index()]
                    .pending
                    .iter()
                    .all(Option::is_none)
            );
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
        }
    }

    #[test]
    fn typed_values_go_out_at_once_and_supplies_do_not_share_pending_values() {
        let (hm, ips) = (SupplyKind::Hanmatek, SupplyKind::Fnirsi);
        let mut bench = Bench::supply(hm, [1440.0, 900.0], &[]);
        send_typed(&mut bench.app, hm, SupplyField::Current, 1.5, 0.0);
        assert_eq!(bench.sent_to(hm), ["SetCurrent(1.5)"]);
        assert!(matches!(
            pending(&bench, hm, SupplyField::Current),
            Some(Pending::Sent { .. })
        ));
        step_field(
            &mut bench.app,
            hm,
            SupplyField::Voltage,
            1,
            StepSize::Normal,
        );
        discard_field(&mut bench.app, hm, SupplyField::Voltage);
        discard_field(&mut bench.app, hm, SupplyField::Current); // a sent value cannot be discarded
        assert_eq!(pending(&bench, hm, SupplyField::Voltage), None);
        assert!(pending(&bench, hm, SupplyField::Current).is_some());
        assert!(
            bench.app.console.supplies[ips.index()]
                .pending
                .iter()
                .all(Option::is_none)
        );
        assert_eq!(bench.sent_to(ips), Vec::<String>::new());

        let mut left = SupplyUi::default();
        left.pending = [
            Some(Pending::Edited(1.0)),
            Some(Pending::Sent {
                value: 2.0,
                at: 0.0,
            }),
            None,
            None,
            None,
        ];
        left.active = Some(SupplyField::Voltage);
        left.leave();
        assert_eq!(left.pending[0], None);
        assert!(left.pending[1].is_some() && left.active.is_none());
        left.reset();
        assert!(left.pending.iter().all(Option::is_none));
    }

    #[test]
    fn a_value_outside_the_limits_is_not_sent() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            let max = spec_of(&bench.app, kind, SupplyField::Voltage).max; // 30 V; 36 V
            for bad in [max + 0.01, 99.0, -0.01, f64::NAN, f64::INFINITY] {
                send_typed(&mut bench.app, kind, SupplyField::Voltage, bad, 0.0);
                assert_eq!(pending(&bench, kind, SupplyField::Voltage), None, "{bad}");
                // A pending value that did not come from a step (a fault elsewhere) does not go out either.
                bench.app.console.supplies[kind.index()].pending[0] = Some(Pending::Edited(bad));
                apply_field(&mut bench.app, kind, SupplyField::Voltage, 0.0);
                assert_eq!(pending(&bench, kind, SupplyField::Voltage), None, "{bad}");
            }
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
            // The limit itself goes out.
            send_typed(&mut bench.app, kind, SupplyField::Voltage, max, 0.0);
            assert_eq!(bench.sent_to(kind).len(), 1);
        }
        // The IPS3608's limit is what it reports: the demo reports 8 A, the driver would take 8.2 A.
        let ips = SupplyKind::Fnirsi;
        let mut bench = Bench::supply(ips, [1440.0, 900.0], &[]);
        send_typed(&mut bench.app, ips, SupplyField::Current, 8.1, 0.0);
        assert_eq!(bench.sent_to(ips), Vec::<String>::new());
    }

    const REGIONS: [&str; 5] = [
        "supply.region.header",
        "supply.region.readouts",
        "supply.region.memory",
        "supply.region.trend",
        "supply.region.side",
    ];

    fn near(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    }

    #[test]
    fn the_page_draws_its_regions_where_the_layout_puts_them() {
        for (label, _, bench) in supply_benches(&[]) {
            let screen = bench.ctx().screen_rect();
            let page = Rect::from_min_max(
                Pos2::new(0.0, 52.0),
                Pos2::new(screen.width(), screen.height() - 24.0),
            );
            let r = layout::regions(page);
            let expected = [r.header, r.readouts, r.memory, r.trend, r.side];
            for (name, expected) in REGIONS.into_iter().zip(expected) {
                let drawn = bench.rect(name);
                assert!(
                    near(drawn, expected),
                    "{label}: {name} at {drawn:?}, expected {expected:?}"
                );
            }
        }
    }

    #[test]
    fn both_supply_tabs_show_the_console_and_the_other_pages_do_not() {
        let mut bench = Bench::supply(SupplyKind::Hanmatek, [1440.0, 900.0], &[]);
        for (tab, shown) in [
            (AppTab::Hanmatek, true),
            (AppTab::Fnirsi, true),
            (AppTab::Rigol, false),
            (AppTab::Fnb58, false),
            (AppTab::Logs, false),
        ] {
            bench.app.settings.selected_tab = tab;
            bench.frame();
            assert_eq!(bench.shown("supply.region.header"), shown, "{tab:?}");
            assert_eq!(
                bench.shown("scope.region.plot"),
                tab == AppTab::Rigol,
                "{tab:?}"
            );
        }
    }

    #[test]
    fn the_first_show_drops_nothing_and_a_missed_frame_drops_what_is_not_sent() {
        let mut ui = SupplyUi::default();
        ui.pending[0] = Some(Pending::Edited(1.0));
        ui.pending[3] = Some(Pending::Sent {
            value: 2.0,
            at: 0.0,
        });
        ui.active = Some(SupplyField::Voltage);
        ui.begin_show(7); // the first show: a state the demo put there stays
        assert!(ui.pending[0].is_some() && ui.active.is_some() && ui.shown_in == Some(7));
        ui.begin_show(8); // drawn in the frame before
        assert!(ui.pending[0].is_some() && ui.active.is_some());
        ui.begin_show(10); // frame 9 showed something else
        assert!(ui.pending[0].is_none() && ui.active.is_none() && ui.pending[3].is_some());
        assert_eq!(ui.shown_in, Some(10));
    }

    /// Steps the voltage and the OCP, applies the OCP and drops what was sent.
    fn step_both_and_send_ocp(bench: &mut Bench, kind: SupplyKind) {
        step_field(
            &mut bench.app,
            kind,
            SupplyField::Voltage,
            1,
            StepSize::Normal,
        );
        step_field(&mut bench.app, kind, SupplyField::Ocp, 1, StepSize::Normal);
        let now = bench.ctx().input(|input| input.time);
        apply_field(&mut bench.app, kind, SupplyField::Ocp, now);
        let _ = bench.sent_to(kind);
    }

    /// The voltage is dropped, no field is active, the OCP is still `Sent` and times out once.
    fn assert_left(bench: &mut Bench, kind: SupplyKind, what: &str) {
        assert_eq!(pending(bench, kind, SupplyField::Voltage), None, "{what}");
        assert_eq!(
            bench.app.console.supplies[kind.index()].active,
            None,
            "{what}"
        );
        assert!(
            matches!(
                pending(bench, kind, SupplyField::Ocp),
                Some(Pending::Sent { .. })
            ),
            "{what}"
        );
        bench.wait(3.5);
        assert_eq!(warnings(bench).len(), 1, "{what}: {:?}", warnings(bench));
    }

    #[test]
    fn the_page_notices_that_it_was_not_shown() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_both_and_send_ocp(&mut bench, kind);
            bench.app.settings.selected_tab = AppTab::Logs;
            bench.frame();
            bench.app.settings.selected_tab = kind.tab();
            bench.frame();
            assert_left(&mut bench, kind, &format!("{} after Logs", kind.name()));

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            step_both_and_send_ocp(&mut bench, kind);
            bench.app.set_ui_mode(UiMode::Classic);
            bench.frame();
            bench.app.set_ui_mode(UiMode::New);
            bench.frame();
            assert_left(&mut bench, kind, &format!("{} after Classic", kind.name()));
        }
    }

    #[test]
    fn a_window_far_below_the_minimum_panics_nowhere() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [308.0, 200.0], &[DemoState::SupplyWide]);
            bench.frames(3);
        }
    }
}
