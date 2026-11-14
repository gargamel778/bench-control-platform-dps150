//! One setpoint row of a supply page: a label, a stepper, and the apply and discard buttons of a
//! value that is stepped and not sent (plan, "The confirm step"). Used by the readouts (Set and
//! Limit) and by Protection.

use eframe::egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::icons::{ICON_CHECK, ICON_CLOSE};

use super::pending::{self, Pending};
use super::values::{self, step_size};
use super::{apply_field, discard_field, send_typed, spec_of, step_field, ui_of};
use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyField, SupplyKind};
use crate::ui::console::controls::{self, Look, Stepped, ValueSpec, tip};
use crate::ui::console::theme::{self, UI, palette};

/// Width of the value part of the stepper.
const VALUE_SLOT: f32 = 84.0;
/// Width of the minus and the plus part of the stepper.
const STEPPER_SIDE: f32 = 22.0;
/// Width of the apply and of the discard button.
const BUTTON: f32 = 22.0;
/// Between the label slot and the stepper.
const LABEL_GAP: f32 = 8.0;
/// Between the stepper and the apply button.
const APPLY_GAP: f32 = 6.0;
/// Between the apply and the discard button.
const DISCARD_GAP: f32 = 4.0;

/// What the row of `field` shows.
#[derive(Debug, Clone, PartialEq)]
pub struct RowModel {
    /// The pending value or the reported one, as `values::text`; "--" without data.
    pub text: String,
    /// `values::number` of the same value.
    pub edit_text: String,
    pub amber: bool,
    /// `Edited`: apply and discard are offered.
    pub buttons: bool,
    /// Enter acts on this row: it is the active field and `Edited`.
    pub active: bool,
    /// Hover text of the stepper's parts: "Click 0.1 V, Shift 1 V, Alt 0.01 V" from the field's
    /// step and resolution, numbers without trailing zeros; "Not connected" if the supply is not live.
    pub step_tip: String,
    /// "Send 12.10 V (Enter)" on the active row, "Send 12.10 V" on another; empty without buttons.
    pub apply_tip: String,
    /// "Drop the change (Esc)" on the active row, "Drop the change" on another; empty without buttons.
    pub discard_tip: String,
}

/// Hover text of every control that is off because the supply is not live.
pub const NOT_CONNECTED: &str = "Not connected";

pub fn row_model(app: &HomeControlApp, kind: SupplyKind, field: SupplyField) -> RowModel {
    let spec = spec_of(app, kind, field);
    let state = &app.console.supplies[kind.index()];
    let pending = state.pending[field.index()];
    let reported = app
        .supply_data(kind)
        .map_or(f64::NAN, |data| data.value(field));
    let (value, amber) = pending::shown(pending, reported);
    let buttons = matches!(pending, Some(Pending::Edited(_)));
    let active = buttons && state.active == Some(field);
    let text = values::text(value, &spec);

    let step_tip = if app.supply_live(kind) {
        let unit = spec.unit;
        format!(
            "Click {} {unit}, Shift {} {unit}, Alt {} {unit}",
            plain(spec.step),
            plain(10.0 * spec.step),
            plain(spec.resolution)
        )
    } else {
        NOT_CONNECTED.to_string()
    };
    let (apply_tip, discard_tip) = match (buttons, active) {
        (false, _) => (String::new(), String::new()),
        (true, true) => (
            format!("Send {text} (Enter)"),
            "Drop the change (Esc)".to_string(),
        ),
        (true, false) => (format!("Send {text}"), "Drop the change".to_string()),
    };

    RowModel {
        edit_text: values::number(value, &spec),
        text,
        amber,
        buttons,
        active,
        step_tip,
        apply_tip,
        discard_tip,
    }
}

/// `value` without trailing zeros: "0.1", "1", "0.001".
fn plain(value: f64) -> String {
    let text = format!("{value:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One row in `rect`: a label in `label_slot`, the stepper named `supply.set.<key>` with a value
/// slot of 84, then the slots of `supply.set.<key>.apply` and `.discard`. Disabled unless the
/// supply is live. A press outside the row's controls ends the active field (deviation 28): the
/// row is the span from the left edge of the label slot to the right edge of the discard slot,
/// at the height of `rect`, also while the buttons are not drawn; the rest of `rect` is outside.
pub fn row(
    app: &mut HomeControlApp,
    ui: &mut Ui,
    kind: SupplyKind,
    field: SupplyField,
    label: &str,
    label_slot: f32,
    rect: Rect,
) {
    let p = palette();
    let name = format!("supply.set.{}", field.key());
    let live = app.supply_live(kind);
    let is_open = |app: &HomeControlApp| {
        let edit = &app.console.supplies[kind.index()].edit;
        edit.as_ref().is_some_and(|edit| edit.name == name)
    };

    // (1) Whether this field's text field is open.
    let was_open = is_open(app);
    // (2) A press outside the row's controls ends the active field (deviation 28).
    let width = label_slot
        + LABEL_GAP
        + 2.0 * STEPPER_SIDE
        + VALUE_SLOT
        + APPLY_GAP
        + BUTTON
        + DISCARD_GAP
        + BUTTON;
    let controls = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let (pressed_outside, now, modifiers) = ui.input(|input| {
        let pressed = input.pointer.any_pressed();
        let outside = input
            .pointer
            .interact_pos()
            .is_some_and(|pos| !controls.contains(pos));
        (pressed && outside, input.time, input.modifiers)
    });
    let state = ui_of(app, kind);
    if pressed_outside && state.active == Some(field) {
        state.active = None;
    }

    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(&name)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 0.0;
    if !live {
        child.disable();
    }

    let (slot, _) = child.allocate_exact_size(vec2(label_slot, rect.height()), Sense::hover());
    let galley = controls::fitted(&child, label, theme::font(UI, 11.0), p.text3, label_slot);
    let pos = pos2(slot.left(), slot.center().y - galley.size().y / 2.0);
    child.painter().galley(pos, galley, p.text3);
    child.add_space(LABEL_GAP);

    // (3) The stepper and what it reports.
    let model = row_model(app, kind, field);
    let spec = spec_of(app, kind, field);
    let parse = |text: &str| values::typed(text, &spec);
    let value = ValueSpec {
        text: &model.text,
        edit_text: &model.edit_text,
        pending: model.amber,
        parse: &parse,
    };
    let edit = &mut ui_of(app, kind).edit;
    match controls::stepper(&mut child, &name, value, VALUE_SLOT, false, edit) {
        Stepped::Step(steps) => step_field(app, kind, field, steps, step_size(modifiers)),
        Stepped::Value(value) => send_typed(app, kind, field, value, now),
        Stepped::None => {}
    }
    let open = is_open(app);
    if live && open && !was_open {
        ui_of(app, kind).active = Some(field);
    }
    let mut parts = vec![
        controls::id(&name).with("minus"),
        controls::id(&name).with("plus"),
    ];
    if !open {
        parts.push(controls::id(&name).with("value"));
    }
    tip(&child, &parts, Some(&model.step_tip));

    // (4) Apply and discard, from the state after the stepper.
    let model = row_model(app, kind, field);
    if !model.buttons || was_open {
        return;
    }
    let apply_name = format!("{name}.apply");
    let discard_name = format!("{name}.discard");
    let look = if model.active {
        Look::Selected
    } else {
        Look::Plain
    };
    child.add_space(APPLY_GAP);
    let apply = controls::mini_button(&mut child, &apply_name, ICON_CHECK, look);
    child.add_space(DISCARD_GAP);
    let discard = controls::mini_button(&mut child, &discard_name, ICON_CLOSE, Look::Plain);
    tip(&child, &[controls::id(&apply_name)], Some(&model.apply_tip));
    tip(
        &child,
        &[controls::id(&discard_name)],
        Some(&model.discard_tip),
    );
    if apply.clicked() {
        apply_field(app, kind, field, now);
    }
    if discard.clicked() {
        discard_field(app, kind, field);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, UiMode};
    use crate::ui::console::supply::layout;
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::tests::{pending, up};
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HM: SupplyKind = SupplyKind::Hanmatek;
    const IPS: SupplyKind = SupplyKind::Fnirsi;
    const DT: f64 = 1.0 / 60.0;

    fn key_event(key: Key, pressed: bool, repeat: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        }
    }

    /// The voltage command two steps above the demo setpoint.
    fn two_up(kind: SupplyKind) -> &'static str {
        match kind {
            SupplyKind::Hanmatek => "SetVoltage(12.2)",
            SupplyKind::Fnirsi => "SetVoltage(5.2)",
        }
    }

    fn nothing_pending(bench: &Bench, kind: SupplyKind) -> bool {
        bench.app.console.supplies[kind.index()]
            .pending
            .iter()
            .all(Option::is_none)
    }

    fn edited(bench: &Bench, kind: SupplyKind, field: SupplyField) -> bool {
        matches!(pending(bench, kind, field), Some(Pending::Edited(_)))
    }

    /// The centre of the trend region, which is empty in this task.
    fn background(bench: &Bench) -> eframe::egui::Pos2 {
        bench.rect("supply.region.trend").center()
    }

    #[test]
    fn a_click_on_plus_makes_the_value_amber_and_sends_nothing() {
        for kind in SupplyKind::ALL {
            let (_, text, command) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            assert!(!bench.shown("supply.set.voltage.apply"));
            bench.click_part("supply.set.voltage", "plus");
            let row = row_model(&bench.app, kind, SupplyField::Voltage);
            assert_eq!(
                (row.text.as_str(), row.amber, row.buttons, row.active),
                (text, true, true, true)
            );
            assert!(
                bench.shown("supply.set.voltage.apply")
                    && bench.shown("supply.set.voltage.discard")
            );
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());

            bench.wait(1.0); // not a double click
            bench.click("supply.set.voltage.apply");
            assert_eq!(bench.sent_to(kind), [command]);
            let row = row_model(&bench.app, kind, SupplyField::Voltage);
            assert_eq!((row.amber, row.buttons), (true, false));
            bench.frame(); // the button was drawn in the frame of its click
            assert!(!bench.shown("supply.set.voltage.apply"));
        }
    }

    #[test]
    fn discard_drops_the_step_and_sends_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.current", "plus");
            bench.wait(1.0);
            bench.click("supply.set.current.discard");
            assert_eq!(pending(&bench, kind, SupplyField::Current), None);
            assert!(!row_model(&bench.app, kind, SupplyField::Current).amber);
            bench.frame();
            assert!(!bench.shown("supply.set.current.discard"));
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
        }
    }

    #[test]
    fn enter_applies_and_escape_discards_the_field_stepped_last() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click_part("supply.set.current", "plus");
            assert!(row_model(&bench.app, kind, SupplyField::Current).active);
            assert!(!row_model(&bench.app, kind, SupplyField::Voltage).active);
            bench.key(Key::Enter);
            let sent = bench.sent_to(kind);
            assert!(
                sent.len() == 1 && sent[0].starts_with("SetCurrent("),
                "{sent:?}"
            );
            // The voltage is still pending with its own buttons.
            assert!(row_model(&bench.app, kind, SupplyField::Voltage).buttons);

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "minus");
            bench.key(Key::Escape);
            assert_eq!(pending(&bench, kind, SupplyField::Voltage), None);
            bench.key(Key::Enter); // on a fresh bench Enter is no repeat
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
        }
    }

    #[test]
    fn a_press_outside_drops_the_typed_text_and_cannot_apply_an_older_step() {
        for kind in SupplyKind::ALL {
            let (_, _, command) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            let apply = bench.rect("supply.set.voltage.apply").center();
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "value");
            bench.frame();
            bench.step(vec![Event::Text("3.3".to_string())], 1.0 / 60.0);
            bench.frame();
            assert!(!bench.shown("supply.set.voltage.apply")); // hidden while typing
            bench.wait(1.0);
            bench.click_at(apply);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
            assert!(bench.app.console.supplies[kind.index()].edit.is_none());
            assert!(matches!(
                pending(&bench, kind, SupplyField::Voltage),
                Some(Pending::Edited(_))
            ));
            bench.wait(1.0);
            bench.click_at(apply); // a whole click on the button that is shown again
            assert_eq!(bench.sent_to(kind), [command]);
        }
    }

    #[test]
    fn shift_steps_ten_times_and_alt_one_resolution_step() {
        for kind in SupplyKind::ALL {
            let (coarse, fine) = match kind {
                SupplyKind::Hanmatek => ("13.00 V", "13.01 V"),
                SupplyKind::Fnirsi => ("6.00 V", "6.01 V"),
            };
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.hold_modifiers(Modifiers::SHIFT);
            bench.click_part("supply.set.voltage", "plus");
            let text = row_model(&bench.app, kind, SupplyField::Voltage).text;
            assert_eq!(text, coarse, "{kind:?}");
            bench.hold_modifiers(Modifiers::ALT);
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "plus");
            let text = row_model(&bench.app, kind, SupplyField::Voltage).text;
            assert_eq!(text, fine, "{kind:?}");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
        }
    }

    #[test]
    fn a_typed_value_is_sent_on_enter_rounded_and_only_inside_the_limits() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.type_into("supply.set.voltage", "3.346");
            assert_eq!(bench.sent_to(kind), ["SetVoltage(3.35)"], "{kind:?}");
            let row = row_model(&bench.app, kind, SupplyField::Voltage);
            assert!(row.amber && !row.buttons, "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.type_into("supply.set.voltage", "50");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            let edit = &bench.app.console.supplies[kind.index()].edit;
            assert!(edit.as_ref().is_some_and(|edit| edit.invalid), "{edit:?}");
            bench.key(Key::Escape);
            assert!(bench.app.console.supplies[kind.index()].edit.is_none());

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.type_into("supply.set.current", "abc");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            let edit = &bench.app.console.supplies[kind.index()].edit;
            assert!(edit.as_ref().is_some_and(|edit| edit.invalid), "{edit:?}");
        }
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.type_into("supply.set.voltage", "36");
        assert_eq!(bench.sent_to(IPS), ["SetVoltage(36.0)"]);
    }

    #[test]
    fn enter_on_unchanged_text_sends_nothing_and_keeps_the_step() {
        for kind in SupplyKind::ALL {
            let (_, _, command) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.click_part("supply.set.voltage", "value");
            bench.frame();
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(bench.app.console.supplies[kind.index()].edit.is_none());
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");

            bench.step(vec![key_event(Key::Enter, false, false)], DT);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [command]);
        }
    }

    #[test]
    fn a_held_enter_applies_once() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click_part("supply.set.current", "plus");
            bench.key(Key::Enter);
            for _ in 0..5 {
                bench.step(vec![key_event(Key::Enter, true, true)], DT);
            }
            let sent = bench.sent_to(kind);
            assert!(
                sent.len() == 1 && sent[0].starts_with("SetCurrent("),
                "{sent:?}"
            );
        }
    }

    #[test]
    fn a_press_elsewhere_ends_what_enter_applies() {
        for kind in SupplyKind::ALL {
            let (_, _, command) = up(kind);

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click("supply.output");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), ["SetOutput(false)"], "{kind:?} output");
            let row = row_model(&bench.app, kind, SupplyField::Voltage);
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert!(row.buttons && !row.active, "{row:?}");
            assert!(!row.apply_tip.contains("(Enter)"), "{row:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click("supply.refresh");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), ["RefreshNow"], "{kind:?} refresh");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let pos = background(&bench);
            bench.click_at(pos);
            bench.key(Key::Enter);
            assert_eq!(
                bench.sent_to(kind),
                Vec::<String>::new(),
                "{kind:?} background"
            );

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [command], "{kind:?} at once");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let pos = background(&bench);
            bench.click_at(pos);
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Enter);
            assert_eq!(
                bench.sent_to(kind),
                [two_up(kind)],
                "{kind:?} stepped again"
            );

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let label = bench.rect("supply.set.voltage").left_center() - vec2(20.0, 0.0);
            bench.click_at(label);
            assert!(row_model(&bench.app, kind, SupplyField::Voltage).active);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [command], "{kind:?} label");
        }
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// A fresh bench of `kind`, the voltage stepped up once and the active field, and 1 s later
    /// the pointer moved to where `at` says.
    fn stepped_with_the_pointer_at(kind: SupplyKind, at: fn(&Bench) -> Pos2) -> (Bench, Pos2) {
        let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
        bench.click_part("supply.set.voltage", "plus");
        bench.wait(1.0);
        let pos = at(&bench);
        bench.step(vec![Event::PointerMoved(pos)], DT);
        assert!(row_model(&bench.app, kind, SupplyField::Voltage).active);
        (bench, pos)
    }

    fn active(bench: &Bench, kind: SupplyKind) -> Option<SupplyField> {
        bench.app.console.supplies[kind.index()].active
    }

    #[test]
    fn enter_and_escape_do_nothing_in_a_frame_with_a_pointer_press() {
        for kind in SupplyKind::ALL {
            let (_, _, command) = up(kind);
            // A press outside the row and Enter in one frame, in both orders: the press ends the
            // active field and Enter applies nothing (deviation 38).
            for enter_first in [false, true] {
                let what = format!("{kind:?} outside, Enter first: {enter_first}");
                let (mut bench, pos) = stepped_with_the_pointer_at(kind, background);
                let mut events = vec![press(pos, true), key_event(Key::Enter, true, false)];
                if enter_first {
                    events.reverse();
                }
                bench.step(events, DT);
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
                assert!(edited(&bench, kind, SupplyField::Voltage), "{what}");
                assert_eq!(active(&bench, kind), None, "{what}");
                bench.step(vec![press(pos, false)], DT);
                bench.frames(2);
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
            }

            // A press on the row's own plus and Enter in one frame: Enter applies nothing. After
            // the release of both (the click steps once more) Enter applies the field once.
            let what = format!("{kind:?} own stepper");
            let plus = |bench: &Bench| bench.part("supply.set.voltage", "plus").center();
            let (mut bench, pos) = stepped_with_the_pointer_at(kind, plus);
            bench.step(
                vec![press(pos, true), key_event(Key::Enter, true, false)],
                DT,
            );
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
            assert_eq!(active(&bench, kind), Some(SupplyField::Voltage), "{what}");
            bench.step(
                vec![press(pos, false), key_event(Key::Enter, false, false)],
                DT,
            );
            bench.frame();
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
            assert_eq!(active(&bench, kind), Some(SupplyField::Voltage), "{what}");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [two_up(kind)], "{what}");

            // Esc in a frame with a press on the row's label: the value stays. Enter in a later
            // frame without a press applies it, exactly one command.
            let what = format!("{kind:?} Esc");
            let label =
                |bench: &Bench| bench.rect("supply.set.voltage").left_center() - vec2(20.0, 0.0);
            let (mut bench, pos) = stepped_with_the_pointer_at(kind, label);
            bench.step(
                vec![press(pos, true), key_event(Key::Escape, true, false)],
                DT,
            );
            assert!(edited(&bench, kind, SupplyField::Voltage), "{what}");
            assert_eq!(active(&bench, kind), Some(SupplyField::Voltage), "{what}");
            bench.step(
                vec![press(pos, false), key_event(Key::Escape, false, false)],
                DT,
            );
            bench.frame();
            assert!(edited(&bench, kind, SupplyField::Voltage), "{what}");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), [command], "{what}");
            assert_eq!(
                bench.sent_to(other_kind(kind)),
                Vec::<String>::new(),
                "{what}"
            );
        }
    }

    fn other_kind(kind: SupplyKind) -> SupplyKind {
        match kind {
            HM => IPS,
            IPS => HM,
        }
    }

    #[test]
    fn a_press_right_of_the_discard_button_ends_what_enter_applies() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1920.0, 1080.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let discard = bench.rect("supply.set.voltage.discard");
            let pos = pos2(
                discard.right() + 30.0,
                bench.rect("supply.set.voltage").center().y,
            );
            // The row's empty strip: inside the Voltage column, left of the Limit label.
            let region = bench.rect("supply.region.readouts");
            let page_width = bench.ctx().screen_rect().width();
            let columns = layout::columns(region, layout::size(page_width));
            assert!(columns.voltage.contains(pos), "{kind:?} {pos:?}");
            let limit_label = bench.rect("supply.set.current").left() - 8.0 - 34.0;
            assert!(pos.x < limit_label, "{kind:?} {pos:?}");

            bench.click_at(pos);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert!(!row_model(&bench.app, kind, SupplyField::Voltage).active);
        }
    }

    #[test]
    fn enter_in_the_frame_of_a_tab_press_applies_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            let both = vec![
                key_event(Key::Tab, true, false),
                key_event(Key::Enter, true, false),
            ];
            bench.step(both, DT);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Tab);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
        }
    }

    #[test]
    fn enter_after_the_page_was_left_sends_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.app.settings.selected_tab = AppTab::Logs;
            bench.frame();
            bench.app.settings.selected_tab = kind.tab();
            bench.frame();
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?} Logs");
            assert!(nothing_pending(&bench, kind), "{kind:?} Logs");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.app.set_ui_mode(UiMode::Classic);
            bench.frame();
            bench.app.set_ui_mode(UiMode::New);
            bench.frame();
            bench.key(Key::Enter);
            assert_eq!(
                bench.sent_to(kind),
                Vec::<String>::new(),
                "{kind:?} Classic"
            );
            assert!(nothing_pending(&bench, kind), "{kind:?} Classic");
        }
    }

    #[test]
    fn the_pending_demo_state_survives_the_first_frame() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyPending]);
            for field in [
                SupplyField::Voltage,
                SupplyField::Current,
                SupplyField::Ovp,
                SupplyField::Opp,
            ] {
                assert!(edited(&bench, kind, field), "{kind:?} {field:?}");
            }
            assert!(
                matches!(
                    pending(&bench, kind, SupplyField::Ocp),
                    Some(Pending::Sent { .. })
                ),
                "{kind:?}"
            );
            assert!(row_model(&bench.app, kind, SupplyField::Voltage).active);
            assert!(bench.shown("supply.set.voltage.apply"), "{kind:?}");
            assert!(bench.shown("supply.set.current.apply"), "{kind:?}");
            bench.key(Key::Enter);
            let expected = match kind {
                SupplyKind::Hanmatek => "SetVoltage(11.9)",
                SupplyKind::Fnirsi => "SetVoltage(4.9)",
            };
            assert_eq!(bench.sent_to(kind), [expected]);
        }
    }

    #[test]
    fn the_hover_texts_say_what_a_click_sends() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.click_part("supply.set.voltage", "plus");
        let row = row_model(&bench.app, HM, SupplyField::Voltage);
        assert_eq!(row.step_tip, "Click 0.1 V, Shift 1 V, Alt 0.01 V");
        assert_eq!(row.apply_tip, "Send 12.10 V (Enter)");
        assert_eq!(row.discard_tip, "Drop the change (Esc)");

        bench.wait(1.0);
        let pos = background(&bench);
        bench.click_at(pos);
        let row = row_model(&bench.app, HM, SupplyField::Voltage);
        assert_eq!(row.apply_tip, "Send 12.10 V");
        assert_eq!(row.discard_tip, "Drop the change");

        let current = row_model(&bench.app, HM, SupplyField::Current);
        assert_eq!(current.step_tip, "Click 0.01 A, Shift 0.1 A, Alt 0.001 A");
        assert_eq!(
            (current.apply_tip.as_str(), current.discard_tip.as_str()),
            ("", "")
        );

        let off = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyOff]);
        let row = row_model(&off.app, HM, SupplyField::Voltage);
        assert_eq!(row.step_tip, NOT_CONNECTED);
    }

    #[test]
    fn the_wheel_over_a_stepper_changes_nothing() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            let center = bench.rect("supply.set.voltage").center();
            bench.wheel(center, vec2(0.0, 120.0), Modifiers::NONE);
            bench.frame();
            assert!(nothing_pending(&bench, kind), "{kind:?}");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
        }
    }

    #[test]
    fn holding_plus_steps_the_pending_value_and_sends_nothing() {
        for kind in SupplyKind::ALL {
            let (set, _, _) = up(kind);
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            let plus = bench.part("supply.set.voltage", "plus").center();
            bench.hold(plus, 1.0);
            let value = pending(&bench, kind, SupplyField::Voltage).map(Pending::value);
            assert!(
                value.is_some_and(|value| value > set + 0.15),
                "{kind:?} {value:?}"
            );
            assert!(edited(&bench, kind, SupplyField::Voltage), "{kind:?}");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
        }
    }

    #[test]
    fn the_setpoint_rows_do_nothing_while_the_supply_is_not_live() {
        for kind in SupplyKind::ALL {
            let reported = match kind {
                SupplyKind::Hanmatek => "12.00 V",
                SupplyKind::Fnirsi => "5.00 V",
            };
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "value");
            bench.frame();
            assert!(nothing_pending(&bench, kind), "{kind:?}");
            assert!(bench.app.console.supplies[kind.index()].edit.is_none());
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert_eq!(
                row_model(&bench.app, kind, SupplyField::Voltage).text,
                reported
            );

            let mixed = Bench::supply_mixed(kind, [1440.0, 900.0]);
            assert_eq!(row_model(&mixed.app, kind, SupplyField::Voltage).text, "--");
        }
    }

    #[test]
    fn the_setpoint_rows_fit_with_their_buttons_at_every_size_and_scale() {
        let names = [
            "supply.set.voltage",
            "supply.set.voltage.apply",
            "supply.set.voltage.discard",
            "supply.set.current",
            "supply.set.current.apply",
            "supply.set.current.discard",
            "supply.readout.voltage",
            "supply.readout.current",
            "supply.readout.power",
            "supply.bar.voltage",
            "supply.bar.current",
            "supply.bar.power",
            "supply.output",
        ];
        for states in [
            &[DemoState::SupplyPending][..],
            &[DemoState::SupplyWide, DemoState::SupplyPending][..],
        ] {
            for (label, _, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, "supply.region.readouts", &names, &what);
                let region = bench.rect("supply.region.readouts");
                let page_width = bench.ctx().screen_rect().width();
                let columns = layout::columns(region, layout::size(page_width));
                for (key, column) in [("voltage", columns.voltage), ("current", columns.current)] {
                    for suffix in ["", ".apply", ".discard"] {
                        let name = format!("supply.set.{key}{suffix}");
                        let rect = bench.rect(&name);
                        assert!(
                            column.contains_rect(rect),
                            "{what}: {name} at {rect:?} leaves {column:?}"
                        );
                    }
                }
            }
        }
    }
}
