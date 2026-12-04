//! The memory strip of a supply page: a tile M1, M2, ... per preset slot of the supply, on a grid
//! of `MAX_SLOTS`, with the stored voltage and current. A click on a tile recalls it, two separate
//! clicks while the output is on or coming on, so that a double click by habit does not jump the
//! voltage on a live output; the store button of a tile writes the reported setpoints into it,
//! since a pending value is not at the supply yet.

use eframe::egui::{
    Align, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    vec2,
};
use egui_material_icons::icons::ICON_SAVE;

use super::instrument::SupplyInstrument;
use super::{NOT_CONNECTED, not_available, write_blocked};
use crate::app::instrument::Shell;
use crate::kinds::supply::{MAX_SLOTS, SupplyAction, SupplyField};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI_SEMIBOLD, palette};

/// For this long after the page switched the output on, it counts as on: until the readback the
/// supply still reports it off, and the next report can be older than the click.
pub const ON_SETTLE: f64 = 2.0;

/// Space left and right inside the strip.
const PAD_X: f32 = 16.0;
/// The slot of the section label.
const LABEL_SLOT: f32 = 58.0;
/// Between the label slot and the first tile.
const LABEL_GAP: f32 = 8.0;
/// Between two tiles.
const TILE_GAP: f32 = 8.0;
const TILE_HEIGHT: f32 = 44.0;
/// Inside a tile, left of its name.
const TILE_PAD: f32 = 8.0;
/// The slot of a tile's name: `M4` is 17.2 wide at scale 1.
const NAME_SLOT: f32 = 18.0;
/// Between the name and the values.
const NAME_GAP: f32 = 7.0;
/// The slot of the two value lines, right-aligned in it; at most what the tile leaves.
const VALUE_SLOT: f32 = 60.0;
/// Between the values and the store button.
const VALUE_GAP: f32 = 4.0;
const STORE: f32 = 22.0;
/// Between the store button and the right edge of the tile.
const STORE_INSET: f32 = 6.0;
/// Between the two value lines.
const LINE_GAP: f32 = 4.0;

const NO_DATA: &str = "--";
/// The outline of an armed tile, in `warn`; a tile that is not armed has 1 px.
const ARMED_LINE: f32 = 2.0;

/// `armed` unless its 3 s are over (`arming::still_armed`).
pub fn still_armed(armed: Option<(usize, f64)>, now: f64) -> Option<(usize, f64)> {
    armed.filter(|&(_, at)| arming::still_armed(Some(at), now).is_some())
}

/// What a click on tile `slot` (counted from 0) at `now` does: the new armed tile, and whether to recall.
/// While the output is on the tile follows `arming::arm_click`, and the arming of another tile
/// counts as none: a click less than 0.5 s after the previous click on that tile does not recall,
/// so that neither a double click nor a burst of clicks does; it re-arms the tile at `now`, so the
/// 3 s count from it.
pub fn recall_click(
    armed: Option<(usize, f64)>,
    slot: usize,
    now: f64,
    output_on: bool,
) -> (Option<(usize, f64)>, bool) {
    if !output_on {
        return (None, true);
    }
    let at = armed.and_then(|(armed_slot, at)| (armed_slot == slot).then_some(at));
    let (armed, recall) = arming::arm_click(at, now);
    (armed.map(|at| (slot, at)), recall)
}

/// Equal at 0.01 V and 0.001 A.
pub fn preset_matches(preset: (f64, f64), voltage_setpoint: f64, current_setpoint: f64) -> bool {
    (preset.0 - voltage_setpoint).abs() < 0.005 && (preset.1 - current_setpoint).abs() < 0.0005
}

/// Whether the output counts as on for a recall: it is reported on, or the page switched it on
/// less than `ON_SETTLE` ago (`SupplyUi::switched_on`).
pub fn counts_as_on(reported_on: bool, switched_on: Option<f64>, now: f64) -> bool {
    reported_on || switched_on.is_some_and(|at| now - at < ON_SETTLE)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// "M1", "M2", ...
    pub name: String,
    pub lines: [String; 2],
    pub outlined: bool,
    pub armed: bool,
    /// "Recall M3: 9.00 V, 1.000 A", with " (output is on: click twice)" while the output counts
    /// as on, "Click again within 3 s to recall M3: 9.00 V, 1.000 A" while armed;
    /// `NOT_CONNECTED` if the supply is not live, the readings-only text while it is locked.
    pub tip: String,
    /// "Store 12.00 V, 2.000 A in M3" with the reported setpoints; as `tip` while the supply is
    /// not writable.
    pub store_tip: String,
}

fn volts(value: f64) -> String {
    format!("{value:.2} V")
}

fn amps(value: f64) -> String {
    format!("{value:.3} A")
}

/// One tile per preset slot of the supply; without data their lines are "--". The lines and the
/// outline are readings, also while the tile is armed; a tile shows armed only while the supply
/// is writable.
pub(crate) fn tiles(supply: &SupplyInstrument, now: f64) -> Vec<Tile> {
    let data = supply.data.as_ref();
    let live = supply.live();
    let blocked = write_blocked(supply);
    let state = &supply.ui;
    let armed = still_armed(state.armed, now).map(|(slot, _)| slot);
    let on = data.is_some_and(|data| counts_as_on(data.output_on, state.switched_on, now));
    (0..supply.info().slots.min(MAX_SLOTS))
        .map(|slot| {
            let name = format!("M{}", slot + 1);
            let preset = data.and_then(|data| data.presets.get(slot).copied());
            let set = data.map(|data| {
                (
                    data.value(SupplyField::Voltage),
                    data.value(SupplyField::Current),
                )
            });
            let armed = supply.writable() && armed == Some(slot);
            let lines = match preset {
                Some((voltage, current)) => [volts(voltage), amps(current)],
                None => [NO_DATA.to_string(), NO_DATA.to_string()],
            };
            let outlined = live
                && preset.zip(set).is_some_and(|(preset, (voltage, current))| {
                    preset_matches(preset, voltage, current)
                });
            let (tip, store_tip) = match (blocked, preset, set) {
                (None, Some((voltage, current)), Some((set_voltage, set_current))) => {
                    let values = format!("{name}: {}, {}", volts(voltage), amps(current));
                    let tip = if armed {
                        format!("Click again within 3 s to recall {values}")
                    } else if on {
                        format!("Recall {values} (output is on: click twice)")
                    } else {
                        format!("Recall {values}")
                    };
                    (
                        tip,
                        format!(
                            "Store {}, {} in {name}",
                            volts(set_voltage),
                            amps(set_current)
                        ),
                    )
                }
                (why, _, _) => {
                    let why = why.unwrap_or(NOT_CONNECTED);
                    (why.to_string(), why.to_string())
                }
            };
            Tile {
                name,
                lines,
                outlined,
                armed,
                tip,
                store_tip,
            }
        })
        .collect()
}

/// The strip in `ui.max_rect()`: the section label, then the tiles, each one of `MAX_SLOTS` of one
/// width from the left. A tile is `supply.memory.<n>`, its store button `supply.memory.<n>.store`;
/// both are disabled unless the supply is writable. A supply without slots shows "not available"
/// where the tiles start.
pub(crate) fn show(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let now = ui.input(|input| input.time);
    let state = &mut inst.ui;
    state.armed = still_armed(state.armed, now);
    if let Some((_, at)) = state.armed {
        ui.ctx()
            .request_repaint_after(arming::repaint_after_end(at, now));
    }
    let writable = inst.writable();

    let row = Rect::from_x_y_ranges(
        area.left() + PAD_X..=area.right() - PAD_X,
        area.center().y - TILE_HEIGHT / 2.0..=area.center().y + TILE_HEIGHT / 2.0,
    );
    let label = Rect::from_min_size(row.min, vec2(LABEL_SLOT, row.height()));
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("supply.memory.label")
            .max_rect(label)
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls::section_label(&mut child, "Memory");

    let left = label.right() + LABEL_GAP;
    let grid = MAX_SLOTS as f32;
    let width = ((row.right() - left - (grid - 1.0) * TILE_GAP) / grid).max(0.0);
    let tiles = tiles(inst, now);
    if tiles.is_empty() {
        not_available(ui, Rect::from_x_y_ranges(left..=row.right(), row.y_range()));
    }
    let mut recalled = None;
    let mut stored = None;
    for (slot, tile) in tiles.iter().enumerate() {
        let x = left + slot as f32 * (width + TILE_GAP);
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(width, TILE_HEIGHT));
        let (tile_clicked, store_clicked) = draw_tile(ui, rect, slot, tile, writable);
        if store_clicked {
            stored = Some(slot);
        } else if tile_clicked {
            recalled = Some(slot);
        }
    }
    if !writable {
        return;
    }
    if let Some(slot) = stored {
        inst.act(shell, SupplyAction::Store(slot as u8));
    }
    if let Some(slot) = recalled {
        click_tile(inst, shell, slot, now);
        ui.ctx().request_repaint();
    }
}

/// A click on tile `slot` of a writable supply: arms it or recalls it (`recall_click`). A recall
/// drops the pending Set and Limit, `Edited` or `Sent`, without a warning, closes their text field
/// and ends them as the active field: a recall is a newer decision about both setpoints, and a
/// sent value it replaces would be logged as not confirmed although the supply took it. OVP, OCP
/// and OPP stay.
fn click_tile(inst: &mut SupplyInstrument, shell: &mut Shell<'_>, slot: usize, now: f64) {
    let Some(output_on) = inst.data.as_ref().map(|data| data.output_on) else {
        return;
    };
    let state = &mut inst.ui;
    let on = counts_as_on(output_on, state.switched_on, now);
    let (armed, recall) = recall_click(state.armed, slot, now, on);
    state.armed = armed;
    if !recall {
        return;
    }
    for field in [SupplyField::Voltage, SupplyField::Current] {
        state.pending[field.index()] = None;
        let name = format!("supply.set.{}", field.key());
        if state.edit.as_ref().is_some_and(|edit| edit.name == name) {
            state.edit = None;
        }
        if state.active == Some(field) {
            state.active = None;
        }
    }
    inst.act(shell, SupplyAction::Recall(slot as u8));
}

/// One tile in `rect`, disabled unless `writable`. Its click area is registered before the store
/// button, so that the button, drawn on top, takes its own clicks. Returns whether the tile and the
/// store button were clicked.
fn draw_tile(ui: &mut Ui, rect: Rect, slot: usize, tile: &Tile, writable: bool) -> (bool, bool) {
    let p = palette();
    let name = format!("supply.memory.{}", slot + 1);
    let store_name = format!("{name}.store");
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(&name)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    if !writable {
        child.disable();
    }
    let mut response = child.interact(rect, controls::id(&name), Sense::CLICK);
    if writable {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }

    let line = if tile.armed {
        p.warn
    } else if tile.outlined {
        p.accent
    } else {
        p.line
    };
    let fill = if writable && response.hovered() {
        p.bg3
    } else {
        p.bg2
    };
    let width = if tile.armed { ARMED_LINE } else { 1.0 };
    child.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(width, line),
        StrokeKind::Inside,
    );

    let name_left = rect.left() + TILE_PAD;
    let galley = controls::fitted(
        &child,
        &tile.name,
        theme::font(UI_SEMIBOLD, 10.5),
        p.text3,
        NAME_SLOT,
    );
    let pos = pos2(name_left, rect.center().y - galley.size().y / 2.0);
    child.painter().galley(pos, galley, p.text3);

    let store = Rect::from_min_size(
        pos2(
            rect.right() - STORE_INSET - STORE,
            rect.center().y - STORE / 2.0,
        ),
        vec2(STORE, STORE),
    );
    let values_left = name_left + NAME_SLOT + NAME_GAP;
    let room = (store.left() - VALUE_GAP - values_left).max(0.0);
    // An armed tile keeps its values, in amber: they are what the second click sets.
    let (first, second) = if tile.armed {
        (p.warn, p.warn)
    } else {
        (p.text, p.text2)
    };
    let slot = VALUE_SLOT.min(room);
    let galleys = [
        controls::fitted(
            &child,
            &tile.lines[0],
            theme::font(MONO_SEMIBOLD, 12.5),
            first,
            slot,
        ),
        controls::fitted(
            &child,
            &tile.lines[1],
            theme::font(MONO, 11.0),
            second,
            slot,
        ),
    ];
    let height = galleys[0].size().y + LINE_GAP + galleys[1].size().y;
    let mut y = rect.center().y - height / 2.0;
    for galley in galleys {
        // Numbers right-aligned in their slot.
        let x = values_left + slot - galley.size().x;
        let galley_height = galley.size().y;
        child.painter().galley(pos2(x, y), galley, p.text);
        y += galley_height + LINE_GAP;
    }

    let mut store_ui = child.new_child(
        UiBuilder::new()
            .id_salt(&store_name)
            .max_rect(store)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let stored = controls::mini_button(&mut store_ui, &store_name, ICON_SAVE, Look::Plain);
    tip(&child, &[controls::id(&name)], Some(&tile.tip));
    tip(&child, &[controls::id(&store_name)], Some(&tile.store_tip));
    (response.clicked(), stored.clicked())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Key};

    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::ui::console::supply::pending::Pending;
    use crate::ui::console::supply::send_typed;
    use crate::ui::console::supply::setpoint::row_model;
    use crate::ui::console::supply::tests::{assert_lacking_rows, pending, warnings};
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_BARE, TEST_PSU, assert_region_fits, fitting,
        set_text, supply_benches, supply_entry, supply_ids,
    };

    fn now(bench: &Bench) -> f64 {
        bench.ctx().input(|input| input.time)
    }

    /// The supplies of `supply_ids()` with at least `slots` slots, which a test of the tile `slots`
    /// runs over; each other one shows no such tile.
    fn with_slots(slots: usize) -> Vec<&'static str> {
        let mut ids = supply_ids();
        ids.retain(|id| {
            if supply_entry(id).info.slots >= slots {
                return true;
            }
            let bench = Bench::supply(id, [1440.0, 900.0], &[]);
            assert!(!bench.shown(&format!("supply.memory.{slots}")), "{id}");
            false
        });
        assert!(
            !ids.is_empty(),
            "no supply of the list or the test profiles has {slots} slots"
        );
        ids
    }

    /// Whether the supply `id` has an OVP; without one, checks what its page shows instead.
    fn check_ovp(bench: &Bench, id: &str) -> bool {
        let has = supply_entry(id).info.has(SupplyField::Ovp);
        if !has {
            assert_lacking_rows(bench, id, id);
        }
        has
    }

    fn armed(bench: &Bench, id: &str) -> Option<(usize, f64)> {
        bench.inst(id).ui.armed
    }

    #[test]
    fn the_first_click_arms_while_the_output_is_on() {
        // Output off: one click recalls.
        assert_eq!(recall_click(None, 2, 10.0, false), (None, true));
        assert_eq!(recall_click(Some((2, 9.0)), 2, 10.0, false), (None, true));
        // Output on: the first click arms, the second recalls.
        assert_eq!(recall_click(None, 2, 10.0, true), (Some((2, 10.0)), false));
        assert_eq!(recall_click(Some((2, 10.0)), 2, 10.5, true), (None, true));
        assert_eq!(recall_click(Some((2, 10.0)), 2, 11.0, true), (None, true));
        assert_eq!(recall_click(Some((2, 10.0)), 2, 13.0, true), (None, true));
        // A double click only arms, and the ignored click counts as the previous one: it arms the
        // tile anew at its own time, so a burst of three is held back as one of two is.
        assert_eq!(
            recall_click(Some((2, 10.0)), 2, 10.2, true),
            (Some((2, 10.2)), false)
        );
        assert_eq!(
            recall_click(Some((2, 10.0)), 2, 10.49, true),
            (Some((2, 10.49)), false)
        );
        // A burst never recalls: arm at 10.0, ignored at 10.25 and 10.5, recall at 11.0.
        let (armed, recall) = recall_click(Some((2, 10.0)), 2, 10.25, true);
        assert_eq!((armed, recall), (Some((2, 10.25)), false));
        let (armed, recall) = recall_click(armed, 2, 10.5, true);
        assert_eq!((armed, recall), (Some((2, 10.5)), false));
        assert_eq!(recall_click(armed, 2, 11.0, true), (None, true));
        // The 3 s count from the ignored click: arm at 10.0, ignored at 10.3, recall at 13.2.
        let (armed, recall) = recall_click(Some((2, 10.0)), 2, 10.3, true);
        assert_eq!((armed, recall), (Some((2, 10.3)), false));
        assert_eq!(still_armed(armed, 13.2), Some((2, 10.3)));
        assert_eq!(recall_click(armed, 2, 13.2, true), (None, true));
        // After 3 s the arming is over: the click arms again.
        assert_eq!(
            recall_click(Some((2, 10.0)), 2, 13.01, true),
            (Some((2, 13.01)), false)
        );
        // Another tile: that one is armed instead.
        assert_eq!(
            recall_click(Some((2, 10.0)), 4, 11.0, true),
            (Some((4, 11.0)), false)
        );
        assert_eq!(still_armed(Some((2, 10.0)), 12.9), Some((2, 10.0)));
        assert_eq!(still_armed(Some((2, 10.0)), 13.01), None);

        assert!(preset_matches(
            (12.0, 2.0),
            f64::from(12.0_f32),
            f64::from(2.0_f32)
        ));
        assert!(preset_matches(
            (f64::from(3.3_f32), f64::from(0.5_f32)),
            3.3,
            0.5
        ));
        assert!(!preset_matches((12.0, 2.0), 12.01, 2.0));
        assert!(!preset_matches((12.0, 2.0), 12.0, 2.001));

        // For 2 s after the page sent ON the output counts as on, whatever is reported.
        assert!(counts_as_on(true, None, 10.0));
        assert!(counts_as_on(true, Some(5.0), 10.0));
        assert!(!counts_as_on(false, None, 10.0));
        assert!(counts_as_on(false, Some(9.0), 10.0));
        assert!(counts_as_on(false, Some(8.01), 10.0));
        assert!(!counts_as_on(false, Some(8.0), 10.0));
        assert!(!counts_as_on(false, Some(5.0), 10.0));
    }

    #[test]
    fn with_the_output_on_a_tile_needs_two_separate_clicks() {
        // The third tile: every supply with three slots or more.
        for id in with_slots(3) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.memory.3");
            bench.click("supply.memory.3"); // 0.05 s later: a double click
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            let now = bench.ctx().input(|input| input.time);
            let tile = &tiles(bench.inst(id), now)[2];
            assert!(tile.armed);
            // Armed, the tile keeps its values, and its hover text says to click again.
            let data = bench.inst(id).data.clone().expect("demo data");
            let (voltage, current) = data.presets[2];
            assert_eq!(tile.lines, [volts(voltage), amps(current)], "{id}");
            let tip = format!(
                "Click again within 3 s to recall M3: {}, {}",
                volts(voltage),
                amps(current)
            );
            assert_eq!(tile.tip, tip, "{id}");
            let painted = bench.texts_in(bench.rect("supply.memory.3"));
            assert!(painted.contains(&volts(voltage)), "{id}: {painted:?}");
            assert!(painted.contains(&amps(current)), "{id}: {painted:?}");
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(id), ["RecallPreset(2)"]);

            // The arming ends after 3 s, and a click on another tile, the last one, moves it.
            let last = bench.inst(id).info().slots;
            bench.wait(1.0);
            bench.click("supply.memory.1");
            bench.wait(3.1);
            bench.click("supply.memory.1");
            bench.wait(1.0);
            bench.click(&format!("supply.memory.{last}"));
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            assert_eq!(
                bench.inst(id).ui.armed.map(|(slot, _)| slot),
                Some(last - 1)
            );
        }
    }

    #[test]
    fn a_burst_of_clicks_on_a_tile_never_recalls() {
        // The third tile: every supply with three slots or more.
        for id in with_slots(3) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            // Clicks 0.3 s apart (a click is three frames, 0.05 s): the third 0.6 s after the first.
            for _ in 0..2 {
                bench.wait(0.25);
                bench.click("supply.memory.3");
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
                assert_eq!(armed(&bench, id).map(|(slot, _)| slot), Some(2), "{id}");
            }
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(id), ["RecallPreset(2)"], "{id}");
        }
    }

    #[test]
    fn with_the_output_off_one_click_recalls() {
        // The second tile: every supply with two slots or more.
        for id in with_slots(2) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, false);
            bench.frame();
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(id), ["RecallPreset(1)"], "{id}");
            assert_eq!(armed(&bench, id), None, "{id}");
        }
    }

    #[test]
    fn a_tile_only_arms_right_after_the_switch_sent_on() {
        // The second tile: every supply with two slots or more.
        for id in with_slots(2) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, false);
            bench.frame();
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");
            // The supply still reports off.
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert_eq!(armed(&bench, id).map(|(slot, _)| slot), Some(1), "{id}");
            // A poll that was read before the write arrives (checked, statement 23).
            bench.report_output(id, false);
            bench.frame();
            bench.wait(0.6);
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(id), ["RecallPreset(1)"], "{id}");

            // 2 s after the switch sent ON, with the supply still reporting off: one click.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, false);
            bench.frame();
            bench.click("supply.output");
            assert_eq!(bench.sent_to(id), ["SetOutput(true)"], "{id}");
            bench.wait(2.1);
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(id), ["RecallPreset(1)"], "{id}");
            assert_eq!(armed(&bench, id), None, "{id}");
        }
    }

    fn lines(tile: &Tile) -> [&str; 2] {
        [tile.lines[0].as_str(), tile.lines[1].as_str()]
    }

    #[test]
    fn tiles_show_the_stored_values_and_outline_the_one_in_use() {
        let hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm_tiles = tiles(hm.inst(HM), now(&hm));
        assert_eq!(lines(&hm_tiles[3]), ["12.00 V", "2.000 A"]);
        let outlined: Vec<usize> = (0..6).filter(|&slot| hm_tiles[slot].outlined).collect();
        assert_eq!(outlined, [3]);
        let names: Vec<&str> = hm_tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(names, ["M1", "M2", "M3", "M4", "M5", "M6"]);
        assert!(hm_tiles.iter().all(|tile| !tile.armed));

        let ips = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let ips_tiles = tiles(ips.inst(IPS), now(&ips));
        assert_eq!(lines(&ips_tiles[1]), ["5.00 V", "1.200 A"]);
        let outlined: Vec<usize> = (0..6).filter(|&slot| ips_tiles[slot].outlined).collect();
        assert_eq!(outlined, [1]);
        let names: Vec<&str> = ips_tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(names, ["M1", "M2", "M3", "M4", "M5", "M6"]);

        for id in REAL_SUPPLIES {
            let off = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            let off_tiles = tiles(off.inst(id), now(&off));
            assert!(off_tiles.iter().all(|tile| !tile.outlined), "{id}");
            let expected = match id {
                HM => ["12.00 V", "2.000 A"],
                IPS => ["12.00 V", "1.000 A"],
                _ => unreachable!("{id}"),
            };
            assert_eq!(lines(&off_tiles[3]), expected, "{id}");
            for tile in &off_tiles {
                assert_eq!(tile.tip, NOT_CONNECTED, "{id}");
                assert_eq!(tile.store_tip, NOT_CONNECTED, "{id}");
            }

            let mixed = Bench::supply_mixed(id, [1440.0, 900.0]);
            for tile in tiles(mixed.inst(id), now(&mixed)) {
                assert_eq!(lines(&tile), ["--", "--"], "{id}");
                assert!(!tile.outlined, "{id}");
            }
        }

        let mut hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        let tile = &tiles(hm.inst(HM), now(&hm))[2];
        assert_eq!(
            tile.tip,
            "Recall M3: 9.00 V, 1.000 A (output is on: click twice)"
        );
        assert_eq!(tile.store_tip, "Store 12.00 V, 2.000 A in M3");
        hm.report_output(HM, false);
        let tile = &tiles(hm.inst(HM), now(&hm))[2];
        assert_eq!(tile.tip, "Recall M3: 9.00 V, 1.000 A");
    }

    #[test]
    fn store_writes_what_the_supply_reports_not_a_pending_value() {
        for id in REAL_SUPPLIES {
            let expected = match id {
                HM => "SavePreset(5, MemoryPreset { voltage: 12.0, current: 2.0 })",
                IPS => "SavePreset(5, MemoryPreset { voltage: 5.0, current: 1.2 })",
                _ => unreachable!("{id}"),
            };
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.click("supply.memory.6.store");
            assert_eq!(bench.sent_to(id), [expected], "{id}");
            assert!(
                matches!(
                    pending(&bench, id, SupplyField::Voltage),
                    Some(Pending::Edited(_))
                ),
                "{id}"
            );
            assert_eq!(armed(&bench, id), None, "{id}");
        }
    }

    #[test]
    fn a_recall_drops_the_pending_setpoints() {
        // The first tile: every supply with a slot; the OVP where the supply has one.
        for id in with_slots(1) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let has_ovp = check_ovp(&bench, id);
            bench.report_output(id, false);
            bench.frame();
            bench.click_step(id, SupplyField::Voltage, "plus");
            bench.click_step(id, SupplyField::Current, "plus");
            if has_ovp {
                bench.click_step(id, SupplyField::Ovp, "plus");
            }
            assert!(pending(&bench, id, SupplyField::Voltage).is_some(), "{id}");
            assert!(pending(&bench, id, SupplyField::Current).is_some(), "{id}");
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(id), ["RecallPreset(0)"], "{id}");
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None, "{id}");
            assert_eq!(pending(&bench, id, SupplyField::Current), None, "{id}");
            if has_ovp {
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Ovp),
                        Some(Pending::Edited(_))
                    ),
                    "{id}"
                );
            }
        }
    }

    fn active(bench: &Bench, id: &str) -> Option<SupplyField> {
        bench.inst(id).ui.active
    }

    #[test]
    fn a_recall_ends_the_set_and_limit_row_and_enter_sends_nothing_after_it() {
        // The first tile: every supply with a slot; the OVP where the supply has one.
        for id in with_slots(1) {
            // Through the page: OVP stepped, Limit sent, Set stepped last (the active field).
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let has_ovp = check_ovp(&bench, id);
            bench.report_output(id, false);
            bench.frame();
            if has_ovp {
                bench.click_step(id, SupplyField::Ovp, "plus");
            }
            let at = now(&bench);
            bench.with_supply(id, |inst, shell| {
                let amps = fitting(inst, SupplyField::Current, 0.5);
                send_typed(inst, shell, SupplyField::Current, amps, at)
            });
            bench.wait(1.0);
            bench.click_step(id, SupplyField::Voltage, "plus");
            assert_eq!(active(&bench, id), Some(SupplyField::Voltage), "{id}");
            let _ = bench.sent_to(id);
            bench.wait(1.0);
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(id), ["RecallPreset(0)"], "{id}");
            assert_eq!(pending(&bench, id, SupplyField::Voltage), None, "{id}");
            assert_eq!(pending(&bench, id, SupplyField::Current), None, "{id}");
            assert_eq!(active(&bench, id), None, "{id}");
            bench.frame();
            bench.key(Key::Enter);
            bench.frames(2);
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            if has_ovp {
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Ovp),
                        Some(Pending::Edited(_))
                    ),
                    "{id}"
                );
            }

            // The recall itself (a click on a tile also ends the row by its press, as any press
            // outside the row does):
            // an open text field of Set or Limit is closed and the field is no longer active.
            for field in [SupplyField::Voltage, SupplyField::Current] {
                let what = format!("{id} {field:?}");
                let name = format!("supply.set.{}", field.key());
                let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
                bench.report_output(id, false);
                bench.frame();
                bench.click_step(id, field, "plus");
                bench.wait(1.0);
                bench.click_part(&name, "value");
                bench.frame();
                bench.step(vec![Event::Text("1".to_string())], 1.0 / 60.0);
                let state = &bench.inst(id).ui;
                assert!(
                    state.edit.as_ref().is_some_and(|edit| edit.name == name),
                    "{what}"
                );
                assert_eq!(state.active, Some(field), "{what}");
                let at = now(&bench);
                bench.with_supply(id, |inst, shell| click_tile(inst, shell, 0, at));
                assert_eq!(bench.sent_to(id), ["RecallPreset(0)"], "{what}");
                let state = &bench.inst(id).ui;
                assert!(state.edit.is_none(), "{what}");
                assert_eq!(state.active, None, "{what}");
                assert_eq!(pending(&bench, id, field), None, "{what}");
                bench.frames(2);
                bench.key(Key::Enter);
                bench.frames(2);
                assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}");
            }
        }
    }

    #[test]
    fn a_recall_drops_sent_set_and_limit_without_a_warning() {
        // The first tile: every supply with a slot; the OVP where the supply has one.
        for id in with_slots(1) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let has_ovp = check_ovp(&bench, id);
            bench.report_output(id, false);
            bench.frame();
            let at = now(&bench);
            // 3.3 V, 0.5 A and an OVP of 13.3 V where the supply takes them (`fitting`).
            let inst = bench.inst(id);
            let volts = fitting(inst, SupplyField::Voltage, 3.3);
            let amps = fitting(inst, SupplyField::Current, 0.5);
            let ovp = has_ovp.then(|| fitting(inst, SupplyField::Ovp, 13.3));
            bench.with_supply(id, |inst, shell| {
                send_typed(inst, shell, SupplyField::Voltage, volts, at)
            });
            bench.with_supply(id, |inst, shell| {
                send_typed(inst, shell, SupplyField::Current, amps, at)
            });
            let mut sent = vec![
                set_text(SupplyField::Voltage, volts),
                set_text(SupplyField::Current, amps),
            ];
            if let Some(ovp) = ovp {
                bench.with_supply(id, |inst, shell| {
                    send_typed(inst, shell, SupplyField::Ovp, ovp, at)
                });
                sent.push(set_text(SupplyField::Ovp, ovp));
            }
            // "SetVoltage(3.3)", "SetCurrent(0.5)" and "SetOvp(13.3)" for the supplies of the tree.
            assert_eq!(bench.sent_to(id), sent, "{id}");
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(id), ["RecallPreset(0)"], "{id}");
            for field in [SupplyField::Voltage, SupplyField::Current] {
                assert_eq!(pending(&bench, id, field), None, "{id} {field:?}");
                let row = row_model(bench.inst(id), field);
                assert!(!row.amber, "{id} {field:?}");
            }
            if has_ovp {
                assert!(
                    matches!(
                        pending(&bench, id, SupplyField::Ovp),
                        Some(Pending::Sent { .. })
                    ),
                    "{id}"
                );
            }
            bench.wait(3.1);
            bench.frame();
            let logged = warnings(&bench);
            if has_ovp {
                assert_eq!(logged.len(), 1, "{id} {logged:?}");
                assert!(logged[0].contains("did not confirm the OVP "), "{logged:?}");
                assert_eq!(pending(&bench, id, SupplyField::Ovp), None, "{id}");
            } else {
                // Nothing was sent that the supply could leave unconfirmed.
                assert_eq!(logged, Vec::<String>::new(), "{id}");
            }
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
    }

    #[test]
    fn losing_the_connection_disarms_the_tile() {
        // The third tile: every supply with three slots or more.
        for id in with_slots(3) {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.memory.3");
            assert_eq!(armed(&bench, id).map(|(slot, _)| slot), Some(2), "{id}");
            bench.deliver_connection(id, ConnectionState::Disconnected);
            bench.frame();
            assert_eq!(armed(&bench, id), None, "{id}");
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            assert_eq!(armed(&bench, id), None, "{id}");

            // Leaving the page disarms too.
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.report_output(id, true); // as its worker reports it; a demo may have it off
            bench.click("supply.memory.3");
            assert!(armed(&bench, id).is_some(), "{id}");
            bench.app.selected = AppTab::Logs;
            bench.frame();
            bench.app.selected = AppTab::Device(id);
            bench.frame();
            assert_eq!(armed(&bench, id), None, "{id}");
        }
    }

    #[test]
    fn the_tiles_of_a_locked_supply_say_why_and_do_nothing() {
        const LOCKED: &str = "Readings only: unlock control in the Connection section";
        let id = TEST_PSU.id;
        let states = [DemoState::SupplyLocked, DemoState::SupplyArmed];
        let mut bench = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &states);
        let free = Bench::with_extra(&TEST_PSU, [1440.0, 900.0], &[]);
        let locked = tiles(bench.inst(id), now(&bench));
        let unlocked = tiles(free.inst(id), now(&free));
        for (tile, free) in locked.iter().zip(&unlocked) {
            // The stored values and the outline are readings; the armed tile is not shown armed.
            assert_eq!((&tile.lines, tile.outlined), (&free.lines, free.outlined));
            assert!(!tile.armed, "{}", tile.name);
            assert_eq!(
                (tile.tip.as_str(), tile.store_tip.as_str()),
                (LOCKED, LOCKED)
            );
        }
        for n in 1..=3 {
            let tile = format!("supply.memory.{n}");
            bench.click(&tile);
            bench.wait(1.0);
            bench.click(&tile);
            bench.wait(1.0);
            bench.click(&format!("{tile}.store"));
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{tile}");
            // No click arms a tile: the demo's arming stays until its 3 s are over.
            let armed = armed(&bench, id);
            assert!(
                armed.is_none_or(|armed| armed == (2, 0.0)),
                "{tile}: {armed:?}"
            );
        }
    }

    #[test]
    fn a_supply_without_slots_shows_no_tile() {
        let bench = Bench::with_extra(&TEST_BARE, [1440.0, 900.0], &[]);
        for n in 0..=MAX_SLOTS {
            assert!(!bench.shown(&format!("supply.memory.{n}")), "{n}");
        }
        // The strip keeps its label and reads "not available".
        let region = bench.rect("supply.region.memory");
        let painted = bench.painted_rects();
        let inside = |wanted: &str| {
            painted
                .iter()
                .any(|(text, rect)| text == wanted && region.contains_rect(*rect))
        };
        assert!(inside("MEMORY"), "{painted:?}");
        assert!(inside("not available"), "{painted:?}");
    }

    #[test]
    fn the_memory_strip_fits_at_every_size_and_scale() {
        let region = "supply.region.memory";
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyArmed][..],
            &[DemoState::SupplyOff][..],
        ] {
            for (label, id, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                // A tile per slot of the supply.
                let slots = bench.inst(id).info().slots;
                let names: Vec<String> =
                    (1..=slots).map(|n| format!("supply.memory.{n}")).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                assert_region_fits(&mut bench, region, &names, &what);
                assert!(
                    !bench.shown(&format!("supply.memory.{}", slots + 1)),
                    "{what}"
                );
                if slots == 0 {
                    // No tile: the strip reads "not available".
                    let texts = bench.texts_in(bench.rect(region));
                    assert!(texts.iter().any(|text| text == "not available"), "{what}");
                    continue;
                }
                let width = bench.rect(names[0]).width();
                for name in &names {
                    let tile = bench.rect(name);
                    let store = bench.rect(&format!("{name}.store"));
                    assert!(
                        tile.contains_rect(store),
                        "{what}: the store button at {store:?} leaves {name} at {tile:?}"
                    );
                    assert!(
                        (tile.width() - width).abs() < 0.5,
                        "{what}: {name} is {} wide, M1 {width}",
                        tile.width()
                    );
                }
            }
        }
    }
}
