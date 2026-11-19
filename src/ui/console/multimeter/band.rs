//! The band across the top of the multimeter page: the reading in large digits and, under it, the
//! chips of its function, range and rate. The right part of the band, the place of a second
//! reading, stays empty.

use eframe::egui::{Align, Color32, Layout, Rangef, Rect, Sense, Ui, UiBuilder, pos2};

use super::instrument::MultimeterInstrument;
use super::layout::Size;
use super::values::{self, Shown, range_text, rate_text};
use crate::core::types::ConnectionState;
use crate::devices::rigol_dm858::model::Function;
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
const FUNCTION: &str = "multimeter.band.function";
const RANGE: &str = "multimeter.band.range";
const RATE: &str = "multimeter.band.rate";

const NO_DATA: &str = "--";

/// The line after the chips while the reading is shown as sent: a frequency, whose unit only the
/// display shows, and any other.
const FREQUENCY_NOTE: &str =
    "Shown as sent, not counted: read the unit, Hz or kHz, on the multimeter's display";
const RAW_NOTE: &str = "Shown as sent, not counted";
const NOTE: &str = "multimeter.band.note";
/// Between the last chip and the line.
const NOTE_GAP: f32 = 12.0;

/// The width of the second reading's place in the band of the size step `size`.
pub(crate) fn second_reading_width(size: Size) -> f32 {
    match size {
        Size::Large => SECOND_LARGE,
        Size::Small => SECOND_SMALL,
    }
}

/// The chips under the reading, each with its control's name. Without a reading `FUNCTION --`,
/// `RANGE --` and `RATE --`. With one its function's label, or its token as sent; the range and
/// the rate only while the setup is of the reading's function: a setup is read apart from the
/// reading and may still be of the function before. No range chip without a range (continuity,
/// frequency), no rate chip without a rate.
pub(crate) fn chips(inst: &MultimeterInstrument) -> Vec<(&'static str, String)> {
    let Some(reading) = &inst.reading else {
        return [(FUNCTION, "FUNCTION"), (RANGE, "RANGE"), (RATE, "RATE")]
            .map(|(name, what)| (name, format!("{what} {NO_DATA}")))
            .into();
    };
    let function = reading.function();
    let label = function.map_or_else(|| reading.token.clone(), |f| f.label().to_string());
    let mut chips = vec![(FUNCTION, label)];
    let setup = inst.setup.filter(|setup| Some(setup.function) == function);
    if let Some(setup) = setup {
        if let Some(range) = setup.range {
            let text = if setup.auto_range == Some(true) {
                "AUTO".to_string()
            } else {
                range_text(range, setup.function)
            };
            chips.push((RANGE, format!("RANGE {text}")));
        }
        if let Some(nplc) = setup.nplc {
            chips.push((RATE, format!("RATE {}", rate_text(nplc))));
        }
    }
    chips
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
/// width, from `multimeter::show`): the reading from the left, the chips under it.
pub(crate) fn show(inst: &MultimeterInstrument, ui: &mut Ui, size: Size) {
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
    let mut x = left;
    for (name, text) in chips(inst) {
        let rect = Rect::from_x_y_ranges(x.min(main.right())..=main.right(), row);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(name)
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let chip = Chip {
            text,
            kind: ChipKind::Neutral,
        };
        widgets::big_chip(&mut child, &chip);
        let drawn = child.min_rect();
        ui.interact(drawn, controls::id(name), Sense::hover());
        x = drawn.right() + CHIP_GAP;
    }
    if let Some(text) = note(inst, &shown) {
        let left = (x - CHIP_GAP + NOTE_GAP).min(main.right());
        let rect = Rect::from_x_y_ranges(left..=main.right(), row);
        let p = palette();
        let font = theme::font(UI, 11.0);
        let galley = controls::fitted(ui, text, font, p.text3, rect.width());
        let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
        let drawn = Rect::from_min_size(at, galley.size());
        ui.painter().galley(at, galley, p.text3);
        ui.interact(drawn, controls::id(NOTE), Sense::hover());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::logging::LogLevel;
    use crate::devices::rigol_dm858::demo;
    use crate::devices::rigol_dm858::model::Reading;
    use crate::devices::rigol_dm858::runtime::Event;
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
                names.extend(chips.iter().map(|(name, _)| *name));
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
