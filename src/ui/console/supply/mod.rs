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

use std::sync::Arc;

use eframe::egui::{self, Context, Event, Frame, Galley, Key, Rect, Ui, pos2};

use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyAction, SupplyField, SupplyKind, supply_limits};
use crate::core::types::ConnectionState;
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
            // The size step `regions` used for the readouts' height, for their digits too.
            let size = layout::size(ui.max_rect().width());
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
                |ui| readouts::show(app, ui, kind, size),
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
/// of the page is open, in a frame in which a pointer button is pressed (deviation 38: this runs
/// before the rows see the press, which may end the active field), and for repeats and presses
/// with a modifier.
fn keys(app: &mut HomeControlApp, ctx: &Context, kind: SupplyKind) {
    let list_open = ctx.memory(|memory| memory.any_popup_open());
    let focused = ctx.memory(|memory| memory.focused()).is_some();
    let pointer_pressed = ctx.input(|input| input.pointer.any_pressed());
    let paused = app.console.keys_paused;
    let state = ui_of(app, kind);
    let typing = state.edit.is_some();
    if list_open || (focused && !typing) {
        state.active = None;
    }
    if list_open || paused || focused || typing || pointer_pressed {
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

/// Hover text of every control that is off because the supply is not live.
pub const NOT_CONNECTED: &str = "Not connected";

/// `galley` vertically centred in `rect`, from its left edge.
pub(crate) fn paint_from(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, palette().text);
}

/// A click on Connect / Disconnect, in the header or in the Connection section ("What each
/// control does"): `Disconnect` while connected, nothing while connecting, else `Connect`.
pub(crate) fn connect_or_disconnect(app: &mut HomeControlApp, kind: SupplyKind) {
    let action = match app.supply_connection(kind) {
        ConnectionState::Connecting => return,
        ConnectionState::Connected => SupplyAction::Disconnect,
        ConnectionState::Disconnected | ConnectionState::Error(_) => SupplyAction::Connect,
    };
    app.supply_act(kind, action);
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

/// Sends `value` as `field` if it passes `sendable`: then `Sent`. If not, nothing is sent and an
/// `Edited` value of the field is dropped; a `Sent` one keeps its 3 s check.
fn send_checked(
    app: &mut HomeControlApp,
    kind: SupplyKind,
    field: SupplyField,
    value: f64,
    now: f64,
) {
    let spec = spec_of(app, kind, field);
    let slot = match sendable(value, &spec) {
        Some(value) => {
            app.supply_act(kind, SupplyAction::Set(field, value));
            Some(Pending::Sent { value, at: now })
        }
        None => match ui_of(app, kind).pending[field.index()] {
            sent @ Some(Pending::Sent { .. }) => sent,
            _ => None,
        },
    };
    ui_of(app, kind).pending[field.index()] = slot;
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
/// fails the check of `apply_field` all the same is not sent; an `Edited` value of the field is
/// dropped, a `Sent` one stays.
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
    use crate::devices::fnirsi::runtime::FnirsiEvent;
    use crate::devices::hanmatek::runtime::HanmatekEvent;
    use crate::ui::console::controls;
    use crate::ui::console::testing::{Bench, Driver, SIZES, supply_benches};
    use eframe::egui::{Id, Modifiers, Pos2, Rect, TextEdit};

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

    #[test]
    fn a_value_just_above_the_limit_goes_out_as_exactly_the_limit() {
        for kind in SupplyKind::ALL {
            for field in SupplyField::ALL {
                let command = match field {
                    SupplyField::Voltage => "SetVoltage",
                    SupplyField::Current => "SetCurrent",
                    SupplyField::Ovp => "SetOvp",
                    SupplyField::Ocp => "SetOcp",
                    SupplyField::Opp => "SetOpp",
                };
                let what = format!("{kind:?} {field:?}");
                let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
                let spec = spec_of(&bench.app, kind, field);
                // HM310T 30 V, 10 A, 300 W; the demo IPS3608 36 V, 8 A, 295.2 W.
                let expected = format!("{command}({:?})", spec.max as f32);
                let above = spec.max + 0.4 * spec.resolution;

                send_typed(&mut bench.app, kind, field, above, 0.0);
                assert_eq!(bench.sent_to(kind), [expected.clone()], "{what} typed");
                assert_eq!(
                    pending(&bench, kind, field).map(Pending::value),
                    Some(spec.max),
                    "{what} typed"
                );

                let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
                bench.app.console.supplies[kind.index()].pending[field.index()] =
                    Some(Pending::Edited(above));
                apply_field(&mut bench.app, kind, field, 0.0);
                assert_eq!(bench.sent_to(kind), [expected], "{what} applied");
            }
        }
    }

    #[test]
    fn a_refused_value_leaves_a_sent_value_of_its_field() {
        for kind in SupplyKind::ALL {
            let (_, text, command) = up(kind);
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
            assert_eq!(bench.sent_to(kind), [command]);
            let sent = pending(&bench, kind, SupplyField::Voltage);
            assert!(matches!(sent, Some(Pending::Sent { at, .. }) if at == now));

            let max = spec_of(&bench.app, kind, SupplyField::Voltage).max;
            bench.frame();
            let later = bench.ctx().input(|input| input.time);
            for bad in [max + 1.0, -0.01, f64::NAN] {
                send_typed(&mut bench.app, kind, SupplyField::Voltage, bad, later);
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{bad}");
                assert_eq!(pending(&bench, kind, SupplyField::Voltage), sent, "{bad}");
            }

            bench.wait(3.1);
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

    /// The five regions as `layout::regions` puts them on the page the tab bar and the status
    /// bar leave, in the order of `REGIONS`.
    fn expected_regions(bench: &Bench) -> [Rect; 5] {
        let screen = bench.ctx().screen_rect();
        let page = Rect::from_min_max(
            Pos2::new(0.0, 52.0),
            Pos2::new(screen.width(), screen.height() - 24.0),
        );
        let r = layout::regions(page);
        [r.header, r.readouts, r.memory, r.trend, r.side]
    }

    #[test]
    fn the_page_draws_its_regions_where_the_layout_puts_them() {
        for (label, _, bench) in supply_benches(&[]) {
            let expected = expected_regions(&bench);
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

    // The whole page.

    const DT: f64 = 1.0 / 60.0;

    const STEPPERS: [&str; 5] = [
        "supply.set.voltage",
        "supply.set.current",
        "supply.set.ovp",
        "supply.set.ocp",
        "supply.set.opp",
    ];

    fn other(kind: SupplyKind) -> SupplyKind {
        match kind {
            SupplyKind::Hanmatek => SupplyKind::Fnirsi,
            SupplyKind::Fnirsi => SupplyKind::Hanmatek,
        }
    }

    /// The named controls of the page by region, as the fit tests of Tasks 6 to 11 name them: the
    /// apply and discard buttons of every `Edited` field, the store buttons of the tiles, the chips
    /// the header model has and the buzzer where the HM310T exposes it.
    fn page_controls(bench: &Bench, kind: SupplyKind) -> Vec<(&'static str, Vec<String>)> {
        let edited =
            |field: SupplyField| matches!(pending(bench, kind, field), Some(Pending::Edited(_)));
        let with_buttons = |names: &mut Vec<String>, field: SupplyField, name: &str| {
            names.push(name.to_string());
            if edited(field) {
                names.push(format!("{name}.apply"));
                names.push(format!("{name}.discard"));
            }
        };
        let strings = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };

        let mut header_names = strings(&["supply.refresh", "supply.connect", "supply.header.box"]);
        let model = header::model(&bench.app, kind);
        if model.mode.is_some() {
            header_names.push("supply.header.mode".to_string());
        }
        if model.protection.is_some() {
            header_names.push("supply.header.protection".to_string());
        }

        let mut readout_names = strings(&[
            "supply.readout.voltage",
            "supply.readout.current",
            "supply.readout.power",
            "supply.bar.voltage",
            "supply.bar.current",
            "supply.bar.power",
            "supply.output",
        ]);
        with_buttons(
            &mut readout_names,
            SupplyField::Voltage,
            "supply.set.voltage",
        );
        with_buttons(
            &mut readout_names,
            SupplyField::Current,
            "supply.set.current",
        );

        let mut memory_names = Vec::new();
        for n in 1..=6 {
            memory_names.push(format!("supply.memory.{n}"));
            memory_names.push(format!("supply.memory.{n}.store"));
        }

        let trend_names = strings(&[
            "supply.trend.mode",
            "supply.trend.window",
            "supply.trend.plot",
        ]);

        let mut side_names = Vec::new();
        with_buttons(&mut side_names, SupplyField::Ovp, "supply.set.ovp");
        with_buttons(&mut side_names, SupplyField::Ocp, "supply.set.ocp");
        with_buttons(&mut side_names, SupplyField::Opp, "supply.set.opp");
        side_names.extend(strings(&[
            "supply.port",
            "supply.path",
            "supply.timeout",
            "supply.scan",
            "supply.side.connect",
        ]));
        if kind == SupplyKind::Hanmatek {
            side_names.extend(strings(&["supply.baud", "supply.slave"]));
            if side::buzzer(&bench.app).is_some() {
                side_names.push("supply.buzzer".to_string());
            }
        }

        let names = [
            header_names,
            readout_names,
            memory_names,
            trend_names,
            side_names,
        ];
        REGIONS.into_iter().zip(names).collect()
    }

    /// Every named control of the page, region by region.
    fn all_controls(bench: &Bench, kind: SupplyKind) -> Vec<String> {
        let controls = page_controls(bench, kind).into_iter();
        controls.flat_map(|(_, names)| names).collect()
    }

    /// The regions are where the layout puts them, every named control lies inside its own region
    /// and reaches into no other, no two controls of a region overlap (a store button lies inside
    /// its tile), no text is cut and every hover text found its control.
    fn assert_page_fits(bench: &mut Bench, kind: SupplyKind, what: &str) {
        let regions: Vec<(&str, Rect)> = REGIONS.into_iter().zip(expected_regions(bench)).collect();
        for (name, expected) in &regions {
            let drawn = bench.rect(name);
            assert!(
                near(drawn, *expected),
                "{what}: {name} at {drawn:?}, expected {expected:?}"
            );
        }
        for (region, names) in page_controls(bench, kind) {
            let own = bench.rect(region);
            let mut rects = Vec::new();
            for name in &names {
                assert!(bench.shown(name), "{what}: {name} was not drawn");
                let rect = bench.rect(name);
                assert!(
                    own.contains_rect(rect),
                    "{what}: {name} at {rect:?} leaves {region} at {own:?}"
                );
                for (other, other_rect) in &regions {
                    if *other == region {
                        continue;
                    }
                    let overlap = rect.intersect(*other_rect);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "{what}: {name} at {rect:?} reaches into {other} at {other_rect:?}"
                    );
                }
                rects.push((name.as_str(), rect));
            }
            for (index, (name, rect)) in rects.iter().enumerate() {
                for (other, other_rect) in &rects[index + 1..] {
                    if *other == format!("{name}.store") {
                        assert!(
                            rect.contains_rect(*other_rect),
                            "{what}: {other} leaves {name}"
                        );
                        continue;
                    }
                    let overlap = rect.intersect(*other_rect);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "{what}: {name} at {rect:?} overlaps {other} at {other_rect:?}"
                    );
                }
            }
        }
        // The names that only carry a hover text lie inside the side column where they are drawn.
        let side = bench.rect("supply.region.side");
        for name in HOVER_ONLY_SIDE {
            if bench.shown(name) {
                let rect = bench.rect(name);
                assert!(
                    side.contains_rect(rect),
                    "{what}: {name} at {rect:?} leaves the side column at {side:?}"
                );
            }
        }
        controls::take_untipped();
        assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}: cut texts");
        assert_eq!(
            controls::take_untipped(),
            Vec::<String>::new(),
            "{what}: hover texts without their control"
        );
    }

    /// Names in the side column that only carry a hover text; each is drawn in some states only.
    const HOVER_ONLY_SIDE: [&str; 4] = [
        "supply.side.protection",
        "supply.side.connection",
        "supply.side.opp",
        "supply.side.model",
    ];

    /// With `SupplyPending` every field but the OCP shows its apply and discard buttons, each in
    /// the row of its stepper and right of it.
    fn assert_buttons_beside_their_steppers(bench: &Bench, kind: SupplyKind, what: &str) {
        let names = all_controls(bench, kind);
        for stepper in [
            "supply.set.voltage",
            "supply.set.current",
            "supply.set.ovp",
            "supply.set.opp",
        ] {
            let row = bench.rect(stepper);
            let mut left = row.right();
            for suffix in [".apply", ".discard"] {
                let name = format!("{stepper}{suffix}");
                assert!(names.contains(&name), "{what}: {name} is not named");
                let rect = bench.rect(&name);
                assert!(
                    rect.left() >= left,
                    "{what}: {name} at {rect:?} is not right of {left}"
                );
                assert!(
                    (rect.center().y - row.center().y).abs() < 0.5,
                    "{what}: {name} at {rect:?} is not in the row of {stepper} at {row:?}"
                );
                left = rect.right();
            }
        }
        assert!(
            !names.iter().any(|name| name.starts_with("supply.set.ocp.")),
            "{what}: the sent OCP shows buttons"
        );
    }

    #[test]
    fn the_whole_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 8] = [
            &[],
            &[SupplyWide],
            &[SupplyTrip],
            &[SupplyOff],
            &[SupplyPending],
            &[SupplyArmed],
            &[SupplyPower],
            &[SupplyWide, SupplyPending, SupplyArmed, SupplyPower],
        ];
        for states in state_sets {
            for (label, kind, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_page_fits(&mut bench, kind, &what);
                if states.contains(&SupplyPending) {
                    assert_buttons_beside_their_steppers(&bench, kind, &what);
                }
            }
        }
        for kind in SupplyKind::ALL {
            for size in SIZES {
                let mut bench = Bench::supply_mixed(kind, size);
                let what = format!("{} mixed at {}x{}", kind.name(), size[0], size[1]);
                assert_page_fits(&mut bench, kind, &what);
            }
        }
    }

    fn key_event(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// One press of Tab, its release and two frames: 4 frames of bench time.
    fn tab(bench: &mut Bench) {
        bench.step(vec![key_event(Key::Tab, true)], DT);
        bench.step(vec![key_event(Key::Tab, false)], DT);
        bench.frames(2);
    }

    fn focused(bench: &Bench) -> Option<Id> {
        bench.ctx().memory(|memory| memory.focused())
    }

    /// The number of distinct Tab stops of the page of `kind`.
    fn stops(kind: SupplyKind) -> usize {
        match kind {
            SupplyKind::Hanmatek => 4, // Path, Baud, Slave, Timeout
            SupplyKind::Fnirsi => 2,   // Path, Timeout
        }
    }

    #[test]
    fn tab_reaches_only_the_text_and_number_fields_of_the_page() {
        for kind in SupplyKind::ALL {
            for size in [[1440.0, 900.0], [1200.0, 740.0]] {
                for states in [&[][..], &[DemoState::SupplyPending][..]] {
                    let what = format!("{} at {}x{} {states:?}", kind.name(), size[0], size[1]);
                    let mut bench = Bench::supply(kind, size, states);
                    let tab_before = bench.app.settings.selected_tab;
                    let mode_before = bench.app.settings.ui_mode;
                    let start = bench.ctx().input(|input| input.time);
                    let mut seen: Vec<Id> = Vec::new();
                    for press in 0..24 {
                        tab(&mut bench);
                        let Some(id) = focused(&bench) else {
                            continue;
                        };
                        assert!(
                            TextEdit::load_state(bench.ctx(), id).is_some(),
                            "{what}, press {press}: the focus is on {id:?}, no text input"
                        );
                        let name = controls::name_of(id);
                        assert!(
                            name.is_none() || name.as_deref() == Some("supply.path"),
                            "{what}, press {press}: the focus is on {name:?}"
                        );
                        if !seen.contains(&id) {
                            seen.push(id);
                        }
                    }
                    let elapsed = bench.ctx().input(|input| input.time) - start;
                    assert!(elapsed < 2.0, "{what}: {elapsed} s of bench time");
                    assert_eq!(seen.len(), stops(kind), "{what}: stops {seen:?}");
                    assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
                    assert_eq!(bench.sent_to(other(kind)), Vec::<String>::new(), "{what}");
                    assert_eq!(bench.app.settings.selected_tab, tab_before, "{what}");
                    assert_eq!(bench.app.settings.ui_mode, mode_before, "{what}");
                }
            }
        }
    }

    #[test]
    fn space_and_enter_at_every_stop_send_nothing() {
        for kind in SupplyKind::ALL {
            for stop in 1..=stops(kind) {
                let what = format!("{} at stop {stop}", kind.name());
                let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyPending]);
                let logged = bench.app.logs.entries().len();
                for _ in 0..stop {
                    tab(&mut bench);
                }
                bench.frames(2);
                assert!(focused(&bench).is_some(), "{what}: nothing has the focus");
                bench.key(Key::Space);
                bench.frames(2);
                bench.key(Key::Enter);
                bench.frames(2);
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
                assert_eq!(bench.sent_to(other(kind)), Vec::<String>::new(), "{what}");
                assert!(
                    matches!(
                        pending(&bench, kind, SupplyField::Voltage),
                        Some(Pending::Edited(_))
                    ),
                    "{what}"
                );
                assert_eq!(bench.app.logs.entries().len(), logged, "{what}");
            }
        }
    }

    /// Where a test clicks: the centre of a named control, or a part of a stepper.
    #[derive(Debug, Clone)]
    enum Target {
        Centre(String),
        Part(String, &'static str),
    }

    impl Target {
        fn name(&self) -> &str {
            match self {
                Target::Centre(name) | Target::Part(name, _) => name,
            }
        }

        fn click(&self, bench: &mut Bench) {
            match self {
                Target::Centre(name) => bench.click(name),
                Target::Part(name, part) => bench.click_part(name, part),
            }
        }
    }

    /// The centre of every named control and the three parts of every stepper.
    fn targets(bench: &Bench, kind: SupplyKind) -> Vec<Target> {
        let mut targets = Vec::new();
        for name in all_controls(bench, kind) {
            if STEPPERS.contains(&name.as_str()) {
                for part in ["minus", "plus"] {
                    targets.push(Target::Part(name.clone(), part));
                }
            }
            targets.push(Target::Centre(name));
        }
        targets
    }

    /// The controls that work while the supply is not live (disconnected, failed, connecting, or
    /// connected and not reported yet): the Connection section, Connect / Disconnect in the header
    /// and the trend's mode and window. Refresh works once the supply is connected.
    const WORK_DISCONNECTED: [&str; 10] = [
        "supply.port",
        "supply.path",
        "supply.baud",
        "supply.slave",
        "supply.timeout",
        "supply.scan",
        "supply.connect",
        "supply.side.connect",
        "supply.trend.mode",
        "supply.trend.window",
    ];

    #[test]
    fn before_the_supply_reports_only_the_connection_controls_and_the_trend_work() {
        let size = [1440.0, 900.0];
        for kind in SupplyKind::ALL {
            let open: [(&str, fn(SupplyKind, [f32; 2]) -> Bench); 4] = [
                ("SupplyOff", |kind, size| {
                    Bench::supply(kind, size, &[DemoState::SupplyOff])
                }),
                ("mixed", Bench::supply_mixed),
                ("connecting", |kind, size| {
                    announced(kind, size, ConnectionState::Connecting)
                }),
                ("connected, not reported", |kind, size| {
                    announced(kind, size, ConnectionState::Connected)
                }),
            ];
            for (variant, open) in open {
                let bench = open(kind, size);
                assert!(!bench.app.supply_live(kind), "{variant}");
                // Refresh works once the supply is connected, before it reported.
                let works = |name: &str| {
                    WORK_DISCONNECTED.contains(&name)
                        || (variant == "connected, not reported" && name == "supply.refresh")
                };
                let all = targets(&bench, kind);
                let targets = all.into_iter().filter(|target| !works(target.name()));
                for target in targets {
                    let what = format!("{} {variant}: {target:?}", kind.name());
                    let mut bench = open(kind, size);
                    target.click(&mut bench);
                    bench.frames(2);
                    assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
                    assert_eq!(bench.sent_to(other(kind)), Vec::<String>::new(), "{what}");
                    let ui = &bench.app.console.supplies[kind.index()];
                    assert!(
                        ui.pending.iter().all(Option::is_none),
                        "{what}: {:?}",
                        ui.pending
                    );
                    assert_eq!(ui.armed, None, "{what}");
                }
            }
            // Connected, not reported yet: Refresh and Disconnect send.
            for (name, sent) in [
                ("supply.refresh", "RefreshNow"),
                ("supply.connect", "Disconnect"),
                ("supply.side.connect", "Disconnect"),
            ] {
                let mut bench = announced(kind, size, ConnectionState::Connected);
                bench.click(name);
                assert_eq!(bench.sent_to(kind), [sent], "{} {name}", kind.name());
            }
            // Scan ports works while connecting and while connected, not reported yet.
            for state in [ConnectionState::Connecting, ConnectionState::Connected] {
                let mut bench = announced(kind, size, state.clone());
                bench.click("supply.scan");
                assert_eq!(
                    bench.sent_to(kind),
                    ["RefreshPorts"],
                    "{} {state:?}",
                    kind.name()
                );
            }
            // Connecting: Connect is off in the header and in the column.
            for name in ["supply.connect", "supply.side.connect"] {
                let mut bench = announced(kind, size, ConnectionState::Connecting);
                bench.click(name);
                assert_eq!(
                    bench.sent_to(kind),
                    Vec::<String>::new(),
                    "{} {name}",
                    kind.name()
                );
            }
        }
    }

    /// The demo page of `kind` after its worker announced `state` and no snapshot followed; what
    /// was sent before is dropped.
    fn announced(kind: SupplyKind, size: [f32; 2], state: ConnectionState) -> Bench {
        let mut bench = Bench::supply(kind, size, &[]);
        match kind {
            SupplyKind::Hanmatek => bench
                .hanmatek_events
                .send(HanmatekEvent::ConnectionStateChanged(state))
                .unwrap(),
            SupplyKind::Fnirsi => bench
                .fnirsi_events
                .send(FnirsiEvent::ConnectionStateChanged(state))
                .unwrap(),
        }
        bench.frames(2);
        let _ = bench.sent_to(kind);
        bench
    }

    /// What a click on `name` sends to the supply with the demo data (output on, buzzer on), as
    /// "What each control does" says; a store sends `SavePreset(n - 1, ..)`, given as its start.
    fn table_row(name: &str) -> Vec<String> {
        let sent = match name {
            "supply.output" => "SetOutput(false)",
            "supply.refresh" => "RefreshNow",
            "supply.scan" => "RefreshPorts",
            "supply.connect" | "supply.side.connect" => "Disconnect",
            "supply.buzzer" => "SetBuzzer(false)",
            _ => match name
                .strip_prefix("supply.memory.")
                .and_then(|rest| rest.strip_suffix(".store"))
            {
                Some(n) => {
                    let n: u8 = n.parse().unwrap();
                    return vec![format!("SavePreset({}, ", n - 1)];
                }
                None => return Vec::new(),
            },
        };
        vec![sent.to_string()]
    }

    /// `sent` is what `table_row(name)` says: the same texts, a store by its start.
    fn assert_table_row(sent: &[String], name: &str, what: &str) {
        let expected = table_row(name);
        let matches = sent.len() == expected.len()
            && sent.iter().zip(&expected).all(|(sent, expected)| {
                if expected.ends_with(", ") {
                    sent.starts_with(expected.as_str())
                } else {
                    sent == expected
                }
            });
        assert!(
            matches,
            "{what}: sent {sent:?}, the table says {expected:?}"
        );
    }

    #[test]
    fn a_click_on_every_control_sends_only_what_its_table_row_says() {
        for kind in SupplyKind::ALL {
            let size = [1440.0, 900.0];
            let bench = Bench::supply(kind, size, &[]);
            let all = targets(&bench, kind);
            for target in all {
                let what = format!("{}: {target:?}", kind.name());
                let mut bench = Bench::supply(kind, size, &[]);
                target.click(&mut bench);
                bench.frames(2);
                assert_table_row(&bench.sent_to(kind), target.name(), &what);
                assert_eq!(bench.sent_to(other(kind)), Vec::<String>::new(), "{what}");
                // With the demo output on, a click on a tile arms it.
                let tile = target.name().strip_prefix("supply.memory.");
                if let Some(n) = tile.and_then(|n| n.parse::<usize>().ok()) {
                    let armed = bench.app.console.supplies[kind.index()].armed;
                    assert_eq!(armed.map(|(slot, _)| slot), Some(n - 1), "{what}");
                }
            }
        }
    }

    #[test]
    fn enter_after_a_click_anywhere_else_sends_only_what_the_click_sent() {
        for kind in SupplyKind::ALL {
            let size = [1440.0, 900.0];
            let bench = Bench::supply(kind, size, &[]);
            let names = all_controls(&bench, kind);
            let others = names
                .into_iter()
                .filter(|name| !name.starts_with("supply.set.voltage"));
            for name in others {
                let what = format!("{}: {name}", kind.name());
                let mut bench = Bench::supply(kind, size, &[]);
                bench.click_part("supply.set.voltage", "plus");
                assert!(
                    matches!(
                        pending(&bench, kind, SupplyField::Voltage),
                        Some(Pending::Edited(_))
                    ),
                    "{what}: the step"
                );
                bench.wait(1.0);
                bench.click(&name);
                bench.key(Key::Enter);
                bench.frames(2);
                let sent = bench.sent_to(kind);
                assert!(
                    !sent.iter().any(|sent| sent.starts_with("SetVoltage")),
                    "{what}: {sent:?}"
                );
                assert_table_row(&sent, &name, &what);
                assert_eq!(bench.sent_to(other(kind)), Vec::<String>::new(), "{what}");
                assert!(
                    matches!(
                        pending(&bench, kind, SupplyField::Voltage),
                        Some(Pending::Edited(_))
                    ),
                    "{what}: the voltage is no longer Edited"
                );
            }
        }
    }
}
