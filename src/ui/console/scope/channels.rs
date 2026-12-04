//! The channel strip of the oscilloscope page: four tiles, one per channel.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, CursorIcon, Painter, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::instrument::{ScopeInstrument, SteppedSetting};
use super::{Setting, setting, slot, value_spec};
use crate::devices::rigol::model::{BandwidthLimit, ChannelCoupling, format_compact_number};
use crate::ui::console::controls::{self, ChipLook, Seg, Stepped, stepper_parts, tip};
use crate::ui::console::format::parse_value;
use crate::ui::console::theme::{self, MONO, UI, UI_SEMIBOLD, channel_color, palette};

/// Narrower tiles show V/div without "/div".
pub const COMPACT_BELOW: f32 = 258.0;

/// Space at the left and right of a tile.
const PADDING: f32 = 8.0;
/// Space between neighbours in a row.
const GAP: f32 = 6.0;
/// Top of each row below the top of the tile ...
const ROW_TOPS: [f32; 3] = [10.0, 37.0, 66.0];
/// ... and its height: the tallest control of the row.
const ROW_HEIGHTS: [f32; 3] = [20.0, 22.0, 18.0];
/// From this tile width on the offset field says "Offset" and is
/// `OFFSET_LONG` wide; below it says "Ofs", which does not read as "off" next to the channel's
/// switch, in `OFFSET_SHORT`. A value of
/// "-150.3 mV" needs 63 px: "Offset" leaves that much only in 114 px, which
/// fits next to the stepper of 132 px from a tile of 268 px on.
const OFFSET_LABEL_FROM: f32 = 268.0;
const OFFSET_LONG: f32 = 114.0;
const OFFSET_SHORT: f32 = 104.0;
/// Width of "Probe" and its value.
const PROBE_SLOT: f32 = 76.0;
const COUPLINGS: [ChannelCoupling; 3] = [
    ChannelCoupling::Dc,
    ChannelCoupling::Ac,
    ChannelCoupling::Gnd,
];

/// Everything a tile shows.
#[derive(Debug, Clone, PartialEq)]
pub struct TileModel {
    pub channel: u8,
    /// Connected and on at the scope.
    pub on: bool,
    /// Shown in the plot.
    pub shown: bool,
    pub focus: bool,
    /// "1 V/div"; "1 V" on a compact tile; "--" while off.
    pub scale: Setting,
    /// "-3.7 V"
    pub offset: Setting,
    /// `None`: off, unknown or not read.
    pub coupling: Option<ChannelCoupling>,
    /// `Some(true)`: 20 MHz.
    pub bw_limit: Option<bool>,
    pub inverted: Option<bool>,
    /// "10x", "--"
    pub probe: String,
}

pub(crate) fn tile(inst: &ScopeInstrument, channel: u8, compact: bool) -> TileModel {
    let on = inst.connection.is_connected() && inst.is_channel_enabled(channel);
    // A channel that is off shows nothing of what the scope last said about it.
    let reported = inst.channel(channel).filter(|_| on);
    let blank_unless_on = |setting: Setting| {
        if on {
            setting
        } else {
            Setting {
                value: None,
                text: "--".to_string(),
                pending: false,
                ..setting
            }
        }
    };
    let scale = setting(inst, SteppedSetting::ChannelScale(channel), "V", !compact);
    let offset = setting(inst, SteppedSetting::ChannelOffset(channel), "V", false);
    TileModel {
        channel,
        on,
        shown: inst.is_waveform_channel_visible(channel),
        focus: inst.waveform_channel == channel,
        scale: blank_unless_on(scale),
        offset: blank_unless_on(offset),
        coupling: reported
            .and_then(|reported| reported.coupling.value)
            .filter(|coupling| *coupling != ChannelCoupling::Unknown),
        bw_limit: reported
            .and_then(|reported| reported.bandwidth_limit.value)
            .and_then(|limit| match limit {
                BandwidthLimit::Off => Some(false),
                BandwidthLimit::Mhz20 => Some(true),
                BandwidthLimit::Unknown => None,
            }),
        inverted: reported.and_then(|reported| reported.inverted.value),
        probe: reported
            .and_then(|reported| reported.probe_ratio.value)
            .filter(|ratio| ratio.is_finite())
            .map_or("--".to_string(), |ratio| {
                format!("{}x", format_compact_number(ratio))
            }),
    }
}

/// The strip: four tiles of a quarter of its width each.
pub(crate) fn show(inst: &mut ScopeInstrument, ui: &mut Ui) {
    let strip = ui.max_rect();
    let width = strip.width() / 4.0;
    let compact = width < COMPACT_BELOW;
    for channel in 1..=4u8 {
        let left = strip.left() + f32::from(channel - 1) * width;
        let rect = Rect::from_min_max(pos2(left, strip.top()), pos2(left + width, strip.bottom()));
        let model = tile(inst, channel, compact);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("scope.ch", channel))
                .max_rect(rect),
        );
        draw_tile(inst, &mut child, &model, compact);
    }
}

/// One tile in `ui`, whose max rect is the tile.
fn draw_tile(inst: &mut ScopeInstrument, ui: &mut Ui, model: &TileModel, compact: bool) {
    let p = palette();
    let rect = ui.max_rect();
    let channel = model.channel;
    let name = format!("scope.ch{channel}");
    let part = |part: &str| format!("{name}.{part}");

    // The tile itself first, so that its controls lie on top of it. It
    // senses clicks also while off: egui gives a click near a widget that
    // senses none to a clickable neighbour within its interact radius.
    let response = ui.interact(rect, controls::id(&name), Sense::CLICK);
    if model.on {
        if response.clicked() {
            inst.set_waveform_channel(channel);
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    if model.focus {
        painter.rect_filled(rect, 0, p.bg2);
    }
    let border = if model.on {
        channel_color(channel)
    } else {
        p.line
    };
    painter.rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), 2.0)),
        0,
        border,
    );
    // The last tile meets the inspector, which draws its own line.
    if channel < 4 {
        painter.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, p.line));
    }

    let left = rect.left() + PADDING;
    let right = rect.right() - PADDING;
    // A control of `size` in row `row`, vertically centred, from `x` on.
    let at = |row: usize, x: f32, width: f32, height: f32| {
        let center = rect.top() + ROW_TOPS[row] + ROW_HEIGHTS[row] / 2.0;
        Rect::from_min_size(pos2(x, center - height / 2.0), vec2(width, height))
    };
    let connected = inst.connection.is_connected();

    // Row 1: chip, switch, "FOCUS"; coupling.
    let chip = at(0, left, 31.0, 18.0);
    slot(ui, chip, "chip", model.on, |ui| {
        let look = if !model.on {
            ChipLook::Off
        } else if model.shown {
            ChipLook::Solid
        } else {
            ChipLook::Outline
        };
        let text = format!("CH{channel}");
        let color = channel_color(channel);
        if controls::channel_chip(ui, &part("chip"), &text, color, look).clicked() {
            inst.set_waveform_channel_visible(channel, !model.shown);
        }
    });
    let switch = at(0, chip.right() + GAP, 28.0, 16.0);
    slot(ui, switch, "on", connected, |ui| {
        if controls::switch(ui, &part("on"), "", model.on).clicked() {
            inst.set_channel_enabled(channel, !model.on);
        }
    });
    if model.focus {
        let focus = at(0, switch.right() + GAP, 0.0, ROW_HEIGHTS[0]);
        slot(ui, focus, "focus", model.on, |ui| {
            focus_mark(ui.painter(), focus);
        });
    }
    let coupling = at(0, right - 96.0, 96.0, 20.0);
    slot(ui, coupling, "coupling", model.on, |ui| {
        let segments = [
            (30.0, Seg::Text("DC")),
            (30.0, Seg::Text("AC")),
            (36.0, Seg::Text("GND")),
        ];
        let selected = model
            .coupling
            .and_then(|coupling| COUPLINGS.iter().position(|each| *each == coupling));
        if let Some(index) = controls::segmented(ui, &part("coupling"), &segments, selected, true) {
            inst.set_channel_coupling(channel, COUPLINGS[index]);
        }
    });

    // Row 2: V/div; offset.
    let value_slot = if compact { 68.0 } else { 96.0 };
    let scale = at(1, left, 18.0 + value_slot + 18.0, 22.0);
    let scale_known = model.on && model.scale.value.is_some();
    slot(ui, scale, "scale", scale_known, |ui| {
        let name = part("scale");
        let volts = |text: &str| parse_value(text, "V").filter(|value| *value > 0.0);
        let spec = value_spec(&model.scale, &volts);
        match controls::stepper(ui, &name, spec, value_slot, true, &mut inst.ui.edit) {
            Stepped::Step(steps) => inst.step_channel_scale(channel, steps),
            Stepped::Value(value) => inst.set_value(SteppedSetting::ChannelScale(channel), value),
            Stepped::None => {}
        }
        tip(ui, &stepper_parts(&name), model.scale.error.as_deref());
    });
    let (label, width) = if rect.width() >= OFFSET_LABEL_FROM {
        ("Offset", OFFSET_LONG)
    } else {
        ("Ofs", OFFSET_SHORT)
    };
    let offset = at(1, right - width, width, 22.0);
    slot(ui, offset, "offset", model.on, |ui| {
        let name = part("offset");
        let volts = |text: &str| parse_value(text, "V");
        let spec = value_spec(&model.offset, &volts);
        let edit = &mut inst.ui.edit;
        if let Some(value) = controls::value_field(ui, &name, label, spec, width, false, edit) {
            inst.set_value(SteppedSetting::ChannelOffset(channel), value);
        }
        let value = controls::id(&name).with("value");
        tip(ui, &[value], model.offset.error.as_deref());
    });

    // Row 3: BW and Invert; probe.
    let bw = at(2, left, 59.0, 18.0);
    slot(ui, bw, "bw", model.bw_limit.is_some(), |ui| {
        let limited = model.bw_limit == Some(true);
        if controls::toggle(ui, &part("bw"), "BW 20M", 59.0, limited).clicked() {
            let limit = if limited {
                BandwidthLimit::Off
            } else {
                BandwidthLimit::Mhz20
            };
            inst.set_channel_bandwidth_limit(channel, limit);
        }
    });
    let invert = at(2, bw.right() + GAP, 43.0, 18.0);
    slot(ui, invert, "invert", model.inverted.is_some(), |ui| {
        let inverted = model.inverted == Some(true);
        if controls::toggle(ui, &part("invert"), "Invert", 43.0, inverted).clicked() {
            inst.set_channel_inverted(channel, !inverted);
        }
    });
    let probe = at(2, right - PROBE_SLOT, PROBE_SLOT, ROW_HEIGHTS[2]);
    slot(ui, probe, "probe", model.on, |ui| {
        let label = controls::fitted(ui, "Probe", theme::font(UI, 11.0), p.text3, PROBE_SLOT);
        let room = PROBE_SLOT - label.size().x - 4.0;
        let value = controls::fitted(ui, &model.probe, theme::font(MONO, 11.0), p.text2, room);
        let middle = probe.center().y;
        let painter = ui.painter();
        let label_at = pos2(probe.left(), middle - label.size().y / 2.0);
        let value_at = pos2(
            probe.right() - value.size().x,
            middle - value.size().y / 2.0,
        );
        painter.galley(label_at, label, Color32::PLACEHOLDER);
        painter.galley(value_at, value, Color32::PLACEHOLDER);
    });
}

/// "FOCUS", from the left of `rect`, vertically centred.
fn focus_mark(painter: &Painter, rect: Rect) {
    let p = palette();
    let mut format = TextFormat::simple(theme::font(UI_SEMIBOLD, 9.0), p.text3);
    format.extra_letter_spacing = 0.9;
    let job = LayoutJob::single_section("FOCUS".to_string(), format);
    let galley = painter.layout_job(job);
    let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol::model::{BandwidthLimit, ChannelCoupling, Field};
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::controls;
    use crate::ui::console::scope::instrument::SteppedSetting;
    use crate::ui::console::testing::{Bench, Driver, SCALES, assert_laid_out};

    fn demo(states: &[DemoState]) -> Bench {
        Bench::scope([1440.0, 900.0], states)
    }
    fn names(channel: u8) -> Vec<String> {
        ["chip", "on", "coupling", "scale", "offset", "bw", "invert"]
            .iter()
            .map(|part| format!("scope.ch{channel}.{part}"))
            .collect()
    }

    #[test]
    fn a_tile_shows_what_the_scope_reports_for_its_channel() {
        let bench = demo(&[]);
        let inst = bench.scope_inst();
        let ch1 = tile(inst, 1, false);
        assert!(ch1.on && ch1.shown && ch1.focus);
        assert_eq!(
            (
                ch1.scale.text.as_str(),
                ch1.offset.text.as_str(),
                ch1.probe.as_str()
            ),
            ("1 V/div", "0 V", "10x")
        );
        assert_eq!(
            (ch1.coupling, ch1.bw_limit, ch1.inverted),
            (Some(ChannelCoupling::Dc), Some(false), Some(false))
        );
        let ch2 = tile(inst, 2, false);
        assert!(ch2.on && ch2.shown && !ch2.focus);
        assert_eq!(
            (ch2.offset.text.as_str(), ch2.bw_limit),
            ("-3.7 V", Some(true))
        );
        // A narrow tile leaves out "/div".
        assert_eq!(tile(inst, 1, true).scale.text, "1 V");

        // Off at the scope: the status poll reads nothing else, so there is nothing to show.
        let ch3 = tile(inst, 3, false);
        assert!(!ch3.on && !ch3.focus);
        assert_eq!(
            (
                ch3.scale.text.as_str(),
                ch3.offset.text.as_str(),
                ch3.probe.as_str()
            ),
            ("--", "--", "--")
        );
        assert_eq!(
            (ch3.coupling, ch3.bw_limit, ch3.inverted),
            (None, None, None)
        );

        let wide = demo(&[DemoState::Wide]);
        let ch1 = tile(wide.scope_inst(), 1, false);
        assert_eq!(
            (
                ch1.scale.text.as_str(),
                ch1.offset.text.as_str(),
                ch1.probe.as_str()
            ),
            ("123.5 mV/div", "-150.3 mV", "1000x")
        );
        assert_eq!(tile(wide.scope_inst(), 1, true).scale.text, "123.5 mV");
        // Not connected: no tile is on.
        assert!(!tile(demo(&[DemoState::ScopeOff]).scope_inst(), 1, false).on);
    }

    #[test]
    fn a_narrow_tile_labels_the_offset_so_that_it_does_not_read_as_off() {
        for (size, label) in [([1200.0, 740.0], "Ofs"), ([1440.0, 900.0], "Offset")] {
            let bench = Bench::scope(size, &[]);
            let tile = bench.rect("scope.ch1");
            assert_eq!(
                tile.width() >= OFFSET_LABEL_FROM,
                label == "Offset",
                "{size:?}"
            );
            let texts = bench.texts_in(bench.rect("scope.ch1.offset"));
            assert!(
                texts.iter().any(|text| text == label),
                "{size:?}: {texts:?}"
            );
            let tile_texts = bench.texts_in(tile);
            assert!(
                !tile_texts.iter().any(|text| text == "Off"),
                "{size:?}: {tile_texts:?}"
            );
        }
    }

    #[test]
    fn tiles_fit_at_every_size_with_short_and_long_values() {
        // 1311 px is the widest window with compact tiles.
        let sizes = [
            [1200.0, 740.0],
            [1280.0, 800.0],
            [1311.0, 800.0],
            [1312.0, 800.0],
            [1440.0, 900.0],
            [1920.0, 1080.0],
        ];
        for (scale, size) in SCALES
            .into_iter()
            .flat_map(|scale| sizes.map(|size| (scale, size)))
        {
            for states in [&[][..], &[DemoState::Wide][..]] {
                let mut bench = Bench::scope_at(size, states, scale);
                let strip = bench.rect("scope.region.strip");
                for channel in 1..=4u8 {
                    let tile = bench.rect(&format!("scope.ch{channel}"));
                    assert!((tile.width() - strip.width() / 4.0).abs() < 0.5, "{size:?}");
                    assert!(strip.expand(0.5).contains_rect(tile), "{size:?}");
                    assert_laid_out(&bench, tile, &names(channel));
                }
                assert_eq!(
                    bench.clipped(),
                    Vec::<String>::new(),
                    "{scale} {size:?} {states:?}"
                );
            }
        }
    }

    #[test]
    fn every_tile_control_does_its_job() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        bench.click("scope.ch2.on"); // reported on: the click asks for off
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetChannelEnabled {
                channel: 2,
                enabled: false
            }]
        );
        bench.click("scope.ch3.on"); // reported off
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetChannelEnabled {
                channel: 3,
                enabled: true
            }]
        );
        bench.click_item("scope.ch2.coupling", 1);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetChannelCoupling {
                channel: 2,
                coupling: ChannelCoupling::Ac
            }]
        );
        bench.click("scope.ch2.bw"); // reported on
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetChannelBandwidthLimit {
                channel: 2,
                limit: BandwidthLimit::Off
            }]
        );
        // A second click before the scope answers asks for the same again.
        bench.click("scope.ch2.invert");
        bench.click("scope.ch2.invert");
        let invert = RigolCommand::SetChannelInverted {
            channel: 2,
            inverted: true,
        };
        assert_eq!(bench.sent(), vec![invert.clone(), invert]);

        // The chip hides and shows the trace. Hiding sends nothing; showing fetches.
        bench.click("scope.ch2.chip");
        assert!(!bench.scope_inst().is_waveform_channel_visible(2));
        assert!(bench.sent().is_empty());
        bench.click("scope.ch2.chip");
        assert!(bench.scope_inst().is_waveform_channel_visible(2));
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::RefreshWaveforms {
                channels: vec![1, 2]
            }]
        );

        // Values show at once; they go out once stepping pauses for `STEP_SEND_DELAY`.
        bench.click_part("scope.ch2.scale", "minus");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelScale(2)),
            Some(0.5)
        );
        bench.type_into("scope.ch2.scale", "250m");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelScale(2)),
            Some(0.25)
        );
        bench.type_into("scope.ch2.offset", "-1.5");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelOffset(2)),
            Some(-1.5)
        );
        bench.type_into("scope.ch2.scale", "0"); // a scale must be above zero
        assert!(
            bench
                .scope_inst()
                .ui
                .edit
                .as_ref()
                .is_some_and(|edit| edit.invalid)
        );
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::ChannelScale(2)),
            Some(0.25)
        );
    }

    #[test]
    fn a_click_on_a_tile_focuses_its_channel_unless_it_hits_a_control() {
        let mut bench = Bench::scope([1200.0, 740.0], &[]);
        let tile = bench.rect("scope.ch2");
        let mut focused = 0;
        let mut y = tile.top() + 4.0;
        while y < tile.bottom() {
            let mut x = tile.left() + 4.0;
            while x < tile.right() {
                bench.scope_inst_mut().waveform_channel = 1;
                bench.scope_inst_mut().ui.edit = None;
                controls::take_activated();
                bench.click_at(pos2(x, y));
                let hit = controls::take_activated();
                let has_focus = bench.scope_inst().waveform_channel == 2;
                // Exactly one of the two: the tile took the click, or one of its controls did.
                assert!(
                    has_focus == hit.is_empty(),
                    "({x}, {y}): focus {has_focus}, controls {hit:?}"
                );
                focused += usize::from(has_focus);
                x += 8.0;
            }
            y += 8.0;
        }
        assert!(focused > 40, "{focused}");
    }

    #[test]
    fn on_the_tile_of_a_channel_that_is_off_only_the_switch_works() {
        let mut bench = Bench::scope([1200.0, 740.0], &[]);
        let tile = bench.rect("scope.ch3");
        let mut y = tile.top() + 4.0;
        while y < tile.bottom() {
            let mut x = tile.left() + 4.0;
            while x < tile.right() {
                controls::take_activated();
                bench.click_at(pos2(x, y));
                let hit = controls::take_activated();
                assert!(
                    hit.is_empty() || hit == ["scope.ch3.on"],
                    "({x}, {y}): {hit:?}"
                );
                x += 8.0;
            }
            y += 8.0;
        }
        assert_eq!(bench.scope_inst().waveform_channel, 1);
        assert!(bench.scope_inst().ui.edit.is_none());
        let sent = bench.sent();
        let on = RigolCommand::SetChannelEnabled {
            channel: 3,
            enabled: true,
        };
        assert!(
            !sent.is_empty() && sent.iter().all(|command| *command == on),
            "{sent:?}"
        );
    }

    #[test]
    fn switching_the_focus_channel_off_moves_the_focus() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        assert!(tile(bench.scope_inst(), 1, false).focus);
        bench.scope_inst_mut().snapshot.as_mut().unwrap().channels[0].enabled = Field::ok(false);
        bench.frame();
        assert_eq!(bench.scope_inst().waveform_channel, 2);
        assert!(
            tile(bench.scope_inst(), 2, false).focus && !tile(bench.scope_inst(), 1, false).focus
        );
    }
}
