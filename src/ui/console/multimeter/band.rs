//! The band across the top of the multimeter page: the reading in large digits and, under it, the
//! chips of its function, range and rate, each a list that sets it while control is not locked,
//! and after them the notice of a write the multimeter did not take. The right part of the band,
//! the place of a second reading, stays empty.

use eframe::egui::{Align, Color32, Layout, Rangef, Rect, Sense, Ui, UiBuilder, pos2};

use super::instrument::MultimeterInstrument;
use super::layout::Size;
use super::values::{self, Shown, range_text, rate_text};
use crate::core::types::ConnectionState;
use crate::devices::rigol_dm858::model::{Function, Rate, Write};
use crate::ui::console::controls::{self, DigitSlot, tip};
use crate::ui::console::theme::{self, UI, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind};

/// The characters the slot of the large digits is made for: `-120.000`, `OVERLOAD`.
pub const SLOT_CHARS: usize = 8;

/// From the band's left edge to the reading and the first chip.
const PAD_X: f32 = 16.0;
/// From the band's top to the number row.
const NUMBER_TOP: f32 = 18.0;
/// From the chips' bottom to the band's bottom.
const CHIPS_BOTTOM: f32 = 18.0;
/// The height of `widgets::big_chip`.
const CHIP_HEIGHT: f32 = 22.0;
/// Between two chips.
const CHIP_GAP: f32 = 6.0;
/// The width of the second reading's place at the right of the band, per size step.
const SECOND_LARGE: f32 = 380.0;
const SECOND_SMALL: f32 = 320.0;

/// The digits and the unit of the reading at each size step. The size of the digits is also the
/// height of the number row.
const LARGE: DigitSlot = DigitSlot {
    size: 132.0,
    width: 616.0,
    unit_size: 44.0,
    unit_width: 112.0,
};
const SMALL: DigitSlot = DigitSlot {
    size: 104.0,
    width: 488.0,
    unit_size: 36.0,
    unit_width: 92.0,
};

const READING: &str = "multimeter.band.reading";
pub(crate) const FUNCTION: &str = "multimeter.band.function";
const RANGE: &str = "multimeter.band.range";
const RATE: &str = "multimeter.band.rate";

const NO_DATA: &str = "--";

/// The line after the chips while the reading is shown as sent: a frequency, whose unit only the
/// display shows, and any other.
const FREQUENCY_NOTE: &str =
    "Shown as sent, not counted: read the unit, Hz or kHz, on the multimeter's display";
const RAW_NOTE: &str = "Shown as sent, not counted";
const NOTE: &str = "multimeter.band.note";
/// The line after the chips that names a write the multimeter did not take, in the slot of the
/// note and in its place.
const NOTICE: &str = "multimeter.band.notice";

/// The hover texts of the chips while they have a list.
const FUNCTION_TIP: &str = "Sets the multimeter's function. Resistance, continuity and capacitance \
                            put its test current on the leads: connect the leads for the function \
                            first.";
const RANGE_TIP: &str = "Sets the range of this function, or AUTO";
const RATE_TIP: &str =
    "Sets the integration time: SLOW is 20, MEDIUM 5 and FAST 0.4 power line cycles";
/// Between the last chip and the line.
const NOTE_GAP: f32 = 12.0;

/// The width of the second reading's place in the band of the size step `size`.
pub(crate) fn second_reading_width(size: Size) -> f32 {
    match size {
        Size::Large => SECOND_LARGE,
        Size::Small => SECOND_SMALL,
    }
}

/// A chip under the reading: its control's name, its text and, while the multimeter is writable,
/// its list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BandChip {
    pub name: &'static str,
    pub text: String,
    pub list: Option<List>,
}

/// The list of a chip: its rows, the row in use and the write of each row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct List {
    pub rows: Vec<String>,
    pub selected: Option<usize>,
    pub writes: Vec<Write>,
}

/// The chips under the reading. Without a reading `FUNCTION --`, `RANGE --` and `RATE --`. With
/// one its function's label, or its token as sent; the range and the rate only while the setup is
/// of the reading's function: a setup is read apart from the reading and may still be of the
/// function before. No range chip without a range (continuity, frequency), no rate chip without a
/// rate. A chip's text is what the multimeter reports, never a pick.
///
/// While `inst.writable()`: the function chip has the list of `Function::ALL`, the reading's
/// function selected, also for a token the model does not know and before the first reading; a
/// range chip of a setup has `AUTO` and the function's ranges, auto range or the setup's range
/// selected; a rate chip of a setup has `Rate::ALL`, the setup's rate selected. `RANGE --` and
/// `RATE --` have none: without a reading no function names their rows.
pub(crate) fn chips(inst: &MultimeterInstrument) -> Vec<BandChip> {
    let writable = inst.writable();
    let function = inst.reading.as_ref().and_then(|reading| reading.function());
    let function_list = writable.then(|| List {
        rows: Function::ALL.map(|f| f.label().to_string()).into(),
        selected: function.and_then(|f| Function::ALL.iter().position(|of| *of == f)),
        writes: Function::ALL.map(Write::Function).into(),
    });
    let Some(reading) = &inst.reading else {
        let text = |what: &str| format!("{what} {NO_DATA}");
        return vec![
            BandChip {
                name: FUNCTION,
                text: text("FUNCTION"),
                list: function_list,
            },
            BandChip {
                name: RANGE,
                text: text("RANGE"),
                list: None,
            },
            BandChip {
                name: RATE,
                text: text("RATE"),
                list: None,
            },
        ];
    };
    let label = function.map_or_else(|| reading.token.clone(), |f| f.label().to_string());
    let mut chips = vec![BandChip {
        name: FUNCTION,
        text: label,
        list: function_list,
    }];
    let setup = inst.setup.filter(|setup| Some(setup.function) == function);
    if let Some(setup) = setup {
        let function = setup.function;
        if let Some(range) = setup.range {
            let auto = setup.auto_range == Some(true);
            let text = if auto {
                "AUTO".to_string()
            } else {
                range_text(range, function)
            };
            let list = writable.then(|| {
                let ranges = function.ranges();
                let near = |of: f64| (range - of).abs() <= of.abs() * 1e-6;
                let selected = if auto {
                    Some(0)
                } else {
                    ranges
                        .iter()
                        .position(|of| near(*of))
                        .map(|index| index + 1)
                };
                let mut rows = vec!["AUTO".to_string()];
                rows.extend(ranges.iter().map(|range| range_text(*range, function)));
                let mut writes = vec![Write::AutoRange(function)];
                writes.extend(ranges.iter().map(|range| Write::Range(function, *range)));
                List {
                    rows,
                    selected,
                    writes,
                }
            });
            chips.push(BandChip {
                name: RANGE,
                text: format!("RANGE {text}"),
                list,
            });
        }
        if let Some(nplc) = setup.nplc {
            let list = writable.then(|| List {
                rows: Rate::ALL.map(|rate| rate.label().to_string()).into(),
                selected: Rate::of(nplc).and_then(|of| Rate::ALL.iter().position(|r| *r == of)),
                writes: Rate::ALL.map(|rate| Write::Rate(function, rate)).into(),
            });
            chips.push(BandChip {
                name: RATE,
                text: format!("RATE {}", rate_text(nplc)),
                list,
            });
        }
    }
    chips
}

/// The hover text of the chip `name` while it has a list.
fn chip_tip(name: &str) -> Option<&'static str> {
    match name {
        FUNCTION => Some(FUNCTION_TIP),
        RANGE => Some(RANGE_TIP),
        RATE => Some(RATE_TIP),
        _ => None,
    }
}

/// The colour of the reading: a word out of range in `bad`, dashes quiet, a value and a reply as
/// sent in `text`. A reading kept after a failed poll is quiet whatever it shows, since it is not
/// what the multimeter measures now.
fn reading_color(inst: &MultimeterInstrument, shown: &Shown) -> Color32 {
    let p = palette();
    match shown {
        _ if inst.stale => p.text3,
        Shown::Value { .. } | Shown::Raw { .. } => p.text,
        Shown::Word(_) => p.bad,
        Shown::Dashes => p.text3,
    }
}

/// The line after the chips: why a reading shown as sent is so and that it is not counted; none
/// for any other reading.
fn note(inst: &MultimeterInstrument, shown: &Shown) -> Option<&'static str> {
    let function = inst.reading.as_ref().and_then(|reading| reading.function());
    match shown {
        Shown::Raw { .. } if function == Some(Function::Frequency) => Some(FREQUENCY_NOTE),
        Shown::Raw { .. } => Some(RAW_NOTE),
        _ => None,
    }
}

/// The hover text of the reading: why it is grey, a word or as sent; for a frequency where its
/// unit is read.
fn reading_tip(inst: &MultimeterInstrument, shown: &Shown) -> Option<&'static str> {
    if inst.stale {
        return Some("The last poll failed");
    }
    let function = inst.reading.as_ref().and_then(|reading| reading.function());
    match shown {
        Shown::Word(_) => Some(
            "The multimeter answers 9.90000000E+37: out of range, or no reading. \
             The reply does not say which.",
        ),
        Shown::Raw { .. } if function == Some(Function::Frequency) => Some(
            "The multimeter sends the frequency in the unit of its display. \
             Read the unit, Hz or kHz, there.",
        ),
        Shown::Raw { .. } => Some("Shown as the multimeter sent it"),
        Shown::Dashes if inst.connection == ConnectionState::Connected => Some("No reading yet"),
        _ => None,
    }
}

/// The band in `ui.max_rect()` at the size step `size` of the page (`layout::size` of the page
/// width, from `multimeter::show`): the reading from the left, the chips under it, a list each
/// while the multimeter is writable, whose pick `inst.set` sends; then the notice, else the note.
pub(crate) fn show(inst: &mut MultimeterInstrument, ui: &mut Ui, size: Size) {
    let band = ui.max_rect();
    let slot = match size {
        Size::Large => &LARGE,
        Size::Small => &SMALL,
    };
    // Nothing of the reading or the chips reaches into the second reading's place.
    let main_right = (band.right() - second_reading_width(size)).max(band.left());
    let main = Rect::from_min_max(band.min, pos2(main_right, band.bottom()));
    ui.set_clip_rect(main.intersect(ui.clip_rect()));

    let shown = values::shown(inst);
    let left = band.left() + PAD_X;
    let number_top = band.top() + NUMBER_TOP;
    let number = Rangef::new(number_top, number_top + slot.size);
    let (_, baseline) = controls::digit_line(ui, number, slot.size);
    let id = controls::id(READING);
    ui.interact(
        Rect::from_x_y_ranges(left..=left + slot.span(), number),
        id,
        Sense::hover(),
    );
    let (digits, unit) = match &shown {
        Shown::Value { digits, unit } => (digits.as_str(), *unit),
        Shown::Raw { number, token } => (number.as_str(), token.as_str()),
        Shown::Word(word) => (*word, ""),
        Shown::Dashes => (NO_DATA, ""),
    };
    let color = reading_color(inst, &shown);
    let at = pos2(left, baseline);
    controls::digits_and_unit(ui, at, slot, SLOT_CHARS, digits, unit, color);
    tip(ui, &[id], reading_tip(inst, &shown));

    let row = Rangef::new(
        band.bottom() - CHIPS_BOTTOM - CHIP_HEIGHT,
        band.bottom() - CHIPS_BOTTOM,
    );
    // A demo state opens a list once.
    if let Some(name) = inst.ui.open_list.take() {
        controls::open_menu(ui, name);
    }
    let mut x = left;
    let mut picked = None;
    for chip in chips(inst) {
        let rect = Rect::from_x_y_ranges(x.min(main.right())..=main.right(), row);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(chip.name)
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        match &chip.list {
            Some(list) => {
                let rows = &list.rows;
                let pick =
                    controls::chip_menu(&mut child, chip.name, &chip.text, rows, list.selected);
                picked = picked.or(pick.and_then(|index| list.writes.get(index).copied()));
                tip(&child, &[controls::id(chip.name)], chip_tip(chip.name));
            }
            None => {
                let plain = Chip {
                    text: chip.text,
                    kind: ChipKind::Neutral,
                };
                widgets::big_chip(&mut child, &plain);
                ui.interact(child.min_rect(), controls::id(chip.name), Sense::hover());
            }
        }
        x = child.min_rect().right() + CHIP_GAP;
    }
    if let Some(write) = picked {
        inst.set(write);
    }
    // The notice of a write not taken, in amber; else the note of a reading shown as sent.
    let p = palette();
    let line = match &inst.notice {
        Some(notice) => Some((notice.as_str(), p.warn, NOTICE)),
        None => note(inst, &shown).map(|text| (text, p.text3, NOTE)),
    };
    if let Some((text, color, name)) = line {
        let left = (x - CHIP_GAP + NOTE_GAP).min(main.right());
        let rect = Rect::from_x_y_ranges(left..=main.right(), row);
        let font = theme::font(UI, 11.0);
        let galley = controls::fitted(ui, text, font, color, rect.width());
        let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
        let drawn = Rect::from_min_size(at, galley.size());
        ui.painter().galley(at, galley, color);
        ui.interact(drawn, controls::id(name), Sense::hover());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::logging::LogLevel;
    use crate::devices::rigol_dm858::demo;
    use crate::devices::rigol_dm858::model::{Rate, Reading, Setup, Write};
    use crate::devices::rigol_dm858::runtime::{Command, Event};
    use crate::ui::console::multimeter::layout;
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, multimeter_benches};

    const BAND: &str = "multimeter.region.band";

    /// The demo states the band's tests run, one by one.
    fn state_sets() -> [&'static [DemoState]; 8] {
        use DemoState::*;
        [
            &[],
            &[MultimeterOff],
            &[MultimeterOverload],
            &[MultimeterAc],
            &[MultimeterOhm],
            &[MultimeterRaw],
            &[MultimeterWaiting],
            &[MultimeterWide],
        ]
    }

    /// The texts painted inside the band in the last frame.
    fn band_texts(bench: &Bench) -> Vec<String> {
        bench.texts_in(bench.rect(BAND))
    }

    #[test]
    fn the_band_fits_at_every_size_and_scale() {
        for states in state_sets() {
            for (label, mut bench) in multimeter_benches(states) {
                let what = format!("{label} {states:?}");
                let chips = chips(bench.multimeter_inst());
                let mut names = vec![READING];
                names.extend(chips.iter().map(|chip| chip.name));
                // The line of a reading shown as sent, after the chips.
                let raw = states.contains(&DemoState::MultimeterRaw);
                assert_eq!(bench.shown(NOTE), raw, "{what}");
                if raw {
                    names.push(NOTE);
                }
                assert_region_fits(&mut bench, BAND, &names, &what);
                let band = bench.rect(BAND);
                let second = band.right() - second_reading_width(layout::size(band.width()));
                for name in names {
                    let rect = bench.rect(name);
                    assert!(
                        rect.right() <= second,
                        "{what}: {name} at {rect:?} reaches into the second reading's place from {second}"
                    );
                }
            }
        }
    }

    #[test]
    fn chips_say_function_range_and_rate_as_read() {
        use DemoState::*;
        let has = |texts: &[String], text: &str| texts.iter().any(|painted| painted == text);
        let starts = |texts: &[String], start: &str| texts.iter().any(|t| t.starts_with(start));

        let demo = band_texts(&Bench::multimeter([1440.0, 900.0], &[]));
        for text in ["DC VOLTAGE", "RANGE 10 V", "RATE SLOW"] {
            assert!(has(&demo, text), "demo: {text} in {demo:?}");
        }
        let ac = band_texts(&Bench::multimeter([1440.0, 900.0], &[MultimeterAc]));
        for text in ["AC VOLTAGE", "RANGE 750 V"] {
            assert!(has(&ac, text), "AC: {text} in {ac:?}");
        }
        assert!(!starts(&ac, "RATE"), "AC has no rate: {ac:?}");
        let ohm = band_texts(&Bench::multimeter([1440.0, 900.0], &[MultimeterOhm]));
        for text in ["RESISTANCE 2-WIRE", "RANGE AUTO", "RATE SLOW"] {
            assert!(has(&ohm, text), "Ohm: {text} in {ohm:?}");
        }
        let off = band_texts(&Bench::multimeter([1440.0, 900.0], &[MultimeterOff]));
        for text in ["FUNCTION --", "RANGE --", "RATE --"] {
            assert!(has(&off, text), "off: {text} in {off:?}");
        }

        // A setup of another function than the reading's, then none: the function alone.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        for setup in [demo::ohm().1, None] {
            let what = format!("{setup:?}");
            bench.multimeter_events.send(Event::Setup(setup)).unwrap();
            bench.frame();
            let texts = band_texts(&bench);
            assert!(has(&texts, "DC VOLTAGE"), "{what}: {texts:?}");
            assert!(!starts(&texts, "RANGE"), "{what}: {texts:?}");
            assert!(!starts(&texts, "RATE"), "{what}: {texts:?}");
            assert!(!bench.shown(RANGE) && !bench.shown(RATE), "{what}");
        }
    }

    /// The chips of the band of `bench`: name, text and list.
    fn chips_of(bench: &Bench) -> Vec<BandChip> {
        chips(bench.multimeter_inst())
    }

    /// The texts of the chips of `bench`.
    fn chip_texts(bench: &Bench) -> Vec<String> {
        chips_of(bench).into_iter().map(|chip| chip.text).collect()
    }

    /// The rows of `rows` as owned strings.
    fn rows(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|row| row.to_string()).collect()
    }

    #[test]
    fn the_chips_are_plain_while_locked_and_lists_while_unlocked() {
        use DemoState::*;
        let locked = Bench::multimeter([1440.0, 900.0], &[MultimeterLocked]);
        assert!(chips_of(&locked).iter().all(|chip| chip.list.is_none()));
        assert_eq!(
            chip_texts(&locked),
            ["DC VOLTAGE", "RANGE 10 V", "RATE SLOW"]
        );

        // Unlocked: the chips of a free multimeter, as the DM858 starts.
        let mut unlocked = Bench::multimeter([1440.0, 900.0], &[MultimeterLocked]);
        unlocked.with_multimeter(|inst, shell| inst.unlock(shell));
        let free = Bench::multimeter([1440.0, 900.0], &[]);
        assert_eq!(chips_of(&unlocked), chips_of(&free));
        let chips = chips_of(&unlocked);
        assert_eq!(chip_texts(&unlocked), chip_texts(&locked));
        let names: Vec<&str> = chips.iter().map(|chip| chip.name).collect();
        assert_eq!(names, [FUNCTION, RANGE, RATE]);
        let lists: Vec<&List> = chips.iter().filter_map(|chip| chip.list.as_ref()).collect();
        let [function, range, rate] = lists[..] else {
            panic!("{} lists", lists.len());
        };
        let labels: Vec<String> = Function::ALL.map(|f| f.label().to_string()).into();
        assert_eq!(function.rows, labels);
        assert_eq!(
            function.rows,
            rows(&[
                "DC VOLTAGE",
                "AC VOLTAGE",
                "DC CURRENT",
                "AC CURRENT",
                "RESISTANCE 2-WIRE",
                "CONTINUITY",
                "CAPACITANCE",
                "FREQUENCY",
            ])
        );
        assert_eq!(function.selected, Some(0));
        let writes: Vec<Write> = Function::ALL.map(Write::Function).into();
        assert_eq!(function.writes, writes);
        assert_eq!(
            range.rows,
            rows(&["AUTO", "100 mV", "1 V", "10 V", "100 V", "1000 V"])
        );
        assert_eq!(range.selected, Some(3));
        use Function::DcVoltage;
        let mut writes = vec![Write::AutoRange(DcVoltage)];
        writes.extend([0.1, 1.0, 10.0, 100.0, 1000.0].map(|r| Write::Range(DcVoltage, r)));
        assert_eq!(range.writes, writes);
        assert_eq!(rate.rows, rows(&["SLOW", "MEDIUM", "FAST"]));
        assert_eq!(rate.selected, Some(0));
        let writes: Vec<Write> = Rate::ALL.map(|r| Write::Rate(DcVoltage, r)).into();
        assert_eq!(rate.writes, writes);

        // Not connected: no list.
        let off = Bench::multimeter([1440.0, 900.0], &[MultimeterOff]);
        assert!(chips_of(&off).iter().all(|chip| chip.list.is_none()));
    }

    #[test]
    fn the_lists_follow_the_function() {
        use DemoState::*;
        let list = |bench: &Bench, name: &str| {
            let chips = chips_of(bench);
            let chip = chips.into_iter().find(|chip| chip.name == name);
            chip.and_then(|chip| chip.list)
        };
        let ac = Bench::multimeter([1440.0, 900.0], &[MultimeterAc]);
        let range = list(&ac, RANGE).unwrap();
        assert_eq!(range.rows.last().map(String::as_str), Some("750 V"));
        assert_eq!(range.selected, Some(5));
        assert!(!chips_of(&ac).iter().any(|chip| chip.name == RATE));
        assert_eq!(list(&ac, FUNCTION).unwrap().selected, Some(1));

        let ohm = Bench::multimeter([1440.0, 900.0], &[MultimeterOhm]);
        let range = list(&ohm, RANGE).unwrap();
        assert_eq!(range.selected, Some(0));
        assert_eq!(range.rows.last().map(String::as_str), Some("50 MOhm"));
        assert_eq!(range.rows.len(), 8);
        assert!(list(&ohm, RATE).is_some());

        let raw = Bench::multimeter([1440.0, 900.0], &[MultimeterRaw]);
        let chips = chips_of(&raw);
        let names: Vec<&str> = chips.iter().map(|chip| chip.name).collect();
        assert_eq!(names, [FUNCTION]);
        assert_eq!(list(&raw, FUNCTION).unwrap().selected, Some(7));

        // A token the model does not know, and no reading: the function list, nothing selected.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let reading = Reading {
            number: "1.0".to_string(),
            token: "FRES".to_string(),
            ..demo::readings().remove(0)
        };
        bench
            .multimeter_events
            .send(Event::Reading(reading))
            .unwrap();
        bench.frame();
        let function = list(&bench, FUNCTION).unwrap();
        assert_eq!((function.rows.len(), function.selected), (8, None));
        bench.with_multimeter(|inst, _| inst.reading = None);
        let function = list(&bench, FUNCTION).unwrap();
        assert_eq!((function.rows.len(), function.selected), (8, None));
    }

    #[test]
    fn a_pick_sends_its_write_and_the_chip_shows_what_the_multimeter_reports() {
        use Function::*;
        let free = || Bench::multimeter([1440.0, 900.0], &[]);
        let before = ["DC VOLTAGE", "RANGE 10 V", "RATE SLOW"];
        let setup = |function: Function, range: Option<f64>| Setup {
            function,
            range,
            auto_range: Some(false),
            nplc: Some(20.0),
        };

        let mut bench = free();
        bench.pick(FUNCTION, 2);
        let sent = vec![Command::Write(Write::Function(DcCurrent))];
        assert_eq!(bench.multimeter_sent(), sent);
        bench.frame();
        assert_eq!(chip_texts(&bench), before);
        let reading = Reading {
            token: "ADC".to_string(),
            range: Some(1e-4),
            ..demo::readings().remove(0)
        };
        let events = [
            Event::Setup(Some(setup(DcCurrent, Some(1e-4)))),
            Event::Reading(reading),
        ];
        for event in events {
            bench.multimeter_events.send(event).unwrap();
        }
        bench.frame();
        assert_eq!(chip_texts(&bench)[0], "DC CURRENT");

        let mut bench = free();
        bench.pick(RANGE, 4);
        let sent = vec![Command::Write(Write::Range(DcVoltage, 100.0))];
        assert_eq!(bench.multimeter_sent(), sent);
        bench.frame();
        assert_eq!(chip_texts(&bench), before);
        let event = Event::Setup(Some(setup(DcVoltage, Some(100.0))));
        bench.multimeter_events.send(event).unwrap();
        bench.frame();
        assert_eq!(chip_texts(&bench)[1], "RANGE 100 V");

        let mut bench = free();
        bench.pick(RANGE, 0);
        let sent = vec![Command::Write(Write::AutoRange(DcVoltage))];
        assert_eq!(bench.multimeter_sent(), sent);

        let mut bench = free();
        bench.pick(RATE, 2);
        let sent = vec![Command::Write(Write::Rate(DcVoltage, Rate::Fast))];
        assert_eq!(bench.multimeter_sent(), sent);
        bench.frame();
        assert_eq!(chip_texts(&bench), before);

        // Two picks one after the other: two writes in their order.
        let mut bench = free();
        bench.pick(RATE, 2);
        bench.frame();
        bench.pick(RANGE, 0);
        let sent = vec![
            Command::Write(Write::Rate(DcVoltage, Rate::Fast)),
            Command::Write(Write::AutoRange(DcVoltage)),
        ];
        assert_eq!(bench.multimeter_sent(), sent);

        // Each chip says on hover what it sets.
        let mut bench = free();
        for (name, text) in [
            (FUNCTION, FUNCTION_TIP),
            (RANGE, RANGE_TIP),
            (RATE, RATE_TIP),
        ] {
            let at = bench.rect(name).center();
            let added = bench.hover_texts(at);
            assert!(added.iter().any(|added| added == text), "{name}: {added:?}");
        }
        assert_eq!(
            FUNCTION_TIP,
            "Sets the multimeter's function. Resistance, continuity and capacitance put its test \
             current on the leads: connect the leads for the function first."
        );
        assert_eq!(RANGE_TIP, "Sets the range of this function, or AUTO");
        assert_eq!(
            RATE_TIP,
            "Sets the integration time: SLOW is 20, MEDIUM 5 and FAST 0.4 power line cycles"
        );
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
    }

    #[test]
    fn the_widest_notice_fits_at_every_size_and_scale() {
        use DemoState::*;
        let notice = "The multimeter did not take RESISTANCE 2-WIRE";
        for (label, mut bench) in multimeter_benches(&[MultimeterWide]) {
            bench.multimeter_inst_mut().notice = Some(notice.to_string());
            bench.frame();
            let mut names = vec![READING];
            names.extend(chips_of(&bench).iter().map(|chip| chip.name));
            names.push(NOTICE);
            assert_region_fits(&mut bench, BAND, &names, &label);
            assert_eq!(bench.texts_in(bench.rect(NOTICE)), [notice], "{label}");
            let band = bench.rect(BAND);
            let second = band.right() - second_reading_width(layout::size(band.width()));
            let rect = bench.rect(NOTICE);
            assert!(rect.right() <= second, "{label}: {rect:?}");
            for chip in chips_of(&bench) {
                let chip = bench.rect(chip.name);
                assert!(rect.left() > chip.right(), "{label}: {rect:?} {chip:?}");
            }
        }
    }

    #[test]
    fn a_failed_poll_greys_the_reading_until_the_next_one() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let failed = Event::PollFailed("timeout: reading response".into());
        bench.multimeter_events.send(failed).unwrap();
        bench.frame();
        assert!(bench.multimeter_inst().stale);
        let last = bench.app.logs.entries().back().unwrap();
        assert_eq!(
            (last.level, last.message.as_str()),
            (LogLevel::Error, "Reading failed: timeout: reading response")
        );
        // The reading before stays, greyed.
        let color = |bench: &Bench| {
            let inst = bench.multimeter_inst();
            reading_color(inst, &values::shown(inst))
        };
        assert_eq!(bench.multimeter_inst().reading, demo::readings().pop());
        assert_eq!(color(&bench), palette().text3);

        let next = demo::readings().remove(0);
        bench.multimeter_events.send(Event::Reading(next)).unwrap();
        bench.frame();
        assert!(!bench.multimeter_inst().stale);
        assert_eq!(color(&bench), palette().text);
    }

    #[test]
    fn a_stale_reading_is_quiet_whatever_it_shows() {
        use DemoState::*;
        for (states, fresh) in [
            (&[][..], palette().text),
            (&[MultimeterOverload][..], palette().bad),
            (&[MultimeterRaw][..], palette().text),
            (&[MultimeterOff][..], palette().text3),
        ] {
            let mut bench = Bench::multimeter([1440.0, 900.0], states);
            let inst = bench.multimeter_inst();
            assert_eq!(
                reading_color(inst, &values::shown(inst)),
                fresh,
                "{states:?}"
            );
            bench.with_multimeter(|inst, _| inst.stale = true);
            let inst = bench.multimeter_inst();
            assert_eq!(
                reading_color(inst, &values::shown(inst)),
                palette().text3,
                "{states:?}"
            );
        }
    }

    #[test]
    fn a_reading_shown_as_sent_says_so_in_the_band_the_statistics_and_the_trend() {
        use DemoState::*;
        let frequency = "Shown as sent, not counted: read the unit, Hz or kHz, on the \
                         multimeter's display";
        let other = "Shown as sent, not counted";
        let not_counted = "A reading shown as sent is not counted";
        let has = |texts: &[String], text: &str| texts.iter().any(|painted| painted == text);
        let in_region = |bench: &Bench, region: &str| bench.texts_in(bench.rect(region));
        for size in [[1440.0, 900.0], [1200.0, 740.0]] {
            // A frequency: the band says where its unit is read.
            let bench = Bench::multimeter(size, &[MultimeterRaw]);
            let band = band_texts(&bench);
            assert!(has(&band, frequency), "{size:?}: {band:?}");
            let stats = in_region(&bench, "multimeter.region.stats");
            assert!(has(&stats, "not counted"), "{size:?}: {stats:?}");
            let trend = in_region(&bench, "multimeter.region.trend");
            assert!(has(&trend, not_counted), "{size:?}: {trend:?}");
            assert!(!has(&trend, "No readings yet"), "{size:?}: {trend:?}");

            // Any other reading as sent: a token not seen at the instrument.
            let mut bench = Bench::multimeter(size, &[MultimeterRaw]);
            let reading = Reading {
                number: "1.0".to_string(),
                token: "FRES".to_string(),
                ..demo::readings().remove(0)
            };
            bench
                .multimeter_events
                .send(Event::Reading(reading))
                .unwrap();
            bench.frame();
            let band = band_texts(&bench);
            assert!(has(&band, other), "{size:?}: {band:?}");
            assert!(!has(&band, frequency), "{size:?}: {band:?}");
            let trend = in_region(&bench, "multimeter.region.trend");
            assert!(has(&trend, not_counted), "{size:?}: {trend:?}");

            // A counted reading, or none: no such line.
            for states in [&[][..], &[MultimeterOff][..], &[MultimeterWaiting][..]] {
                let bench = Bench::multimeter(size, states);
                let band = band_texts(&bench);
                assert!(!has(&band, frequency) && !has(&band, other), "{states:?}");
                let stats = in_region(&bench, "multimeter.region.stats");
                assert!(!has(&stats, "not counted"), "{states:?}: {stats:?}");
                let trend = in_region(&bench, "multimeter.region.trend");
                assert!(!has(&trend, not_counted), "{states:?}: {trend:?}");
            }
        }
    }

    #[test]
    fn the_reading_says_on_hover_why_it_is_grey_a_word_or_as_sent() {
        use DemoState::*;
        let tip_of = |states: &[DemoState]| {
            let bench = Bench::multimeter([1440.0, 900.0], states);
            reading_tip(
                bench.multimeter_inst(),
                &values::shown(bench.multimeter_inst()),
            )
        };
        assert_eq!(tip_of(&[]), None);
        assert_eq!(tip_of(&[MultimeterOff]), None);
        let word = tip_of(&[MultimeterOverload]).unwrap();
        assert!(
            word.starts_with("The multimeter answers 9.90000000E+37"),
            "{word}"
        );
        assert_eq!(
            tip_of(&[MultimeterRaw]),
            Some(
                "The multimeter sends the frequency in the unit of its display. \
                 Read the unit, Hz or kHz, there."
            )
        );
        // Any other reading as sent: a token not seen at the instrument.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let reading = Reading {
            number: "1.0".to_string(),
            token: "FRES".to_string(),
            ..demo::readings().remove(0)
        };
        bench
            .multimeter_events
            .send(Event::Reading(reading))
            .unwrap();
        bench.frame();
        let inst = bench.multimeter_inst();
        assert_eq!(
            reading_tip(inst, &values::shown(inst)),
            Some("Shown as the multimeter sent it")
        );
        assert_eq!(tip_of(&[MultimeterWaiting]), Some("No reading yet"));
        let mut bench = Bench::multimeter([1440.0, 900.0], &[MultimeterOverload]);
        bench.multimeter_inst_mut().stale = true;
        let inst = bench.multimeter_inst();
        assert_eq!(
            reading_tip(inst, &values::shown(inst)),
            Some("The last poll failed")
        );
    }
}
