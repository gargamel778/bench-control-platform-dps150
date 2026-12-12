//! One setpoint row of a supply page: a label, a stepper, and the apply and discard buttons of a
//! value that is stepped and not sent (`pending::Pending::Edited`). Used by the readouts (Set and
//! Limit) and by Protection; the rows of the Settings section (`settings.rs`) take its model, its
//! input and its buttons.

use eframe::egui::{Align, Layout, Modifiers, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::icons::{ICON_CHECK, ICON_CLOSE};

use super::instrument::SupplyInstrument;
use super::pending::{self, Pending};
use super::values::{self, plain, step_size};
use super::{apply_field, discard_field, field_blocked, send_typed, step_field};
use crate::app::instrument::Shell;
use crate::kinds::supply::{FieldSpec, SupplyField};
use crate::ui::console::controls::{self, Look, Stepped, ValueSpec, tip};
use crate::ui::console::theme::{self, UI, palette};

/// Width of the value part of the stepper.
pub(super) const VALUE_SLOT: f32 = 84.0;
/// Width of the minus and the plus part of the stepper.
const STEPPER_SIDE: f32 = 22.0;
/// Width of the apply and of the discard button.
const BUTTON: f32 = 22.0;
/// Between the label slot and the stepper.
pub(super) const LABEL_GAP: f32 = 8.0;
/// Between the stepper and the apply button.
const APPLY_GAP: f32 = 6.0;
/// Between the apply and the discard button.
const DISCARD_GAP: f32 = 4.0;
/// The apply and the discard button with their gaps, right of a stepper.
pub(super) const BUTTONS_WIDTH: f32 = APPLY_GAP + BUTTON + DISCARD_GAP + BUTTON;

/// What the row of a field, or of a setting that is a number or a level, shows.
#[derive(Debug, Clone, PartialEq)]
pub struct RowModel {
    /// The pending value or the reported one, as `values::text`; "--" without data.
    pub text: String,
    /// `values::number` of the same value.
    pub edit_text: String,
    pub amber: bool,
    /// `Edited`: apply and discard are offered.
    pub buttons: bool,
    /// Enter acts on this row: it is the active field or setting and `Edited`.
    pub active: bool,
    /// Hover text of the stepper's parts: "Click 0.1 V, Shift 1 V, Alt 0.01 V" from the field's
    /// step and resolution, numbers without trailing zeros; "Not connected" if the supply is not
    /// live, the readings-only text while it is locked.
    pub step_tip: String,
    /// "Send 12.10 V (Enter)" on the active row, "Send 12.10 V" on another; empty without buttons;
    /// with buttons the step tip's reason while the supply is not writable.
    pub apply_tip: String,
    /// "Drop the change (Esc)" on the active row, "Drop the change" on another; empty without
    /// buttons; with buttons the step tip's reason while the supply is not writable.
    pub discard_tip: String,
}

/// The left edge of the stepper in a row `rect` whose label slot is `label_slot` wide; a part a
/// supply lacks is shown from there too.
pub(super) fn value_left(rect: Rect, label_slot: f32) -> f32 {
    rect.left() + label_slot + LABEL_GAP
}

pub(crate) fn row_model(supply: &SupplyInstrument, field: SupplyField) -> RowModel {
    let reported = supply
        .data
        .as_ref()
        .map_or(f64::NAN, |data| data.value(field));
    let state = &supply.ui;
    let pending = state.pending[field.index()];
    let active = state.active == Some(field);
    let blocked = field_blocked(supply, field);
    model(blocked, &supply.spec(field), pending, reported, active)
}

/// The row of a value of `spec` that the supply reports as `reported` (not finite: not reported),
/// with `pending` not confirmed yet; `active`: it is the field or the setting Enter acts on;
/// `blocked`: why it cannot be set now (`field_blocked` of a field, `write_blocked` of a setting).
pub(super) fn model(
    blocked: Option<&'static str>,
    spec: &FieldSpec,
    pending: Option<Pending>,
    reported: f64,
    active: bool,
) -> RowModel {
    let (value, amber) = pending::shown(pending, reported);
    let buttons = matches!(pending, Some(Pending::Edited(_)));
    let active = buttons && active;
    let text = values::text(value, spec);

    let step_tip = match blocked {
        None => {
            // "0.1 V", "1" without a unit.
            let amount = |amount: f64| {
                let number = plain(amount, 6);
                match spec.unit {
                    "" => number,
                    unit => format!("{number} {unit}"),
                }
            };
            format!(
                "Click {}, Shift {}, Alt {}",
                amount(spec.step),
                amount(10.0 * spec.step),
                amount(spec.resolution)
            )
        }
        Some(why) => why.to_string(),
    };
    let (apply_tip, discard_tip) = match (buttons, active, blocked) {
        (false, _, _) => (String::new(), String::new()),
        (true, _, Some(why)) => (why.to_string(), why.to_string()),
        (true, true, None) => (
            format!("Send {text} (Enter)"),
            "Drop the change (Esc)".to_string(),
        ),
        (true, false, None) => (format!("Send {text}"), "Drop the change".to_string()),
    };

    RowModel {
        edit_text: values::number(value, spec),
        text,
        amber,
        buttons,
        active,
        step_tip,
        apply_tip,
        discard_tip,
    }
}

/// What a row whose controls span `controls` takes from this frame's input: whether a pointer
/// button was pressed outside them, which ends the row's active field or setting, as a click
/// elsewhere ends a keyboard focus (an Enter after it must not send the stepped value); the egui
/// time; the modifiers, which set the size of a step.
pub(super) fn row_input(ui: &Ui, controls: Rect) -> (bool, f64, Modifiers) {
    ui.input(|input| {
        let pressed = input.pointer.any_pressed();
        let outside = input
            .pointer
            .interact_pos()
            .is_some_and(|pos| !controls.contains(pos));
        (pressed && outside, input.time, input.modifiers)
    })
}

/// The apply and the discard button of the stepper `name` after it in `child`,
/// `<name>.apply` and `<name>.discard`, with the hover texts of `model`. Returns whether each was
/// clicked.
pub(super) fn buttons(child: &mut Ui, name: &str, model: &RowModel) -> (bool, bool) {
    let apply_name = format!("{name}.apply");
    let discard_name = format!("{name}.discard");
    let look = if model.active {
        Look::Selected
    } else {
        Look::Plain
    };
    child.add_space(APPLY_GAP);
    let apply = controls::mini_button(child, &apply_name, ICON_CHECK, look);
    child.add_space(DISCARD_GAP);
    let discard = controls::mini_button(child, &discard_name, ICON_CLOSE, Look::Plain);
    tip(child, &[controls::id(&apply_name)], Some(&model.apply_tip));
    tip(
        child,
        &[controls::id(&discard_name)],
        Some(&model.discard_tip),
    );
    (apply.clicked(), discard.clicked())
}

/// One row in `rect`: a label in `label_slot`, the stepper named `supply.set.<key>` with a value
/// slot of 84, then the slots of `supply.set.<key>.apply` and `.discard`. Disabled unless the
/// supply is writable: live and not in readings only. A press outside the row's controls ends
/// the active field: the row is the span from the left edge of the label slot to the right edge
/// of the discard slot, at the height of `rect`, also while the buttons are not drawn; the rest
/// of `rect` is outside.
pub(crate) fn row(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    field: SupplyField,
    label: &str,
    label_slot: f32,
    rect: Rect,
) {
    let p = palette();
    let name = format!("supply.set.{}", field.key());
    let writable = field_blocked(inst, field).is_none();
    let is_open = |inst: &SupplyInstrument| {
        let edit = &inst.ui.edit;
        edit.as_ref().is_some_and(|edit| edit.name == name)
    };

    // (1) Whether this field's text field is open.
    let was_open = is_open(inst);
    // (2) A press outside the row's controls ends the active field.
    let width = label_slot + LABEL_GAP + 2.0 * STEPPER_SIDE + VALUE_SLOT + BUTTONS_WIDTH;
    let controls = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let (pressed_outside, now, modifiers) = row_input(ui, controls);
    let state = &mut inst.ui;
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
    if !writable {
        child.disable();
    }

    let (slot, _) = child.allocate_exact_size(vec2(label_slot, rect.height()), Sense::hover());
    let galley = controls::fitted(&child, label, theme::font(UI, 11.0), p.text3, label_slot);
    let pos = pos2(slot.left(), slot.center().y - galley.size().y / 2.0);
    child.painter().galley(pos, galley, p.text3);
    child.add_space(value_left(rect, label_slot) - slot.right());

    // (3) The stepper and what it reports.
    let model = row_model(inst, field);
    let spec = inst.spec(field);
    let parse = |text: &str| values::typed(text, &spec);
    let value = ValueSpec {
        text: &model.text,
        edit_text: &model.edit_text,
        pending: model.amber,
        parse: &parse,
    };
    let edit = &mut inst.ui.edit;
    match controls::stepper(&mut child, &name, value, VALUE_SLOT, false, edit) {
        Stepped::Step(steps) => step_field(inst, field, steps, step_size(modifiers)),
        Stepped::Value(value) => send_typed(inst, shell, field, value, now),
        Stepped::None => {}
    }
    let open = is_open(inst);
    if writable && open && !was_open {
        inst.ui.active = Some(field);
        inst.ui.active_setting = None;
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
    let model = row_model(inst, field);
    if !model.buttons || was_open {
        return;
    }
    let (apply, discard) = buttons(&mut child, &name, &model);
    if apply {
        apply_field(inst, shell, field, now);
    }
    if discard {
        discard_field(inst, field);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::ui::console::supply::layout;
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::tests::{pending, up};
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, assert_region_fits, others, set_text,
        supply_benches, supply_ids,
    };
    use crate::ui::console::widgets::NOT_CONNECTED;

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
    fn two_up(id: &str) -> &'static str {
        match id {
            HM => "SetVoltage(12.2)",
            IPS => "SetVoltage(5.2)",
            _ => unreachable!("{id}"),
        }
    }

    fn nothing_pending(bench: &Bench, id: &str) -> bool {
        bench.inst(id).ui.pending.iter().all(Option::is_none)
    }

    fn edited(bench: &Bench, id: &str, field: SupplyField) -> bool {
        matches!(pending(bench, id, field), Some(Pending::Edited(_)))
    }

    /// The centre of the trend region: its plot, which senses hover only, no click.
    fn background(bench: &Bench) -> eframe::egui::Pos2 {
        bench.rect("supply.region.trend").center()
    }

    #[test]
    fn a_click_on_plus_makes_the_value_amber_and_sends_nothing() {
        for id in REAL_SUPPLIES {
            let (_, text, command) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert!(!bench.shown("supply.set.voltage.apply"));
            bench.click_part("supply.set.voltage", "plus");
            let row = row_model(bench.inst(id), SupplyField::Voltage);
            assert_eq!(
                (row.text.as_str(), row.amber, row.buttons, row.active),
                (text, true, true, true)
            );
            assert!(
                bench.shown("supply.set.voltage.apply")
                    && bench.shown("supply.set.voltage.discard")
            );
            assert_eq!(bench.sent_to(id), Vec::<String>::new());

            bench.wait(1.0); // not a double click
            bench.click("supply.set.voltage.apply");
            assert_eq!(bench.sent_to(id), [command]);
            let row = row_model(bench.inst(id), SupplyField::Voltage);
            assert_eq!((row.amber, row.buttons), (true, false));
            bench.frame(); // the button was drawn in the frame of its click
            assert!(!bench.shown("supply.set.voltage.apply"));
        }
    }

    #[test]
    fn discard_drops_the_step_and_sends_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Current, "plus");
            bench.wait(1.0);
            bench.click("supply.set.current.discard");
            assert_eq!(pending(&bench, id, SupplyField::Current), None);
            assert!(!row_model(bench.inst(id), SupplyField::Current).amber);
            bench.frame();
            assert!(!bench.shown("supply.set.current.discard"));
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn enter_applies_and_escape_discards_the_field_stepped_last() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.wait(1.0);
            bench.click_step(id, SupplyField::Current, "plus");
            assert!(row_model(bench.inst(id), SupplyField::Current).active);
            assert!(!row_model(bench.inst(id), SupplyField::Voltage).active);
            bench.key(Key::Enter);
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("SetCurrent("),
                "{sent:?}"
            );
            // The voltage is still pending with its own buttons.
            assert!(row_model(bench.inst(id), SupplyField::Voltage).buttons);

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "minus");
            bench.key(Key::Escape);
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None);
            bench.key(Key::Enter); // on a fresh bench Enter is no repeat
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn a_press_outside_drops_the_typed_text_and_cannot_apply_an_older_step() {
        for id in REAL_SUPPLIES {
            let (_, _, command) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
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
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            assert!(bench.inst(id).ui.edit.is_none());
            assert!(matches!(
                pending(&bench, id, SupplyField::Voltage),
                Some(Pending::Edited(_))
            ));
            bench.wait(1.0);
            bench.click_at(apply); // a whole click on the button that is shown again
            assert_eq!(bench.sent_to(id), [command]);
        }
    }

    #[test]
    fn shift_steps_ten_times_and_alt_one_resolution_step() {
        for id in REAL_SUPPLIES {
            let (coarse, fine) = match id {
                HM => ("13.00 V", "13.01 V"),
                IPS => ("6.00 V", "6.01 V"),
                _ => unreachable!("{id}"),
            };
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.hold_modifiers(Modifiers::SHIFT);
            bench.click_part("supply.set.voltage", "plus");
            let text = row_model(bench.inst(id), SupplyField::Voltage).text;
            assert_eq!(text, coarse, "{id}");
            bench.hold_modifiers(Modifiers::ALT);
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "plus");
            let text = row_model(bench.inst(id), SupplyField::Voltage).text;
            assert_eq!(text, fine, "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn a_typed_value_is_sent_on_enter_rounded_and_only_inside_the_limits() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            // 3.346 V goes out rounded to the resolution of the supply: 3.35 V at 0.01 V. A supply
            // whose limit is below it leaves this part out.
            let spec = bench.inst(id).spec(SupplyField::Voltage);
            if spec.max >= 3.346 {
                bench.type_into("supply.set.voltage", "3.346");
                let rounded = (3.346 / spec.resolution).round() * spec.resolution;
                let sent = [set_text(SupplyField::Voltage, rounded.min(spec.max))];
                assert_eq!(bench.sent_to(id), sent, "{id}");
                let row = row_model(bench.inst(id), SupplyField::Voltage);
                assert!(row.amber && !row.buttons, "{id}");
            }

            // A volt above the limit of the field.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let above = bench.inst(id).spec(SupplyField::Voltage).max + 1.0;
            bench.type_into("supply.set.voltage", &above.to_string());
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} {above}");
            let edit = &bench.inst(id).ui.edit;
            assert!(edit.as_ref().is_some_and(|edit| edit.invalid), "{edit:?}");
            bench.key(Key::Escape);
            assert!(bench.inst(id).ui.edit.is_none());

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.type_into("supply.set.current", "abc");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let edit = &bench.inst(id).ui.edit;
            assert!(edit.as_ref().is_some_and(|edit| edit.invalid), "{edit:?}");
        }
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.type_into("supply.set.voltage", "36");
        assert_eq!(bench.sent_to(IPS), ["SetVoltage(36.0)"]);
    }

    #[test]
    fn enter_on_unchanged_text_sends_nothing_and_keeps_the_step() {
        for id in REAL_SUPPLIES {
            let (_, _, command) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0); // not a double click
            bench.click_part("supply.set.voltage", "value");
            bench.frame();
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert!(bench.inst(id).ui.edit.is_none());
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");

            bench.step(vec![key_event(Key::Enter, false, false)], DT);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [command]);
        }
    }

    #[test]
    fn a_held_enter_applies_once() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.wait(1.0);
            bench.click_step(id, SupplyField::Current, "plus");
            bench.key(Key::Enter);
            for _ in 0..5 {
                bench.step(vec![key_event(Key::Enter, true, true)], DT);
            }
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("SetCurrent("),
                "{sent:?}"
            );
        }
    }

    #[test]
    fn a_press_elsewhere_ends_what_enter_applies() {
        for id in REAL_SUPPLIES {
            let (_, _, command) = up(id);

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click("supply.output");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), ["SetOutput(false)"], "{id} output");
            let row = row_model(bench.inst(id), SupplyField::Voltage);
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
            assert!(row.buttons && !row.active, "{row:?}");
            assert!(!row.apply_tip.contains("(Enter)"), "{row:?}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click("supply.refresh");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), ["RefreshNow"], "{id} refresh");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let pos = background(&bench);
            bench.click_at(pos);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} background");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [command], "{id} at once");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let pos = background(&bench);
            bench.click_at(pos);
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [two_up(id)], "{id} stepped again");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            let label = bench.rect("supply.set.voltage").left_center() - vec2(20.0, 0.0);
            bench.click_at(label);
            assert!(row_model(bench.inst(id), SupplyField::Voltage).active);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [command], "{id} label");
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

    /// A fresh bench of the supply `id`, the voltage stepped up once and the active field, and
    /// 1 s later the pointer moved to where `at` says.
    fn stepped_with_the_pointer_at(id: &str, at: fn(&Bench) -> Pos2) -> (Bench, Pos2) {
        let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
        bench.click_part("supply.set.voltage", "plus");
        bench.wait(1.0);
        let pos = at(&bench);
        bench.step(vec![Event::PointerMoved(pos)], DT);
        assert!(row_model(bench.inst(id), SupplyField::Voltage).active);
        (bench, pos)
    }

    fn active(bench: &Bench, id: &str) -> Option<SupplyField> {
        bench.inst(id).ui.active
    }

    #[test]
    fn enter_and_escape_do_nothing_in_a_frame_with_a_pointer_press() {
        for id in REAL_SUPPLIES {
            let (_, _, command) = up(id);
            // A press outside the row and Enter in one frame, in both orders: the press ends the
            // active field and Enter applies nothing, although the keys run before the rows see
            // the press.
            for enter_first in [false, true] {
                let what = format!("{id} outside, Enter first: {enter_first}");
                let (mut bench, pos) = stepped_with_the_pointer_at(id, background);
                let mut events = vec![press(pos, true), key_event(Key::Enter, true, false)];
                if enter_first {
                    events.reverse();
                }
                bench.step(events, DT);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
                assert!(edited(&bench, id, SupplyField::Voltage), "{what}");
                assert_eq!(active(&bench, id), None, "{what}");
                bench.step(vec![press(pos, false)], DT);
                bench.frames(2);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
            }

            // A press on the row's own plus and Enter in one frame: Enter applies nothing. After
            // the release of both (the click steps once more) Enter applies the field once.
            let what = format!("{id} own stepper");
            let plus = |bench: &Bench| bench.part("supply.set.voltage", "plus").center();
            let (mut bench, pos) = stepped_with_the_pointer_at(id, plus);
            bench.step(
                vec![press(pos, true), key_event(Key::Enter, true, false)],
                DT,
            );
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
            assert_eq!(active(&bench, id), Some(SupplyField::Voltage), "{what}");
            bench.step(
                vec![press(pos, false), key_event(Key::Enter, false, false)],
                DT,
            );
            bench.frame();
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
            assert_eq!(active(&bench, id), Some(SupplyField::Voltage), "{what}");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [two_up(id)], "{what}");

            // Esc in a frame with a press on the row's label: the value stays. Enter in a later
            // frame without a press applies it, exactly one command.
            let what = format!("{id} Esc");
            let label =
                |bench: &Bench| bench.rect("supply.set.voltage").left_center() - vec2(20.0, 0.0);
            let (mut bench, pos) = stepped_with_the_pointer_at(id, label);
            bench.step(
                vec![press(pos, true), key_event(Key::Escape, true, false)],
                DT,
            );
            assert!(edited(&bench, id, SupplyField::Voltage), "{what}");
            assert_eq!(active(&bench, id), Some(SupplyField::Voltage), "{what}");
            bench.step(
                vec![press(pos, false), key_event(Key::Escape, false, false)],
                DT,
            );
            bench.frame();
            assert!(edited(&bench, id, SupplyField::Voltage), "{what}");
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), [command], "{what}");
            for other in others(id) {
                assert_eq!(
                    bench.sent_to(other),
                    Vec::<String>::new(),
                    "{what}: {other}"
                );
            }
        }
    }

    #[test]
    fn a_press_right_of_the_discard_button_ends_what_enter_applies() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1920.0, 1080.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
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
            assert!(columns.voltage.contains(pos), "{id} {pos:?}");
            let limit_label = bench.rect("supply.set.current").left() - 8.0 - 34.0;
            assert!(pos.x < limit_label, "{id} {pos:?}");

            bench.click_at(pos);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
            assert!(!row_model(bench.inst(id), SupplyField::Voltage).active);
        }
    }

    #[test]
    fn enter_in_the_frame_of_a_tab_press_applies_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
            let both = vec![
                key_event(Key::Tab, true, false),
                key_event(Key::Enter, true, false),
            ];
            bench.step(both, DT);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.key(Key::Tab);
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
        }
    }

    #[test]
    fn enter_after_the_page_was_left_sends_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.app.selected = AppTab::Logs;
            bench.frame();
            bench.app.selected = AppTab::Device(id);
            bench.frame();
            bench.key(Key::Enter);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} Logs");
            assert!(nothing_pending(&bench, id), "{id} Logs");
        }
    }

    #[test]
    fn the_pending_demo_state_survives_the_first_frame() {
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyPending]);
            for field in [
                SupplyField::Voltage,
                SupplyField::Current,
                SupplyField::Ovp,
                SupplyField::Opp,
            ] {
                // The HM310T has no OPP: nothing is pending for it.
                let lacks = id == HM && field == SupplyField::Opp;
                assert_eq!(edited(&bench, id, field), !lacks, "{id} {field:?}");
            }
            assert!(
                matches!(
                    pending(&bench, id, SupplyField::Ocp),
                    Some(Pending::Sent { .. })
                ),
                "{id}"
            );
            assert!(row_model(bench.inst(id), SupplyField::Voltage).active);
            assert!(bench.shown("supply.set.voltage.apply"), "{id}");
            assert!(bench.shown("supply.set.current.apply"), "{id}");
            bench.key(Key::Enter);
            let expected = match id {
                HM => "SetVoltage(11.9)",
                IPS => "SetVoltage(4.9)",
                _ => unreachable!("{id}"),
            };
            assert_eq!(bench.sent_to(id), [expected]);
        }
    }

    #[test]
    fn the_hover_texts_say_what_a_click_sends() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.click_part("supply.set.voltage", "plus");
        let row = row_model(bench.inst(HM), SupplyField::Voltage);
        assert_eq!(row.step_tip, "Click 0.1 V, Shift 1 V, Alt 0.01 V");
        assert_eq!(row.apply_tip, "Send 12.10 V (Enter)");
        assert_eq!(row.discard_tip, "Drop the change (Esc)");

        bench.wait(1.0);
        let pos = background(&bench);
        bench.click_at(pos);
        let row = row_model(bench.inst(HM), SupplyField::Voltage);
        assert_eq!(row.apply_tip, "Send 12.10 V");
        assert_eq!(row.discard_tip, "Drop the change");

        let current = row_model(bench.inst(HM), SupplyField::Current);
        assert_eq!(current.step_tip, "Click 0.01 A, Shift 0.1 A, Alt 0.001 A");
        assert_eq!(
            (current.apply_tip.as_str(), current.discard_tip.as_str()),
            ("", "")
        );

        let off = Bench::supply(HM, [1440.0, 900.0], &[DemoState::SupplyOff]);
        let row = row_model(off.inst(HM), SupplyField::Voltage);
        assert_eq!(row.step_tip, NOT_CONNECTED);
    }

    #[test]
    fn the_wheel_over_a_stepper_changes_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let center = bench.rect("supply.set.voltage").center();
            bench.wheel(center, vec2(0.0, 120.0), Modifiers::NONE);
            bench.frame();
            assert!(nothing_pending(&bench, id), "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
    }

    #[test]
    fn holding_plus_steps_the_pending_value_and_sends_nothing() {
        for id in REAL_SUPPLIES {
            let (set, _, _) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let plus = bench.part("supply.set.voltage", "plus").center();
            bench.hold(plus, 1.0);
            let value = pending(&bench, id, SupplyField::Voltage).map(Pending::value);
            assert!(
                value.is_some_and(|value| value > set + 0.15),
                "{id} {value:?}"
            );
            assert!(edited(&bench, id, SupplyField::Voltage), "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
    }

    #[test]
    fn the_setpoint_rows_do_nothing_while_the_supply_is_not_live() {
        for id in REAL_SUPPLIES {
            let reported = match id {
                HM => "12.00 V",
                IPS => "5.00 V",
                _ => unreachable!("{id}"),
            };
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click_part("supply.set.voltage", "plus");
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "value");
            bench.frame();
            assert!(nothing_pending(&bench, id), "{id}");
            assert!(bench.inst(id).ui.edit.is_none());
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert_eq!(
                row_model(bench.inst(id), SupplyField::Voltage).text,
                reported
            );

            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
            assert_eq!(row_model(mixed.inst(id), SupplyField::Voltage).text, "--");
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
