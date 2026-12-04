//! The toolbar of the oscilloscope page: run controls, timebase, trigger,
//! view and tools. One row from `TOOLBAR_ONE_ROW_FROM` on, two rows below.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use egui_material_icons::icons::{ICON_DOWNLOAD, ICON_PHOTO_CAMERA, ICON_REFRESH, ICON_TERMINAL};

use super::instrument::{ScopeInstrument, ScreenshotStatus, SteppedSetting, WaveformStatus};
use super::layout::{TOOLBAR_ROW, toolbar_rows};
use super::{InspectorTab, Setting, setting, slot, value_spec};
use crate::app::instrument::Shell;
use crate::devices::rigol::model::{RunState, TriggerSlope, TriggerSource, TriggerSweep};
use crate::ui::console::controls::{
    self, ChipLook, Look, Seg, Stepped, segment_ids, stepper_parts, tip,
};
use crate::ui::console::format::parse_value;
use crate::ui::console::tab_bar::chip;
use crate::ui::console::theme::{self, UI_SEMIBOLD, channel_color, palette};
use crate::ui::console::widgets::{Chip, ChipKind};

/// Space at both ends of a row.
const PADDING: f32 = 12.0;
/// Space between neighbours.
const GAP: f32 = 8.0;
/// Waveform fetch rates of live mode.
const RATES_HZ: [u8; 5] = [2, 4, 8, 12, 20];
const SWEEPS: [TriggerSweep; 3] = [
    TriggerSweep::Auto,
    TriggerSweep::Normal,
    TriggerSweep::Single,
];
const SLOPES: [TriggerSlope; 3] = [
    TriggerSlope::Rising,
    TriggerSlope::Falling,
    TriggerSlope::Either,
];

/// Edge icons in a 16 x 16 box: rising, falling, either.
const SLOPE_ICONS: [&[(f32, f32)]; 3] = [
    &[(2.0, 12.0), (5.5, 12.0), (10.5, 4.0), (14.0, 4.0)],
    &[(2.0, 4.0), (5.5, 4.0), (10.5, 12.0), (14.0, 12.0)],
    &[
        (2.0, 12.0),
        (4.5, 12.0),
        (7.0, 4.0),
        (9.0, 4.0),
        (11.5, 12.0),
        (14.0, 12.0),
    ],
];

const NOT_CONNECTED: &str = "Not connected";

/// The state chip of a reported run state: RUN, AUTO, SINGLE, STOP, the raw
/// text of an unknown state, or "--" if it was not read.
pub fn run_chip(state: Option<&RunState>) -> Chip {
    match state {
        Some(RunState::Run) => chip("RUN", ChipKind::Ok),
        Some(RunState::Auto) => chip("AUTO", ChipKind::Ok),
        Some(RunState::Single) => chip("SINGLE", ChipKind::Warn),
        Some(RunState::Stop) => chip("STOP", ChipKind::Bad),
        Some(RunState::Unknown(raw)) => chip(raw, ChipKind::Neutral),
        None => chip("--", ChipKind::Neutral),
    }
}

/// The Run/Stop toggle stops an acquiring scope and starts a stopped one.
pub(crate) fn run_toggle_stops(state: Option<&RunState>) -> bool {
    matches!(
        state,
        Some(RunState::Run | RunState::Auto | RunState::Single)
    )
}

pub(crate) fn current_run_state(inst: &ScopeInstrument) -> Option<&RunState> {
    inst.snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.run_state.value.as_ref())
}

pub(crate) fn toggle_run_stop(inst: &mut ScopeInstrument) {
    if run_toggle_stops(current_run_state(inst)) {
        inst.stop();
    } else {
        inst.run();
    }
}

/// Everything the toolbar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarModel {
    pub connected: bool,
    /// `run_chip` of the reported state; "--" while not connected.
    pub run: Chip,
    /// A click on Run stops (true) or starts.
    pub stops: bool,
    /// "200 us/div"
    pub timebase: Setting,
    /// "0 s"
    pub pos: Setting,
    /// Trigger channel, if it is one.
    pub source: Option<u8>,
    /// "CH1", "EXT", or "--".
    pub source_text: String,
    /// `None`: unknown or not read.
    pub slope: Option<TriggerSlope>,
    /// "1.65 V"
    pub level: Setting,
    pub sweep: Option<TriggerSweep>,
    pub screen_view: bool,
    pub live: bool,
    pub rate_hz: u8,
    /// Connected and a channel is on and shown.
    pub can_fetch: bool,
    /// A waveform fetch is under way.
    pub fetching: bool,
    /// A screenshot fetch is under way.
    pub capturing: bool,
    pub drawer_open: bool,
}

pub(crate) fn model(inst: &ScopeInstrument) -> ToolbarModel {
    let connected = inst.connection.is_connected();
    let trigger = inst
        .snapshot
        .as_ref()
        .filter(|_| connected)
        .map(|snapshot| &snapshot.trigger);
    let source_text = match trigger.and_then(|trigger| trigger.source.value.as_ref()) {
        Some(source @ (TriggerSource::Channel(_) | TriggerSource::Ext)) => source.to_string(),
        _ => "--".to_string(),
    };
    let run = if connected {
        run_chip(current_run_state(inst))
    } else {
        Chip {
            text: "--".to_string(),
            kind: ChipKind::Neutral,
        }
    };
    ToolbarModel {
        connected,
        run,
        stops: run_toggle_stops(current_run_state(inst)),
        timebase: setting(inst, SteppedSetting::TimebaseScale, "s", true),
        pos: setting(inst, SteppedSetting::TimebaseOffset, "s", false),
        source: inst.trigger_channel().filter(|_| connected),
        source_text,
        slope: trigger
            .and_then(|trigger| trigger.slope.value)
            .filter(|slope| *slope != TriggerSlope::Unknown),
        level: setting(inst, SteppedSetting::TriggerLevel, "V", false),
        sweep: trigger
            .and_then(|trigger| trigger.sweep_mode.value)
            .filter(|sweep| *sweep != TriggerSweep::Unknown),
        screen_view: inst.screen_view,
        live: inst.waveform_live,
        rate_hz: inst.waveform_rate_hz(),
        can_fetch: connected && !inst.visible_enabled_waveform_channels().is_empty(),
        fetching: inst.waveform_status == WaveformStatus::Fetching,
        capturing: inst.screenshot_status == ScreenshotStatus::Fetching,
        drawer_open: inst.ui.drawer_open,
    }
}

/// The parts of the toolbar, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Run,
    Single,
    Auto,
    Force,
    Separator,
    TimeLabel,
    Timebase,
    Pos,
    TrigLabel,
    Source,
    Slope,
    Level,
    Sweep,
    View,
    Live,
    Rate,
    Refresh,
    Capture,
    Export,
    Scpi,
}

/// Run controls, timebase and trigger: the left block.
const LEFT: [Item; 14] = [
    Item::Run,
    Item::Single,
    Item::Auto,
    Item::Force,
    Item::Separator,
    Item::TimeLabel,
    Item::Timebase,
    Item::Pos,
    Item::Separator,
    Item::TrigLabel,
    Item::Source,
    Item::Slope,
    Item::Level,
    Item::Sweep,
];
/// View and waveform fetching.
const VIEW: [Item; 4] = [Item::View, Item::Live, Item::Rate, Item::Refresh];
/// The tools at the right end.
const TOOLS: [Item; 3] = [Item::Capture, Item::Export, Item::Scpi];
/// The right block of a single row.
const RIGHT: [Item; 8] = [
    Item::View,
    Item::Live,
    Item::Rate,
    Item::Refresh,
    Item::Separator,
    Item::Capture,
    Item::Export,
    Item::Scpi,
];

/// The width of the slot of `item`.
fn width(item: Item) -> f32 {
    match item {
        Item::Run => 78.0,
        Item::Single => 58.0,
        Item::Auto => 50.0,
        Item::Force => 56.0,
        Item::Separator => 1.0,
        Item::TimeLabel => 29.0,
        Item::Timebase => 22.0 + 112.0 + 22.0,
        Item::Pos => 112.0,
        Item::TrigLabel => 27.0,
        Item::Source => 31.0,
        Item::Slope => 29.0 + 28.0 + 29.0,
        Item::Level => 22.0 + 88.0 + 22.0,
        Item::Sweep => 76.0,
        Item::View => 58.0 + 34.0,
        Item::Live => 59.0,
        Item::Rate => 68.0,
        Item::Refresh | Item::Capture | Item::Export | Item::Scpi => 26.0,
    }
}

/// Width of `items` side by side.
fn block(items: &[Item]) -> f32 {
    let widths: f32 = items.iter().map(|item| width(*item)).sum();
    widths + GAP * items.len().saturating_sub(1) as f32
}

/// The page width from which the toolbar fits into one row.
#[cfg(test)]
pub fn one_row_width() -> f32 {
    PADDING + block(&LEFT) + GAP + block(&RIGHT) + PADDING
}

pub(crate) fn show(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let model = model(inst);
    let area = ui.max_rect();
    let row = |index: usize| {
        Rect::from_min_size(
            pos2(area.left(), area.top() + index as f32 * TOOLBAR_ROW),
            vec2(area.width(), TOOLBAR_ROW),
        )
    };
    let from_left = area.left() + PADDING;
    let to_right = |items: &[Item]| area.right() - PADDING - block(items);
    if toolbar_rows(area.width()) == 1 {
        place(inst, shell, ui, &model, (0, row(0)), from_left, &LEFT);
        place(
            inst,
            shell,
            ui,
            &model,
            (1, row(0)),
            to_right(&RIGHT),
            &RIGHT,
        );
    } else {
        place(inst, shell, ui, &model, (0, row(0)), from_left, &LEFT);
        place(inst, shell, ui, &model, (1, row(1)), from_left, &VIEW);
        place(
            inst,
            shell,
            ui,
            &model,
            (2, row(1)),
            to_right(&TOOLS),
            &TOOLS,
        );
    }
}

/// `items` side by side in `row` from `x` on, each in a child `Ui` of its
/// slot, vertically centred. `block` keeps the ids of the slots apart.
fn place(
    inst: &mut ScopeInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    model: &ToolbarModel,
    (block, row): (usize, Rect),
    mut x: f32,
    items: &[Item],
) {
    for (index, item) in items.iter().enumerate() {
        let rect = Rect::from_min_size(pos2(x, row.top()), vec2(width(*item), row.height()));
        x = rect.right() + GAP;
        let salt = ("scope.toolbar", block, index);
        slot(ui, rect, salt, enabled(*item, model), |ui| {
            draw(inst, shell, ui, model, *item)
        });
    }
}

fn enabled(item: Item, model: &ToolbarModel) -> bool {
    let connected = model.connected;
    match item {
        Item::View | Item::Scpi => true,
        Item::Timebase => connected && model.timebase.value.is_some(),
        Item::Level => connected && model.level.value.is_some() && model.source.is_some(),
        Item::Live => model.can_fetch,
        Item::Refresh => model.can_fetch && !model.fetching,
        Item::Capture => connected && !model.capturing,
        _ => connected,
    }
}

fn draw(
    inst: &mut ScopeInstrument,
    shell: &mut Shell<'_>,
    ui: &mut Ui,
    model: &ToolbarModel,
    item: Item,
) {
    // What a disabled control says while the scope is not connected.
    let off = (!model.connected).then_some(NOT_CONNECTED);
    match item {
        Item::Run => {
            let hint = if model.stops {
                "Running. Click to stop (Space)"
            } else {
                "Stopped. Click to run (Space)"
            };
            if run_button(ui, &model.run).clicked() {
                toggle_run_stop(inst);
            }
            tip(ui, &[controls::id("scope.run")], off.or(Some(hint)));
        }
        Item::Single => {
            if controls::button(ui, "scope.single", "Single", 58.0, Look::Plain).clicked() {
                inst.single();
            }
            let hint = "Acquire one trigger, then stop (S)";
            tip(ui, &[controls::id("scope.single")], off.or(Some(hint)));
        }
        Item::Auto => {
            if controls::button(ui, "scope.auto", "Auto", 50.0, Look::Plain).clicked() {
                inst.autoset();
            }
            let hint = "Autoset: the scope picks timebase, V/div and trigger";
            tip(ui, &[controls::id("scope.auto")], off.or(Some(hint)));
        }
        Item::Force => {
            if controls::button(ui, "scope.force", "Force", 56.0, Look::Plain).clicked() {
                inst.force_trigger();
            }
            tip(
                ui,
                &[controls::id("scope.force")],
                off.or(Some("Force a trigger (F)")),
            );
        }
        Item::Separator => {
            let rect = ui.max_rect();
            let line = Rect::from_center_size(rect.center(), vec2(1.0, 26.0));
            ui.painter().rect_filled(line, 0, palette().line);
        }
        Item::TimeLabel => controls::section_label(ui, "Time"),
        Item::TrigLabel => controls::section_label(ui, "Trig"),
        Item::Timebase => {
            let seconds = |text: &str| parse_value(text, "s").filter(|value| *value > 0.0);
            let hint = "Timebase, 1-2-5 steps. Click the value to type one. \
                        Shift+scroll over the plot steps it too.";
            let spec = value_spec(&model.timebase, &seconds);
            match controls::stepper(ui, "scope.timebase", spec, 112.0, false, &mut inst.ui.edit) {
                Stepped::Step(steps) => inst.step_timebase_scale(steps),
                Stepped::Value(value) => inst.set_value(SteppedSetting::TimebaseScale, value),
                Stepped::None => {}
            }
            tip(
                ui,
                &stepper_parts("scope.timebase"),
                off.or(setting_tip(&model.timebase, Some(hint))),
            );
        }
        Item::Pos => {
            let seconds = |text: &str| parse_value(text, "s");
            let spec = value_spec(&model.pos, &seconds);
            let edit = &mut inst.ui.edit;
            if let Some(value) =
                controls::value_field(ui, "scope.pos", "Pos", spec, 112.0, true, edit)
            {
                inst.set_value(SteppedSetting::TimebaseOffset, value);
            }
            let value = controls::id("scope.pos").with("value");
            tip(ui, &[value], off.or(setting_tip(&model.pos, None)));
        }
        Item::Source => {
            let look = if model.source.is_some() {
                ChipLook::Solid
            } else {
                ChipLook::Off
            };
            let color = model.source.map_or(palette().text3, channel_color);
            let anchor =
                controls::channel_chip(ui, "scope.source", &model.source_text, color, look);
            let rows: Vec<String> = (1..=4).map(|channel| format!("CH{channel}")).collect();
            let selected = model.source.map(|channel| usize::from(channel) - 1);
            if let Some(index) = controls::menu(ui, "scope.source", &anchor, &rows, selected) {
                inst.set_trigger_source(TriggerSource::Channel(index as u8 + 1));
            }
            tip(ui, &[controls::id("scope.source")], off);
        }
        Item::Slope => {
            type SlopeIcon<'a> = &'a dyn Fn(&Painter, Rect, Color32);
            let paint: [SlopeIcon<'_>; 3] = [
                &|painter, rect, color| edge(painter, rect, color, SLOPE_ICONS[0]),
                &|painter, rect, color| edge(painter, rect, color, SLOPE_ICONS[1]),
                &|painter, rect, color| edge(painter, rect, color, SLOPE_ICONS[2]),
            ];
            let segments = [
                (29.0, Seg::Paint(paint[0])),
                (28.0, Seg::Paint(paint[1])),
                (29.0, Seg::Paint(paint[2])),
            ];
            let selected = model
                .slope
                .and_then(|slope| SLOPES.iter().position(|each| *each == slope));
            if let Some(index) = controls::segmented(ui, "scope.slope", &segments, selected, false)
            {
                inst.set_trigger_slope(SLOPES[index]);
            }
            tip(ui, &segment_ids("scope.slope", 3), off);
        }
        Item::Level => {
            let volts = |text: &str| parse_value(text, "V");
            let hint = "Trigger level in tenths of a division of the trigger channel. \
                        Click the value to type one.";
            let spec = value_spec(&model.level, &volts);
            match controls::stepper(ui, "scope.level", spec, 88.0, false, &mut inst.ui.edit) {
                Stepped::Step(steps) => inst.step_trigger_level(steps),
                Stepped::Value(value) => inst.set_value(SteppedSetting::TriggerLevel, value),
                Stepped::None => {}
            }
            tip(
                ui,
                &stepper_parts("scope.level"),
                off.or(setting_tip(&model.level, Some(hint))),
            );
        }
        Item::Sweep => {
            let text = model
                .sweep
                .map_or("--".to_string(), |sweep| sweep.to_string());
            let rows: Vec<String> = SWEEPS.iter().map(ToString::to_string).collect();
            let selected = model
                .sweep
                .and_then(|sweep| SWEEPS.iter().position(|each| *each == sweep));
            if let Some(index) = controls::dropdown(ui, "scope.sweep", &text, 76.0, &rows, selected)
            {
                inst.set_trigger_sweep(SWEEPS[index]);
            }
            tip(ui, &[controls::id("scope.sweep")], off);
        }
        Item::View => {
            let segments = [(58.0, Seg::Text("Screen")), (34.0, Seg::Text("Fit"))];
            let selected = Some(if model.screen_view { 0 } else { 1 });
            if let Some(index) = controls::segmented(ui, "scope.view", &segments, selected, false) {
                // Also on the selected half: it puts a moved view back.
                inst.ui.moved = None;
                inst.set_screen_view(index == 0);
            }
            let hint = "Screen: the scope screen, each channel in its own V/div and offset. \
                        Fit: all traces on one volt axis, fitted to the data. A click here, \
                        or a middle click on the plot, puts a moved view back.";
            tip(ui, &segment_ids("scope.view", 2), Some(hint));
        }
        Item::Live => {
            if controls::switch(ui, "scope.live", "Live", model.live).clicked() {
                inst.waveform_live = !model.live;
            }
            tip(ui, &[controls::id("scope.live")], off);
        }
        Item::Rate => {
            let rows: Vec<String> = RATES_HZ.iter().map(|rate| format!("{rate} Hz")).collect();
            let text = format!("{} Hz", model.rate_hz);
            let selected = RATES_HZ.iter().position(|rate| *rate == model.rate_hz);
            if let Some(index) = controls::dropdown(ui, "scope.rate", &text, 68.0, &rows, selected)
            {
                inst.set_waveform_rate_hz(shell, RATES_HZ[index]);
            }
            tip(ui, &[controls::id("scope.rate")], off);
        }
        Item::Refresh => {
            if controls::icon_button(ui, "scope.refresh", ICON_REFRESH, false).clicked() {
                inst.refresh_waveform();
            }
            let hint = "Fetch the shown channels once (R)";
            tip(ui, &[controls::id("scope.refresh")], off.or(Some(hint)));
        }
        Item::Capture => {
            if controls::icon_button(ui, "scope.capture", ICON_PHOTO_CAMERA, false).clicked() {
                inst.fetch_screenshot();
                inst.ui.tab = InspectorTab::Screen;
            }
            let hint = "Capture the scope screen";
            tip(ui, &[controls::id("scope.capture")], off.or(Some(hint)));
        }
        Item::Export => {
            if controls::icon_button(ui, "scope.export", ICON_DOWNLOAD, false).clicked() {
                inst.export_waveform(shell);
            }
            let hint = "Export the focus channel as CSV";
            tip(ui, &[controls::id("scope.export")], off.or(Some(hint)));
        }
        Item::Scpi => {
            let open = model.drawer_open;
            if controls::icon_button(ui, "scope.scpi", ICON_TERMINAL, open).clicked() {
                inst.ui.drawer_open = !open;
            }
            tip(ui, &[controls::id("scope.scpi")], Some("SCPI console"));
        }
    }
}

/// The read error of a setting without a value, else `hint`.
fn setting_tip<'a>(setting: &'a Setting, hint: Option<&'a str>) -> Option<&'a str> {
    match &setting.error {
        Some(error) if setting.value.is_none() => Some(error),
        _ => hint,
    }
}

/// An edge icon: `points` of a 16 x 16 box centred in `rect`.
fn edge(painter: &Painter, rect: Rect, color: Color32, points: &[(f32, f32)]) {
    let origin = rect.center() - vec2(8.0, 8.0);
    let points = points.iter().map(|(x, y)| origin + vec2(*x, *y)).collect();
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
}

/// The Run/Stop button: drawn like the state chip of `run`, with a dot.
fn run_button(ui: &mut Ui, run: &Chip) -> egui::Response {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(vec2(78.0, 28.0), Sense::hover());
    let response = ui
        .interact(rect, controls::id("scope.run"), Sense::CLICK)
        .on_hover_cursor(CursorIcon::PointingHand);
    let (fill, stroke, ink) = match run.kind {
        ChipKind::Ok | ChipKind::OkSolid => (p.ok_bg, p.ok, p.ok),
        ChipKind::Warn => (p.warn_bg, p.warn, p.warn),
        ChipKind::Bad | ChipKind::Rec => (p.bad_bg, p.bad, p.bad),
        ChipKind::Neutral => (p.bg3, p.line, p.text2),
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    const DOT: f32 = 7.0;
    const DOT_GAP: f32 = 6.0;
    const INSET: f32 = 8.0;
    let text_room = rect.width() - 2.0 * INSET - DOT - DOT_GAP;
    let galley = controls::cut(
        ui,
        &run.text,
        theme::font(UI_SEMIBOLD, 12.0),
        ink,
        text_room,
    );
    let content = DOT + DOT_GAP + galley.size().x;
    let left = rect.center().x - content / 2.0;
    painter.circle_filled(pos2(left + DOT / 2.0, rect.center().y), DOT / 2.0, ink);
    let text_pos = pos2(
        left + DOT + DOT_GAP,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text_pos, galley, ink);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::rigol::model::{Field, TriggerSlope, TriggerSource, TriggerSweep};
    use crate::devices::rigol::runtime::{RigolCommand, RigolRuntimeHandle};
    use crate::ui::console::scope::instrument::{ScreenshotStatus, SteppedSetting, WaveformStatus};
    use crate::ui::console::scope::{InspectorTab, layout};
    use crate::ui::console::testing::{Bench, Driver, SCALES, assert_laid_out};
    use crate::ui::console::widgets::{Chip, ChipKind};

    const CONTROLS: [&str; 17] = [
        "scope.run",
        "scope.single",
        "scope.auto",
        "scope.force",
        "scope.timebase",
        "scope.pos",
        "scope.source",
        "scope.slope",
        "scope.level",
        "scope.sweep",
        "scope.view",
        "scope.live",
        "scope.rate",
        "scope.refresh",
        "scope.capture",
        "scope.export",
        "scope.scpi",
    ];
    const SIZES: [[f32; 2]; 6] = [
        [1200.0, 740.0],
        [1280.0, 800.0],
        [1408.0, 900.0],
        [1409.0, 900.0],
        [1440.0, 900.0],
        [1920.0, 1080.0],
    ];

    fn bench() -> Bench {
        Bench::scope([1440.0, 900.0], &[])
    }

    #[test]
    fn the_toolbar_shows_the_scope_state() {
        let model = model(bench().scope_inst());
        assert!(model.connected && model.stops);
        assert_eq!(
            model.run,
            Chip {
                text: "RUN".into(),
                kind: ChipKind::Ok
            }
        );
        assert_eq!(
            (model.timebase.text.as_str(), model.pos.text.as_str()),
            ("200 us/div", "0 s")
        );
        assert_eq!((model.source, model.source_text.as_str()), (Some(1), "CH1"));
        assert_eq!(model.slope, Some(TriggerSlope::Rising));
        assert_eq!(model.level.text, "1.65 V");
        assert_eq!(model.sweep, Some(TriggerSweep::Auto));
        assert!(model.screen_view && model.can_fetch);
        assert!(!model.live && !model.fetching && !model.capturing && !model.drawer_open);
        assert_eq!(model.rate_hz, 4);

        let wide = model_of(&[DemoState::Wide]);
        assert_eq!(wide.run.text, "SINGLE");
        assert_eq!(wide.timebase.text, "123.5 us/div");
        assert_eq!(wide.pos.text, "-123.4 ms");
        assert_eq!(wide.level.text, "-150.3 mV");
        assert_eq!(wide.source_text, "CH4");

        let off = model_of(&[DemoState::ScopeOff]);
        assert!(!off.connected && !off.can_fetch);
        assert_eq!(
            (off.run.text.as_str(), off.timebase.text.as_str()),
            ("--", "--")
        );
    }

    fn model_of(states: &[DemoState]) -> ToolbarModel {
        model(Bench::scope([1440.0, 900.0], states).scope_inst())
    }

    #[test]
    fn a_failed_read_says_why_on_hover() {
        let mut bench = bench();
        let error = "read failed: no answer within 300 ms";
        bench
            .scope_inst_mut()
            .snapshot
            .as_mut()
            .unwrap()
            .timebase
            .scale_seconds = Field::err(error);
        bench.frame();
        assert!(!bench.painted_texts().iter().any(|text| text == error));
        let over = bench.part("scope.timebase", "value").center();
        bench.step(vec![eframe::egui::Event::PointerMoved(over)], 1.0 / 60.0);
        for _ in 0..20 {
            bench.step(vec![], 0.1);
        }
        assert!(
            bench.painted_texts().iter().any(|text| text == error),
            "{:?}",
            bench.painted_texts()
        );
    }

    #[test]
    fn failed_reads_show_dashes_and_cannot_be_stepped() {
        let mut bench = bench();
        let snapshot = bench.scope_inst_mut().snapshot.as_mut().unwrap();
        snapshot.timebase.scale_seconds = Field::err("timeout");
        snapshot.trigger.source = Field::err("timeout");
        snapshot.run_state = Field::err("timeout");
        bench.frame();

        let model = model(bench.scope_inst());
        assert_eq!(model.run.text, "--");
        assert_eq!(
            (
                model.timebase.text.as_str(),
                model.timebase.error.as_deref()
            ),
            ("--", Some("timeout"))
        );
        assert_eq!((model.source, model.source_text.as_str()), (None, "--"));

        bench.click_part("scope.timebase", "plus");
        bench.click("scope.timebase");
        bench.click_part("scope.level", "plus"); // needs a trigger channel
        bench.frame();
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TimebaseScale),
            None
        );
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TriggerLevel),
            Some(1.65)
        );
        assert!(bench.scope_inst().ui.edit.is_none());
    }

    #[test]
    fn the_toolbar_has_one_row_from_1409_px() {
        assert_eq!(one_row_width(), layout::TOOLBAR_ONE_ROW_FROM);
        let rows = |width: f32| {
            let bench = Bench::scope([width, 900.0], &[]);
            ["scope.run", "scope.view", "scope.scpi"].map(|name| bench.rect(name).center().y)
        };
        // The page starts under the 52 px tab bar; a row is 44 px high.
        assert!(
            rows(1409.0).iter().all(|y| (y - 74.0).abs() < 0.5),
            "{:?}",
            rows(1409.0)
        );
        let [run, view, scpi] = rows(1408.0);
        assert!(
            (run - 74.0).abs() < 0.5 && (view - 118.0).abs() < 0.5 && (scpi - 118.0).abs() < 0.5
        );
    }

    #[test]
    fn toolbar_controls_fit_at_every_size_with_short_and_long_values() {
        for scale in SCALES {
            for size in SIZES {
                for states in [&[][..], &[DemoState::Wide][..]] {
                    let mut bench = Bench::scope_at(size, states, scale);
                    let region = bench.rect("scope.region.toolbar");
                    assert_laid_out(&bench, region, &CONTROLS);
                    assert_eq!(
                        bench.clipped(),
                        Vec::<String>::new(),
                        "{scale} {size:?} {states:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_toolbar_control_does_its_job() {
        let mut bench = bench();
        bench.click("scope.run"); // reported as running: the click stops
        assert_eq!(bench.sent(), vec![RigolCommand::Stop]);
        bench.click("scope.single");
        assert_eq!(bench.sent(), vec![RigolCommand::Single]);
        bench.click("scope.auto");
        assert_eq!(bench.sent(), vec![RigolCommand::Autoset]);
        bench.click("scope.force");
        assert_eq!(bench.sent(), vec![RigolCommand::ForceTrigger]);
        bench.pick("scope.source", 1);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetTriggerSource(TriggerSource::Channel(2))]
        );
        bench.click_item("scope.slope", 1);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetTriggerSlope(TriggerSlope::Falling)]
        );
        bench.pick("scope.sweep", 1);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetTriggerSweep(TriggerSweep::Normal)]
        );

        // The instrument's own settings: nothing goes to the scope.
        bench.click_item("scope.view", 1);
        assert!(!bench.scope_inst().screen_view);
        bench.pick("scope.rate", 4);
        assert_eq!(bench.scope_inst().waveform_rate_hz(), 20);
        bench.click("scope.scpi");
        assert!(bench.scope_inst().ui.drawer_open);
        // No file dialog in demo mode; the click is logged instead.
        bench.click("scope.export");
        assert!(
            bench
                .app
                .logs
                .entries()
                .back()
                .unwrap()
                .message
                .contains("rigol-waveform.csv")
        );
        assert!(bench.sent().is_empty());

        // Requests that wait for an answer.
        bench.scope_inst_mut().ui.tab = InspectorTab::Device;
        bench.click("scope.capture");
        assert_eq!(bench.sent(), vec![RigolCommand::FetchScreenshot]);
        assert_eq!(bench.scope_inst().ui.tab, InspectorTab::Screen);
        bench.click("scope.refresh");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::RefreshWaveforms {
                channels: vec![1, 2]
            }]
        );
        // Both are busy now: another click does nothing.
        bench.click("scope.refresh");
        bench.click("scope.capture");
        assert!(bench.sent().is_empty());

        bench.click("scope.live");
        assert!(bench.scope_inst().waveform_live);
    }

    #[test]
    fn enter_on_an_unchanged_value_sends_nothing() {
        let mut bench = bench();
        let snapshot = bench.scope_inst_mut().snapshot.as_mut().unwrap();
        // More digits than the fields show ("1.654", "123.5 us").
        snapshot.trigger.level_volts = Field::ok(1.6543);
        snapshot.timebase.offset_seconds = Field::ok(123.456e-6);
        bench.frame();
        for (name, setting) in [
            ("scope.level", SteppedSetting::TriggerLevel),
            ("scope.pos", SteppedSetting::TimebaseOffset),
        ] {
            bench.click(name);
            bench.frame();
            assert!(bench.scope_inst().ui.edit.is_some(), "{name}");
            bench.key(eframe::egui::Key::Enter);
            bench.frame();
            assert_eq!(bench.scope_inst().ui.edit, None, "{name}");
            assert!(!bench.scope_inst().value_pending(setting), "{name}");
        }
        assert_eq!(bench.sent(), Vec::new());
    }

    #[test]
    fn steps_and_typed_values_show_at_once_as_pending() {
        let mut bench = bench();
        bench.click_part("scope.timebase", "plus");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TimebaseScale),
            Some(0.0005)
        );
        let shown = model(bench.scope_inst()).timebase;
        assert_eq!((shown.text.as_str(), shown.pending), ("500 us/div", true));

        bench.click_part("scope.level", "minus"); // a tenth of CH1's 1 V/div
        let level = bench
            .scope_inst()
            .stepped_value(SteppedSetting::TriggerLevel)
            .unwrap();
        assert!(level < 1.65 && level > 1.4, "{level}");

        bench.type_into("scope.timebase", "1m");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TimebaseScale),
            Some(1e-3)
        );
        bench.type_into("scope.pos", "250u");
        let pos = bench
            .scope_inst()
            .stepped_value(SteppedSetting::TimebaseOffset)
            .unwrap();
        assert!((pos - 250e-6).abs() < 1e-12);
        bench.type_into("scope.level", "-0.5");
        assert_eq!(
            bench
                .scope_inst()
                .stepped_value(SteppedSetting::TriggerLevel),
            Some(-0.5)
        );

        // Not a number, or a timebase that is not above zero: nothing changes, the field stays open.
        for text in ["abc", "0", "-1m", "nan"] {
            bench.type_into("scope.timebase", text);
            assert_eq!(
                bench
                    .scope_inst()
                    .stepped_value(SteppedSetting::TimebaseScale),
                Some(1e-3),
                "{text}"
            );
            assert!(
                bench
                    .scope_inst()
                    .ui
                    .edit
                    .as_ref()
                    .is_some_and(|edit| edit.invalid),
                "{text}"
            );
            bench.key(eframe::egui::Key::Escape);
            bench.frame();
        }
    }

    #[test]
    fn a_disconnected_scope_leaves_the_view_and_console_controls() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::ScopeOff]);
        for name in [
            "scope.run",
            "scope.single",
            "scope.auto",
            "scope.force",
            "scope.source",
            "scope.sweep",
            "scope.live",
            "scope.rate",
            "scope.refresh",
            "scope.capture",
            "scope.export",
            "scope.timebase",
            "scope.pos",
            "scope.level",
        ] {
            bench.click(name);
        }
        bench.click_part("scope.timebase", "plus");
        bench.click_item("scope.slope", 2);
        bench.frames(2);
        assert!(bench.sent().is_empty());
        assert!(!bench.scope_inst().waveform_live && bench.scope_inst().ui.edit.is_none());
        assert!(!bench.ctx().memory(|memory| memory.any_popup_open()));

        bench.click_item("scope.view", 1);
        bench.click("scope.scpi");
        assert!(!bench.scope_inst().screen_view && bench.scope_inst().ui.drawer_open);
    }

    #[test]
    fn in_demo_mode_no_toolbar_control_leaves_the_page_busy() {
        let mut bench = bench();
        bench
            .scope_inst_mut()
            .set_handle(RigolRuntimeHandle::idle()); // as under BCP_DEMO
        for name in ["scope.refresh", "scope.capture", "scope.live"] {
            bench.click(name);
        }
        bench.frames(3);
        assert_eq!(bench.scope_inst().waveform_status, WaveformStatus::Ready);
        assert_eq!(bench.scope_inst().screenshot_status, ScreenshotStatus::Idle);
        assert!(bench.scope_inst().waveform_live);
    }

    #[test]
    fn run_toggle_stops_only_an_acquiring_scope() {
        assert!(run_toggle_stops(Some(&RunState::Run)));
        assert!(run_toggle_stops(Some(&RunState::Auto)));
        assert!(run_toggle_stops(Some(&RunState::Single)));
        assert!(!run_toggle_stops(Some(&RunState::Stop)));
        assert!(!run_toggle_stops(Some(&RunState::Unknown("X".to_string()))));
        assert!(!run_toggle_stops(None));
    }
}
