//! The Settings section of a supply page, below Protection: a row per setting the supply declares
//! (`SupplyInfo::settings`). A number or a level is stepped or typed as a protection value is:
//! nothing is sent until apply or Enter, and a sent value stays amber until the supply reports
//! it. A toggle is a switch that sends the opposite of what the supply reports, at once.

use eframe::egui::{Align, Layout, Rect, Ui, UiBuilder, vec2};

use super::instrument::SupplyInstrument;
use super::pending::{self, Pending};
use super::setpoint::{self, BUTTONS_WIDTH, LABEL_GAP, RowModel, VALUE_SLOT};
use super::side::{HEADER_ROW, SECTION_END, mono, value_color};
use super::values::{self, StepSize, step_size};
use super::{not_available, paint_from, sendable, write_blocked};
use crate::app::instrument::Shell;
use crate::kinds::supply::{SettingKind, SettingSpec, SupplyAction};
use crate::ui::console::controls::{self, Stepped, ValueSpec, tip};
use crate::ui::console::theme::{self, UI, palette};
use crate::ui::console::widgets::{KV_LABEL, Rows, section_header, slot};

/// A row of the section: the small stepper and the buttons beside it are 22 high.
const ROW: f32 = 26.0;
/// Width of the minus and of the plus part of the small stepper.
const STEPPER_SIDE: f32 = 18.0;
/// The bare switch of `controls::switch`.
const SWITCH_WIDTH: f32 = 28.0;
/// What a row shows for a value without data.
const NO_DATA: &str = "--";

/// The name of the control of `setting`: `supply.setting.<key>`.
pub(crate) fn name(setting: &SettingSpec) -> String {
    format!("supply.setting.{}", setting.key)
}

/// The section in the next rows of the column: its header, then a row per setting of the
/// supply, each with its label in the slot of a Device row's label and its control after it.
pub(crate) fn show(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    rows: &mut Rows,
) {
    section_header(ui, rows.next(HEADER_ROW), "Settings", None);
    for (index, setting) in inst.info().settings.iter().enumerate() {
        let rect = rows.next(ROW);
        label(ui, rect, setting, inst.live());
        let left = rect.left() + KV_LABEL + LABEL_GAP;
        let place = Rect::from_x_y_ranges(left..=rect.right(), rect.y_range());
        match setting.kind {
            SettingKind::Toggle => toggle(inst, shell, ui, index, setting, place),
            SettingKind::Number { .. } | SettingKind::Level { .. } => {
                number(inst, shell, ui, index, setting, rect, place);
            }
        }
    }
    rows.next(SECTION_END);
}

/// The label of `setting` in the label slot of `rect`, faded while the supply is not live, as
/// the labels of Protection.
fn label(ui: &mut Ui, rect: Rect, setting: &SettingSpec, live: bool) {
    let p = palette();
    let slot = Rect::from_min_size(rect.min, vec2(KV_LABEL, rect.height()));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.setting.label", setting.key))
            .max_rect(slot),
    );
    if !live {
        child.disable();
    }
    let font = theme::font(UI, 12.0);
    let galley = controls::fitted(&child, setting.label, font, p.text3, KV_LABEL);
    paint_from(&child, slot, galley);
}

/// What the row of the setting `index`, a number or a level, shows; `None` for a toggle and for
/// an index the supply lacks.
pub(crate) fn row_model(supply: &SupplyInstrument, index: usize) -> Option<RowModel> {
    let spec = supply.setting_spec(index)?;
    let reported = supply.setting_value(index).unwrap_or(f64::NAN);
    let state = &supply.ui;
    let active = state.active_setting == Some(index);
    let model = setpoint::model(
        write_blocked(supply),
        &spec,
        state.setting(index),
        reported,
        active,
    );
    Some(model)
}

/// A number or a level in `place`, the part of its row `rect` after the label: the small stepper
/// with the apply and discard buttons of a stepped value, as a setpoint row has them. Disabled
/// unless the supply is writable. A supply whose data lacks the value shows "not available".
fn number(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    index: usize,
    setting: &SettingSpec,
    rect: Rect,
    place: Rect,
) {
    if inst.data.is_some() && inst.setting_value(index).is_none() {
        not_available(ui, place);
        return;
    }
    let (Some(spec), Some(model)) = (inst.setting_spec(index), row_model(inst, index)) else {
        return;
    };
    let name = name(setting);
    let writable = inst.writable();
    let is_open = |inst: &SupplyInstrument| {
        let edit = &inst.ui.edit;
        edit.as_ref().is_some_and(|edit| edit.name == name)
    };
    let was_open = is_open(inst);
    // A press outside the row's controls, from its label to its discard button, ends the active
    // setting.
    let width = place.left() - rect.left() + 2.0 * STEPPER_SIDE + VALUE_SLOT + BUTTONS_WIDTH;
    let controls = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let (pressed_outside, now, modifiers) = setpoint::row_input(ui, controls);
    if pressed_outside && inst.ui.active_setting == Some(index) {
        inst.ui.active_setting = None;
    }

    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(&name)
            .max_rect(place)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 0.0;
    if !writable {
        child.disable();
    }
    let parse = |text: &str| values::typed(text, &spec);
    let value = ValueSpec {
        text: &model.text,
        edit_text: &model.edit_text,
        pending: model.amber,
        parse: &parse,
    };
    let edit = &mut inst.ui.edit;
    match controls::stepper(&mut child, &name, value, VALUE_SLOT, true, edit) {
        Stepped::Step(steps) => step(inst, index, steps, step_size(modifiers)),
        Stepped::Value(value) => send_typed(inst, shell, index, value, now),
        Stepped::None => {}
    }
    let open = is_open(inst);
    if writable && open && !was_open {
        inst.ui.active_setting = Some(index);
        inst.ui.active = None;
    }
    let mut parts = vec![
        controls::id(&name).with("minus"),
        controls::id(&name).with("plus"),
    ];
    if !open {
        parts.push(controls::id(&name).with("value"));
    }
    tip(&child, &parts, Some(&model.step_tip));

    // Apply and discard, from the state after the stepper.
    let Some(model) = row_model(inst, index) else {
        return;
    };
    if !model.buttons || was_open {
        return;
    }
    let (applied, discarded) = setpoint::buttons(&mut child, &name, &model);
    if applied {
        apply(inst, shell, index, now);
    }
    if discarded {
        discard(inst, index);
    }
}

/// A toggle in `place`: a switch while the supply reports it, enabled while the supply is
/// writable; a click sends the opposite of what the supply reports, and nothing is amber. "--"
/// without data, "not available" where the data lacks it.
fn toggle(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    index: usize,
    setting: &SettingSpec,
    place: Rect,
) {
    if inst.data.is_none() {
        let galley = controls::fitted(ui, NO_DATA, mono(), value_color(false), place.width());
        paint_from(ui, place, galley);
        return;
    }
    let Some(value) = inst.setting_value(index) else {
        not_available(ui, place);
        return;
    };
    let on = value != 0.0;
    let name = name(setting);
    let switch = Rect::from_x_y_ranges(place.left()..=place.left() + SWITCH_WIDTH, place.y_range());
    let writable = inst.writable();
    slot(
        ui,
        switch,
        ("supply.side.setting", setting.key),
        writable,
        |ui| {
            let clicked = controls::switch(ui, &name, "", on).clicked();
            if clicked && writable {
                let value = if on { 0.0 } else { 1.0 };
                inst.act(shell, SupplyAction::Setting { index, value });
            }
        },
    );
    tip(ui, &[controls::id(&name)], write_blocked(inst));
}

// The four operations on a setting that is a number or a level, as on a field (`step_field`,
// `apply_field`, `send_typed` and `discard_field` in `mod.rs`): the three that lead to a write do
// nothing unless the supply is writable; discard needs it live.

/// Steps the shown value of the setting `index` (`pending::step`) and makes it the setting Enter
/// and Esc act on. Sends nothing; nothing for a setting the supply does not report.
pub(crate) fn step(inst: &mut SupplyInstrument, index: usize, steps: i32, size: StepSize) {
    if !inst.writable() {
        return;
    }
    let (Some(spec), Some(reported)) = (inst.setting_spec(index), inst.setting_value(index)) else {
        return;
    };
    let stepped = pending::step(inst.ui.setting(index), reported, steps, size, &spec);
    inst.ui.set_setting(index, stepped);
    inst.ui.active_setting = Some(index);
    inst.ui.active = None;
}

/// `Edited` becomes `Sent` and its `SupplyAction::Setting` goes out. Nothing in any other state.
pub(crate) fn apply(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, index: usize, now: f64) {
    if !inst.writable() {
        return;
    }
    if let Some(Pending::Edited(value)) = inst.ui.setting(index) {
        send_checked(inst, shell, index, value, now);
    }
}

/// A typed value of the setting `index`: sent at once, state `Sent`, as `send_typed` sends a
/// field's.
pub(crate) fn send_typed(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    index: usize,
    value: f64,
    now: f64,
) {
    if !inst.writable() {
        return;
    }
    send_checked(inst, shell, index, value, now);
}

/// Drops an `Edited` value of the setting `index`; a `Sent` one stays.
pub(crate) fn discard(inst: &mut SupplyInstrument, index: usize) {
    if !inst.live() {
        return;
    }
    if matches!(inst.ui.setting(index), Some(Pending::Edited(_))) {
        inst.ui.set_setting(index, None);
    }
}

/// Sends `value` for the setting `index` if it passes `sendable` with the setting's spec: then
/// `Sent`. If not, nothing is sent and an `Edited` value is dropped; a `Sent` one keeps its 3 s
/// check.
fn send_checked(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    index: usize,
    value: f64,
    now: f64,
) {
    let Some(spec) = inst.setting_spec(index) else {
        return;
    };
    let pending = match sendable(value, &spec) {
        Some(value) => {
            inst.act(shell, SupplyAction::Setting { index, value });
            Some(Pending::Sent { value, at: now })
        }
        None => match inst.ui.setting(index) {
            sent @ Some(Pending::Sent { .. }) => sent,
            _ => None,
        },
    };
    inst.ui.set_setting(index, pending);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Key, Modifiers, Rect};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::kinds::supply::SupplyField;
    use crate::ui::console::supply::tests::{pending, setting_controls, warnings};
    use crate::ui::console::testing::{
        Bench, Driver, FRAME_DT, SCALES, SIZES, TEST_PSU, TEST_SETTINGS, assert_region_fits,
        key_event, supply_ids,
    };
    use crate::ui::console::widgets::NOT_CONNECTED;

    /// The made-up supply with a setting of each kind, and its settings by their index.
    const ID: &str = "test-psu";
    const LVP: usize = 0;
    const ALARM: usize = 1;
    const BRIGHTNESS: usize = 2;
    const METERING: usize = 3;

    /// The made-up supply's page at 1440 x 900 in `states`.
    fn open(states: &[DemoState]) -> Bench {
        assert_eq!(TEST_PSU.id, ID);
        Bench::with_extra(&TEST_PSU, [1440.0, 900.0], states)
    }

    /// The control of the setting `index` of the made-up supply.
    fn control(index: usize) -> String {
        name(&TEST_SETTINGS[index])
    }

    fn pending_of(bench: &Bench, index: usize) -> Option<Pending> {
        bench.inst(ID).ui.setting(index)
    }

    /// The text the row of the setting `index` shows.
    fn text_of(bench: &Bench, index: usize) -> String {
        let model = row_model(bench.inst(ID), index);
        model
            .unwrap_or_else(|| panic!("setting {index} has no stepper"))
            .text
    }

    /// The supply reports `value` for the setting `index`, as the `f32` a driver reads.
    fn report(bench: &mut Bench, index: usize, value: f64) {
        let data = bench.inst_mut(ID).data.as_mut().expect("data");
        data.settings[index].value = f64::from(value as f32);
    }

    /// The rects of the text `text` painted in the side column.
    fn all_in_side(bench: &Bench, text: &str) -> Vec<Rect> {
        let side = bench.rect("supply.region.side");
        let painted = bench.painted_rects().into_iter();
        let found = painted.filter(|(painted, rect)| painted == text && side.contains_rect(*rect));
        found.map(|(_, rect)| rect).collect()
    }

    /// The rect of the text `text` painted in the side column, the only one there.
    fn in_side(bench: &Bench, text: &str) -> Rect {
        let found = all_in_side(bench, text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        found[0]
    }

    fn nothing_sent(bench: &mut Bench) {
        assert_eq!(bench.sent_to(ID), Vec::<String>::new());
    }

    #[test]
    fn only_a_supply_with_settings_has_the_section_between_protection_and_connection() {
        for id in supply_ids() {
            let bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let declares = !bench.inst(id).info().settings.is_empty();
            let shown = all_in_side(&bench, "SETTINGS").len();
            assert_eq!(shown, usize::from(declares), "{id}");
        }

        let bench = open(&[]);
        let protection = in_side(&bench, "PROTECTION");
        let section = in_side(&bench, "SETTINGS");
        let connection = in_side(&bench, "CONNECTION");
        assert!(protection.bottom() < section.top(), "{section:?}");
        // A row per setting, in their order, its control right of its label in its row.
        let mut above = section.bottom();
        for (index, setting) in TEST_SETTINGS.iter().enumerate() {
            let label = in_side(&bench, setting.label);
            assert!(label.top() >= above, "{}: {label:?}", setting.label);
            let control = bench.rect(&control(index));
            assert!(control.left() > label.right(), "{}", setting.label);
            let off = (control.center().y - label.center().y).abs();
            assert!(off < 1.0, "{}: {control:?} {label:?}", setting.label);
            above = control.bottom().max(label.bottom());
        }
        assert!(above < connection.top(), "{above} {connection:?}");
        // Each control starts where the one above it starts.
        let lefts: Vec<f32> = (0..4)
            .map(|index| bench.rect(&control(index)).left())
            .collect();
        assert!(lefts.iter().all(|left| *left == lefts[0]), "{lefts:?}");

        // What the supply reports, in each setting's unit and decimals.
        let texts: Vec<String> = (0..3).map(|index| text_of(&bench, index)).collect();
        assert_eq!(texts, ["3.30 V", "60 \u{00B0}C", "7"]);
        assert_eq!(row_model(bench.inst(ID), METERING), None);
        assert_eq!(row_model(bench.inst(ID), 4), None);
    }

    #[test]
    fn a_stepped_setting_is_amber_and_goes_out_on_apply_until_the_supply_reports_it() {
        let mut bench = open(&[]);
        let apply = format!("{}.apply", control(LVP));
        let discard = format!("{}.discard", control(LVP));
        assert!(!bench.shown(&apply));
        bench.click_part(&control(LVP), "plus");
        let row = row_model(bench.inst(ID), LVP).unwrap();
        let shown = (row.text.as_str(), row.amber, row.buttons, row.active);
        assert_eq!(shown, ("3.40 V", true, true, true));
        assert_eq!(row.apply_tip, "Send 3.40 V (Enter)");
        assert!(bench.shown(&apply) && bench.shown(&discard));
        nothing_sent(&mut bench);

        bench.wait(1.0);
        bench.click(&apply);
        assert_eq!(bench.sent_to(ID), ["SetSetting(0, 3.4)"]);
        let row = row_model(bench.inst(ID), LVP).unwrap();
        assert_eq!((row.amber, row.buttons), (true, false));
        bench.frame();
        assert!(!bench.shown(&apply));
        // The supply reports it: confirmed, without a warning.
        report(&mut bench, LVP, 3.4);
        bench.frame();
        assert_eq!(pending_of(&bench, LVP), None);
        assert!(!row_model(bench.inst(ID), LVP).unwrap().amber);
        assert_eq!(warnings(&bench), Vec::<String>::new());

        // Discard drops a step and sends nothing.
        let mut bench = open(&[]);
        bench.click_part(&control(ALARM), "minus");
        assert_eq!(text_of(&bench, ALARM), "59 \u{00B0}C");
        bench.wait(1.0);
        bench.click(&format!("{}.discard", control(ALARM)));
        assert_eq!(pending_of(&bench, ALARM), None);
        nothing_sent(&mut bench);
    }

    #[test]
    fn enter_and_escape_act_on_the_field_or_the_setting_stepped_last() {
        let mut bench = open(&[]);
        bench.click_part(&control(ALARM), "plus");
        bench.key(Key::Enter);
        assert_eq!(bench.sent_to(ID), ["SetSetting(1, 61.0)"]);

        let mut bench = open(&[]);
        bench.click_part(&control(BRIGHTNESS), "minus");
        bench.wait(1.0);
        // A field stepped after the setting takes Enter and Esc from it.
        bench.click_step(ID, SupplyField::Voltage, "plus");
        let ui = &bench.inst(ID).ui;
        let active = (ui.active, ui.active_setting);
        assert_eq!(active, (Some(SupplyField::Voltage), None));
        bench.key(Key::Escape);
        assert_eq!(pending(&bench, ID, SupplyField::Voltage), None);
        let brightness = pending_of(&bench, BRIGHTNESS);
        assert!(matches!(brightness, Some(Pending::Edited(_))));
        // Released, so that the next press is no repeat.
        bench.step(vec![key_event(Key::Escape, false)], FRAME_DT);
        // And a setting stepped after a field takes them back.
        bench.wait(1.0);
        bench.click_step(ID, SupplyField::Current, "plus");
        bench.wait(1.0);
        bench.click_part(&control(BRIGHTNESS), "minus");
        let ui = &bench.inst(ID).ui;
        assert_eq!((ui.active, ui.active_setting), (None, Some(BRIGHTNESS)));
        assert_eq!(text_of(&bench, BRIGHTNESS), "5");
        bench.key(Key::Escape);
        assert_eq!(pending_of(&bench, BRIGHTNESS), None);
        assert!(pending(&bench, ID, SupplyField::Current).is_some());
        bench.key(Key::Enter);
        nothing_sent(&mut bench);

        // A press outside its row ends the setting Enter acts on.
        let mut bench = open(&[]);
        bench.click_part(&control(ALARM), "plus");
        bench.wait(1.0);
        bench.click_at(bench.rect("supply.region.trend").center());
        assert_eq!(bench.inst(ID).ui.active_setting, None);
        bench.key(Key::Enter);
        nothing_sent(&mut bench);
        let alarm = pending_of(&bench, ALARM);
        assert!(matches!(alarm, Some(Pending::Edited(_))));
    }

    #[test]
    fn a_typed_setting_goes_out_on_enter_only_inside_its_bounds() {
        for (index, text, sent) in [
            (ALARM, "75", Some("SetSetting(1, 75.0)")),
            (ALARM, "30", Some("SetSetting(1, 30.0)")),
            (ALARM, "29", None),
            (ALARM, "91", None),
            // The LVP goes up to the 15 V the supply reports, below its own 20 V, and from 1 V.
            (LVP, "15", Some("SetSetting(0, 15.0)")),
            (LVP, "4.567 V", Some("SetSetting(0, 4.57)")),
            (LVP, "15.01", None),
            (LVP, "0.5", None),
            (BRIGHTNESS, "10", Some("SetSetting(2, 10.0)")),
            (BRIGHTNESS, "0", Some("SetSetting(2, 0.0)")),
            (BRIGHTNESS, "11", None),
            (BRIGHTNESS, "abc", None),
        ] {
            let mut bench = open(&[]);
            bench.type_into(&control(index), text);
            bench.frames(2);
            let expected: Vec<String> = sent.into_iter().map(String::from).collect();
            assert_eq!(bench.sent_to(ID), expected, "{text}");
            let state = pending_of(&bench, index);
            match sent {
                Some(_) => assert!(matches!(state, Some(Pending::Sent { .. })), "{text}"),
                // Refused: nothing pending, the field stays open and is marked.
                None => {
                    assert_eq!(state, None, "{text}");
                    let edit = bench.inst(ID).ui.edit.as_ref();
                    assert!(edit.is_some_and(|edit| edit.invalid), "{text}");
                }
            }
        }
    }

    #[test]
    fn a_sent_setting_the_supply_does_not_report_falls_back_after_3_s_with_one_warning() {
        let mut bench = open(&[]);
        bench.type_into(&control(ALARM), "75");
        bench.frames(2);
        assert_eq!(bench.sent_to(ID), ["SetSetting(1, 75.0)"]);
        bench.wait(1.0);
        let alarm = pending_of(&bench, ALARM);
        assert!(matches!(alarm, Some(Pending::Sent { .. })));
        assert_eq!(text_of(&bench, ALARM), "75 \u{00B0}C");
        bench.wait(2.5);
        bench.frame();
        assert_eq!(pending_of(&bench, ALARM), None);
        assert_eq!(text_of(&bench, ALARM), "60 \u{00B0}C");
        let warned = "TEST did not confirm the Alarm at 75 \u{00B0}C within 3 s";
        assert_eq!(warnings(&bench), [warned]);
        bench.wait(5.0);
        assert_eq!(warnings(&bench), [warned]);
    }

    #[test]
    fn a_toggle_sends_the_opposite_of_what_the_supply_reports_and_is_never_amber() {
        let mut bench = open(&[]);
        bench.click(&control(METERING));
        assert_eq!(bench.sent_to(ID), ["SetSetting(3, 0.0)"]);
        assert_eq!(pending_of(&bench, METERING), None);
        // It shows what the supply reports, not what was sent.
        bench.wait(1.0);
        bench.click(&control(METERING));
        assert_eq!(bench.sent_to(ID), ["SetSetting(3, 0.0)"]);
        report(&mut bench, METERING, 0.0);
        bench.wait(1.0);
        bench.click(&control(METERING));
        assert_eq!(bench.sent_to(ID), ["SetSetting(3, 1.0)"]);

        // Not connected: off, and its hover text says why.
        let mut bench = open(&[DemoState::SupplyOff]);
        bench.click(&control(METERING));
        nothing_sent(&mut bench);
        let at = bench.rect(&control(METERING)).center();
        let texts = bench.hover_texts(at);
        assert!(texts.iter().any(|text| text == NOT_CONNECTED), "{texts:?}");
    }

    #[test]
    fn a_level_steps_by_one_and_stops_at_its_maximum() {
        let mut bench = open(&[]);
        bench.click_part(&control(BRIGHTNESS), "plus");
        assert_eq!(text_of(&bench, BRIGHTNESS), "8");
        bench.hold_modifiers(Modifiers::SHIFT);
        bench.wait(1.0);
        bench.click_part(&control(BRIGHTNESS), "plus");
        assert_eq!(text_of(&bench, BRIGHTNESS), "10");
        bench.wait(1.0);
        bench.click_part(&control(BRIGHTNESS), "minus");
        assert_eq!(text_of(&bench, BRIGHTNESS), "0");

        // A maximum the supply reports lowers it.
        let mut bench = open(&[]);
        let data = bench.inst_mut(ID).data.as_mut().unwrap();
        data.settings[BRIGHTNESS].max = Some(8.0);
        bench.frame();
        bench.hold_modifiers(Modifiers::SHIFT);
        bench.click_part(&control(BRIGHTNESS), "plus");
        assert_eq!(text_of(&bench, BRIGHTNESS), "8");

        // The hover text of the steps, with the unit where the setting has one.
        let bench = open(&[]);
        let tip = |index| row_model(bench.inst(ID), index).unwrap().step_tip;
        assert_eq!(tip(BRIGHTNESS), "Click 1, Shift 10, Alt 1");
        assert_eq!(tip(LVP), "Click 0.1 V, Shift 1 V, Alt 0.01 V");
        let alarm = "Click 1 \u{00B0}C, Shift 10 \u{00B0}C, Alt 1 \u{00B0}C";
        assert_eq!(tip(ALARM), alarm);
    }

    #[test]
    fn a_setting_the_supply_does_not_report_reads_not_available() {
        let mut bench = open(&[]);
        let data = bench.inst_mut(ID).data.as_mut().unwrap();
        data.settings[LVP].value = f64::NAN;
        // A read without the toggle's value at all.
        data.settings.truncate(METERING);
        bench.frame();
        for index in [LVP, METERING] {
            assert!(!bench.shown(&control(index)), "{index}");
        }
        assert!(bench.shown(&control(ALARM)) && bench.shown(&control(BRIGHTNESS)));
        let missing = all_in_side(&bench, "not available");
        for label in ["LVP", "Metering"] {
            let label = in_side(&bench, label);
            let in_its_row = missing.iter().any(|rect| {
                rect.left() > label.right() && label.y_range().contains(rect.center().y)
            });
            assert!(in_its_row, "{label:?} {missing:?}");
        }
        // Nothing to step, nothing sent.
        bench.with_supply(ID, |inst, _| step(inst, LVP, 1, StepSize::Normal));
        assert_eq!(pending_of(&bench, LVP), None);
        nothing_sent(&mut bench);

        // Before the first data every row reads "--", and the toggle has no switch.
        let mut bench = open(&[]);
        bench.inst_mut(ID).data = None;
        bench.frame();
        for index in [LVP, ALARM, BRIGHTNESS] {
            assert_eq!(text_of(&bench, index), "--", "{index}");
        }
        assert!(!bench.shown(&control(METERING)));
        let label = in_side(&bench, "Metering");
        let dashes = all_in_side(&bench, "--").into_iter();
        let mut in_its_row = dashes.filter(|rect| label.y_range().contains(rect.center().y));
        assert!(in_its_row.next().is_some(), "{label:?}");
    }

    #[test]
    fn the_instrument_sends_no_setting_the_supply_lacks_or_does_not_take() {
        let mut bench = open(&[]);
        for (index, value) in [
            (4, 1.0),
            // Above the 15 V the supply reports, below the setting's own minimum.
            (LVP, 15.5),
            (LVP, 0.5),
            (ALARM, f64::NAN),
            (BRIGHTNESS, 7.5),
            (METERING, 0.5),
        ] {
            let action = SupplyAction::Setting { index, value };
            bench.with_supply(ID, |inst, shell| inst.act(shell, action));
            assert_eq!(bench.sent_to(ID), Vec::<String>::new(), "{action:?}");
        }
        for (index, value, sent) in [
            (LVP, 15.0, "SetSetting(0, 15.0)"),
            (BRIGHTNESS, 0.0, "SetSetting(2, 0.0)"),
            (METERING, 1.0, "SetSetting(3, 1.0)"),
        ] {
            let action = SupplyAction::Setting { index, value };
            bench.with_supply(ID, |inst, shell| inst.act(shell, action));
            assert_eq!(bench.sent_to(ID), [sent], "{action:?}");
        }

        // Readings only: nothing, also from the four operations.
        let mut bench = open(&[DemoState::SupplyLocked]);
        let action = SupplyAction::Setting {
            index: METERING,
            value: 0.0,
        };
        bench.with_supply(ID, |inst, shell| {
            inst.act(shell, action);
            step(inst, ALARM, 1, StepSize::Normal);
            send_typed(inst, shell, ALARM, 50.0, 0.0);
            apply(inst, shell, ALARM, 0.0);
        });
        nothing_sent(&mut bench);
        assert_eq!(pending_of(&bench, ALARM), None);
    }

    #[test]
    fn leaving_the_page_drops_a_stepped_setting_and_the_end_of_the_connection_every_one() {
        let mut bench = open(&[]);
        bench.click_part(&control(ALARM), "plus");
        bench.wait(1.0);
        bench.type_into(&control(LVP), "5");
        bench.frames(2);
        assert_eq!(bench.sent_to(ID), ["SetSetting(0, 5.0)"]);
        bench.app.selected = AppTab::Logs;
        bench.frame();
        bench.app.selected = AppTab::Device(TEST_PSU.id);
        bench.frame();
        assert_eq!(pending_of(&bench, ALARM), None);
        let lvp = pending_of(&bench, LVP);
        assert!(matches!(lvp, Some(Pending::Sent { .. })));
        assert_eq!(bench.inst(ID).ui.active_setting, None);

        bench.deliver_connection(ID, ConnectionState::Disconnected);
        bench.frames(2);
        assert_eq!(pending_of(&bench, LVP), None);
        assert_eq!(warnings(&bench), Vec::<String>::new());
        nothing_sent(&mut bench);
    }

    #[test]
    fn the_section_fits_the_column_in_every_state_at_every_size_and_scale() {
        use DemoState::*;
        let region = "supply.region.side";
        for states in [
            &[][..],
            &[SupplyWide][..],
            &[SupplyOff][..],
            &[SupplyPending][..],
            &[SupplyWide, SupplyPending][..],
            &[SupplyLocked][..],
            &[SupplyWide, SupplyPending, SupplyLocked][..],
        ] {
            for size in SIZES {
                for scale in SCALES {
                    let mut bench = Bench::with_extra_at(&TEST_PSU, size, states, scale);
                    let at = format!("{}x{}, scale {scale}", size[0], size[1]);
                    let what = format!("{at} {states:?}");
                    let mut names = setting_controls(bench.inst(ID));
                    assert!(names.len() >= TEST_SETTINGS.len(), "{what}: {names:?}");
                    names.extend(["supply.side.connect", "supply.buzzer"].map(String::from));
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    assert_region_fits(&mut bench, region, &names, &what);
                    // The Device section's buzzer, the lowest control, stays inside the column.
                    let bottom = bench.rect(region).bottom();
                    let lowest = bench.rect("supply.buzzer").bottom();
                    assert!(lowest < bottom, "{what}: {lowest} reaches {bottom}");
                }
            }
        }
    }
}
