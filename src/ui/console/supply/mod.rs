//! The supply page, one for every supply of the device list. It draws the state of its supply
//! instrument and asks the supply's contract (`SupplyInfo`, `SupplyData`) what to show.

pub mod csv;
pub mod header;
pub mod instrument;
pub mod layout;
pub mod memory;
pub mod pending;
pub mod readouts;
pub mod sequence;
pub mod setpoint;
pub mod settings;
pub mod side;
pub mod trend;
pub mod values;

use eframe::egui::{self, Color32, Context, Event, FontId, Frame, Key, Rect, Ui};

use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::kinds::supply::{
    FieldSpec, Regulation, SupplyAction, SupplyData, SupplyField, SupplyInfo,
};
use crate::ui::console::controls::{self, Edit};
use crate::ui::console::tab_bar::{self, TabSummary, chip};
use crate::ui::console::theme::{self, UI, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind, Edges, region};
// The page's modules take these through `super::`.
use crate::ui::console::widgets::{NOT_CONNECTED, paint_from};
use instrument::SupplyInstrument;
use pending::Pending;
use values::StepSize;

/// Session state of one supply page. Not saved.
#[derive(Debug, Default)]
pub struct SupplyUi {
    /// The value being typed, if any.
    pub edit: Option<Edit>,
    /// Values the supply has not confirmed, by `SupplyField::index`.
    pub pending: [Option<Pending>; 5],
    /// The field Enter and Esc act on: the one stepped or opened last. Never together with
    /// `active_setting`.
    pub active: Option<SupplyField>,
    /// Values of settings the supply has not confirmed, by their index in `SupplyInfo::settings`;
    /// `setting` and `set_setting` read and write it.
    pub setting_pending: Vec<Option<Pending>>,
    /// The setting Enter and Esc act on, when it was stepped or opened last. Never together with
    /// `active`.
    pub active_setting: Option<usize>,
    /// The pass in which the page was drawn last (`Context::cumulative_pass_nr`).
    pub shown_in: Option<u64>,
    /// The egui time of the last click on the output switch, also of one that sent nothing.
    pub output_clicked: Option<f64>,
    /// The egui time at which the page last switched the output on: `SupplyAction::Output(true)`,
    /// which goes to the worker as `Write::Output(true)`.
    pub switched_on: Option<f64>,
    /// The memory tile (counted from 0) armed by a first click, and the egui time of that click.
    pub armed: Option<(usize, f64)>,
    /// The egui time of the click that armed Unlock, while it is armed.
    pub unlock_armed: Option<f64>,
    /// The egui time of the last click on Record / Stop recording, also of one that did nothing.
    pub record_clicked: Option<f64>,
    /// The egui time of the last click on the sequence's Start, Pause / Resume and Next, in that
    /// order, also of one that did nothing (`sequence::run_click`).
    pub run_clicked: [Option<f64>; 3],
    /// What the trend shows: V + I or power. Kept by `leave` and `reset`.
    pub trend: trend::TrendMode,
    /// How far back the trend reaches. Kept by `leave` and `reset`.
    pub window: trend::TrendWindow,
    /// The sequence drawer is open: under the trend while the trend keeps `layout::MIN_TREND`.
    /// Kept by `leave` and `reset`.
    pub sequence_open: bool,
    /// The program of the sequence drawer. Kept by `leave` and `reset`.
    pub sequence: sequence::Editor,
}

impl SupplyUi {
    /// A sequence or a recall decides the voltage and the current anew: their pending values go,
    /// `Edited` or `Sent`, without a warning, their text field closes and neither stays the
    /// active field. A sent value they replace would be logged as not confirmed although the
    /// supply took it.
    pub fn end_setpoints(&mut self) {
        for field in [SupplyField::Voltage, SupplyField::Current] {
            self.pending[field.index()] = None;
            let name = format!("supply.set.{}", field.key());
            if self.edit.as_ref().is_some_and(|edit| edit.name == name) {
                self.edit = None;
            }
            if self.active == Some(field) {
                self.active = None;
            }
        }
    }

    /// The page was not shown: drop what is not sent (text, `Edited` values of fields and settings,
    /// the active field or setting) and disarm the memory tile and Unlock. The times of the output
    /// switch stay: they are no pending input.
    pub fn leave(&mut self) {
        self.edit = None;
        self.armed = None;
        self.unlock_armed = None;
        for pending in self.pending.iter_mut().chain(&mut self.setting_pending) {
            if matches!(pending, Some(Pending::Edited(_))) {
                *pending = None;
            }
        }
        self.active = None;
        self.active_setting = None;
    }

    /// The page is drawn in the pass `pass`. If it was not drawn in the pass before, it was left:
    /// `leave`. The first show drops nothing: the demo states put pending values and an armed tile
    /// into the state before any frame ran.
    pub fn begin_show(&mut self, pass: u64) {
        if !widgets::shown_before(self.shown_in, pass) {
            self.leave();
        }
        self.shown_in = Some(pass);
    }

    /// The connection ended: drop the text, every pending value, the active field or setting, the
    /// times of the output switch, the armed tile and the arming of Unlock. `shown_in`, the
    /// trend's mode and window and the sequence drawer with its program stay.
    pub fn reset(&mut self) {
        self.armed = None;
        self.unlock_armed = None;
        self.edit = None;
        self.pending = [None; 5];
        self.setting_pending.clear();
        self.active = None;
        self.active_setting = None;
        self.output_clicked = None;
        self.switched_on = None;
    }

    /// The value of the setting `index` that the supply has not confirmed, if any.
    pub fn setting(&self, index: usize) -> Option<Pending> {
        self.setting_pending.get(index).copied().flatten()
    }

    /// `pending` as the value of the setting `index` that the supply has not confirmed.
    pub fn set_setting(&mut self, index: usize, pending: Option<Pending>) {
        if index >= self.setting_pending.len() {
            if pending.is_none() {
                return;
            }
            self.setting_pending.resize(index + 1, None);
        }
        self.setting_pending[index] = pending;
    }
}

/// The page of the supply `inst`: fixed regions, each in its own child `Ui`.
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    inst.ui.begin_show(ctx.cumulative_pass_nr());
    keys(inst, shell, ctx);
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect(), inst.ui.sequence_open);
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
                header::show(inst, shell, ui)
            });
            region(
                ui,
                r.readouts,
                "supply.region.readouts",
                p.bg1,
                none,
                |ui| readouts::show(inst, shell, ui, size),
            );
            let memory = "supply.region.memory";
            region(ui, r.memory, memory, p.bg1, top_and_bottom, |ui| {
                memory::show(inst, shell, ui)
            });
            region(ui, r.trend, "supply.region.trend", p.bg1, none, |ui| {
                trend::show(inst, shell, ui)
            });
            if let Some(drawer) = r.sequence {
                let top = Edges {
                    top: true,
                    ..Edges::default()
                };
                region(ui, drawer, "supply.region.sequence", p.bg1, top, |ui| {
                    sequence::show(inst, shell, ui)
                });
            }
            region(ui, r.side, "supply.region.side", p.bg1, left, |ui| {
                side::show(inst, shell, ui)
            });
        });
}

/// Enter and Esc of the page: apply and discard of the active field or setting, the one stepped
/// or opened last. An open list, or the keyboard with anything but a text field of the page's
/// steppers, ends the active field or setting, as it would end a keyboard focus: a stepped value
/// must not go out by an Enter meant for something else. The keys do nothing while a list is open
/// (egui closes it on Esc, and that Esc must not also discard a value), in the frame of a Tab
/// press and the frame after it (nothing has the focus yet when the page looks), while anything
/// has the keyboard or a text field of the page is open, in a frame in which a pointer button is
/// pressed (this runs before the rows see the press, which may end the active field), and for
/// repeats and presses with a modifier.
fn keys(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    let list_open = ctx.memory(|memory| memory.any_popup_open());
    let focused = ctx.memory(|memory| memory.focused()).is_some();
    let pointer_pressed = ctx.input(|input| input.pointer.any_pressed());
    let paused = shell.keys_paused;
    let state = &mut inst.ui;
    let typing = state.edit.is_some();
    if list_open || (focused && !typing) {
        state.active = None;
        state.active_setting = None;
    }
    if list_open || paused || focused || typing || pointer_pressed {
        return;
    }
    let (field, setting) = (state.active, state.active_setting);
    if field.is_none() && setting.is_none() {
        return;
    }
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
        match (key, field, setting) {
            (Key::Enter, Some(field), _) => apply_field(inst, shell, field, now),
            (Key::Escape, Some(field), _) => discard_field(inst, field),
            (Key::Enter, None, Some(index)) => settings::apply(inst, shell, index, now),
            (Key::Escape, None, Some(index)) => settings::discard(inst, index),
            _ => {}
        }
    }
}

fn output_chip(enabled: bool) -> Chip {
    if enabled {
        chip("ON", ChipKind::OkSolid)
    } else {
        chip("OFF", ChipKind::Neutral)
    }
}

/// The chip of a supply in readings only: the page's Unlock unlocks it.
const LOCKED_CHIP: &str = "R/O";

/// A supply's chips (R/O in readings only, its trips, its regulation mode if it reports one,
/// the output) and its readings with `decimals` (voltage, current, power).
fn supply_values(
    data: &SupplyData,
    decimals: [usize; 3],
    readings_only: bool,
) -> (Vec<Chip>, Vec<String>) {
    let mut chips = Vec::new();
    if readings_only {
        chips.push(chip(LOCKED_CHIP, ChipKind::Neutral));
    }
    if !data.trips.is_empty() {
        chips.push(chip(&data.trips.join(" | "), ChipKind::Bad));
    }
    if let Some(regulation) = &data.regulation {
        chips.push(match regulation {
            Regulation::Cv => chip("CV", ChipKind::Ok),
            Regulation::Cc => chip("CC", ChipKind::Warn),
            Regulation::Unknown(mode) => chip(mode, ChipKind::Neutral),
        });
    }
    chips.push(output_chip(data.output_on));
    let [volts, amps, watts] = decimals;
    (
        chips,
        vec![
            format!("{:.volts$} V", data.voltage),
            format!("{:.amps$} A", data.current),
            format!("{:.watts$} W", data.power),
        ],
    )
}

/// The chip of a trip in a tab too narrow for its bits, which the page shows.
const TRIP_CHIP: &str = "TRIP";

/// The tab of the supply `entry`: R/O while it is in readings only (`readings_only`), its
/// trips, regulation mode and output, and its readings with the decimals of `info`. With a trip
/// its short chips are R/O, `TRIP` in place of the trip's bits, and the output, without the
/// regulation mode.
pub fn summary(
    entry: &'static DeviceEntry,
    info: &SupplyInfo,
    connection: &ConnectionState,
    data: Option<&SupplyData>,
    readings_only: bool,
) -> TabSummary {
    let decimals = info.readout_decimals;
    let mut summary = tab_bar::summary(
        entry,
        connection,
        tab_bar::NOT_CONNECTED,
        data.map(|data| supply_values(data, decimals, readings_only)),
    );
    let tripped = data.filter(|data| !data.trips.is_empty());
    if let Some(data) = tripped.filter(|_| !summary.chips.is_empty()) {
        let mut short = Vec::new();
        if readings_only {
            short.push(chip(LOCKED_CHIP, ChipKind::Neutral));
        }
        short.push(chip(TRIP_CHIP, ChipKind::Bad));
        short.push(output_chip(data.output_on));
        summary.short_chips = Some(short);
    }
    summary
}

/// What the page shows in place of a part the supply lacks.
const NOT_AVAILABLE: &str = "not available";

/// The look of `NOT_AVAILABLE`: faded UI text.
fn not_available_look() -> (FontId, Color32) {
    (theme::font(UI, 12.0), palette().text3)
}

/// `NOT_AVAILABLE` from the left edge of `rect`, vertically centred.
fn not_available(ui: &Ui, rect: Rect) {
    let (font, color) = not_available_look();
    let galley = controls::fitted(ui, NOT_AVAILABLE, font, color, rect.width());
    paint_from(ui, rect, galley);
}

/// The hover text of a control that writes while a supply in readings only is live.
const LOCKED_TIP: &str = "Readings only: unlock control in the Connection section";

/// Why a control that writes does nothing now: the supply is not live (`NOT_CONNECTED`) or in
/// readings only (`LOCKED_TIP`); `None` while it is writable.
fn write_blocked(inst: &SupplyInstrument) -> Option<&'static str> {
    if !inst.live() {
        Some(NOT_CONNECTED)
    } else if !inst.writable() {
        Some(LOCKED_TIP)
    } else {
        None
    }
}

/// The hover text of a control that sets the voltage or the current while a sequence holds them.
const SEQUENCE_TIP: &str = "A sequence sets the voltage and current: stop it first";

/// Why the voltage and current setpoints, the memory tiles and their store buttons do nothing
/// now: `write_blocked`, or a sequence holds the setpoints (`SEQUENCE_TIP`).
fn setpoints_blocked(inst: &SupplyInstrument) -> Option<&'static str> {
    write_blocked(inst).or_else(|| inst.sequence_active().then_some(SEQUENCE_TIP))
}

/// Why `field` cannot be set now: `setpoints_blocked` for the voltage and the current,
/// `write_blocked` for a protection value, which a sequence leaves alone.
fn field_blocked(inst: &SupplyInstrument, field: SupplyField) -> Option<&'static str> {
    match field {
        SupplyField::Voltage | SupplyField::Current => setpoints_blocked(inst),
        SupplyField::Ovp | SupplyField::Ocp | SupplyField::Opp => write_blocked(inst),
    }
}

/// A click on Connect / Disconnect, in the header or in the Connection section ("What each
/// control does"): `Disconnect` while connected, nothing while connecting, else `Connect`.
pub(crate) fn connect_or_disconnect(inst: &mut SupplyInstrument, shell: &mut Shell<'_>) {
    let action = match inst.connection {
        ConnectionState::Connecting => return,
        ConnectionState::Connected => SupplyAction::Disconnect,
        ConnectionState::Disconnected | ConnectionState::Error(_) => SupplyAction::Connect,
    };
    inst.act(shell, action);
}

/// `value` as it may go out: finite, not below the minimum (zero for a field) and at most half a
/// resolution step above the limit (then the limit); `None` if not. Checked again here, where the
/// value is sent, whatever control produced it. A zero is `+0.0`.
fn sendable(value: f64, spec: &FieldSpec) -> Option<f64> {
    if !value.is_finite() || value < spec.min || (value - spec.max) / spec.resolution > 0.5 {
        return None;
    }
    let kept = value.min(spec.max);
    Some(if kept == 0.0 { 0.0 } else { kept })
}

/// Sends `value` as `field` if it passes `sendable`: then `Sent`. If not, nothing is sent and an
/// `Edited` value of the field is dropped; a `Sent` one keeps its 3 s check.
fn send_checked(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    field: SupplyField,
    value: f64,
    now: f64,
) {
    let spec = inst.spec(field);
    let slot = match sendable(value, &spec) {
        Some(value) => {
            inst.act(shell, SupplyAction::Set(field, value));
            Some(Pending::Sent { value, at: now })
        }
        None => match inst.ui.pending[field.index()] {
            sent @ Some(Pending::Sent { .. }) => sent,
            _ => None,
        },
    };
    inst.ui.pending[field.index()] = slot;
}

// The four operations on a field. The three that lead to a write do nothing unless the field can
// be set (`field_blocked`: the supply is live and not in readings only, and no sequence holds the
// voltage and current), so that no value of a locked supply becomes pending; discard needs it
// live.

/// Steps the shown value of `field` (`pending::step`) and makes it the active field. Sends nothing.
pub(crate) fn step_field(
    inst: &mut SupplyInstrument,
    field: SupplyField,
    steps: i32,
    size: StepSize,
) {
    if field_blocked(inst, field).is_some() {
        return;
    }
    let Some(reported) = inst.data.as_ref().map(|data| data.value(field)) else {
        return;
    };
    let spec = inst.spec(field);
    let slot = &mut inst.ui.pending[field.index()];
    *slot = pending::step(*slot, reported, steps, size, &spec);
    inst.ui.active = Some(field);
    inst.ui.active_setting = None;
}

/// `Edited` becomes `Sent` and its command goes out. Nothing in any other state. A value that is
/// not finite, below zero or more than half a resolution step above `inst.spec(..).max` is not
/// sent: the pending value is dropped (`sendable`).
pub(crate) fn apply_field(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    field: SupplyField,
    now: f64,
) {
    if field_blocked(inst, field).is_some() {
        return;
    }
    if let Some(Pending::Edited(value)) = inst.ui.pending[field.index()] {
        send_checked(inst, shell, field, value, now);
    }
}

/// A typed value: sent at once, state `Sent`. The caller has it from `values::typed`; a value that
/// fails the check of `apply_field` all the same is not sent; an `Edited` value of the field is
/// dropped, a `Sent` one stays.
pub(crate) fn send_typed(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    field: SupplyField,
    value: f64,
    now: f64,
) {
    if field_blocked(inst, field).is_some() {
        return;
    }
    send_checked(inst, shell, field, value, now);
}

/// Drops an `Edited` value; a `Sent` one stays.
pub(crate) fn discard_field(inst: &mut SupplyInstrument, field: SupplyField) {
    if !inst.live() {
        return;
    }
    let slot = &mut inst.ui.pending[field.index()];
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
    use crate::core::logging::LogLevel;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::devices::{fnb58, rigol};
    use crate::guards::{device_names, lines_naming, production_part_of, production_parts_under};
    use crate::kinds::supply::{ParamKind, SettingKind, SettingSpec, SupplyField, SupplyInfo};
    use crate::ui::console::controls;
    use crate::ui::console::supply::instrument::Control;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, SCALES, SIZES, TEST_PSU, focused, others,
        supply_benches, supply_ids, tab, toward_room,
    };
    use eframe::egui::{Id, Pos2, Rect, TextEdit};

    #[test]
    fn the_supply_page_and_the_supply_code_name_no_device() {
        let mut files = production_parts_under("src/ui/console/supply");
        files.extend(production_parts_under("src/kinds"));
        files.push(production_part_of("src/app/instrument.rs"));
        // The supply's instrument lives in the page's folder, so the scan reads it.
        let instrument = std::path::Path::new("src/ui/console/supply/instrument.rs");
        let scanned = files.iter().any(|(file, _)| file == instrument);
        assert!(scanned, "{instrument:?} is not scanned");

        // Every id, name and maker of the list, and every folder of a device.
        let names = device_names();
        assert!(!names.is_empty(), "the list names no device");
        let found = lines_naming(&files, &names);
        assert!(found.is_empty(), "names of devices:\n{}", found.join("\n"));
    }

    /// The demo setpoint of the supply `id`, the text and the command after one step up of the
    /// voltage.
    pub(super) fn up(id: &str) -> (f64, &'static str, &'static str) {
        match id {
            HM => (12.0, "12.10 V", "SetVoltage(12.1)"),
            IPS => (5.0, "5.10 V", "SetVoltage(5.1)"),
            _ => unreachable!("{id}"),
        }
    }

    pub(super) fn pending(bench: &Bench, id: &str, field: SupplyField) -> Option<Pending> {
        bench.inst(id).ui.pending[field.index()]
    }

    /// The messages of the log entries at `LogLevel::Warn`.
    pub(super) fn warnings(bench: &Bench) -> Vec<String> {
        let entries = bench.app.logs.entries().iter();
        let warned = entries.filter(|entry| entry.level == LogLevel::Warn);
        warned.map(|entry| entry.message.clone()).collect()
    }

    #[test]
    fn a_step_sends_nothing_apply_sends_it_and_the_report_confirms_it() {
        for id in REAL_SUPPLIES {
            let (set, _, command) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            bench.frames(3);
            assert!(matches!(
                pending(&bench, id, SupplyField::Voltage),
                Some(Pending::Edited(_))
            ));
            assert_eq!(bench.inst(id).ui.active, Some(SupplyField::Voltage));
            assert_eq!(bench.sent_to(id), Vec::<String>::new());

            let now = bench.ctx().input(|input| input.time);
            bench.with_supply(id, |inst, shell| {
                apply_field(inst, shell, SupplyField::Voltage, now)
            });
            bench.with_supply(id, |inst, shell| {
                apply_field(inst, shell, SupplyField::Voltage, now)
            }); // a second apply sends nothing
            assert_eq!(bench.sent_to(id), [command]);
            assert!(matches!(
                pending(&bench, id, SupplyField::Voltage),
                Some(Pending::Sent { .. })
            ));
            bench.frame();
            assert!(pending(&bench, id, SupplyField::Voltage).is_some());

            bench.report(id, SupplyField::Voltage, set + 0.1);
            bench.frame();
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None);
            assert_eq!(warnings(&bench), Vec::<String>::new());
        }
    }

    #[test]
    fn a_sent_value_the_supply_does_not_report_falls_back_after_3_s_with_one_warning() {
        for id in REAL_SUPPLIES {
            let (_, text, _) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            let now = bench.ctx().input(|input| input.time);
            bench.with_supply(id, |inst, shell| {
                apply_field(inst, shell, SupplyField::Voltage, now)
            });
            let _ = bench.sent_to(id);
            bench.wait(2.9);
            assert!(pending(&bench, id, SupplyField::Voltage).is_some());
            bench.wait(0.2);
            bench.frames(3);
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None);
            let name = bench.inst(id).entry.name;
            let expected = format!("{name} did not confirm the voltage setpoint {text} within 3 s");
            assert_eq!(warnings(&bench), [expected]);
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn losing_the_connection_drops_all_pending_values() {
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Ocp, 1, StepSize::Normal)
            });
            let now = bench.ctx().input(|input| input.time);
            bench.with_supply(id, |inst, shell| {
                apply_field(inst, shell, SupplyField::Ocp, now)
            });
            let _ = bench.sent_to(id);
            let lost = match id {
                HM => ConnectionState::Error("gone".into()),
                IPS => ConnectionState::Disconnected,
                _ => unreachable!("{id}"),
            };
            bench.deliver_connection(id, lost);
            bench.frame();
            let ui = &bench.inst(id).ui;
            assert!(
                ui.pending.iter().all(Option::is_none) && ui.active.is_none() && ui.edit.is_none()
            );
            bench.wait(3.5);
            assert_eq!(warnings(&bench), Vec::<String>::new());
            // Nothing works on a supply that is not live.
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            bench.with_supply(id, |inst, shell| {
                send_typed(inst, shell, SupplyField::Voltage, 3.3, 0.0)
            });
            assert!(bench.inst(id).ui.pending.iter().all(Option::is_none));
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn typed_values_go_out_at_once_and_supplies_do_not_share_pending_values() {
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        bench.with_supply(HM, |inst, shell| {
            send_typed(inst, shell, SupplyField::Current, 1.5, 0.0)
        });
        assert_eq!(bench.sent_to(HM), ["SetCurrent(1.5)"]);
        assert!(matches!(
            pending(&bench, HM, SupplyField::Current),
            Some(Pending::Sent { .. })
        ));
        bench.with_supply(HM, |inst, _| {
            step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
        });
        bench.with_supply(HM, |inst, _| discard_field(inst, SupplyField::Voltage));
        bench.with_supply(HM, |inst, _| discard_field(inst, SupplyField::Current)); // a sent value cannot be discarded
        assert_eq!(pending(&bench, HM, SupplyField::Voltage), None);
        assert!(pending(&bench, HM, SupplyField::Current).is_some());
        for other in others(HM) {
            let pending = &bench.inst(other).ui.pending;
            assert!(pending.iter().all(Option::is_none), "{other}");
            assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{other}");
        }

        let mut left = SupplyUi {
            pending: [
                Some(Pending::Edited(1.0)),
                Some(Pending::Sent {
                    value: 2.0,
                    at: 0.0,
                }),
                None,
                None,
                None,
            ],
            active: Some(SupplyField::Voltage),
            ..Default::default()
        };
        left.leave();
        assert_eq!(left.pending[0], None);
        assert!(left.pending[1].is_some() && left.active.is_none());
        left.reset();
        assert!(left.pending.iter().all(Option::is_none));
    }

    #[test]
    fn a_value_outside_the_limits_is_not_sent() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let spec = bench.inst(id).spec(SupplyField::Voltage);
            let max = spec.max; // 30 V; 36 V
            // One resolution step above the limit (0.01 V), and 99 V, or ten times the limit of a
            // supply that takes 99 V.
            let far = if max < 99.0 { 99.0 } else { 10.0 * max };
            for bad in [max + spec.resolution, far, -0.01, f64::NAN, f64::INFINITY] {
                bench.with_supply(id, |inst, shell| {
                    send_typed(inst, shell, SupplyField::Voltage, bad, 0.0)
                });
                assert_eq!(pending(&bench, id, SupplyField::Voltage), None, "{bad}");
                // A pending value that did not come from a step (a fault elsewhere) does not go out either.
                bench.inst_mut(id).ui.pending[0] = Some(Pending::Edited(bad));
                bench.with_supply(id, |inst, shell| {
                    apply_field(inst, shell, SupplyField::Voltage, 0.0)
                });
                assert_eq!(pending(&bench, id, SupplyField::Voltage), None, "{bad}");
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            // The limit itself goes out.
            bench.with_supply(id, |inst, shell| {
                send_typed(inst, shell, SupplyField::Voltage, max, 0.0)
            });
            assert_eq!(bench.sent_to(id).len(), 1);
        }
        // The IPS3608's limit is what it reports: the demo reports 8 A, the driver would take 8.2 A.
        let mut bench = Bench::supply(IPS, [1440.0, 900.0], &[]);
        bench.with_supply(IPS, |inst, shell| {
            send_typed(inst, shell, SupplyField::Current, 8.1, 0.0)
        });
        assert_eq!(bench.sent_to(IPS), Vec::<String>::new());
    }

    #[test]
    fn a_value_just_above_the_limit_goes_out_as_exactly_the_limit() {
        for id in supply_ids() {
            for field in SupplyField::ALL {
                let command = match field {
                    SupplyField::Voltage => "SetVoltage",
                    SupplyField::Current => "SetCurrent",
                    SupplyField::Ovp => "SetOvp",
                    SupplyField::Ocp => "SetOcp",
                    SupplyField::Opp => "SetOpp",
                };
                let what = format!("{id} {field:?}");
                let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                let spec = bench.inst(id).spec(field);
                // HM310T 30 V, 10 A, 300 W; the demo IPS3608 36 V, 8 A, 295.2 W.
                let expected = format!("{command}({:?})", spec.max as f32);
                let above = spec.max + 0.4 * spec.resolution;

                bench.with_supply(id, |inst, shell| send_typed(inst, shell, field, above, 0.0));
                if !bench.inst(id).info().has(field) {
                    // Nothing goes out for a field the supply lacks, typed or applied.
                    assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what} typed");
                    let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                    bench.inst_mut(id).ui.pending[field.index()] = Some(Pending::Edited(above));
                    bench.with_supply(id, |inst, shell| apply_field(inst, shell, field, 0.0));
                    assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what} applied");
                    continue;
                }
                assert_eq!(
                    bench.sent_to(id),
                    std::slice::from_ref(&expected),
                    "{what} typed"
                );
                assert_eq!(
                    pending(&bench, id, field).map(Pending::value),
                    Some(spec.max),
                    "{what} typed"
                );

                let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                bench.inst_mut(id).ui.pending[field.index()] = Some(Pending::Edited(above));
                bench.with_supply(id, |inst, shell| apply_field(inst, shell, field, 0.0));
                assert_eq!(bench.sent_to(id), [expected], "{what} applied");
            }
        }
    }

    #[test]
    fn a_refused_value_leaves_a_sent_value_of_its_field() {
        for id in REAL_SUPPLIES {
            let (_, text, command) = up(id);
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            let now = bench.ctx().input(|input| input.time);
            bench.with_supply(id, |inst, shell| {
                apply_field(inst, shell, SupplyField::Voltage, now)
            });
            assert_eq!(bench.sent_to(id), [command]);
            let sent = pending(&bench, id, SupplyField::Voltage);
            assert!(matches!(sent, Some(Pending::Sent { at, .. }) if at == now));

            let max = bench.inst(id).spec(SupplyField::Voltage).max;
            bench.frame();
            let later = bench.ctx().input(|input| input.time);
            for bad in [max + 1.0, -0.01, f64::NAN] {
                bench.with_supply(id, |inst, shell| {
                    send_typed(inst, shell, SupplyField::Voltage, bad, later)
                });
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{bad}");
                assert_eq!(pending(&bench, id, SupplyField::Voltage), sent, "{bad}");
            }

            bench.wait(3.1);
            bench.frames(3);
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None);
            let name = bench.inst(id).entry.name;
            let expected = format!("{name} did not confirm the voltage setpoint {text} within 3 s");
            assert_eq!(warnings(&bench), [expected]);
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
        }
    }

    #[test]
    fn a_value_for_a_locked_supply_never_becomes_pending() {
        let id = TEST_PSU.id;
        let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[DemoState::SupplyLocked]);
        assert!(bench.inst(id).live() && !bench.inst(id).writable());
        // Through the page: a typed value and Enter, a step and Enter.
        bench.type_into("supply.set.voltage", "3.3");
        bench.frames(2);
        bench.click_part("supply.set.current", "plus");
        bench.key(Key::Enter);
        // Through the field operations, as the page calls them.
        let now = bench.ctx().input(|input| input.time);
        for field in SupplyField::ALL {
            bench.with_supply(id, |inst, shell| send_typed(inst, shell, field, 1.0, now));
            bench.with_supply(id, |inst, _| step_field(inst, field, 1, StepSize::Normal));
            bench.with_supply(id, |inst, shell| apply_field(inst, shell, field, now));
        }
        let ui = &bench.inst(id).ui;
        assert!(ui.pending.iter().all(Option::is_none), "{:?}", ui.pending);
        assert_eq!((ui.active, ui.edit.as_ref()), (None, None));
        // No value waits for a report: no warning after 3 s.
        bench.wait(3.1);
        bench.frames(3);
        assert_eq!(warnings(&bench), Vec::<String>::new());
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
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

    /// The regions as `layout::regions` puts them on the page of the supply `id`, the tab bar and
    /// the status bar left out, with its sequence drawer open or not.
    fn layout_of(bench: &Bench, id: &str) -> layout::Regions {
        let screen = bench.ctx().screen_rect();
        let page = Rect::from_min_max(
            Pos2::new(0.0, 52.0),
            Pos2::new(screen.width(), screen.height() - 24.0),
        );
        layout::regions(page, bench.inst(id).ui.sequence_open)
    }

    /// The five regions of `layout_of`, in the order of `REGIONS`.
    fn expected_regions(bench: &Bench, id: &str) -> [Rect; 5] {
        let r = layout_of(bench, id);
        [r.header, r.readouts, r.memory, r.trend, r.side]
    }

    #[test]
    fn the_page_draws_its_regions_where_the_layout_puts_them() {
        for (label, id, bench) in supply_benches(&[]) {
            let expected = expected_regions(&bench, id);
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
        let mut bench = Bench::supply(HM, [1440.0, 900.0], &[]);
        let scope = AppTab::Device(rigol::ENTRY.id);
        for (tab, shown) in [
            (AppTab::Device(HM), true),
            (AppTab::Device(IPS), true),
            (scope, false),
            (AppTab::Device(fnb58::ENTRY.id), false),
            (AppTab::Logs, false),
        ] {
            bench.app.selected = tab;
            bench.frame();
            assert_eq!(bench.shown("supply.region.header"), shown, "{tab:?}");
            assert_eq!(bench.shown("scope.region.plot"), tab == scope, "{tab:?}");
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

    /// The field `step_both_and_send_ocp` sends: the OCP, or the current of a supply without one.
    fn sent_field(bench: &Bench, id: &str) -> SupplyField {
        if bench.inst(id).info().has(SupplyField::Ocp) {
            SupplyField::Ocp
        } else {
            SupplyField::Current
        }
    }

    /// Steps the voltage and the OCP (`sent_field`), each one step up where it has room
    /// (`toward_room`), applies the OCP and drops what was sent.
    fn step_both_and_send_ocp(bench: &mut Bench, id: &str) {
        let sent = sent_field(bench, id);
        bench.with_supply(id, |inst, _| {
            let steps = toward_room(inst, SupplyField::Voltage, 1);
            step_field(inst, SupplyField::Voltage, steps, StepSize::Normal)
        });
        bench.with_supply(id, |inst, _| {
            let steps = toward_room(inst, sent, 1);
            step_field(inst, sent, steps, StepSize::Normal)
        });
        let now = bench.ctx().input(|input| input.time);
        bench.with_supply(id, |inst, shell| apply_field(inst, shell, sent, now));
        let _ = bench.sent_to(id);
    }

    /// The voltage is dropped, no field is active, the OCP (`sent_field`) is still `Sent` and times
    /// out once.
    fn assert_left(bench: &mut Bench, id: &str, what: &str) {
        assert_eq!(pending(bench, id, SupplyField::Voltage), None, "{what}");
        assert_eq!(bench.inst(id).ui.active, None, "{what}");
        assert!(
            matches!(
                pending(bench, id, sent_field(bench, id)),
                Some(Pending::Sent { .. })
            ),
            "{what}"
        );
        bench.wait(3.5);
        assert_eq!(warnings(bench).len(), 1, "{what}: {:?}", warnings(bench));
    }

    #[test]
    fn the_page_notices_that_it_was_not_shown() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            step_both_and_send_ocp(&mut bench, id);
            bench.app.selected = AppTab::Logs;
            bench.frame();
            bench.app.selected = AppTab::Device(id);
            bench.frame();
            assert_left(&mut bench, id, &format!("{id} after Logs"));
        }
    }

    #[test]
    fn a_window_far_below_the_minimum_panics_nowhere() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [308.0, 200.0], &[DemoState::SupplyWide]);
            bench.frames(3);
        }
    }

    // The whole page.

    const STEPPERS: [&str; 5] = [
        "supply.set.voltage",
        "supply.set.current",
        "supply.set.ovp",
        "supply.set.ocp",
        "supply.set.opp",
    ];

    /// The controls of the supply's connection parameters: the Port list, the Path field and the
    /// Scan button with a port, a field `supply.<key>` per number.
    pub(super) fn connection_controls(info: &SupplyInfo) -> Vec<String> {
        let mut names = Vec::new();
        if info.has_port() {
            names.extend(["supply.port", "supply.path", "supply.scan"].map(String::from));
        }
        for param in info.connection {
            if matches!(param.kind, ParamKind::Number { .. }) {
                names.push(format!("supply.{}", param.key));
            }
        }
        names
    }

    /// The controls of the supply's settings: the stepper or the switch `supply.setting.<key>` of
    /// each setting it has data for (none without data for a toggle, none where the data lacks
    /// the value), and the apply and discard buttons of each `Edited` one.
    pub(super) fn setting_controls(supply: &SupplyInstrument) -> Vec<String> {
        let mut names = Vec::new();
        for (index, setting) in supply.info().settings.iter().enumerate() {
            let toggle = setting.kind == SettingKind::Toggle;
            let drawn = match &supply.data {
                None => !toggle,
                Some(_) => supply.setting_value(index).is_some(),
            };
            if !drawn {
                continue;
            }
            let name = settings::name(setting);
            if matches!(supply.ui.setting(index), Some(Pending::Edited(_))) {
                names.push(format!("{name}.apply"));
                names.push(format!("{name}.discard"));
            }
            names.push(name);
        }
        names
    }

    /// The buzzer switch is drawn: the supply has a buzzer and its data exposes it.
    pub(super) fn buzzer_shown(supply: &SupplyInstrument) -> bool {
        supply.info().has_buzzer && side::buzzer(supply).is_some()
    }

    /// The protection fields the supply lacks.
    pub(super) fn lacking(info: &SupplyInfo) -> Vec<SupplyField> {
        let protection = [SupplyField::Ovp, SupplyField::Ocp, SupplyField::Opp];
        protection
            .into_iter()
            .filter(|field| !info.has(*field))
            .collect()
    }

    /// What the page of the supply `id` shows for each protection field it lacks: no control, and
    /// "not available" in its row of the side column, right of its label.
    pub(super) fn assert_lacking_rows(bench: &Bench, id: &str, what: &str) {
        let side = bench.rect("supply.region.side");
        let painted = bench.painted_rects().into_iter();
        let in_side: Vec<(String, Rect)> = painted
            .filter(|(_, rect)| side.contains_rect(*rect))
            .collect();
        for field in lacking(bench.inst(id).info()) {
            let name = format!("supply.set.{}", field.key());
            assert!(!bench.shown(&name), "{what}: {name} was drawn");
            let label = field.label();
            let mut labels = in_side.iter().filter(|(text, _)| text == label);
            let in_its_row = labels.any(|(_, label)| {
                in_side.iter().any(|(text, rect)| {
                    text == NOT_AVAILABLE
                        && rect.left() > label.right()
                        && label.y_range().contains(rect.center().y)
                })
            });
            assert!(
                in_its_row,
                "{what}: the {label} row does not read {NOT_AVAILABLE}"
            );
        }
    }

    /// The named controls of the page by region, as `assert_page_fits` checks them: the apply and
    /// discard buttons of every `Edited` field, a tile and its store button per slot, the chips
    /// the header model has, the controls of the settings, those of the connection parameters and
    /// the buzzer where the supply exposes it.
    fn page_controls(bench: &Bench, id: &str) -> Vec<(&'static str, Vec<String>)> {
        let edited =
            |field: SupplyField| matches!(pending(bench, id, field), Some(Pending::Edited(_)));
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
        let model = header::model(bench.inst(id));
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
        for n in 1..=bench.inst(id).info().slots {
            memory_names.push(format!("supply.memory.{n}"));
            memory_names.push(format!("supply.memory.{n}.store"));
        }

        let trend_names = strings(&[
            "supply.trend.mode",
            "supply.trend.window",
            "supply.trend.export",
            "supply.trend.record",
            "supply.trend.plot",
            "supply.trend.sequence",
        ]);

        let mut side_names = Vec::new();
        let info = bench.inst(id).info();
        for (field, name) in [
            (SupplyField::Ovp, "supply.set.ovp"),
            (SupplyField::Ocp, "supply.set.ocp"),
            (SupplyField::Opp, "supply.set.opp"),
        ] {
            // A field the supply lacks has no control (`assert_lacking_rows`).
            if info.has(field) {
                with_buttons(&mut side_names, field, name);
            }
        }
        side_names.extend(setting_controls(bench.inst(id)));
        side_names.extend(connection_controls(bench.inst(id).info()));
        side_names.push("supply.side.connect".to_string());
        if bench.inst(id).control != Control::Free {
            side_names.push("supply.unlock".to_string());
        }
        if buzzer_shown(bench.inst(id)) {
            side_names.push("supply.buzzer".to_string());
        }

        let names = [
            header_names,
            readout_names,
            memory_names,
            trend_names,
            side_names,
        ];
        let mut regions: Vec<_> = REGIONS.into_iter().zip(names).collect();
        if layout_of(bench, id).sequence.is_some() {
            regions.push((DRAWER, sequence::tests::drawer_controls(bench, id)));
        }
        regions
    }

    /// The region of the sequence drawer, after `REGIONS` while it is open.
    const DRAWER: &str = "supply.region.sequence";

    /// Every named control of the page, region by region.
    pub(super) fn all_controls(bench: &Bench, id: &str) -> Vec<String> {
        let controls = page_controls(bench, id).into_iter();
        controls.flat_map(|(_, names)| names).collect()
    }

    /// The regions are where the layout puts them, every named control lies inside its own region
    /// and reaches into no other, no two controls of a region overlap (a store button lies inside
    /// its tile), no text is cut but a name or maker line with its hover, and every hover text
    /// found its control.
    fn assert_page_fits(bench: &mut Bench, id: &str, what: &str) {
        let mut regions: Vec<(&str, Rect)> = REGIONS
            .into_iter()
            .zip(expected_regions(bench, id))
            .collect();
        regions.extend(layout_of(bench, id).sequence.map(|drawer| (DRAWER, drawer)));
        for (name, expected) in &regions {
            let drawn = bench.rect(name);
            assert!(
                near(drawn, *expected),
                "{what}: {name} at {drawn:?}, expected {expected:?}"
            );
        }
        for (region, names) in page_controls(bench, id) {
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
        // The names that only carry a hover text lie inside the side column or the header where
        // they are drawn.
        let side = bench.rect("supply.region.side");
        for name in hover_only_side(bench.inst(id).info()) {
            if bench.shown(&name) {
                let rect = bench.rect(&name);
                assert!(
                    side.contains_rect(rect),
                    "{what}: {name} at {rect:?} leaves the side column at {side:?}"
                );
            }
        }
        let header = bench.rect("supply.region.header");
        for name in ["supply.header.name", "supply.header.sub"] {
            if bench.shown(name) {
                let rect = bench.rect(name);
                assert!(
                    header.contains_rect(rect),
                    "{what}: {name} at {rect:?} leaves the header at {header:?}"
                );
            }
        }
        assert_lacking_rows(bench, id, what);
        controls::take_untipped();
        assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}: cut texts");
        assert_eq!(
            controls::take_untipped(),
            Vec::<String>::new(),
            "{what}: hover texts without their control"
        );
    }

    /// Names in the side column that only carry a hover text, a Device row that may be cut among
    /// them; each is drawn in some states only.
    fn hover_only_side(info: &SupplyInfo) -> Vec<String> {
        let mut names = [
            "supply.side.protection",
            "supply.side.connection",
            "supply.side.opp",
        ]
        .map(String::from)
        .to_vec();
        for (index, row) in info.device_rows.iter().enumerate() {
            if row.cut {
                names.push(format!("supply.side.cut.{index}"));
            }
        }
        names
    }

    /// With `SupplyPending` every field but the OCP shows its apply and discard buttons, each in
    /// the row of its stepper and right of it; a field the supply lacks shows neither.
    fn assert_buttons_beside_their_steppers(bench: &Bench, id: &str, what: &str) {
        let names = all_controls(bench, id);
        let info = bench.inst(id).info();
        for (field, stepper) in [
            (SupplyField::Voltage, "supply.set.voltage"),
            (SupplyField::Current, "supply.set.current"),
            (SupplyField::Ovp, "supply.set.ovp"),
            (SupplyField::Opp, "supply.set.opp"),
        ] {
            if !info.has(field) {
                for suffix in [".apply", ".discard"] {
                    let name = format!("{stepper}{suffix}");
                    assert!(!bench.shown(&name), "{what}: {name} was drawn");
                }
                continue;
            }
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
        // So does every setting that is a number or a level and that the supply reports.
        let inst = bench.inst(id);
        for (index, setting) in info.settings.iter().enumerate() {
            let stepper = settings::name(setting);
            let edited = matches!(inst.ui.setting(index), Some(Pending::Edited(_)));
            let has_value = inst.setting_value(index).is_some();
            let number = setting.kind != SettingKind::Toggle;
            assert_eq!(edited, number && has_value, "{what}: {stepper}");
            if !edited {
                continue;
            }
            let row = bench.rect(&stepper);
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
    }

    #[test]
    fn the_whole_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 13] = [
            &[],
            &[SupplyWide],
            &[SupplyTrip],
            &[SupplyOff],
            &[SupplyPending],
            &[SupplyArmed],
            &[SupplyPower],
            &[SupplyWide, SupplyPending, SupplyArmed, SupplyPower],
            &[SupplyLocked],
            &[SupplyWide, SupplyPending, SupplyLocked],
            &[SupplySequence],
            &[SupplyWide, SupplySequence, SupplyPower],
            &[SupplyWide, SupplySequence, SupplyLocked],
        ];
        for states in state_sets {
            for (label, id, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_page_fits(&mut bench, id, &what);
                if states.contains(&SupplyPending) {
                    assert_buttons_beside_their_steppers(&bench, id, &what);
                }
            }
        }
        for id in supply_ids() {
            for size in SIZES {
                let mut bench = Bench::supply_mixed(id, size);
                let what = format!("{id} mixed at {}x{}", size[0], size[1]);
                assert_page_fits(&mut bench, id, &what);
            }
        }
    }

    #[test]
    fn a_made_up_supply_fits_the_page_in_every_state_at_every_size_and_scale() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 8] = [
            &[],
            &[SupplyWide],
            &[SupplyTrip],
            &[SupplyOff],
            &[SupplyWide, SupplyPending, SupplyArmed, SupplyPower],
            &[SupplyLocked],
            &[SupplyWide, SupplyPending, SupplyLocked],
            &[SupplyWide, SupplySequence],
        ];
        for states in state_sets {
            for size in SIZES {
                for scale in SCALES {
                    let mut bench = Bench::with_extra_at(&TEST_PSU, size, states, scale);
                    let at = format!("{}x{}, scale {scale}", size[0], size[1]);
                    let what = format!("{} at {at} {states:?}", TEST_PSU.name);
                    assert_page_fits(&mut bench, TEST_PSU.id, &what);
                    if states.contains(&SupplyPending) {
                        assert_buttons_beside_their_steppers(&bench, TEST_PSU.id, &what);
                    }
                }
            }
        }
    }

    /// The number of distinct Tab stops of the page of the supply `id`.
    fn stops(id: &str) -> usize {
        match id {
            HM => 4,  // Path, Baud, Slave, Timeout
            IPS => 2, // Path, Timeout
            _ => unreachable!("{id}"),
        }
    }

    #[test]
    fn tab_reaches_only_the_text_and_number_fields_of_the_page() {
        for id in REAL_SUPPLIES {
            for size in [[1440.0, 900.0], [1200.0, 740.0]] {
                for states in [&[][..], &[DemoState::SupplyPending][..]] {
                    let what = format!("{id} at {}x{} {states:?}", size[0], size[1]);
                    let mut bench = Bench::supply(id, size, states);
                    let tab_before = bench.app.selected;
                    let start = bench.ctx().input(|input| input.time);
                    let mut seen: Vec<Id> = Vec::new();
                    for press in 0..24 {
                        tab(&mut bench);
                        let Some(focus) = focused(&bench) else {
                            continue;
                        };
                        assert!(
                            TextEdit::load_state(bench.ctx(), focus).is_some(),
                            "{what}, press {press}: the focus is on {focus:?}, no text input"
                        );
                        let name = controls::name_of(focus);
                        assert!(
                            name.is_none() || name.as_deref() == Some("supply.path"),
                            "{what}, press {press}: the focus is on {name:?}"
                        );
                        if !seen.contains(&focus) {
                            seen.push(focus);
                        }
                    }
                    let elapsed = bench.ctx().input(|input| input.time) - start;
                    assert!(elapsed < 2.0, "{what}: {elapsed} s of bench time");
                    assert_eq!(seen.len(), stops(id), "{what}: stops {seen:?}");
                    assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
                    for other in others(id) {
                        assert_eq!(
                            bench.sent_to(other),
                            Vec::<String>::new(),
                            "{what}: {other}"
                        );
                    }
                    assert_eq!(bench.app.selected, tab_before, "{what}");
                }
            }
        }
    }

    #[test]
    fn space_and_enter_at_every_stop_send_nothing() {
        for id in REAL_SUPPLIES {
            for stop in 1..=stops(id) {
                let what = format!("{id} at stop {stop}");
                let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyPending]);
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
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
                for other in others(id) {
                    assert_eq!(
                        bench.sent_to(other),
                        Vec::<String>::new(),
                        "{what}: {other}"
                    );
                }
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Voltage),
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
    fn targets(bench: &Bench, id: &str) -> Vec<Target> {
        let mut targets = Vec::new();
        for name in all_controls(bench, id) {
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
    /// connected and not reported yet): the Connection section (`connection_controls` and
    /// Connect / Disconnect), Connect / Disconnect in the header and the trend's mode and window.
    /// Refresh works once the supply is connected.
    const WORK_DISCONNECTED: [&str; 4] = [
        "supply.connect",
        "supply.side.connect",
        "supply.trend.mode",
        "supply.trend.window",
    ];

    #[test]
    fn before_the_supply_reports_only_the_connection_controls_and_the_trend_work() {
        let size = [1440.0, 900.0];
        for id in supply_ids() {
            type WayToOpen = (&'static str, fn(&str, [f32; 2]) -> Bench);
            let open: [WayToOpen; 4] = [
                ("SupplyOff", |id, size| {
                    Bench::supply(id, size, &[DemoState::SupplyOff])
                }),
                ("mixed", Bench::supply_mixed),
                ("connecting", |id, size| {
                    announced(id, size, ConnectionState::Connecting)
                }),
                ("connected, not reported", |id, size| {
                    announced(id, size, ConnectionState::Connected)
                }),
            ];
            for (variant, open) in open {
                let bench = open(id, size);
                assert!(!bench.inst(id).live(), "{variant}");
                assert_lacking_rows(&bench, id, &format!("{id} {variant}"));
                // Refresh works once the supply is connected, before it reported.
                let parameters = connection_controls(bench.inst(id).info());
                let works = |name: &str| {
                    WORK_DISCONNECTED.contains(&name)
                        || parameters.iter().any(|parameter| parameter == name)
                        || (variant == "connected, not reported" && name == "supply.refresh")
                };
                let all = targets(&bench, id);
                let targets = all.into_iter().filter(|target| !works(target.name()));
                for target in targets {
                    let what = format!("{id} {variant}: {target:?}");
                    let mut bench = open(id, size);
                    target.click(&mut bench);
                    bench.frames(2);
                    assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
                    for other in others(id) {
                        assert_eq!(
                            bench.sent_to(other),
                            Vec::<String>::new(),
                            "{what}: {other}"
                        );
                    }
                    let ui = &bench.inst(id).ui;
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
                let mut bench = announced(id, size, ConnectionState::Connected);
                bench.click(name);
                assert_eq!(bench.sent_to(id), [sent], "{id} {name}");
            }
            // Scan ports, of a supply with a port, works while connecting and while connected,
            // not reported yet.
            for state in [ConnectionState::Connecting, ConnectionState::Connected] {
                let mut bench = announced(id, size, state.clone());
                if !bench.inst(id).info().has_port() {
                    assert!(!bench.shown("supply.scan"), "{id} {state:?}");
                    continue;
                }
                bench.click("supply.scan");
                assert_eq!(bench.sent_to(id), ["RefreshPorts"], "{id} {state:?}");
            }
            // Connecting: Connect is off in the header and in the column.
            for name in ["supply.connect", "supply.side.connect"] {
                let mut bench = announced(id, size, ConnectionState::Connecting);
                bench.click(name);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id} {name}");
            }
        }
    }

    /// The demo page of the supply `id` after its worker announced `state` and no snapshot
    /// followed; what was sent before is dropped.
    fn announced(id: &str, size: [f32; 2], state: ConnectionState) -> Bench {
        let mut bench = Bench::supply(id, size, &[]);
        bench.deliver_connection(id, state);
        bench.frames(2);
        let _ = bench.sent_to(id);
        bench
    }

    /// Switches on, as the worker of the supply `id` would report it, what `table_row` takes as on:
    /// the output, the buzzer of a supply that exposes one and each setting that is a toggle. A
    /// profile's demo may have them off.
    fn switch_on_as_the_table_says(bench: &mut Bench, id: &str) {
        bench.report_output(id, true);
        let settings = bench.inst(id).info().settings;
        let data = bench.inst_mut(id).data.as_mut();
        let data = data.unwrap_or_else(|| panic!("{id} has no data"));
        if let Some(buzzer) = data.buzzer.as_mut() {
            *buzzer = true;
        }
        for (setting, value) in settings.iter().zip(&mut data.settings) {
            if setting.kind == SettingKind::Toggle {
                value.value = 1.0;
            }
        }
    }

    /// What a click on `name` sends to the supply whose settings are `settings`, with the demo
    /// data (output, buzzer and toggles on: `switch_on_as_the_table_says`); a store sends
    /// `SavePreset(n - 1, ..)`, given as its start.
    fn table_row(name: &str, settings: &[SettingSpec]) -> Vec<String> {
        let toggle = settings.iter().position(|setting| {
            setting.kind == SettingKind::Toggle && super::settings::name(setting) == name
        });
        if let Some(index) = toggle {
            return vec![format!("SetSetting({index}, 0.0)")];
        }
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

    /// `sent` is what `table_row(name, settings)` says: the same texts, a store by its start.
    fn assert_table_row(sent: &[String], name: &str, settings: &[SettingSpec], what: &str) {
        let expected = table_row(name, settings);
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
        for id in supply_ids() {
            let size = [1440.0, 900.0];
            let bench = Bench::supply(id, size, &[]);
            assert_lacking_rows(&bench, id, id);
            let all = targets(&bench, id);
            for target in all {
                let what = format!("{id}: {target:?}");
                let mut bench = Bench::supply(id, size, &[]);
                switch_on_as_the_table_says(&mut bench, id);
                target.click(&mut bench);
                bench.frames(2);
                let settings = bench.inst(id).info().settings;
                assert_table_row(&bench.sent_to(id), target.name(), settings, &what);
                for other in others(id) {
                    assert_eq!(
                        bench.sent_to(other),
                        Vec::<String>::new(),
                        "{what}: {other}"
                    );
                }
                // With the output on, a click on a tile arms it.
                let tile = target.name().strip_prefix("supply.memory.");
                if let Some(n) = tile.and_then(|n| n.parse::<usize>().ok()) {
                    let armed = bench.inst(id).ui.armed;
                    assert_eq!(armed.map(|(slot, _)| slot), Some(n - 1), "{what}");
                }
            }
        }
    }

    #[test]
    fn enter_after_a_click_anywhere_else_sends_only_what_the_click_sent() {
        for id in supply_ids() {
            let size = [1440.0, 900.0];
            let bench = Bench::supply(id, size, &[]);
            assert_lacking_rows(&bench, id, id);
            let names = all_controls(&bench, id);
            let rest = names
                .into_iter()
                .filter(|name| !name.starts_with("supply.set.voltage"));
            for name in rest {
                let what = format!("{id}: {name}");
                let mut bench = Bench::supply(id, size, &[]);
                switch_on_as_the_table_says(&mut bench, id);
                bench.click_step(id, SupplyField::Voltage, "plus");
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Voltage),
                        Some(Pending::Edited(_))
                    ),
                    "{what}: the step"
                );
                bench.wait(1.0);
                bench.click(&name);
                bench.key(Key::Enter);
                bench.frames(2);
                let sent = bench.sent_to(id);
                assert!(
                    !sent.iter().any(|sent| sent.starts_with("SetVoltage")),
                    "{what}: {sent:?}"
                );
                let settings = bench.inst(id).info().settings;
                assert_table_row(&sent, &name, settings, &what);
                for other in others(id) {
                    assert_eq!(
                        bench.sent_to(other),
                        Vec::<String>::new(),
                        "{what}: {other}"
                    );
                }
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Voltage),
                        Some(Pending::Edited(_))
                    ),
                    "{what}: the voltage is no longer Edited"
                );
            }
        }
    }
}
