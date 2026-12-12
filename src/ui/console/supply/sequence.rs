//! The sequence drawer of a supply page, under the trend: a list of steps or a sweep of the
//! voltage or the current (`kinds::supply::sequence`), Start, Pause or Resume, Stop and Next, and
//! where the sequence stands. The program is session state of the page and sends nothing; Start
//! hands it to the supply's worker, which writes each step's current and voltage on its thread
//! and never the output. Every value is kept to the limits the supply reports.

use std::time::Duration;

use eframe::egui::{Align, Layout, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::icons::{ICON_ADD, ICON_CLOSE, ICON_REMOVE};

use super::SupplyUi;
use super::instrument::{Reported, SupplyInstrument};
use super::values::{self, settle};
use super::write_blocked;
use crate::app::instrument::Shell;
use crate::kinds::supply::sequence::{
    List, MAX_CYCLES, MAX_DWELL_S, MAX_STEPS, MIN_DWELL_S, Program, Progress, RunAction, RunEnd,
    RunState, Step, Sweep, Swept, dwell_kept,
};
use crate::kinds::supply::{FieldSpec, Limits, SupplyAction, SupplyField};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, Seg, Stepped, ValueSpec, tip};
use crate::ui::console::format::{hms, parse_value};
use crate::ui::console::theme::{self, MONO, UI, palette};
use crate::ui::console::widgets::{paint_from, paint_to, slot};

/// What the drawer edits: a list or one of the two sweeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    List,
    VoltageSweep,
    CurrentSweep,
}

impl Mode {
    const ALL: [Mode; 3] = [Mode::List, Mode::VoltageSweep, Mode::CurrentSweep];
}

/// The values of a sweep as the drawer edits them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SweepFields {
    /// The setpoint that stays.
    pub fixed: f64,
    pub start: f64,
    pub stop: f64,
    pub step: f64,
    pub dwell_s: f64,
}

impl SweepFields {
    fn sweep(self, swept: Swept) -> Sweep {
        Sweep {
            swept,
            fixed: self.fixed,
            start: self.start,
            stop: self.stop,
            step: self.step,
            dwell_s: self.dwell_s,
        }
    }
}

/// The program of the drawer: session state of the page, not saved, kept while a sequence runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Editor {
    pub mode: Mode,
    /// The list's steps: at least one, at most `MAX_STEPS`.
    pub steps: Vec<Step>,
    pub cycles: u32,
    /// The first and the last step a cycle runs, from 1: `1 <= first <= last <= steps.len()`.
    pub first: usize,
    pub last: usize,
    /// Each step holds until Next.
    pub manual: bool,
    pub voltage_sweep: SweepFields,
    pub current_sweep: SweepFields,
}

impl Default for Editor {
    fn default() -> Self {
        let step = |voltage, current, dwell_s| Step {
            voltage,
            current,
            dwell_s,
        };
        Self {
            mode: Mode::List,
            steps: vec![step(3.3, 0.5, 5.0), step(5.0, 0.5, 5.0)],
            cycles: 1,
            first: 1,
            last: 2,
            manual: false,
            voltage_sweep: SweepFields {
                fixed: 0.5,
                start: 0.0,
                stop: 5.0,
                step: 0.5,
                dwell_s: 1.0,
            },
            current_sweep: SweepFields {
                fixed: 5.0,
                start: 0.1,
                stop: 1.0,
                step: 0.1,
                dwell_s: 1.0,
            },
        }
    }
}

impl Editor {
    /// The program Start sends; the instrument keeps it to the limits.
    pub fn program(&self) -> Program {
        match self.mode {
            Mode::List => Program::List(List {
                steps: self.steps.clone(),
                cycles: self.cycles,
                first: self.first,
                last: self.last,
                manual: self.manual,
            }),
            Mode::VoltageSweep => Program::Sweep(self.voltage_sweep.sweep(Swept::Voltage)),
            Mode::CurrentSweep => Program::Sweep(self.current_sweep.sweep(Swept::Current)),
        }
    }

    /// A step after the last, a copy of it; nothing at `MAX_STEPS`. A cycle that ran to the last
    /// step runs to the new one.
    pub fn add_step(&mut self) {
        let Some(last) = self.steps.last().copied() else {
            return;
        };
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        let to_the_end = self.last == self.steps.len();
        self.steps.push(last);
        if to_the_end {
            self.last = self.steps.len();
        }
    }

    /// Removes the step `index` (from 0), unless it is the only one; first and last stay on the
    /// steps they named where those remain, else move to the nearest that does.
    pub fn remove_step(&mut self, index: usize) {
        if self.steps.len() <= 1 || index >= self.steps.len() {
            return;
        }
        self.steps.remove(index);
        let number = index + 1;
        if self.first > number {
            self.first -= 1;
        }
        if self.last >= number && self.last > 1 {
            self.last -= 1;
        }
        let count = self.steps.len();
        self.last = self.last.clamp(1, count);
        self.first = self.first.clamp(1, self.last);
    }

    /// The demo state's program: three steps up to the limits, the last held for a day, 9999
    /// cycles, so that every slot shows its widest value.
    pub fn demo(limits: Limits) -> Self {
        let step = |voltage: f64, current: f64, dwell_s| Step {
            voltage: voltage.min(limits.voltage),
            current: current.min(limits.current),
            dwell_s,
        };
        Self {
            steps: vec![
                step(3.3, 0.5, 2.0),
                step(5.0, 1.0, 30.0),
                step(limits.voltage, limits.current, MAX_DWELL_S),
            ],
            cycles: MAX_CYCLES,
            first: 1,
            last: 3,
            ..Self::default()
        }
    }

    /// The demo state's report: the demo program running at its second step.
    pub fn demo_progress(&self) -> Progress {
        let step = self.steps[1];
        Progress {
            state: RunState::Running,
            step: 2,
            first: self.first,
            last: self.last,
            cycle: 1,
            cycles: self.cycles,
            voltage: step.voltage,
            current: step.current,
            left: Some(Duration::from_secs_f64(27.5)),
            swept: None,
        }
    }
}

/// Height of the header row.
const HEADER: f32 = 30.0;
/// Space at the left and right of the drawer.
const PADDING: f32 = 12.0;
/// Space above and below the body.
const BODY_PAD: f32 = 8.0;
/// Space at the right of the header.
const HEADER_RIGHT: f32 = 8.0;
/// Width of `icon_button`.
const ICON_SIZE: f32 = 26.0;
const MODE_SEGMENTS: [f32; 3] = [52.0, 72.0, 72.0];
const LABEL_GAP: f32 = 12.0;
/// The width of the list's table or of the sweep's fields, at the left of the body.
const TABLE: f32 = 396.0;
/// Between the table and the run column.
const COLUMN_GAP: f32 = 20.0;
/// The table's head row and each of its rows.
const HEAD: f32 = 24.0;
const ROW: f32 = 24.0;
/// The columns of a row: its number, three values, the remove button.
const NUMBER: f32 = 26.0;
const CELL: f32 = 96.0;
/// The space a field without a frame keeps at its ends (`controls::value_field`).
const CELL_INSET: f32 = 6.0;
const CELL_GAP: f32 = 8.0;
const MINI: f32 = 22.0;
/// A field of a sweep, two to a row, and the space between its rows.
const SWEEP_FIELD: f32 = 194.0;
const SWEEP_GAP: f32 = 8.0;
const SWEEP_ROW: f32 = 26.0;
/// The rows of the run column.
const SETUP_ROW: f32 = 30.0;
const CHECK_ROW: f32 = 26.0;
const BUTTON_ROW: f32 = 30.0;
const STATE_ROW: f32 = 20.0;
const VALUES_ROW: f32 = 18.0;
const HINT_ROW: f32 = 18.0;
/// The labels of Cycles, First and Last, and the value slots of their steppers.
const CYCLES_LABEL: f32 = 44.0;
const FIRST_LABEL: f32 = 34.0;
const LAST_LABEL: f32 = 30.0;
const CYCLES_SLOT: f32 = 44.0;
const STEP_SLOT: f32 = 30.0;
const SETUP_GAP: f32 = 6.0;
const GROUP_GAP: f32 = 14.0;
const START_WIDTH: f32 = 64.0;
const PAUSE_WIDTH: f32 = 72.0;
const STOP_WIDTH: f32 = 60.0;
const NEXT_WIDTH: f32 = 60.0;
const BUTTON_GAP: f32 = 8.0;

const MODE: &str = "supply.sequence.mode";
const CLOSE: &str = "supply.sequence.close";
const ADD: &str = "supply.sequence.add";
const CYCLES: &str = "supply.sequence.cycles";
const FIRST: &str = "supply.sequence.first";
const LAST: &str = "supply.sequence.last";
const MANUAL: &str = "supply.sequence.manual";
const START: &str = "supply.sequence.start";
const PAUSE: &str = "supply.sequence.pause";
const STOP: &str = "supply.sequence.stop";
const NEXT: &str = "supply.sequence.next";
/// The line of where the sequence stands, with its whole text on hover.
const STATE: &str = "supply.sequence.state";

/// The hover text of a control of the program while a sequence is on its way.
const EDIT_TIP: &str = "Stop the sequence to change it";
const NOT_RUNNING: &str = "No sequence is on its way";
const OUTPUT_OFF: &str = "The output is off: the steps set V and I, nothing comes out.";
const OUTPUT_KEPT: &str = "A sequence never switches the output on or off.";

/// The name of the control `what` of the list's row `number` (from 1).
pub fn row_name(number: usize, what: &str) -> String {
    format!("supply.sequence.{number}.{what}")
}

/// The name of the sweep's field `what`.
pub fn sweep_name(what: &str) -> String {
    format!("supply.sequence.sweep.{what}")
}

/// `dwell_s` rounded to 0.1 s and kept in `MIN_DWELL_S` to `MAX_DWELL_S`.
fn dwell_settled(dwell_s: f64) -> f64 {
    dwell_kept((dwell_s * 10.0).round() / 10.0)
}

fn dwell_text(dwell_s: f64) -> String {
    format!("{:.1} s", dwell_kept(dwell_s))
}

/// What is left of a step, in seconds below a minute, else as hours, minutes and seconds.
fn left_text(left_s: f64) -> String {
    if left_s < 60.0 {
        format!("{left_s:.1} s left")
    } else {
        format!("{} left", hms(left_s))
    }
}

/// The line of where the sequence stands: its state, step and cycle, or why it ended.
pub fn state_line(progress: &Progress) -> String {
    let at = if progress.swept.is_some() {
        format!("step {} of {}", progress.step, progress.last)
    } else {
        let (step, first, last) = (progress.step, progress.first, progress.last);
        let (cycle, cycles) = (progress.cycle, progress.cycles);
        format!("step {step} of {first} to {last}, cycle {cycle} of {cycles}")
    };
    match &progress.state {
        RunState::Running => format!("Running: {at}"),
        RunState::Paused => format!("Paused: {at}"),
        RunState::Waiting => format!("Waits for Next: {at}"),
        RunState::Ended(RunEnd::Finished) => format!("Finished: {at}"),
        RunState::Ended(end) => match end.reason() {
            Some(reason) => format!("Stopped: {reason}"),
            None => format!("Stopped: {at}"),
        },
    }
}

/// The line under it: the setpoints the step wrote and what is left of its dwell at `now`.
fn values_line(reported: &Reported, now: f64) -> String {
    let progress = &reported.progress;
    let setpoints = format!("{:.2} V, {:.3} A", progress.voltage, progress.current);
    match reported.left_s(now) {
        Some(left) => format!("{setpoints}, {}", left_text(left)),
        None if progress.state.is_active() => setpoints,
        None => format!("The supply holds {setpoints}"),
    }
}

/// Whether a click at `now` on the run button of `action` acts. Start, Pause / Resume and Next
/// do nothing less than `arming::CLICK_HOLD` after the previous click on the same button
/// (`arming::too_soon`), and `clicked`, in the order of `SupplyUi::run_clicked`, keeps every
/// click on them. So a double click counts once: without the hold, the second click of a double
/// click on Next would write the step after next at once, and one on Pause would land on Resume.
/// Stop acts on every click; a second one finds no sequence and does nothing.
pub(crate) fn run_click(clicked: &mut [Option<f64>; 3], action: RunAction, now: f64) -> bool {
    let button = match action {
        RunAction::Start => 0,
        RunAction::Pause | RunAction::Resume => 1,
        RunAction::Next => 2,
        RunAction::Stop => return true,
    };
    let last = clicked[button].replace(now);
    !arming::too_soon(last, now)
}

/// Why Start does nothing now; `None` while it starts the program.
fn start_blocked(inst: &SupplyInstrument) -> Option<String> {
    if let Some(why) = write_blocked(inst) {
        return Some(why.to_string());
    }
    if inst.sequence_active() {
        return Some("A sequence is on its way".to_string());
    }
    let data = inst.data.as_ref();
    if let Some(data) = data.filter(|data| !data.trips.is_empty()) {
        return Some(format!(
            "Clear the protection trip {} first",
            data.trips.join(" | ")
        ));
    }
    let program = inst.ui.sequence.program().clamped(inst.limits());
    program.problem().map(|problem| {
        let mut text = problem;
        if let Some(first) = text.get(..1) {
            let upper = first.to_uppercase();
            text.replace_range(..1, &upper);
        }
        text
    })
}

/// The drawer in the region `ui.max_rect()`: the header row with the mode and the close button,
/// the program at the left and the run column at the right.
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let header = Rect::from_min_size(area.min, vec2(area.width(), HEADER));
    let stroke = Stroke::new(1.0, palette().line2);
    ui.painter()
        .hline(header.x_range(), header.bottom() - 0.5, stroke);
    header_row(inst, ui, header);
    let body = Rect::from_min_max(
        pos2(area.left() + PADDING, header.bottom() + BODY_PAD),
        pos2(area.right() - PADDING, area.bottom() - BODY_PAD),
    );
    let table = Rect::from_min_max(
        body.min,
        pos2((body.left() + TABLE).min(body.right()), body.bottom()),
    );
    let column = Rect::from_min_max(
        pos2((table.right() + COLUMN_GAP).min(body.right()), body.top()),
        body.max,
    );
    let editable = !inst.sequence_active();
    match inst.ui.sequence.mode {
        Mode::List => list(inst, ui, table, editable),
        Mode::VoltageSweep | Mode::CurrentSweep => sweep(inst, ui, table, editable),
    }
    run_column(inst, shell, ui, column, editable);
}

/// The label `Sequence` and the mode at the left, the close button at the right.
fn header_row(inst: &mut SupplyInstrument, ui: &mut Ui, header: Rect) {
    let editable = !inst.sequence_active();
    let row = Rect::from_min_max(
        pos2(header.left() + PADDING, header.top()),
        pos2(header.right() - HEADER_RIGHT - ICON_SIZE, header.bottom()),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("supply.sequence.header")
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = LABEL_GAP;
    controls::section_label(&mut child, "Sequence");
    let mut mode_ui = child.new_child(
        UiBuilder::new()
            .id_salt("supply.sequence.mode.slot")
            .max_rect(child.available_rect_before_wrap())
            .layout(Layout::left_to_right(Align::Center)),
    );
    if !editable {
        mode_ui.disable();
    }
    let segments = [
        (MODE_SEGMENTS[0], Seg::Text("List")),
        (MODE_SEGMENTS[1], Seg::Text("V sweep")),
        (MODE_SEGMENTS[2], Seg::Text("I sweep")),
    ];
    let state = &mut inst.ui.sequence;
    let selected = Mode::ALL.iter().position(|mode| *mode == state.mode);
    if let Some(index) = controls::segmented(&mut mode_ui, MODE, &segments, selected, true) {
        state.mode = Mode::ALL[index];
        close_fields(&mut inst.ui);
    }
    let mode_tip = if editable {
        "A list of steps, or a sweep of the voltage or of the current"
    } else {
        EDIT_TIP
    };
    tip(&mode_ui, &controls::segment_ids(MODE, 3), Some(mode_tip));

    let close = Rect::from_min_max(
        pos2(header.right() - HEADER_RIGHT - ICON_SIZE, header.top()),
        pos2(header.right() - HEADER_RIGHT, header.bottom()),
    );
    slot(ui, close, "supply.sequence.close.slot", true, |ui| {
        if controls::icon_button(ui, CLOSE, ICON_CLOSE, false).clicked() {
            inst.ui.sequence_open = false;
        }
        tip(
            ui,
            &[controls::id(CLOSE)],
            Some("Close the drawer; a sequence goes on"),
        );
    });
}

/// Closes a text field of the drawer, so that a field of a row that moved or left does not stay
/// open on another one.
fn close_fields(state: &mut SupplyUi) {
    let open = state.edit.as_ref();
    if open.is_some_and(|edit| edit.name.starts_with("supply.sequence.")) {
        state.edit = None;
    }
}

/// The texts of a voltage or current field: what it shows and what its text field opens with,
/// both of the value kept to the field's limit and resolution, as Start would send it.
fn setpoint_texts(value: f64, spec: &FieldSpec) -> (String, String) {
    let shown = settle(value, spec);
    (values::text(shown, spec), values::number(shown, spec))
}

/// The list: a head row with the column labels and Add, under it the rows in a scroll area, the
/// step that holds marked.
fn list(inst: &mut SupplyInstrument, ui: &mut Ui, table: Rect, editable: bool) {
    let p = palette();
    let head = Rect::from_min_size(table.min, vec2(table.width(), HEAD));
    let columns = [
        (0.0, NUMBER, "#"),
        (NUMBER + CELL_GAP, CELL, "Voltage"),
        (NUMBER + 2.0 * CELL_GAP + CELL, CELL, "Current"),
        (NUMBER + 3.0 * CELL_GAP + 2.0 * CELL, CELL, "Dwell"),
    ];
    // Each label over its values: the number from the left, the values right-aligned in their
    // fields, which keep `CELL_INSET` free at their right.
    let font = theme::font(UI, 11.0);
    for (index, (x, width, label)) in columns.into_iter().enumerate() {
        let rect = Rect::from_x_y_ranges(head.left() + x..=head.left() + x + width, head.y_range());
        let galley = controls::fitted(ui, label, font.clone(), p.text3, width - CELL_INSET);
        if index == 0 {
            paint_from(ui, rect.translate(vec2(CELL_INSET, 0.0)), galley);
        } else {
            paint_to(ui, rect.translate(vec2(-CELL_INSET, 0.0)), galley);
        }
    }
    let add_left = head.left() + NUMBER + 3.0 * (CELL + CELL_GAP) + CELL_GAP;
    let add = Rect::from_x_y_ranges(add_left..=add_left + MINI, head.y_range());
    let room = inst.ui.sequence.steps.len() < MAX_STEPS;
    slot(
        ui,
        add,
        "supply.sequence.add.slot",
        editable && room,
        |ui| {
            if controls::mini_button(ui, ADD, ICON_ADD, Look::Plain).clicked() {
                inst.ui.sequence.add_step();
                close_fields(&mut inst.ui);
            }
            let add_tip = if !editable {
                EDIT_TIP.to_string()
            } else if room {
                "Add a step after the last, a copy of it".to_string()
            } else {
                format!("A list has at most {MAX_STEPS} steps")
            };
            tip(ui, &[controls::id(ADD)], Some(&add_tip));
        },
    );

    let rows = Rect::from_min_max(pos2(table.left(), head.bottom()), table.max);
    if rows.height() <= 0.0 {
        return;
    }
    let voltage = inst.spec(SupplyField::Voltage);
    let current = inst.spec(SupplyField::Current);
    // The row of the step a list's sequence holds now.
    let progress = inst.sequence.as_ref().map(|reported| &reported.progress);
    let holding = progress
        .filter(|progress| progress.state.is_active() && progress.swept.is_none())
        .map(|progress| progress.step);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("supply.sequence.rows")
            .max_rect(rows)
            .layout(Layout::top_down(Align::Min)),
    );
    // The scroll area would paint its content beyond its rect.
    child.set_clip_rect(rows.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    if !editable {
        child.disable();
    }
    let count = inst.ui.sequence.steps.len();
    let mut removed = None;
    ScrollArea::vertical()
        .id_salt("supply.sequence.scroll")
        .auto_shrink([false, false])
        .show_rows(&mut child, ROW, count, |ui, range| {
            for index in range {
                let (rect, _) = ui.allocate_exact_size(vec2(TABLE, ROW), Sense::hover());
                if holding == Some(index + 1) {
                    ui.painter().rect_filled(rect, 4.0, p.sel_bg);
                }
                if row(inst, ui, rect, index, (&voltage, &current), count) {
                    removed = Some(index);
                }
            }
        });
    if let Some(index) = removed {
        inst.ui.sequence.remove_step(index);
        close_fields(&mut inst.ui);
    }
}

/// One row of the list in `rect`: its number, its voltage, current and dwell, and its remove
/// button. Returns whether the remove button was clicked.
fn row(
    inst: &mut SupplyInstrument,
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    specs: (&FieldSpec, &FieldSpec),
    count: usize,
) -> bool {
    let p = palette();
    let number = index + 1;
    let editable = ui.is_enabled();
    let mut cells = ui.new_child(
        UiBuilder::new()
            .id_salt(("supply.sequence.row", number))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    cells.spacing_mut().item_spacing.x = CELL_GAP;
    let (number_rect, _) = cells.allocate_exact_size(vec2(NUMBER, ROW), Sense::hover());
    let galley = controls::fitted(
        &cells,
        &number.to_string(),
        theme::font(MONO, 11.0),
        p.text3,
        NUMBER - CELL_INSET,
    );
    paint_from(&cells, number_rect.translate(vec2(CELL_INSET, 0.0)), galley);

    let SupplyUi { edit, sequence, .. } = &mut inst.ui;
    let step = &mut sequence.steps[index];
    let (voltage, current) = specs;
    for (what, spec) in [("voltage", voltage), ("current", current)] {
        let value = if what == "voltage" {
            step.voltage
        } else {
            step.current
        };
        let (text, edit_text) = setpoint_texts(value, spec);
        let parse = |text: &str| parse_value(text, spec.unit).map(|value| settle(value, spec));
        let spec_value = ValueSpec {
            text: &text,
            edit_text: &edit_text,
            pending: false,
            parse: &parse,
        };
        let name = row_name(number, what);
        if let Some(typed) =
            controls::value_field(&mut cells, &name, "", spec_value, CELL, false, edit)
        {
            if what == "voltage" {
                step.voltage = typed;
            } else {
                step.current = typed;
            }
        }
    }
    let text = dwell_text(step.dwell_s);
    let edit_text = format!("{:.1}", dwell_kept(step.dwell_s));
    let parse = |text: &str| parse_value(text, "s").map(dwell_settled);
    let dwell = ValueSpec {
        text: &text,
        edit_text: &edit_text,
        pending: false,
        parse: &parse,
    };
    let dwell_name = row_name(number, "dwell");
    if let Some(typed) =
        controls::value_field(&mut cells, &dwell_name, "", dwell, CELL, false, edit)
    {
        step.dwell_s = typed;
    }
    let remove_name = row_name(number, "remove");
    let mut remove_ui = cells.new_child(
        UiBuilder::new()
            .id_salt(("supply.sequence.remove", number))
            .max_rect(cells.available_rect_before_wrap())
            .layout(Layout::left_to_right(Align::Center)),
    );
    if count <= 1 {
        remove_ui.disable();
    }
    let removed =
        controls::mini_button(&mut remove_ui, &remove_name, ICON_REMOVE, Look::Plain).clicked();
    let value_tip = if editable { None } else { Some(EDIT_TIP) };
    let names = [
        row_name(number, "voltage"),
        row_name(number, "current"),
        dwell_name,
    ];
    let ids: Vec<_> = names
        .iter()
        .map(|name| controls::id(name).with("value"))
        .collect();
    let open = edit.as_ref().map(|edit| edit.name.clone());
    let shown: Vec<_> = ids
        .into_iter()
        .zip(&names)
        .filter(|(_, name)| open.as_deref() != Some(name.as_str()))
        .map(|(id, _)| id)
        .collect();
    tip(&cells, &shown, value_tip);
    let remove_tip = if !editable {
        EDIT_TIP.to_string()
    } else if count <= 1 {
        "The list keeps one step at least".to_string()
    } else {
        format!("Remove step {number}")
    };
    tip(&remove_ui, &[controls::id(&remove_name)], Some(&remove_tip));
    removed
}

/// The fields of a sweep: start and stop, step and dwell, the setpoint that stays and the number
/// of steps with the time they take.
fn sweep(inst: &mut SupplyInstrument, ui: &mut Ui, table: Rect, editable: bool) {
    let p = palette();
    let mode = inst.ui.sequence.mode;
    let (swept, fixed, fixed_label) = match mode {
        Mode::CurrentSweep => (SupplyField::Current, SupplyField::Voltage, "Voltage"),
        _ => (SupplyField::Voltage, SupplyField::Current, "Current"),
    };
    let swept_spec = inst.spec(swept);
    let fixed_spec = inst.spec(fixed);
    let limits = inst.limits();
    let cell = |row: usize, column: usize| {
        let left = table.left() + column as f32 * (SWEEP_FIELD + SWEEP_GAP);
        let top = table.top() + row as f32 * (SWEEP_ROW + SWEEP_GAP);
        Rect::from_min_size(pos2(left, top), vec2(SWEEP_FIELD, SWEEP_ROW))
    };
    let summary_rect = cell(2, 1);
    let SupplyUi { edit, sequence, .. } = &mut inst.ui;
    let fields = match mode {
        Mode::CurrentSweep => &mut sequence.current_sweep,
        _ => &mut sequence.voltage_sweep,
    };
    let resolution = swept_spec.resolution;
    let entries: [(&str, &str, (usize, usize)); 5] = [
        ("start", "Start", (0, 0)),
        ("stop", "Stop", (0, 1)),
        ("step", "Step", (1, 0)),
        ("dwell", "Dwell", (1, 1)),
        ("fixed", fixed_label, (2, 0)),
    ];
    for (what, label, (row, column)) in entries {
        let name = sweep_name(what);
        let rect = cell(row, column);
        let value = match what {
            "start" => fields.start,
            "stop" => fields.stop,
            "step" => fields.step,
            "dwell" => fields.dwell_s,
            _ => fields.fixed,
        };
        let (text, edit_text) = match what {
            "dwell" => (dwell_text(value), format!("{:.1}", dwell_kept(value))),
            "fixed" => setpoint_texts(value, &fixed_spec),
            "step" => setpoint_texts(value.max(resolution), &swept_spec),
            _ => setpoint_texts(value, &swept_spec),
        };
        let parse = |text: &str| match what {
            "dwell" => parse_value(text, "s").map(dwell_settled),
            "fixed" => parse_value(text, fixed_spec.unit).map(|value| settle(value, &fixed_spec)),
            "step" => parse_value(text, swept_spec.unit)
                .map(|value| settle(value, &swept_spec).max(resolution)),
            _ => parse_value(text, swept_spec.unit).map(|value| settle(value, &swept_spec)),
        };
        let spec = ValueSpec {
            text: &text,
            edit_text: &edit_text,
            pending: false,
            parse: &parse,
        };
        let mut typed = None;
        slot(ui, rect, (&name, "slot"), editable, |ui| {
            typed = controls::value_field(ui, &name, label, spec, SWEEP_FIELD, true, edit);
            if !editable && edit.as_ref().is_none_or(|edit| edit.name != name) {
                tip(ui, &[controls::id(&name).with("value")], Some(EDIT_TIP));
            }
        });
        if let Some(typed) = typed {
            match what {
                "start" => fields.start = typed,
                "stop" => fields.stop = typed,
                "step" => fields.step = typed,
                "dwell" => fields.dwell_s = typed,
                _ => fields.fixed = typed,
            }
        }
    }
    let program = sequence.program().clamped(limits);
    let summary = match program.problem() {
        Some(problem) => problem,
        None => {
            let steps = program.len();
            let total = steps as f64 * dwell_kept(fields_dwell(&program));
            format!("{steps} steps, {} in all", hms(total))
        }
    };
    let galley = controls::cut(
        ui,
        &summary,
        theme::font(UI, 12.0),
        p.text2,
        summary_rect.width(),
    );
    paint_from(ui, summary_rect.translate(vec2(8.0, 0.0)), galley);
}

/// The dwell of a sweep's steps.
fn fields_dwell(program: &Program) -> f64 {
    match program {
        Program::Sweep(sweep) => sweep.dwell_s,
        Program::List(_) => MIN_DWELL_S,
    }
}

/// The run column in `column`: Cycles, First and Last and the manual mode of a list; Start, Pause
/// or Resume, Stop and Next; where the sequence stands; and the line on the output.
fn run_column(
    inst: &mut SupplyInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    column: Rect,
    editable: bool,
) {
    let p = palette();
    let mut rows = crate::ui::console::widgets::Rows {
        x: column.left()..=column.right(),
        y: column.top(),
    };
    let setup = rows.next(SETUP_ROW);
    let check = rows.next(CHECK_ROW);
    let buttons = rows.next(BUTTON_ROW);
    let state_row = rows.next(STATE_ROW);
    let values_row = rows.next(VALUES_ROW);
    let hint_row = rows.next(HINT_ROW);

    if inst.ui.sequence.mode == Mode::List {
        list_setup(inst, ui, setup, check, editable);
    }

    let now = ui.input(|input| input.time);
    let state = inst
        .sequence
        .as_ref()
        .map(|reported| reported.progress.state.clone());
    let live_and_free = write_blocked(inst);
    let start_blocked = start_blocked(inst);
    let mut action = None;
    let paused = state == Some(RunState::Paused);
    let running = state == Some(RunState::Running);
    let waiting = state == Some(RunState::Waiting);
    let active = state.as_ref().is_some_and(RunState::is_active);
    let (pause_label, pause_action, pause_on, pause_tip) = if paused {
        let tip = live_and_free.unwrap_or("Go on with what was left of the step's dwell");
        ("Resume", RunAction::Resume, live_and_free.is_none(), tip)
    } else if waiting {
        (
            "Pause",
            RunAction::Pause,
            false,
            "A manual sequence waits for Next",
        )
    } else if running {
        let tip = "Hold the step: what is left of its dwell waits for Resume";
        ("Pause", RunAction::Pause, true, tip)
    } else {
        ("Pause", RunAction::Pause, false, NOT_RUNNING)
    };
    let (next_on, next_tip) = match (waiting, live_and_free) {
        (true, None) => (true, "Write the next step"),
        (true, Some(why)) => (false, why),
        (false, _) => (false, "Only a manual sequence waits for Next"),
    };
    let start_tip = start_blocked.clone().unwrap_or_else(|| {
        "Write each step's current and voltage; the output stays as it is".to_string()
    });
    let stop_tip = if active {
        "End the sequence: the supply keeps the step's setpoints"
    } else {
        NOT_RUNNING
    };
    let entries = [
        (
            START,
            "Start",
            START_WIDTH,
            start_blocked.is_none(),
            Look::Plain,
            RunAction::Start,
            start_tip,
        ),
        (
            PAUSE,
            pause_label,
            PAUSE_WIDTH,
            pause_on,
            Look::Plain,
            pause_action,
            pause_tip.to_string(),
        ),
        (
            STOP,
            "Stop",
            STOP_WIDTH,
            active,
            Look::Danger,
            RunAction::Stop,
            stop_tip.to_string(),
        ),
        (
            NEXT,
            "Next",
            NEXT_WIDTH,
            next_on,
            Look::Plain,
            RunAction::Next,
            next_tip.to_string(),
        ),
    ];
    let mut x = buttons.left();
    for (name, label, width, enabled, look, run_action, hover) in entries {
        let rect = Rect::from_x_y_ranges(x..=x + width, buttons.y_range());
        x += width + BUTTON_GAP;
        slot(ui, rect, (name, "slot"), enabled, |ui| {
            if controls::button(ui, name, label, width, look).clicked() {
                action = Some(run_action);
            }
            tip(ui, &[controls::id(name)], Some(&hover));
        });
    }
    if let Some(action) = action
        && run_click(&mut inst.ui.run_clicked, action, now)
    {
        inst.act(shell, SupplyAction::Run(action));
    }

    // Where it stands, cut at the column's edge with its whole text on hover.
    let (state_text, values_text) = match &inst.sequence {
        Some(reported) => (state_line(&reported.progress), values_line(reported, now)),
        None => ("Not started".to_string(), String::new()),
    };
    let galley = controls::cut(
        ui,
        &state_text,
        theme::font(UI, 12.0),
        p.text,
        state_row.width(),
    );
    paint_from(ui, state_row, galley);
    ui.interact(state_row, controls::id(STATE), Sense::hover());
    tip(ui, &[controls::id(STATE)], Some(&state_text));
    let galley = controls::fitted(
        ui,
        &values_text,
        theme::font(MONO, 11.0),
        p.text2,
        values_row.width(),
    );
    paint_from(ui, values_row, galley);
    let output_on = inst.data.as_ref().is_some_and(|data| data.output_on);
    let hint = if inst.live() && !output_on {
        OUTPUT_OFF
    } else {
        OUTPUT_KEPT
    };
    let galley = controls::fitted(ui, hint, theme::font(UI, 11.0), p.text3, hint_row.width());
    paint_from(ui, hint_row, galley);
    if running {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Cycles, First and Last in `setup`, the manual mode in `check`.
fn list_setup(inst: &mut SupplyInstrument, ui: &mut Ui, setup: Rect, check: Rect, editable: bool) {
    let p = palette();
    let mut row = ui.new_child(
        UiBuilder::new()
            .id_salt("supply.sequence.setup")
            .max_rect(setup)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = SETUP_GAP;
    if !editable {
        row.disable();
    }
    let modifiers = row.input(|input| input.modifiers);
    let coarse = if modifiers.shift { 10 } else { 1 };
    let SupplyUi { edit, sequence, .. } = &mut inst.ui;
    let count = sequence.steps.len();
    let entries = [
        (CYCLES, "Cycles", CYCLES_LABEL, CYCLES_SLOT),
        (FIRST, "First", FIRST_LABEL, STEP_SLOT),
        (LAST, "Last", LAST_LABEL, STEP_SLOT),
    ];
    for (index, (name, label, label_width, value_slot)) in entries.into_iter().enumerate() {
        if index > 0 {
            row.add_space(GROUP_GAP - SETUP_GAP);
        }
        let (label_rect, _) = row.allocate_exact_size(vec2(label_width, SETUP_ROW), Sense::hover());
        let galley = controls::fitted(&row, label, theme::font(UI, 11.0), p.text3, label_width);
        paint_from(&row, label_rect, galley);
        let (value, min, max) = match name {
            CYCLES => (sequence.cycles as usize, 1, MAX_CYCLES as usize),
            FIRST => (sequence.first, 1, sequence.last),
            _ => (sequence.last, sequence.first, count),
        };
        let text = value.to_string();
        let parse = |text: &str| parse_value(text, "").map(f64::round);
        let spec = ValueSpec {
            text: &text,
            edit_text: &text,
            pending: false,
            parse: &parse,
        };
        let kept = |wanted: f64| wanted.min(max as f64).max(min as f64) as usize;
        let changed = match controls::stepper(&mut row, name, spec, value_slot, true, edit) {
            Stepped::Step(steps) => Some(kept(value as f64 + f64::from(steps * coarse))),
            Stepped::Value(typed) => Some(kept(typed)),
            Stepped::None => None,
        };
        if let Some(new) = changed {
            match name {
                CYCLES => sequence.cycles = new as u32,
                FIRST => sequence.first = new,
                _ => sequence.last = new,
            }
        }
        let hover = if !editable {
            EDIT_TIP.to_string()
        } else {
            match name {
                CYCLES => format!("How often the steps run, 1 to {MAX_CYCLES}; Shift steps 10"),
                FIRST => "The first step of each cycle".to_string(),
                _ => "The last step of each cycle".to_string(),
            }
        };
        let open = edit.as_ref().is_some_and(|edit| edit.name == name);
        let mut parts = vec![
            controls::id(name).with("minus"),
            controls::id(name).with("plus"),
        ];
        if !open {
            parts.push(controls::id(name).with("value"));
        }
        tip(&row, &parts, Some(&hover));
    }

    let manual = sequence.manual;
    slot(ui, check, "supply.sequence.manual.slot", editable, |ui| {
        if controls::checkbox(ui, MANUAL, "Manual: each step holds until Next", manual).clicked() {
            sequence.manual = !manual;
        }
        let hover = if editable {
            "Each step holds until Next instead of its dwell"
        } else {
            EDIT_TIP
        };
        tip(ui, &[controls::id(MANUAL)], Some(hover));
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use eframe::egui::Key;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::logging::LogLevel;
    use crate::core::types::ConnectionState;
    use crate::kinds::supply::sequence::RunCommand;
    use crate::kinds::supply::worker::{SupplyCommand, SupplyEvent};
    use crate::ui::console::supply::layout::SEQUENCE;
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::step_field;
    use crate::ui::console::supply::tests::pending;
    use crate::ui::console::supply::values::StepSize;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_PSU, assert_region_fits, others,
        supply_benches, supply_ids,
    };

    const DRAWER: &str = "supply.region.sequence";
    const TOGGLE: &str = "supply.trend.sequence";

    /// The rows of the list the drawer shows without scrolling.
    const VISIBLE_ROWS: usize = ((SEQUENCE - HEADER - 2.0 * BODY_PAD - HEAD) / ROW) as usize;

    /// The named controls of the open drawer of the supply `id` in its mode: the rows of a list
    /// down to the last one shown without scrolling.
    pub(crate) fn drawer_controls(bench: &Bench, id: &str) -> Vec<String> {
        let editor = &bench.inst(id).ui.sequence;
        let mut names: Vec<String> = [MODE, CLOSE].map(String::from).to_vec();
        match editor.mode {
            Mode::List => {
                names.push(ADD.to_string());
                for number in 1..=editor.steps.len().min(VISIBLE_ROWS) {
                    for what in ["voltage", "current", "dwell", "remove"] {
                        names.push(row_name(number, what));
                    }
                }
                names.extend([CYCLES, FIRST, LAST, MANUAL].map(String::from));
            }
            Mode::VoltageSweep | Mode::CurrentSweep => {
                names.extend(["start", "stop", "step", "dwell", "fixed"].map(sweep_name));
            }
        }
        names.extend([START, PAUSE, STOP, NEXT, STATE].map(String::from));
        names
    }

    /// A sequence of the two steps of the default list as its worker reports it: `state` at step
    /// `step`.
    fn progress(state: RunState, step: usize) -> Progress {
        Progress {
            state,
            step,
            first: 1,
            last: 2,
            cycle: 1,
            cycles: 3,
            voltage: 5.0,
            current: 0.5,
            left: Some(Duration::from_secs(4)),
            swept: None,
        }
    }

    /// The bench of the supply `id` with its drawer open.
    fn opened(id: &str) -> Bench {
        let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
        bench.click(TOGGLE);
        bench.frames(2);
        assert!(bench.shown(DRAWER), "{id}: the drawer did not open");
        bench
    }

    fn step(voltage: f64, current: f64, dwell_s: f64) -> Step {
        Step {
            voltage,
            current,
            dwell_s,
        }
    }

    #[test]
    fn the_toggle_opens_the_drawer_and_editing_the_program_sends_nothing() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let trend = bench.rect("supply.region.trend");
            assert!(!bench.shown(DRAWER), "{id}");
            bench.click(TOGGLE);
            bench.frames(2);
            assert!(bench.shown(DRAWER), "{id}");
            // The drawer takes the bottom of the trend.
            let drawer = bench.rect(DRAWER);
            assert!((drawer.bottom() - trend.bottom()).abs() < 0.5, "{id}");
            let shorter = bench.rect("supply.region.trend");
            assert!(shorter.bottom() <= drawer.top() + 0.5, "{id}");

            bench.click(ADD);
            bench.type_into(&row_name(3, "dwell"), "2.5");
            bench.click(&row_name(1, "remove"));
            bench.click_part(CYCLES, "plus");
            bench.click(MANUAL);
            bench.frames(2);
            let editor = &bench.inst(id).ui.sequence;
            assert_eq!(editor.steps.len(), 2, "{id}");
            assert_eq!(editor.steps[1].dwell_s, 2.5, "{id}");
            assert_eq!(
                (editor.first, editor.last, editor.cycles),
                (1, 2, 2),
                "{id}"
            );
            assert!(editor.manual, "{id}");
            bench.click_item(MODE, 1);
            bench.frames(2);
            assert_eq!(bench.inst(id).ui.sequence.mode, Mode::VoltageSweep, "{id}");
            assert!(bench.shown(&sweep_name("start")), "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");

            bench.click(CLOSE);
            bench.frames(2);
            assert!(!bench.shown(DRAWER), "{id}");
            assert_eq!(bench.rect("supply.region.trend"), trend, "{id}");
            // The program stays for the next time the drawer opens.
            assert_eq!(bench.inst(id).ui.sequence.mode, Mode::VoltageSweep, "{id}");
        }
    }

    #[test]
    fn a_typed_value_is_kept_to_the_limits_the_supply_reports() {
        // The demo IPS3608 reports 36 V and 8 A.
        let mut bench = opened(IPS);
        bench.type_into(&row_name(1, "voltage"), "50");
        bench.type_into(&row_name(1, "current"), "9 A");
        bench.type_into(&row_name(2, "voltage"), "-3");
        bench.type_into(&row_name(2, "dwell"), "0.01");
        bench.type_into(&row_name(1, "dwell"), "1e6");
        bench.frames(2);
        let steps = bench.inst(IPS).ui.sequence.steps.clone();
        assert_eq!(steps[0], step(36.0, 8.0, MAX_DWELL_S));
        assert_eq!(steps[1], step(0.0, 0.5, MIN_DWELL_S));
        assert_eq!(bench.sent_to(IPS), Vec::<String>::new());
    }

    #[test]
    fn start_sends_the_program_kept_to_the_limits_and_ends_the_pending_setpoints() {
        for id in REAL_SUPPLIES {
            let mut bench = opened(id);
            let limits = bench.inst(id).limits();
            // A value from before the limits came down is kept to them when it starts.
            bench.inst_mut(id).ui.sequence.steps[0] = step(99.0, 99.0, 1.0);
            bench.with_supply(id, |inst, _| {
                step_field(inst, SupplyField::Voltage, 1, StepSize::Normal)
            });
            assert!(matches!(
                pending(&bench, id, SupplyField::Voltage),
                Some(Pending::Edited(_))
            ));
            bench.click(START);
            let commands = bench.commands_to(id);
            let Some(SupplyCommand::Run(RunCommand::Start(Program::List(list)))) =
                commands.first().cloned()
            else {
                panic!("{id}: {commands:?}");
            };
            assert_eq!(commands.len(), 1, "{id}: {commands:?}");
            let kept = step(limits.voltage, limits.current, 1.0);
            assert_eq!(list.steps[0], kept, "{id}");
            assert_eq!((list.first, list.last, list.cycles), (1, 2, 1), "{id}");
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None, "{id}");
            for other in others(id) {
                assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{id}: {other}");
            }
        }
    }

    #[test]
    fn start_needs_a_live_unlocked_supply_without_a_trip() {
        for states in [
            &[DemoState::SupplyOff][..],
            &[DemoState::SupplyTrip][..],
            &[DemoState::SupplyLocked][..],
        ] {
            let id = TEST_PSU.id;
            let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], states);
            bench.click(TOGGLE);
            bench.frames(2);
            bench.click(START);
            bench.frames(2);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{states:?}");
            // Through the instrument: a locked supply gets no start, no Resume and no Next;
            // Pause and Stop write nothing and go out.
            for action in [RunAction::Start, RunAction::Resume, RunAction::Next] {
                bench.with_supply(id, |inst, shell| inst.act(shell, SupplyAction::Run(action)));
            }
            let sent = bench.sent_to(id);
            if states.contains(&DemoState::SupplyLocked) {
                assert_eq!(sent, Vec::<String>::new(), "{states:?}");
            }
            for action in [RunAction::Pause, RunAction::Stop] {
                bench.with_supply(id, |inst, shell| inst.act(shell, SupplyAction::Run(action)));
            }
            let sent = bench.sent_to(id);
            assert_eq!(sent, ["Sequence(Pause)", "Sequence(Stop)"], "{states:?}");
        }
    }

    #[test]
    fn while_a_sequence_holds_the_setpoints_set_limit_and_memory_send_nothing() {
        for id in REAL_SUPPLIES {
            let mut bench = opened(id);
            bench.deliver(id, SupplyEvent::Run(progress(RunState::Running, 1)));
            bench.frames(2);
            assert!(bench.inst(id).sequence_active(), "{id}");
            // Set and Limit, a tile and its store, through the page and the instrument.
            bench.click_part("supply.set.voltage", "plus");
            bench.key(Key::Enter);
            bench.type_into("supply.set.current", "0.2");
            bench.click("supply.memory.1");
            bench.click("supply.memory.1.store");
            bench.frames(2);
            for action in [
                SupplyAction::Set(SupplyField::Voltage, 3.0),
                SupplyAction::Set(SupplyField::Current, 0.3),
                SupplyAction::Recall(0),
            ] {
                bench.with_supply(id, |inst, shell| inst.act(shell, action));
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let ui = &bench.inst(id).ui;
            assert!(ui.pending[0].is_none() && ui.pending[1].is_none(), "{id}");
            // The program cannot change while it runs, and Start does nothing.
            let before = bench.inst(id).ui.sequence.clone();
            bench.click(ADD);
            bench.click(&row_name(1, "remove"));
            bench.click(&row_name(1, "voltage"));
            bench.click_item(MODE, 2);
            bench.click(START);
            bench.frames(2);
            assert_eq!(bench.inst(id).ui.sequence, before, "{id}");
            assert_eq!(bench.inst(id).ui.edit, None, "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            // A protection value goes out, and so do Pause and Stop.
            bench.with_supply(id, |inst, shell| {
                inst.act(shell, SupplyAction::Set(SupplyField::Ovp, 20.0))
            });
            bench.click(PAUSE);
            bench.click(STOP);
            assert_eq!(
                bench.sent_to(id),
                ["SetOvp(20.0)", "Sequence(Pause)", "Sequence(Stop)"],
                "{id}"
            );
        }
    }

    #[test]
    fn the_buttons_follow_what_the_worker_reports() {
        let id = HM;
        let mut bench = opened(id);
        // Paused: Resume; waiting for Next: Next; ended: Start again.
        for (state, name, sent) in [
            (RunState::Paused, PAUSE, "Sequence(Resume)"),
            (RunState::Waiting, NEXT, "Sequence(Next)"),
            (RunState::Running, PAUSE, "Sequence(Pause)"),
            (RunState::Ended(RunEnd::Finished), START, "Sequence(Start)"),
        ] {
            bench.deliver(id, SupplyEvent::Run(progress(state.clone(), 2)));
            bench.frames(2);
            // Past the hold of the click before on the same button.
            bench.wait(arming::CLICK_HOLD);
            bench.click(name);
            assert_eq!(bench.sent_to(id), [sent], "{state:?}");
        }
        // Nothing runs: Pause, Stop and Next do nothing.
        bench.wait(arming::CLICK_HOLD);
        for name in [PAUSE, STOP, NEXT] {
            bench.click(name);
        }
        assert_eq!(bench.sent_to(id), Vec::<String>::new());
    }

    /// A double click on Next, Pause or Start counts once, also when the worker's report turns
    /// Pause into Resume between its clicks; a click after the hold acts. Stop takes every click.
    #[test]
    fn a_double_click_on_a_run_button_counts_once() {
        let id = HM;
        let mut bench = opened(id);
        // Waiting for Next: the second click of a double click on Next sends nothing.
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Waiting, 2)));
        bench.frames(2);
        bench.click(NEXT);
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Waiting, 2)));
        bench.frame();
        bench.click(NEXT);
        assert_eq!(bench.sent_to(id), ["Sequence(Next)"]);
        bench.wait(arming::CLICK_HOLD);
        bench.click(NEXT);
        assert_eq!(bench.sent_to(id), ["Sequence(Next)"]);

        // Running: Pause, the report of the pause, and a second click on what reads Resume now.
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Running, 2)));
        bench.frames(2);
        bench.click(PAUSE);
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Paused, 2)));
        bench.frame();
        bench.click(PAUSE);
        assert_eq!(bench.sent_to(id), ["Sequence(Pause)"]);
        bench.wait(arming::CLICK_HOLD);
        bench.click(PAUSE);
        assert_eq!(bench.sent_to(id), ["Sequence(Resume)"]);

        // Stop takes both clicks; the worker finds no sequence for the second.
        bench.click(STOP);
        bench.click(STOP);
        assert_eq!(bench.sent_to(id), ["Sequence(Stop)", "Sequence(Stop)"]);

        // Ended: a double click on Start sends one start.
        let ended = progress(RunState::Ended(RunEnd::Stopped), 2);
        bench.deliver(id, SupplyEvent::Run(ended));
        bench.frames(2);
        bench.click(START);
        bench.click(START);
        assert_eq!(bench.sent_to(id), ["Sequence(Start)"]);
    }

    #[test]
    fn only_start_pause_resume_and_next_hold_a_click() {
        let mut clicked = [None; 3];
        assert!(run_click(&mut clicked, RunAction::Pause, 1.0));
        // The same button, Pause or Resume, 0.2 s later: held, and the hold starts anew.
        assert!(!run_click(&mut clicked, RunAction::Resume, 1.2));
        assert!(!run_click(&mut clicked, RunAction::Pause, 1.6));
        assert!(run_click(&mut clicked, RunAction::Resume, 2.3));
        // Another button is not held by it; Stop never is.
        assert!(run_click(&mut clicked, RunAction::Next, 2.4));
        assert!(run_click(&mut clicked, RunAction::Start, 2.4));
        assert!(run_click(&mut clicked, RunAction::Stop, 2.4));
        assert!(run_click(&mut clicked, RunAction::Stop, 2.5));
        assert!(!run_click(&mut clicked, RunAction::Next, 2.5));
        assert!(!run_click(&mut clicked, RunAction::Start, 2.5));
    }

    #[test]
    fn the_drawer_and_the_trend_show_where_the_sequence_stands_and_the_log_its_end() {
        let id = HM;
        let mut bench = opened(id);
        let painted = bench.painted_texts();
        assert!(painted.contains(&"Not started".to_string()), "{painted:?}");
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Running, 2)));
        bench.frames(2);
        let painted = bench.painted_texts();
        for text in [
            "Running: step 2 of 1 to 2, cycle 1 of 3",
            "Sequence running",
        ] {
            assert!(painted.contains(&text.to_string()), "{text}: {painted:?}");
        }
        // What is left of the dwell counts down from the report: 4 s then, about 2.5 s now.
        bench.wait(1.5);
        let painted = bench.painted_texts();
        let left = painted
            .iter()
            .any(|text| text.starts_with("5.00 V, 0.500 A, 2.") && text.ends_with(" s left"));
        assert!(left, "{painted:?}");
        let logged = bench.app.logs.entries().len();
        let tripped = RunState::Ended(RunEnd::Tripped("OVP".to_string()));
        bench.deliver(id, SupplyEvent::Run(progress(tripped, 2)));
        bench.frames(2);
        let painted = bench.painted_texts();
        assert!(painted.contains(&"Stopped: protection trip OVP".to_string()));
        assert!(!painted.contains(&"Sequence running".to_string()));
        let entries = bench.app.logs.entries().iter().skip(logged);
        let lines: Vec<_> = entries
            .map(|entry| (entry.level, entry.message.as_str()))
            .collect();
        let line = "Sequence stopped: protection trip OVP";
        assert_eq!(lines, [(LogLevel::Warn, line)]);

        // A connection that ends while a sequence runs ends it, also without its worker's word.
        bench.deliver(id, SupplyEvent::Run(progress(RunState::Paused, 1)));
        bench.frames(2);
        assert!(bench.inst(id).sequence_active());
        bench.deliver_connection(id, ConnectionState::Error("gone".to_string()));
        bench.frames(2);
        assert!(!bench.inst(id).sequence_active());
        let warned = bench.app.logs.entries().iter().any(|entry| {
            entry.level == LogLevel::Warn
                && entry.message == "Sequence stopped: the connection ended"
        });
        assert!(warned);
    }

    #[test]
    fn the_drawer_says_when_the_output_is_off_and_start_never_switches_it() {
        for id in REAL_SUPPLIES {
            let mut bench = opened(id);
            bench.report_output(id, false);
            bench.frames(2);
            assert!(
                bench.painted_texts().contains(&OUTPUT_OFF.to_string()),
                "{id}"
            );
            bench.click(START);
            bench.report_output(id, true);
            bench.frames(2);
            assert!(
                bench.painted_texts().contains(&OUTPUT_KEPT.to_string()),
                "{id}"
            );
            assert_eq!(bench.sent_to(id), ["Sequence(Start)"], "{id}");
        }
    }

    #[test]
    fn the_list_keeps_one_to_fifty_steps_and_its_first_and_last_on_them() {
        let mut editor = Editor::default();
        assert_eq!((editor.steps.len(), editor.first, editor.last), (2, 1, 2));
        for _ in 0..60 {
            editor.add_step();
        }
        assert_eq!((editor.steps.len(), editor.last), (MAX_STEPS, MAX_STEPS));
        editor.first = 10;
        editor.last = 20;
        editor.remove_step(4); // step 5: both move down
        assert_eq!((editor.first, editor.last), (9, 19));
        editor.remove_step(30); // after them: they stay
        assert_eq!((editor.first, editor.last), (9, 19));
        editor.add_step(); // not to the end: the last stays
        assert_eq!(editor.last, 19);
        while editor.steps.len() > 1 {
            editor.remove_step(0);
        }
        editor.remove_step(0);
        assert_eq!((editor.steps.len(), editor.first, editor.last), (1, 1, 1));
        assert_eq!(editor.program().problem(), None);
    }

    #[test]
    fn the_lines_say_where_the_sequence_stands() {
        let running = progress(RunState::Running, 2);
        let line = "Running: step 2 of 1 to 2, cycle 1 of 3";
        assert_eq!(state_line(&running), line);
        let swept = Progress {
            swept: Some(Swept::Current),
            last: 31,
            ..progress(RunState::Waiting, 12)
        };
        assert_eq!(state_line(&swept), "Waits for Next: step 12 of 31");
        let stopped = progress(RunState::Ended(RunEnd::Stopped), 2);
        let line = "Stopped: step 2 of 1 to 2, cycle 1 of 3";
        assert_eq!(state_line(&stopped), line);
        let failed = RunState::Ended(RunEnd::Failed("no answer".to_string()));
        assert_eq!(state_line(&progress(failed, 2)), "Stopped: no answer");
        let reported = Reported {
            progress: progress(RunState::Running, 2),
            at: 10.0,
        };
        assert_eq!(values_line(&reported, 11.5), "5.00 V, 0.500 A, 2.5 s left");
        assert_eq!(values_line(&reported, 20.0), "5.00 V, 0.500 A, 0.0 s left");
        let long = Reported {
            progress: Progress {
                left: Some(Duration::from_secs(86_400)),
                ..progress(RunState::Paused, 2)
            },
            at: 0.0,
        };
        assert_eq!(values_line(&long, 99.0), "5.00 V, 0.500 A, 24:00:00 left");
        let ended = Reported {
            progress: progress(RunState::Ended(RunEnd::Finished), 2),
            at: 0.0,
        };
        let line = "The supply holds 5.00 V, 0.500 A";
        assert_eq!(values_line(&ended, 0.0), line);
    }

    #[test]
    fn the_drawer_fits_in_every_mode_at_every_size_and_scale() {
        for states in [
            &[DemoState::SupplySequence][..],
            &[DemoState::SupplyWide, DemoState::SupplySequence][..],
            &[
                DemoState::SupplyWide,
                DemoState::SupplySequence,
                DemoState::SupplyLocked,
            ][..],
        ] {
            for (label, id, mut bench) in supply_benches(states) {
                for mode in Mode::ALL {
                    bench.inst_mut(id).ui.sequence.mode = mode;
                    bench.frames(2);
                    let what = format!("{label} {states:?} {mode:?}");
                    let names = drawer_controls(&bench, id);
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    assert_region_fits(&mut bench, DRAWER, &names, &what);
                }
                // Fifty steps scroll; the controls but the rows stay where they are.
                bench.inst_mut(id).ui.sequence.mode = Mode::List;
                for _ in 0..MAX_STEPS {
                    bench.inst_mut(id).ui.sequence.add_step();
                }
                bench.frames(2);
                let names = drawer_controls(&bench, id);
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let what = format!("{label} {states:?} with 50 steps");
                assert_region_fits(&mut bench, DRAWER, &names, &what);
            }
        }
    }
}
