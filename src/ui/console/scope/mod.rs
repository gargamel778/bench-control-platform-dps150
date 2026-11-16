//! The oscilloscope page of the new interface, drawn from the scope's instrument
//! (`instrument/`).

pub mod channels;
pub mod drawer;
pub mod inspector;
pub mod instrument;
pub mod layout;
pub mod plot;
pub mod screen;
pub mod shortcuts;
pub mod texts;
pub mod toolbar;

use eframe::egui::{
    self, Color32, Context, DragValue, Frame, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use super::controls::{self, Edit, ValueSpec};
use super::format::si_short;
use super::tab_bar::{self, NOT_CONNECTED, TabSummary};
use super::theme::{self as console_theme, UI, palette};
use super::widgets::{Edges, region};
use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::devices::rigol::model::{
    MeasurementKind, RigolSnapshot, format_measurement_value, format_sample_rate,
};
use instrument::{ScopeInstrument, SteppedSetting};
use screen::View;
use texts::compact_time;

pub(super) use crate::ui::console::widgets::slot;

/// The tabs of the inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Screen,
    Export,
    Device,
}

/// Session state of the oscilloscope page. Not saved. Later tasks add fields.
#[derive(Debug, Default)]
pub struct ScopeUi {
    pub tab: InspectorTab,
    pub drawer_open: bool,
    /// The drawer was drawn in the last frame.
    pub drawer_was_open: bool,
    /// The value being typed, if any.
    pub edit: Option<Edit>,
    /// The view the user dragged the plot to, if any.
    pub moved: Option<Moved>,
    /// The view when the drag that moves it began, and the time axis (x
    /// range) of the base view then.
    pub drag_from: Option<(View, [f64; 2])>,
}

/// A view the user dragged away from the scope screen or from the fitted data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    /// It belongs to the Screen view; false: to the Fit view.
    pub screen: bool,
    /// The time axis (x range) of the view it was dragged from.
    pub base_x: [f64; 2],
    pub view: View,
}

impl Moved {
    /// Whether it still applies to the `base` view of that kind: the time axis
    /// is the one it was dragged from. Only x counts: the Fit view's y range
    /// follows the data on every refresh.
    pub fn belongs_to(&self, screen: bool, base: View) -> bool {
        self.screen == screen && same_time_axis(self.base_x, base)
    }
}

/// Whether the x range `x` is the time axis of `base`.
pub fn same_time_axis(x: [f64; 2], base: View) -> bool {
    let tolerance = 1e-9 * (base.x[1] - base.x[0]).abs();
    (x[0] - base.x[0]).abs() <= tolerance && (x[1] - base.x[1]).abs() <= tolerance
}

/// A scope setting as the page shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    /// Reported by the scope, or the step or typed value it has not confirmed.
    pub value: Option<f64>,
    /// `si_short` of the value, with "/div" if asked for; "--" without a value.
    pub text: String,
    pub pending: bool,
    /// The read error if there is no value.
    pub error: Option<String>,
}

/// `which` as the page shows it, in `unit`. Without a connection nothing is known.
pub(super) fn setting(
    inst: &ScopeInstrument,
    which: SteppedSetting,
    unit: &str,
    per_div: bool,
) -> Setting {
    let connected = inst.connection.is_connected();
    let value = if connected {
        inst.stepped_value(which)
    } else {
        None
    };
    let text = match value {
        Some(value) if per_div => format!("{}/div", si_short(value, unit)),
        Some(value) => si_short(value, unit),
        None => "--".to_string(),
    };
    Setting {
        value,
        text,
        pending: value.is_some() && inst.value_pending(which),
        error: (connected && value.is_none())
            .then(|| inst.value_error(which))
            .flatten(),
    }
}

/// The value of a stepper or a value field. The field starts with the text
/// without "/div".
pub(super) fn value_spec<'a>(
    setting: &'a Setting,
    parse: &'a dyn Fn(&str) -> Option<f64>,
) -> ValueSpec<'a> {
    ValueSpec {
        text: &setting.text,
        edit_text: setting.text.trim_end_matches("/div"),
        pending: setting.pending,
        parse,
    }
}

/// Width of the connection fields.
const CONNECTION_FIELDS_WIDTH: f32 = 248.0;
/// Height of the connection fields: two rows of 26 px, 6 px apart.
pub(super) const CONNECTION_FIELDS_HEIGHT: f32 = 26.0 + 6.0 + 26.0;

/// Host as a text field, port (1 to 65535) and timeout (100 to 20000 ms) as
/// number fields.
/// The host field has the id `controls::id("<prefix>.host")`. A change is a changed setting.
pub(super) fn connection_fields(
    inst: &mut ScopeInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    prefix: &str,
) {
    // Label widths: "Host" and "Port", and "Timeout".
    const SHORT: f32 = 40.0;
    const LONG: f32 = 54.0;
    let (area, _) = ui.allocate_exact_size(
        vec2(CONNECTION_FIELDS_WIDTH, CONNECTION_FIELDS_HEIGHT),
        Sense::hover(),
    );
    let top = area.top();
    let bottom = area.bottom() - 26.0;
    // A label of `label_width` and a field of `width` side by side, from `x`
    // on in the row at `y`. Returns the right edge of the field.
    let mut changed = false;
    let mut slot = |ui: &mut Ui,
                    (x, y): (f32, f32),
                    (label, label_width, width): (&str, f32, f32),
                    add: &mut dyn FnMut(&mut Ui) -> egui::Response| {
        let label_rect = Rect::from_min_size(pos2(x, y), vec2(label_width, 26.0));
        let galley = controls::fitted(
            ui,
            label,
            console_theme::font(UI, 12.0),
            palette().text3,
            label_width,
        );
        let at = pos2(
            label_rect.left(),
            label_rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(at, galley, Color32::PLACEHOLDER);
        let field = Rect::from_min_size(pos2(label_rect.right(), y), vec2(width, 26.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt((prefix, label)).max_rect(field));
        changed |= add(&mut child).changed();
        field.right()
    };
    let host = controls::id(&format!("{prefix}.host"));
    slot(
        ui,
        (area.left(), top),
        ("Host", SHORT, CONNECTION_FIELDS_WIDTH - SHORT),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                TextEdit::singleline(&mut inst.settings.host)
                    .id(host)
                    .vertical_align(egui::Align::Center),
            )
        },
    );
    let port_end = slot(
        ui,
        (area.left(), bottom),
        ("Port", SHORT, 60.0),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                DragValue::new(&mut inst.settings.port).range(1..=65535),
            )
        },
    );
    let timeout_x = port_end + 10.0;
    let timeout_width = area.right() - timeout_x - LONG;
    slot(
        ui,
        (timeout_x, bottom),
        ("Timeout", LONG, timeout_width),
        &mut |ui| {
            ui.add_sized(
                ui.max_rect().size(),
                DragValue::new(&mut inst.settings.timeout_ms)
                    .speed(10)
                    .range(100..=20_000)
                    .suffix(" ms"),
            )
        },
    );
    if changed {
        shell.mark_settings_changed();
    }
}

/// The oscilloscope page: fixed regions, each in its own child `Ui`.
pub(crate) fn show(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect(), inst.ui.drawer_open);
            let bottom = Edges {
                bottom: true,
                ..Edges::default()
            };
            let top = Edges {
                top: true,
                ..Edges::default()
            };
            let left = Edges {
                left: true,
                ..Edges::default()
            };
            region(ui, r.toolbar, "scope.region.toolbar", p.bg1, bottom, |ui| {
                toolbar::show(inst, shell, ui)
            });
            region(
                ui,
                r.plot,
                "scope.region.plot",
                p.plot_bg,
                Edges::default(),
                |ui| plot::show(inst, shell, ui),
            );
            if let Some(drawer) = r.drawer {
                region(ui, drawer, "scope.region.drawer", p.bg1, top, |ui| {
                    drawer::show(inst, ui)
                });
            }
            inst.ui.drawer_was_open = r.drawer.is_some();
            region(ui, r.strip, "scope.region.strip", p.bg1, top, |ui| {
                channels::show(inst, ui)
            });
            region(
                ui,
                r.inspector,
                "scope.region.inspector",
                p.bg1,
                left,
                |ui| inspector::show(inst, shell, ui),
            );
        });
}

/// The tab of the scope `entry`: the chip of its run state, and its timebase, trigger level and
/// sample rate, "--" for one not read; without a connection Connect.
pub fn summary(
    entry: &'static DeviceEntry,
    connection: &ConnectionState,
    snapshot: Option<&RigolSnapshot>,
) -> TabSummary {
    let data = snapshot.map(|snapshot| {
        let run = toolbar::run_chip(snapshot.run_state.value.as_ref());
        let or_dashes = |text: Option<String>| text.unwrap_or_else(|| "--".to_string());
        let timebase = snapshot
            .timebase
            .scale_seconds
            .value
            .map(|seconds| format!("{}/div", compact_time(seconds)));
        let level = snapshot
            .trigger
            .level_volts
            .value
            .map(|volts| format_measurement_value(MeasurementKind::Vrms, volts));
        let rate = snapshot.sample_rate.value.map(format_sample_rate);
        (
            vec![run],
            vec![
                or_dashes(timebase),
                format!("T {}", or_dashes(level)),
                or_dashes(rate),
            ],
        )
    });
    tab_bar::summary(entry, connection, NOT_CONNECTED, data)
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect};

    use super::instrument::SteppedSetting;
    use super::{layout, setting, summary};
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::devices::rigol::{self, demo, model::Field};
    use crate::devices::{fnb58, fnirsi};
    use crate::ui::console::controls;
    use crate::ui::console::tab_bar::{TabLine, chip};
    use crate::ui::console::testing::{Bench, Driver, HM, SCALES};
    use crate::ui::console::widgets::{ChipKind, Dot};

    fn near(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    }

    fn values(items: &[&str]) -> TabLine {
        TabLine::Values(items.iter().map(|s| s.to_string()).collect())
    }
    const ON: ConnectionState = ConnectionState::Connected;

    #[test]
    fn scope_tab_shows_run_state_and_settings() {
        let s = summary(&rigol::ENTRY, &ON, Some(&demo::snapshot()));
        assert_eq!(
            (s.tab, s.name, s.role, s.units, s.dot),
            (
                AppTab::Device("rigol-dho924s"),
                "DHO924S",
                "Oscilloscope",
                false,
                Dot::Ok
            )
        );
        assert_eq!(s.chips, vec![chip("RUN", ChipKind::Ok)]);
        assert_eq!(s.line, values(&["200 us/div", "T 1.65 V", "5 MSa/s"]));
    }

    #[test]
    fn scope_tab_shows_dashes_for_failed_reads() {
        let mut snapshot = demo::snapshot();
        snapshot.sample_rate = Field::err("timeout");
        snapshot.run_state = Field::err("timeout");
        let s = summary(&rigol::ENTRY, &ON, Some(&snapshot));
        assert_eq!(s.chips, vec![chip("--", ChipKind::Neutral)]);
        assert_eq!(s.line, values(&["200 us/div", "T 1.65 V", "--"]));
    }

    #[test]
    fn the_page_draws_its_regions_where_the_layout_puts_them() {
        for (size, drawer) in [([1440.0, 900.0], false), ([1200.0, 740.0], true)] {
            let states: &[DemoState] = if drawer { &[DemoState::Drawer] } else { &[] };
            let bench = Bench::scope(size, states);
            let page = Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(size[0], size[1] - 24.0));
            let expected = layout::regions(page, drawer);
            assert!(
                near(bench.rect("scope.region.toolbar"), expected.toolbar),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.plot"), expected.plot),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.strip"), expected.strip),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.inspector"), expected.inspector),
                "{size:?}"
            );
            assert_eq!(bench.shown("scope.region.drawer"), drawer);
        }
    }

    #[test]
    fn the_whole_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 13] = [
            &[],
            &[Wide],
            &[Wide, Drawer],
            &[ScopeOff],
            &[ScopeFailed],
            &[NoChannel],
            &[NoWaveform],
            &[WaveError],
            &[TabExport],
            &[TabDevice],
            &[Fit],
            &[Armed],
            &[Wide, Drawer, TabDevice, Armed, Fit],
        ];
        let sizes = [
            [1200.0, 740.0],
            [1280.0, 800.0],
            [1440.0, 900.0],
            [1920.0, 1080.0],
        ];
        for (scale, size) in SCALES
            .into_iter()
            .flat_map(|scale| sizes.map(|size| (scale, size)))
        {
            let page = Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(size[0], size[1] - 24.0));
            for states in state_sets {
                let mut bench = Bench::scope_at(size, states, scale);
                let expected = layout::regions(page, states.contains(&Drawer));
                assert!(
                    near(bench.rect("scope.region.toolbar"), expected.toolbar),
                    "{size:?} {states:?}"
                );
                assert!(
                    near(bench.rect("scope.region.plot"), expected.plot),
                    "{size:?} {states:?}"
                );
                assert!(
                    near(bench.rect("scope.region.strip"), expected.strip),
                    "{size:?} {states:?}"
                );
                assert!(
                    near(bench.rect("scope.region.inspector"), expected.inspector),
                    "{size:?} {states:?}"
                );
                assert_eq!(bench.shown("scope.region.drawer"), states.contains(&Drawer));
                // No control anywhere on the page had to cut its text, and
                // every hover text found the control it belongs to.
                controls::take_untipped();
                assert_eq!(
                    bench.clipped(),
                    Vec::<String>::new(),
                    "{scale} {size:?} {states:?}"
                );
                assert_eq!(
                    controls::take_untipped(),
                    Vec::<String>::new(),
                    "{scale} {size:?} {states:?}"
                );
            }
        }
    }

    /// The widget that has the keyboard focus, with where it was drawn.
    fn focused(bench: &Bench) -> Option<(eframe::egui::Id, Rect)> {
        let id = bench.ctx().memory(|memory| memory.focused())?;
        let rect = bench
            .ctx()
            .viewport(|viewport| viewport.prev_pass.widgets.get(id).map(|widget| widget.rect))?;
        Some((id, rect))
    }

    #[test]
    fn tab_reaches_no_control_of_the_page_but_its_text_inputs() {
        use eframe::egui::{Key, TextEdit};
        let size = [1440.0, 900.0];
        let page = Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(size[0], size[1] - 24.0));
        // What Space sends on an untouched page: the Run/Stop shortcut.
        let mut fresh = Bench::scope(size, &[]);
        fresh.key(Key::Space);
        let run_stop = fresh.sent();
        assert_eq!(run_stop.len(), 1);
        for states in [&[][..], &[DemoState::Drawer][..]] {
            let mut bench = Bench::scope(size, states);
            let mut text_inputs = 0;
            for tab in 1..=60 {
                bench.key(Key::Tab);
                let Some((id, rect)) = focused(&bench) else {
                    continue;
                };
                let text_input = TextEdit::load_state(bench.ctx(), id).is_some();
                if let Some(name) = controls::name_of(id) {
                    assert!(text_input, "{states:?}: Tab {tab} focuses {name}");
                }
                if page.contains(rect.center()) && text_input {
                    text_inputs += 1;
                }
            }
            assert!(bench.sent().is_empty(), "{states:?}");
            // With the drawer open the SCPI field is one of the stops.
            assert_eq!(text_inputs > 0, !states.is_empty(), "{states:?}");

            // Frames without input pass before Space. On the default page
            // nothing takes the focus, so Space is Run/Stop. With the drawer
            // open the focus settles on the SCPI log or field, where Space
            // is no shortcut (`space_and_enter_after_tab_act_on_nothing_of_the_shell`).
            bench.frames(crate::ui::console::TAB_SETTLE_FRAMES + 3);
            if states.is_empty() {
                assert_eq!(bench.ctx().memory(|memory| memory.focused()), None);
                bench.key(Key::Space);
                assert_eq!(bench.sent(), run_stop);
            } else {
                assert!(focused(&bench).is_some(), "{states:?}");
            }
        }
    }

    #[test]
    fn space_is_run_stop_again_once_the_focus_has_settled_after_tab() {
        use eframe::egui::Key;
        let settle = crate::ui::console::TAB_SETTLE_FRAMES;
        let mut fresh = Bench::scope([1440.0, 900.0], &[]);
        fresh.key(Key::Space);
        let run_stop = fresh.sent();
        // The default page has no control in the focus order: after Tab
        // nothing has the focus, and Space waits only for the settle frames.
        for wait in 0..settle + 3 {
            let mut bench = Bench::scope([1440.0, 900.0], &[]);
            bench.key(Key::Tab);
            bench.frames(wait);
            assert_eq!(focused(&bench), None);
            bench.key(Key::Space);
            let expected = if wait < settle {
                vec![]
            } else {
                run_stop.clone()
            };
            assert_eq!(bench.sent(), expected, "Space in frame +{}", wait + 1);
        }
    }

    #[test]
    fn where_the_inspector_scrolls_tab_stops_on_it_and_pauses_the_shortcuts() {
        use eframe::egui::{Event, Key, Modifiers};
        let mut fresh = Bench::scope([1440.0, 800.0], &[]);
        fresh.key(Key::Space);
        let run_stop = fresh.sent();
        assert_eq!(run_stop.len(), 1);
        // In a window too low for the inspector's tab body the body scrolls,
        // and a scroll area of egui is a focus stop that shows no mark.
        for size in [[1440.0, 800.0], [1200.0, 740.0]] {
            let mut bench = Bench::scope(size, &[]);
            let inspector = bench.rect("scope.region.inspector");
            bench.key(Key::Tab);
            bench.frames(crate::ui::console::TAB_SETTLE_FRAMES + 3);
            let (_, rect) = focused(&bench).expect("the scroll area has the focus");
            assert!(inspector.expand(0.5).contains_rect(rect), "{size:?}");
            bench.key(Key::Space);
            assert_eq!(bench.sent(), Vec::new(), "{size:?}");
            // The key goes up again: egui takes a second press of a key that
            // is still down for a repeat, and the shortcuts ignore repeats.
            let release = Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            bench.step(vec![release], 1.0 / 60.0);
            // Esc gives the focus up, and Space is Run/Stop again.
            bench.key(Key::Escape);
            bench.frames(2);
            assert_eq!(bench.ctx().memory(|memory| memory.focused()), None);
            bench.key(Key::Space);
            assert_eq!(bench.sent(), run_stop, "{size:?}");
        }
    }

    #[test]
    fn space_and_enter_after_tab_act_on_nothing_of_the_shell() {
        use eframe::egui::{Key, TextEdit};
        const SETTLE: usize = 2;
        // ScopeOff: the scope's tab shows its Connect button. In the smallest
        // window the inspector's tab body scrolls and is a stop as well.
        let cases = [
            ([1440.0, 900.0], &[][..]),
            ([1440.0, 900.0], &[DemoState::Drawer][..]),
            ([1440.0, 900.0], &[DemoState::ScopeOff][..]),
            ([1200.0, 740.0], &[][..]),
        ];
        for (size, states) in cases {
            // Each stop on a fresh bench: Enter in a text field drops the
            // focus, and the next Tab would start the cycle again.
            for stop in 1..=16 {
                let mut bench = Bench::scope(size, states);
                bench.frames(SETTLE);
                let _ = bench.sent();
                let tab = bench.app.selected;
                let log = bench.app.logs.to_plain_text();
                for _ in 0..stop {
                    bench.key(Key::Tab);
                    bench.frames(SETTLE);
                }
                let Some((id, _)) = focused(&bench) else {
                    continue; // Space here is Run/Stop; tested elsewhere.
                };
                // A text input, or a scroll area of egui (it senses drags
                // and is none of the page's named controls).
                let text_input = TextEdit::load_state(bench.ctx(), id).is_some();
                let drags = bench.ctx().viewport(|viewport| {
                    viewport
                        .prev_pass
                        .widgets
                        .get(id)
                        .is_some_and(|widget| widget.sense.senses_drag())
                });
                assert!(
                    text_input || (drags && controls::name_of(id).is_none()),
                    "{size:?} {states:?}: Tab {stop} focuses {id:?}"
                );
                for key in [Key::Space, Key::Enter] {
                    bench.key(key);
                    bench.frames(SETTLE);
                    let what = format!("{size:?} {states:?}: {key:?} at Tab {stop}");
                    assert_eq!(bench.sent(), Vec::new(), "{what}");
                    assert_eq!(bench.app.selected, tab, "{what}");
                    assert_eq!(bench.app.logs.to_plain_text(), log, "{what}");
                }
            }
        }
    }

    #[test]
    fn a_shortcut_key_right_after_tab_out_of_the_scpi_field_sends_nothing() {
        use eframe::egui::{Event, Key};
        for wait in 0..3 {
            let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Drawer]);
            bench.click("scope.drawer.input");
            bench.frame();
            bench.step(vec![Event::Text("*IDN".to_string())], 1.0 / 60.0);
            bench.frame();
            let _ = bench.sent();
            bench.key(Key::Tab);
            bench.frames(wait);
            // `S` in frame +1, +2 or +3 after the Tab.
            bench.key(Key::S);
            assert_eq!(bench.sent(), Vec::new(), "S in frame +{}", wait + 1);
        }
    }

    #[test]
    fn a_window_far_below_the_minimum_panics_nowhere() {
        use eframe::egui::{PointerButton, vec2};
        for states in [&[][..], &[DemoState::Wide, DemoState::Drawer][..]] {
            // 308 points: below that the shell's tab bar trips an egui debug
            // assertion (milestone 1, not this page).
            let mut bench = Bench::scope([308.0, 200.0], states);
            bench.frames(3);
            let plot = bench.rect("scope.region.plot");
            let from = plot.center();
            bench.drag(from, from + vec2(40.0, 20.0), PointerButton::Primary);
            bench.drag(from, from - vec2(40.0, 20.0), PointerButton::Primary);
            bench.frames(3);
        }
    }

    #[test]
    fn a_disconnected_scope_shows_no_value_and_no_read_error() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        // The last snapshot is still there and reports CH3 as "channel disabled".
        bench.scope_inst_mut().connection = ConnectionState::Disconnected;
        let scale = setting(
            bench.scope_inst(),
            SteppedSetting::ChannelScale(3),
            "V",
            true,
        );
        assert_eq!(
            (scale.value, scale.error, scale.text.as_str()),
            (None, None, "--")
        );
    }

    #[test]
    fn a_scope_shortcut_on_another_page_sends_nothing() {
        use eframe::egui::Key;

        use crate::devices::rigol::runtime::RigolCommand;
        use crate::ui::console::scope::instrument::{WaveformCursorTarget, WaveformStatus};

        const KEYS: [Key; 6] = [Key::Space, Key::S, Key::F, Key::R, Key::Num1, Key::Escape];
        let size = [1440.0, 900.0];
        let armed = Some(WaveformCursorTarget::TimeB);
        // On the scope's page the keys act.
        let mut bench = Bench::scope(size, &[]);
        bench.scope_inst_mut().set_waveform_cursor_target(armed);
        assert_eq!(bench.sent(), Vec::new());
        for key in KEYS {
            bench.key(key);
        }
        assert_eq!(bench.scope_inst().waveform_cursor_target, None);
        let refresh = RigolCommand::RefreshWaveforms {
            channels: vec![1, 2],
        };
        let acted = [
            RigolCommand::Stop,
            RigolCommand::Single,
            RigolCommand::ForceTrigger,
            refresh,
        ];
        assert_eq!(bench.sent(), acted);
        let visible = bench.scope_inst().waveform_visible_channels;
        assert_eq!(visible, [false, true, false, false]);

        for (page, mut bench) in [
            ("the meter's page", Bench::meter(size, &[])),
            ("the HM310T's page", Bench::supply(HM, size, &[])),
        ] {
            assert_eq!(bench.sent(), Vec::new(), "{page}");
            let visible = bench.scope_inst().waveform_visible_channels;
            assert_eq!(visible, [true, true, false, false], "{page}");
            assert_eq!(bench.scope_inst().waveform_status, WaveformStatus::Ready);
            bench.scope_inst_mut().set_waveform_cursor_target(armed);
            for key in KEYS {
                bench.key(key);
                bench.frame();
            }
            assert_eq!(bench.sent(), Vec::new(), "{page}");
            let inst = bench.scope_inst();
            assert_eq!(inst.waveform_visible_channels, visible, "{page}");
            assert_eq!(inst.waveform_status, WaveformStatus::Ready, "{page}");
            assert_eq!(inst.waveform_cursor_target, armed, "{page}");
        }
    }

    #[test]
    fn supply_meter_and_log_pages_are_untouched() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        for tab in [
            AppTab::Device(HM),
            AppTab::Device(fnirsi::ENTRY.id),
            AppTab::Device(fnb58::ENTRY.id),
            AppTab::Logs,
        ] {
            bench.app.selected = tab;
            bench.frame();
            assert!(!bench.shown("scope.region.plot"), "{tab:?}");
        }
    }
}
