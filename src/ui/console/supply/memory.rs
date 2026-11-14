//! The memory strip of a supply page: six tiles M1 to M6 with the stored voltage and current. A
//! click on a tile recalls it, two separate clicks while the output is on (deviations 6 and 29);
//! the store button of a tile writes the reported setpoints into it (deviation 7).

use std::time::Duration;

use eframe::egui::{
    Align, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    vec2,
};
use egui_material_icons::icons::ICON_SAVE;

use super::{NOT_CONNECTED, ui_of};
use crate::app::HomeControlApp;
use crate::app::supplies::{SupplyAction, SupplyField, SupplyKind};
use crate::ui::console::arming;
/// A tile stays armed for `ARM_SECS` after the first click; a click on the armed tile less than
/// `arming::ARM_MIN_GAP` after the previous click on that tile does not recall and counts as the
/// previous click (deviations 6 and 36): a burst of clicks never recalls.
pub use crate::ui::console::arming::ARM_SECS;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, UI_SEMIBOLD, palette};

/// For this long after the page sent `SetOutput(true)` the output counts as on (deviation 29).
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
/// The slot of `M1`. "Sizes" says 16; `M4` is 17.2 wide at scale 1.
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
const ARMED_LINES: [&str; 2] = ["Click again", "to recall"];

/// `armed` unless its 3 s are over (`arming::still_armed`).
pub fn still_armed(armed: Option<(usize, f64)>, now: f64) -> Option<(usize, f64)> {
    armed.filter(|&(_, at)| arming::still_armed(Some(at), now).is_some())
}

/// What a click on tile `slot` (0 to 5) at `now` does: the new armed tile, and whether to recall.
/// While the output is on the tile follows `arming::arm_click`, and the arming of another tile
/// counts as none: a click less than 0.5 s after the previous click on that tile does not recall
/// (deviations 6 and 36); it re-arms the tile at `now`, so the 3 s count from it.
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

/// Whether the output counts as on for a recall (deviation 29): it is reported on, or the page
/// sent `SetOutput(true)` less than `ON_SETTLE` ago (`SupplyUi::switched_on`, Task 7).
pub fn counts_as_on(reported_on: bool, switched_on: Option<f64>, now: f64) -> bool {
    reported_on || switched_on.is_some_and(|at| now - at < ON_SETTLE)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// "M1" to "M6".
    pub name: String,
    pub lines: [String; 2],
    pub outlined: bool,
    pub armed: bool,
    /// "Recall M3: 9.00 V, 1.000 A", with " (output is on: click twice)" while the output counts
    /// as on; `NOT_CONNECTED` if the supply is not live.
    pub tip: String,
    /// "Store 12.00 V, 2.000 A in M3" with the reported setpoints; `NOT_CONNECTED` if not live.
    pub store_tip: String,
}

fn volts(value: f64) -> String {
    format!("{value:.2} V")
}

fn amps(value: f64) -> String {
    format!("{value:.3} A")
}

/// Six tiles; without data their lines are "--".
pub fn tiles(app: &HomeControlApp, kind: SupplyKind, now: f64) -> Vec<Tile> {
    let data = app.supply_data(kind);
    let live = app.supply_live(kind);
    let state = &app.console.supplies[kind.index()];
    let armed = still_armed(state.armed, now).map(|(slot, _)| slot);
    let on = data
        .as_ref()
        .is_some_and(|data| counts_as_on(data.output_on, state.switched_on, now));
    (0..6)
        .map(|slot| {
            let name = format!("M{}", slot + 1);
            let preset = data.as_ref().map(|data| data.presets[slot]);
            let set = data.as_ref().map(|data| {
                (
                    data.value(SupplyField::Voltage),
                    data.value(SupplyField::Current),
                )
            });
            let armed = live && armed == Some(slot);
            let lines = match preset {
                _ if armed => ARMED_LINES.map(str::to_string),
                Some((voltage, current)) => [volts(voltage), amps(current)],
                None => [NO_DATA.to_string(), NO_DATA.to_string()],
            };
            let outlined = live
                && preset.zip(set).is_some_and(|(preset, (voltage, current))| {
                    preset_matches(preset, voltage, current)
                });
            let (tip, store_tip) = match (live, preset, set) {
                (true, Some((voltage, current)), Some((set_voltage, set_current))) => {
                    let suffix = if on {
                        " (output is on: click twice)"
                    } else {
                        ""
                    };
                    (
                        format!(
                            "Recall {name}: {}, {}{suffix}",
                            volts(voltage),
                            amps(current)
                        ),
                        format!(
                            "Store {}, {} in {name}",
                            volts(set_voltage),
                            amps(set_current)
                        ),
                    )
                }
                _ => (NOT_CONNECTED.to_string(), NOT_CONNECTED.to_string()),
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

/// The strip in `ui.max_rect()`: the section label, then six tiles of one width. A tile is
/// `supply.memory.<n>`, its store button `supply.memory.<n>.store`.
pub fn show(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind) {
    let area = ui.max_rect();
    let now = ui.input(|input| input.time);
    let state = ui_of(app, kind);
    state.armed = still_armed(state.armed, now);
    if let Some((_, at)) = state.armed {
        // Just past the end, so that the frame sees the arming over.
        let left = (at + ARM_SECS - now).max(0.0) + 0.01;
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left));
    }
    let live = app.supply_live(kind);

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
    let width = ((row.right() - left - 5.0 * TILE_GAP) / 6.0).max(0.0);
    let mut recalled = None;
    let mut stored = None;
    for (slot, tile) in tiles(app, kind, now).iter().enumerate() {
        let x = left + slot as f32 * (width + TILE_GAP);
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(width, TILE_HEIGHT));
        let (tile_clicked, store_clicked) = draw_tile(ui, rect, slot, tile, live);
        if store_clicked {
            stored = Some(slot);
        } else if tile_clicked {
            recalled = Some(slot);
        }
    }
    if !live {
        return;
    }
    if let Some(slot) = stored {
        app.supply_act(kind, SupplyAction::Store(slot as u8));
    }
    if let Some(slot) = recalled {
        click_tile(app, kind, slot, now);
        ui.ctx().request_repaint();
    }
}

/// A click on tile `slot` of a live supply: arms it or recalls it (`recall_click`). A recall
/// drops the pending Set and Limit, `Edited` or `Sent`, without a warning, closes their text field
/// and ends them as the active field (deviations 5 and 37); OVP, OCP and OPP stay.
fn click_tile(app: &mut HomeControlApp, kind: SupplyKind, slot: usize, now: f64) {
    let Some(data) = app.supply_data(kind) else {
        return;
    };
    let state = ui_of(app, kind);
    let on = counts_as_on(data.output_on, state.switched_on, now);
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
    app.supply_act(kind, SupplyAction::Recall(slot as u8));
}

/// One tile in `rect`. Its click area is registered before the store button, so that the button,
/// drawn on top, takes its own clicks. Returns whether the tile and the store button were clicked.
fn draw_tile(ui: &mut Ui, rect: Rect, slot: usize, tile: &Tile, live: bool) -> (bool, bool) {
    let p = palette();
    let name = format!("supply.memory.{}", slot + 1);
    let store_name = format!("{name}.store");
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(&name)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    if !live {
        child.disable();
    }
    let mut response = child.interact(rect, controls::id(&name), Sense::CLICK);
    if live {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }

    let line = if tile.armed {
        p.warn
    } else if tile.outlined {
        p.accent
    } else {
        p.line
    };
    let fill = if live && response.hovered() {
        p.bg3
    } else {
        p.bg2
    };
    child.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, line),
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
    let galleys = if tile.armed {
        let font = theme::font(UI, 11.0);
        tile.lines
            .clone()
            .map(|text| controls::fitted(&child, &text, font.clone(), p.warn, room))
    } else {
        let slot = VALUE_SLOT.min(room);
        [
            controls::fitted(
                &child,
                &tile.lines[0],
                theme::font(MONO_SEMIBOLD, 12.5),
                p.text,
                slot,
            ),
            controls::fitted(
                &child,
                &tile.lines[1],
                theme::font(MONO, 11.0),
                p.text2,
                slot,
            ),
        ]
    };
    let height = galleys[0].size().y + LINE_GAP + galleys[1].size().y;
    let mut y = rect.center().y - height / 2.0;
    for galley in galleys {
        // Numbers right-aligned in their slot, the two lines of an armed tile from its left.
        let x = if tile.armed {
            values_left
        } else {
            values_left + VALUE_SLOT.min(room) - galley.size().x
        };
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
    use crate::ui::console::supply::tests::{pending, warnings};
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HM: SupplyKind = SupplyKind::Hanmatek;
    const IPS: SupplyKind = SupplyKind::Fnirsi;

    fn now(bench: &Bench) -> f64 {
        bench.ctx().input(|input| input.time)
    }

    fn armed(bench: &Bench, kind: SupplyKind) -> Option<(usize, f64)> {
        bench.app.console.supplies[kind.index()].armed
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
        // A double click only arms, and the ignored click counts as the previous one (deviation 36;
        // these two vectors and the two chains were changed and added by that ruling, after Task 10
        // was committed with `(Some((2, 10.0)), false)` in both).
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
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]); // the demo output is on
            bench.click("supply.memory.3");
            bench.click("supply.memory.3"); // 0.05 s later: a double click
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
            let now = bench.ctx().input(|input| input.time);
            let tile = &tiles(&bench.app, kind, now)[2];
            assert!(tile.armed);
            assert_eq!(
                tile.lines,
                ["Click again".to_string(), "to recall".to_string()]
            );
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(2)"]);

            // The arming ends after 3 s, and a click on another tile moves it.
            bench.wait(1.0);
            bench.click("supply.memory.1");
            bench.wait(3.1);
            bench.click("supply.memory.1");
            bench.wait(1.0);
            bench.click("supply.memory.5");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new());
            assert_eq!(
                bench.app.console.supplies[kind.index()]
                    .armed
                    .map(|(slot, _)| slot),
                Some(4)
            );
        }
    }

    #[test]
    fn a_burst_of_clicks_on_a_tile_never_recalls() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]); // the demo output is on
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            // Clicks 0.3 s apart (a click is three frames, 0.05 s): the third 0.6 s after the first.
            for _ in 0..2 {
                bench.wait(0.25);
                bench.click("supply.memory.3");
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
                assert_eq!(
                    armed(&bench, kind).map(|(slot, _)| slot),
                    Some(2),
                    "{kind:?}"
                );
            }
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(2)"], "{kind:?}");
        }
    }

    #[test]
    fn with_the_output_off_one_click_recalls() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(1)"], "{kind:?}");
            assert_eq!(armed(&bench, kind), None, "{kind:?}");
        }
    }

    #[test]
    fn a_tile_only_arms_right_after_the_switch_sent_on() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");
            // The supply still reports off.
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert_eq!(
                armed(&bench, kind).map(|(slot, _)| slot),
                Some(1),
                "{kind:?}"
            );
            // A poll that was read before the write arrives (checked, statement 23).
            bench.report_output(kind, false);
            bench.frame();
            bench.wait(0.6);
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(1)"], "{kind:?}");

            // 2 s after the switch sent ON, with the supply still reporting off: one click.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click("supply.output");
            assert_eq!(bench.sent_to(kind), ["SetOutput(true)"], "{kind:?}");
            bench.wait(2.1);
            bench.click("supply.memory.2");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(1)"], "{kind:?}");
            assert_eq!(armed(&bench, kind), None, "{kind:?}");
        }
    }

    fn lines(tile: &Tile) -> [&str; 2] {
        [tile.lines[0].as_str(), tile.lines[1].as_str()]
    }

    #[test]
    fn tiles_show_the_stored_values_and_outline_the_one_in_use() {
        let hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        let hm_tiles = tiles(&hm.app, HM, now(&hm));
        assert_eq!(lines(&hm_tiles[3]), ["12.00 V", "2.000 A"]);
        let outlined: Vec<usize> = (0..6).filter(|&slot| hm_tiles[slot].outlined).collect();
        assert_eq!(outlined, [3]);
        let names: Vec<&str> = hm_tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(names, ["M1", "M2", "M3", "M4", "M5", "M6"]);
        assert!(hm_tiles.iter().all(|tile| !tile.armed));

        let ips = Bench::supply(IPS, [1440.0, 900.0], &[]);
        let ips_tiles = tiles(&ips.app, IPS, now(&ips));
        assert_eq!(lines(&ips_tiles[1]), ["5.00 V", "1.200 A"]);
        let outlined: Vec<usize> = (0..6).filter(|&slot| ips_tiles[slot].outlined).collect();
        assert_eq!(outlined, [1]);
        let names: Vec<&str> = ips_tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(names, ["M1", "M2", "M3", "M4", "M5", "M6"]);

        for kind in SupplyKind::ALL {
            let off = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            let off_tiles = tiles(&off.app, kind, now(&off));
            assert!(off_tiles.iter().all(|tile| !tile.outlined), "{kind:?}");
            let expected = match kind {
                SupplyKind::Hanmatek => ["12.00 V", "2.000 A"],
                SupplyKind::Fnirsi => ["12.00 V", "1.000 A"],
            };
            assert_eq!(lines(&off_tiles[3]), expected, "{kind:?}");
            for tile in &off_tiles {
                assert_eq!(tile.tip, NOT_CONNECTED, "{kind:?}");
                assert_eq!(tile.store_tip, NOT_CONNECTED, "{kind:?}");
            }

            let mixed = Bench::supply_mixed(kind, [1440.0, 900.0]);
            for tile in tiles(&mixed.app, kind, now(&mixed)) {
                assert_eq!(lines(&tile), ["--", "--"], "{kind:?}");
                assert!(!tile.outlined, "{kind:?}");
            }
        }

        let mut hm = Bench::supply(HM, [1440.0, 900.0], &[]);
        let tile = &tiles(&hm.app, HM, now(&hm))[2];
        assert_eq!(
            tile.tip,
            "Recall M3: 9.00 V, 1.000 A (output is on: click twice)"
        );
        assert_eq!(tile.store_tip, "Store 12.00 V, 2.000 A in M3");
        hm.report_output(HM, false);
        let tile = &tiles(&hm.app, HM, now(&hm))[2];
        assert_eq!(tile.tip, "Recall M3: 9.00 V, 1.000 A");
    }

    #[test]
    fn store_writes_what_the_supply_reports_not_a_pending_value() {
        for kind in SupplyKind::ALL {
            let expected = match kind {
                SupplyKind::Hanmatek => {
                    "SavePreset(5, MemoryPreset { voltage: 12.0, current: 2.0 })"
                }
                SupplyKind::Fnirsi => "SavePreset(5, MemoryPreset { voltage: 5.0, current: 1.2 })",
            };
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click_part("supply.set.voltage", "plus");
            bench.click("supply.memory.6.store");
            assert_eq!(bench.sent_to(kind), [expected], "{kind:?}");
            assert!(
                matches!(
                    pending(&bench, kind, SupplyField::Voltage),
                    Some(Pending::Edited(_))
                ),
                "{kind:?}"
            );
            assert_eq!(armed(&bench, kind), None, "{kind:?}");
        }
    }

    #[test]
    fn a_recall_drops_the_pending_setpoints() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click_part("supply.set.voltage", "plus");
            bench.click_part("supply.set.current", "plus");
            bench.click_part("supply.set.ovp", "plus");
            assert!(
                pending(&bench, kind, SupplyField::Voltage).is_some(),
                "{kind:?}"
            );
            assert!(
                pending(&bench, kind, SupplyField::Current).is_some(),
                "{kind:?}"
            );
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(0)"], "{kind:?}");
            assert_eq!(
                pending(&bench, kind, SupplyField::Voltage),
                None,
                "{kind:?}"
            );
            assert_eq!(
                pending(&bench, kind, SupplyField::Current),
                None,
                "{kind:?}"
            );
            assert!(
                matches!(
                    pending(&bench, kind, SupplyField::Ovp),
                    Some(Pending::Edited(_))
                ),
                "{kind:?}"
            );
        }
    }

    fn active(bench: &Bench, kind: SupplyKind) -> Option<SupplyField> {
        bench.app.console.supplies[kind.index()].active
    }

    #[test]
    fn a_recall_ends_the_set_and_limit_row_and_enter_sends_nothing_after_it() {
        for kind in SupplyKind::ALL {
            // Through the page: OVP stepped, Limit sent, Set stepped last (the active field).
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            bench.click_part("supply.set.ovp", "plus");
            let at = now(&bench);
            send_typed(&mut bench.app, kind, SupplyField::Current, 0.5, at);
            bench.wait(1.0);
            bench.click_part("supply.set.voltage", "plus");
            assert_eq!(active(&bench, kind), Some(SupplyField::Voltage), "{kind:?}");
            let _ = bench.sent_to(kind);
            bench.wait(1.0);
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(0)"], "{kind:?}");
            assert_eq!(
                pending(&bench, kind, SupplyField::Voltage),
                None,
                "{kind:?}"
            );
            assert_eq!(
                pending(&bench, kind, SupplyField::Current),
                None,
                "{kind:?}"
            );
            assert_eq!(active(&bench, kind), None, "{kind:?}");
            bench.frame();
            bench.key(Key::Enter);
            bench.frames(2);
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert!(
                matches!(
                    pending(&bench, kind, SupplyField::Ovp),
                    Some(Pending::Edited(_))
                ),
                "{kind:?}"
            );

            // The recall itself (a click on a tile also ends the row by its press, deviation 28):
            // an open text field of Set or Limit is closed and the field is no longer active.
            for field in [SupplyField::Voltage, SupplyField::Current] {
                let what = format!("{kind:?} {field:?}");
                let name = format!("supply.set.{}", field.key());
                let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
                bench.report_output(kind, false);
                bench.frame();
                bench.click_part(&name, "plus");
                bench.wait(1.0);
                bench.click_part(&name, "value");
                bench.frame();
                bench.step(vec![Event::Text("1".to_string())], 1.0 / 60.0);
                let state = &bench.app.console.supplies[kind.index()];
                assert!(
                    state.edit.as_ref().is_some_and(|edit| edit.name == name),
                    "{what}"
                );
                assert_eq!(state.active, Some(field), "{what}");
                let at = now(&bench);
                click_tile(&mut bench.app, kind, 0, at);
                assert_eq!(bench.sent_to(kind), ["RecallPreset(0)"], "{what}");
                let state = &bench.app.console.supplies[kind.index()];
                assert!(state.edit.is_none(), "{what}");
                assert_eq!(state.active, None, "{what}");
                assert_eq!(pending(&bench, kind, field), None, "{what}");
                bench.frames(2);
                bench.key(Key::Enter);
                bench.frames(2);
                assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{what}");
            }
        }
    }

    #[test]
    fn a_recall_drops_sent_set_and_limit_without_a_warning() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.report_output(kind, false);
            bench.frame();
            let at = now(&bench);
            send_typed(&mut bench.app, kind, SupplyField::Voltage, 3.3, at);
            send_typed(&mut bench.app, kind, SupplyField::Current, 0.5, at);
            send_typed(&mut bench.app, kind, SupplyField::Ovp, 13.3, at);
            assert_eq!(
                bench.sent_to(kind),
                ["SetVoltage(3.3)", "SetCurrent(0.5)", "SetOvp(13.3)"],
                "{kind:?}"
            );
            bench.click("supply.memory.1");
            assert_eq!(bench.sent_to(kind), ["RecallPreset(0)"], "{kind:?}");
            for field in [SupplyField::Voltage, SupplyField::Current] {
                assert_eq!(pending(&bench, kind, field), None, "{kind:?} {field:?}");
                let row = row_model(&bench.app, kind, field);
                assert!(!row.amber, "{kind:?} {field:?}");
            }
            assert!(
                matches!(
                    pending(&bench, kind, SupplyField::Ovp),
                    Some(Pending::Sent { .. })
                ),
                "{kind:?}"
            );
            bench.wait(3.1);
            bench.frame();
            let logged = warnings(&bench);
            assert_eq!(logged.len(), 1, "{kind:?} {logged:?}");
            assert!(logged[0].contains("did not confirm the OVP "), "{logged:?}");
            assert_eq!(pending(&bench, kind, SupplyField::Ovp), None, "{kind:?}");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
        }
    }

    #[test]
    fn losing_the_connection_disarms_the_tile() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.memory.3");
            assert_eq!(
                armed(&bench, kind).map(|(slot, _)| slot),
                Some(2),
                "{kind:?}"
            );
            match kind {
                SupplyKind::Hanmatek => {
                    bench.app.hanmatek_connection = ConnectionState::Disconnected
                }
                SupplyKind::Fnirsi => bench.app.fnirsi_connection = ConnectionState::Disconnected,
            }
            bench.frame();
            assert_eq!(armed(&bench, kind), None, "{kind:?}");
            bench.wait(0.6);
            bench.click("supply.memory.3");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            assert_eq!(armed(&bench, kind), None, "{kind:?}");

            // Leaving the page disarms too.
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.memory.3");
            assert!(armed(&bench, kind).is_some(), "{kind:?}");
            bench.app.settings.selected_tab = AppTab::Logs;
            bench.frame();
            bench.app.settings.selected_tab = kind.tab();
            bench.frame();
            assert_eq!(armed(&bench, kind), None, "{kind:?}");
        }
    }

    #[test]
    fn the_memory_strip_fits_at_every_size_and_scale() {
        let region = "supply.region.memory";
        let names: Vec<String> = (1..=6).map(|n| format!("supply.memory.{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyArmed][..],
            &[DemoState::SupplyOff][..],
        ] {
            for (label, _, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, region, &names, &what);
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
