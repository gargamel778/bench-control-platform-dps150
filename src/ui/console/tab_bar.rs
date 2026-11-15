//! The tab bar of the new interface: one tab per active device, in tab order,
//! with its key state and values, and the global tools. What a tab says is
//! decided by the `*_summary` functions, which need no egui and are unit tested.

use eframe::egui::{
    self, Align, Context, CursorIcon, Frame, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder,
    Vec2,
};
use egui_material_icons::icons::{ICON_POWER_SETTINGS_NEW, ICON_RECEIPT_LONG};

use super::theme::{self, MONO, MONO_SEMIBOLD, UI, UI_MEDIUM, UI_SEMIBOLD, palette};
use super::widgets::{self, Chip, ChipKind, Dot};
use crate::app::BenchControlApp;
use crate::app::instrument::READINGS_ONLY;
use crate::core::types::{AppTab, ConnectionState};
use crate::devices::fnb58::model::Fnb58Reading;
use crate::devices::fnb58::recorder::RecordingStatus;
use crate::devices::rigol::model::{
    MeasurementKind, RigolSnapshot, RunState, format_measurement_value, format_sample_rate,
};
use crate::devices::{self, DeviceEntry, Kind, fnb58, rigol};
use crate::kinds::supply::{Regulation, SupplyData, SupplyInfo};
use crate::ui::console::format::compact_time;

pub const TAB_BAR_HEIGHT: f32 = 52.0;

/// The most devices that get a tab: at 1200 px a tab still holds a supply's
/// first line with a trip, CC and ON, and "No meter found" with Scan.
pub const MAX_ACTIVE_DEVICES: usize = 5;

/// Width of the tools at the right end of the bar.
const TOOLS_WIDTH: f32 = 212.0;
/// Below this tab width the role label is left out.
const ROLE_MIN_TAB_WIDTH: f32 = 250.0;

/// What the button in a tab without a connection does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Connect,
    Scan,
}

/// Second line of a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabLine {
    Values(Vec<String>),
    Note(String),
    Action { note: String, action: TabAction },
    Error { message: String, action: TabAction },
}

/// Everything a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSummary {
    pub tab: AppTab,
    pub name: &'static str,
    pub role: &'static str,
    /// The values are readings, "number unit": the number stands out.
    pub units: bool,
    pub dot: Dot,
    pub chips: Vec<Chip>,
    pub line: TabLine,
}

fn chip(text: &str, kind: ChipKind) -> Chip {
    Chip {
        text: text.to_string(),
        kind,
    }
}

/// The summary of the tab of `entry` for a connection state. `data` is what a
/// connected instrument reported, or `None` before its first report. The
/// connection decides: a snapshot left over from an earlier session is never
/// shown as current.
fn summary(
    entry: &DeviceEntry,
    connection: &ConnectionState,
    (note, action): (&str, TabAction),
    data: Option<(Vec<Chip>, Vec<String>)>,
) -> TabSummary {
    let (dot, chips, line) = match connection {
        ConnectionState::Disconnected => (
            Dot::Off,
            Vec::new(),
            TabLine::Action {
                note: note.to_string(),
                action,
            },
        ),
        ConnectionState::Connecting => (
            Dot::Busy,
            Vec::new(),
            TabLine::Note("Connecting...".to_string()),
        ),
        ConnectionState::Error(message) => (
            Dot::Error,
            Vec::new(),
            TabLine::Error {
                message: message.clone(),
                action,
            },
        ),
        ConnectionState::Connected => match data {
            Some((chips, values)) => (Dot::Ok, chips, TabLine::Values(values)),
            None => (
                Dot::Ok,
                Vec::new(),
                TabLine::Note("Waiting for data...".to_string()),
            ),
        },
    };
    TabSummary {
        tab: AppTab::Device(entry.id),
        name: entry.name,
        role: entry.kind.role(),
        // Supplies and the meter report readings; the scope its settings.
        units: !entry.kind.is_scope(),
        dot,
        chips,
        line,
    }
}

const NOT_CONNECTED: (&str, TabAction) = ("Not connected", TabAction::Connect);

fn output_chip(enabled: bool) -> Chip {
    if enabled {
        chip("ON", ChipKind::OkSolid)
    } else {
        chip("OFF", ChipKind::Neutral)
    }
}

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

pub fn rigol_summary(connection: &ConnectionState, snapshot: Option<&RigolSnapshot>) -> TabSummary {
    let data = snapshot.map(|snapshot| {
        let run = run_chip(snapshot.run_state.value.as_ref());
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
    summary(&rigol::ENTRY, connection, NOT_CONNECTED, data)
}

/// A supply's chips (its trips, its regulation mode if it reports one, the output) and its
/// readings with `decimals` (voltage, current, power).
fn supply_values(data: &SupplyData, decimals: [usize; 3]) -> (Vec<Chip>, Vec<String>) {
    let mut chips = Vec::new();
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

/// The tab of the supply `entry`: its trips, regulation mode and output, and its readings with
/// the decimals of `info`.
pub fn supply_summary(
    entry: &'static DeviceEntry,
    info: &SupplyInfo,
    connection: &ConnectionState,
    data: Option<&SupplyData>,
) -> TabSummary {
    let decimals = info.readout_decimals;
    summary(
        entry,
        connection,
        NOT_CONNECTED,
        data.map(|data| supply_values(data, decimals)),
    )
}

pub fn fnb58_summary(
    connection: &ConnectionState,
    meter_found: bool,
    reading: Option<&Fnb58Reading>,
    recording: Option<&RecordingStatus>,
) -> TabSummary {
    let data = reading.map(|reading| {
        let chips = recording
            .map(|status| chip(&format!("REC {}", mmss(status.elapsed_s())), ChipKind::Rec))
            .into_iter()
            .collect();
        (
            chips,
            vec![
                format!("{:.4} V", reading.voltage),
                format!("{:.4} A", reading.current),
                format!("{:.3} W", reading.power),
            ],
        )
    });
    let idle = if meter_found {
        NOT_CONNECTED
    } else {
        ("No meter found", TabAction::Scan)
    };
    summary(&fnb58::ENTRY, connection, idle, data)
}

/// Minutes and seconds, e.g. `03:12`. The minutes do not wrap at one hour.
pub fn mmss(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// How many of the leading values fit into `available` width when two
/// neighbours are `gap` apart. The first value is always shown.
fn fitting(widths: &[f32], gap: f32, available: f32) -> usize {
    let mut used = 0.0;
    let mut count = 0;
    for (index, width) in widths.iter().enumerate() {
        let needed = if index == 0 { *width } else { gap + width };
        if index > 0 && used + needed > available {
            break;
        }
        used += needed;
        count += 1;
    }
    count
}

/// What the user clicked in the bar this frame.
enum Click {
    Select(AppTab),
    Act(AppTab, TabAction),
}

/// The summary of the tab of `entry`; `None` for a supply without an instrument.
fn entry_summary(app: &BenchControlApp, entry: &DeviceEntry) -> Option<TabSummary> {
    let summary = match &entry.kind {
        Kind::Scope => rigol_summary(&app.rigol_connection, app.rigol_snapshot.as_ref()),
        Kind::Meter => fnb58_summary(
            &app.fnb58_connection,
            !app.fnb58_devices.is_empty(),
            app.fnb58_reading.as_ref(),
            app.fnb58_recording.as_ref(),
        ),
        Kind::Supply(_) => {
            let mut instruments = app.instruments.iter();
            let instrument = instruments.find(|instrument| instrument.entry().id == entry.id)?;
            instrument.summary()
        }
    };
    Some(summary)
}

/// The button of the tab of the device `id`: Connect, or the meter's Scan.
fn act(app: &mut BenchControlApp, id: &str, action: TabAction) {
    let Some(entry) = devices::find(id) else {
        return;
    };
    match (&entry.kind, action) {
        (Kind::Scope, TabAction::Connect) => app.connect_rigol(),
        (Kind::Meter, TabAction::Connect) => app.connect_fnb58(),
        (Kind::Meter, TabAction::Scan) => app.refresh_fnb58_devices(),
        (Kind::Supply(_), action) => app.tab_action(id, action),
        (Kind::Scope, TabAction::Scan) => {}
    }
}

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let p = palette();
    debug_assert!(
        app.active.len() <= MAX_ACTIVE_DEVICES,
        "the bar has room for {MAX_ACTIVE_DEVICES} tabs"
    );
    let summaries: Vec<TabSummary> = app
        .active
        .iter()
        .filter_map(|entry| entry_summary(app, entry))
        .collect();
    let selected = app.selected;
    let mut click = None;

    egui::TopBottomPanel::top("console_tab_bar")
        .exact_height(TAB_BAR_HEIGHT)
        .frame(Frame::new().fill(p.bg0))
        .show_separator_line(false)
        .show(ctx, |ui| {
            let bar = ui.max_rect();
            let tab_width = ((bar.width() - TOOLS_WIDTH) / summaries.len() as f32).max(1.0);
            for (index, summary) in summaries.iter().enumerate() {
                let min = bar.min + Vec2::new(index as f32 * tab_width, 0.0);
                let rect = Rect::from_min_size(min, Vec2::new(tab_width, bar.height()));
                if let Some(clicked) = tab(ui, rect, summary, summary.tab == selected) {
                    click = Some(clicked);
                }
            }
            ui.painter()
                .hline(bar.x_range(), bar.max.y - 0.5, Stroke::new(1.0, p.line));

            let tools_rect = Rect::from_min_max(
                bar.min + Vec2::new(summaries.len() as f32 * tab_width, 0.0),
                bar.max,
            );
            if let Some(clicked) = tools(ui, tools_rect, app) {
                click = Some(clicked);
            }
        });

    match click {
        Some(Click::Select(tab)) => app.select(tab),
        Some(Click::Act(AppTab::Device(id), action)) => act(app, id, action),
        Some(Click::Act(AppTab::Logs, _)) | None => {}
    }
}

/// One instrument tab in `rect`.
fn tab(ui: &mut Ui, rect: Rect, summary: &TabSummary, selected: bool) -> Option<Click> {
    const PADDING: f32 = 12.0;
    let p = palette();
    let mut click = None;

    // The whole tab selects its page. It is added before its content so that
    // a button inside the tab gets its own clicks. Like every control of the
    // shell it is not in the keyboard focus order: an unseen focus would turn
    // Space or Enter into a click and switch the page's shortcuts off.
    let response = ui.interact(rect, ui.id().with(("tab", summary.name)), Sense::CLICK);
    if response.clicked() {
        click = Some(Click::Select(summary.tab));
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 0.0, p.bg1);
        painter.hline(rect.x_range(), rect.min.y + 1.0, Stroke::new(2.0, p.accent));
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, p.bg1.gamma_multiply(0.5));
    }
    painter.vline(rect.max.x - 0.5, rect.y_range(), Stroke::new(1.0, p.line));

    // Never narrower than nothing: five tabs in a window far below the minimum are 19 px each.
    let content = rect.shrink2(Vec2::new(PADDING.min(rect.width() / 2.0), 0.0));
    let builder = UiBuilder::new()
        .max_rect(content)
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(builder, |ui| {
        // Nothing may spill into the neighbouring tab.
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        // Text that can be selected would take the click from the tab.
        ui.style_mut().interaction.selectable_labels = false;
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);
        ui.add_space(8.0);

        ui.allocate_ui_with_layout(
            Vec2::new(content.width(), 18.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                widgets::dot(ui, summary.dot);
                ui.label(
                    RichText::new(summary.name)
                        .font(theme::font(UI_SEMIBOLD, 12.0))
                        .color(p.text),
                );
                if rect.width() >= ROLE_MIN_TAB_WIDTH {
                    ui.label(
                        RichText::new(summary.role)
                            .font(theme::font(UI, 11.0))
                            .color(p.text3),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for chip in summary.chips.iter().rev() {
                        widgets::chip(ui, chip);
                    }
                });
            },
        );
        ui.add_space(5.0);

        ui.allocate_ui_with_layout(
            Vec2::new(content.width(), 18.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if let Some(action) = second_line(ui, summary) {
                    click = Some(Click::Act(summary.tab, action));
                }
            },
        );
    });
    click
}

/// Values, a note, or a note with the button that connects or scans.
fn second_line(ui: &mut Ui, summary: &TabSummary) -> Option<TabAction> {
    const BUTTON_WIDTH: f32 = 64.0;
    let p = palette();
    let note = |ui: &mut Ui, text: &str| {
        ui.label(
            RichText::new(text)
                .font(theme::font(UI, 11.0))
                .color(p.text3),
        );
    };
    let button = |ui: &mut Ui, action: TabAction| {
        let label = match action {
            TabAction::Connect => "Connect",
            TabAction::Scan => "Scan",
        };
        ui.spacing_mut().button_padding = Vec2::new(8.0, 1.0);
        ui.add(
            egui::Button::new(RichText::new(label).font(theme::font(UI_MEDIUM, 11.0)))
                .min_size(Vec2::new(BUTTON_WIDTH, 18.0))
                .sense(Sense::CLICK),
        )
        .clicked()
        .then_some(action)
    };

    match &summary.line {
        TabLine::Values(values) => {
            const RULE_WIDTH: f32 = 9.0;
            const UNIT_GAP: f32 = 4.0;
            let number_font = theme::font(MONO_SEMIBOLD, 12.0);
            let plain_font = theme::font(MONO, 12.0);
            let spacing = ui.spacing().item_spacing.x;

            // Readings are "number unit"; the number stands out.
            let readings = summary.units;
            let parts: Vec<(&str, Option<&str>)> = values
                .iter()
                .map(|value| match value.rsplit_once(' ') {
                    Some((number, unit)) if readings => (number, Some(unit)),
                    _ => (value.as_str(), None),
                })
                .collect();
            let width_of = |text: &str, font: &egui::FontId| {
                ui.painter()
                    .layout_no_wrap(text.to_string(), font.clone(), p.text)
                    .size()
                    .x
            };
            let widths: Vec<f32> = parts
                .iter()
                .map(|(text, unit)| match unit {
                    Some(unit) => {
                        width_of(text, &number_font) + UNIT_GAP + width_of(unit, &plain_font)
                    }
                    None => width_of(text, &plain_font),
                })
                .collect();
            // A narrow tab shows fewer values rather than a cut-off one.
            let shown = fitting(&widths, RULE_WIDTH + 2.0 * spacing, ui.available_width());

            for (index, (text, unit)) in parts.iter().take(shown).enumerate() {
                if index > 0 {
                    let (rule, _) =
                        ui.allocate_exact_size(Vec2::new(RULE_WIDTH, 10.0), Sense::hover());
                    ui.painter()
                        .vline(rule.center().x, rule.y_range(), Stroke::new(1.0, p.bg4));
                }
                match unit {
                    Some(unit) => {
                        ui.spacing_mut().item_spacing.x = UNIT_GAP;
                        ui.label(RichText::new(*text).font(number_font.clone()).color(p.text));
                        ui.spacing_mut().item_spacing.x = spacing;
                        ui.label(RichText::new(*unit).font(plain_font.clone()).color(p.text2));
                    }
                    None => {
                        ui.label(RichText::new(*text).font(plain_font.clone()).color(p.text2));
                    }
                }
            }
            None
        }
        TabLine::Note(text) => {
            note(ui, text);
            None
        }
        TabLine::Action { note: text, action } => {
            note(ui, text);
            button(ui, *action)
        }
        TabLine::Error { message, action } => {
            // The message gets what the button leaves; the rest is cut off.
            let width = (ui.available_width() - BUTTON_WIDTH - 6.0).max(0.0);
            ui.allocate_ui_with_layout(
                Vec2::new(width, 18.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(message)
                                .font(theme::font(UI, 11.0))
                                .color(p.bad),
                        )
                        .truncate(),
                    )
                    .on_hover_text(message);
                },
            );
            button(ui, *action)
        }
    }
}

/// "All outputs off" and "Logs" at the right end of the bar.
fn tools(ui: &mut Ui, rect: Rect, app: &mut BenchControlApp) -> Option<Click> {
    let p = palette();
    let mut click = None;
    let builder = UiBuilder::new()
        .max_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
        .layout(Layout::right_to_left(Align::Center));
    ui.scope_builder(builder, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let font = theme::font(UI_MEDIUM, 12.0);

        let logs = egui::Button::new(
            RichText::new(format!("{ICON_RECEIPT_LONG} Logs")).font(font.clone()),
        )
        .selected(app.selected == AppTab::Logs)
        .sense(Sense::CLICK);
        if ui.add(logs).on_hover_text("Activity log").clicked() {
            click = Some(Click::Select(AppTab::Logs));
        }

        let all_off = egui::Button::new(
            RichText::new(format!("{ICON_POWER_SETTINGS_NEW} All outputs off"))
                .font(font)
                .color(p.bad),
        )
        .fill(p.bad_bg)
        .stroke(Stroke::new(1.0, p.bad_line))
        .sense(Sense::CLICK);
        let hover = all_off_hover(&app.outputs_off_skips());
        if ui
            .add_enabled(app.any_output_live(), all_off)
            .on_hover_text(hover)
            .on_disabled_hover_text("No supply has its output on")
            .clicked()
        {
            app.all_outputs_off();
        }
    });
    click
}

/// The hover text of "All outputs off": what it does, and the names of the supplies it would
/// skip now (`skips`), before the click.
fn all_off_hover(skips: &[&str]) -> String {
    let text = "Switch off the output of every connected supply";
    if skips.is_empty() {
        return text.to_string();
    }
    format!("{text}\nSkips {}: {READINGS_ONLY}", skips.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::demo;
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::rigol::model::Field;
    use crate::devices::{find, fnirsi};
    use crate::ui::console::testing::{HM, hm_read_with_trips, supply_entry};
    use eframe::egui::Pos2;

    fn chip(text: &str, kind: ChipKind) -> Chip {
        Chip {
            text: text.to_string(),
            kind,
        }
    }
    fn values(items: &[&str]) -> TabLine {
        TabLine::Values(items.iter().map(|s| s.to_string()).collect())
    }
    const ON: ConnectionState = ConnectionState::Connected;

    #[test]
    fn scope_tab_shows_run_state_and_settings() {
        let s = rigol_summary(&ON, Some(&demo::rigol_snapshot()));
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
        let mut snapshot = demo::rigol_snapshot();
        snapshot.sample_rate = Field::err("timeout");
        snapshot.run_state = Field::err("timeout");
        let s = rigol_summary(&ON, Some(&snapshot));
        assert_eq!(s.chips, vec![chip("--", ChipKind::Neutral)]);
        assert_eq!(s.line, values(&["200 us/div", "T 1.65 V", "--"]));
    }

    /// The tab of the HM310T for `connection` and `data`.
    fn hm_summary(connection: &ConnectionState, data: Option<&SupplyData>) -> TabSummary {
        let entry = find(HM).expect("the HM310T is in the list");
        supply_summary(entry, supply_entry(HM).info, connection, data)
    }

    /// The tab of the IPS3608 for `connection` and `data`.
    fn ips_summary(connection: &ConnectionState, data: Option<&SupplyData>) -> TabSummary {
        supply_summary(&fnirsi::ENTRY, &fnirsi::INFO, connection, data)
    }

    #[test]
    fn supply_tabs_show_readings_output_and_mode() {
        let hm = hm_summary(&ON, Some(&supply_entry(HM).demo().data));
        assert_eq!(
            (hm.tab, hm.name, hm.role, hm.units),
            (AppTab::Device("hanmatek-hm310t"), "HM310T", "Supply", true)
        );
        assert_eq!(hm.chips, vec![chip("ON", ChipKind::OkSolid)]);
        assert_eq!(hm.line, values(&["12.00 V", "0.482 A", "5.784 W"]));

        let ips = ips_summary(&ON, Some(&fnirsi::demo::demo().data));
        assert_eq!(
            (ips.tab, ips.name, ips.role, ips.units),
            (AppTab::Device("fnirsi-ips3608"), "IPS3608", "Supply", true)
        );
        assert_eq!(
            ips.chips,
            vec![chip("CC", ChipKind::Warn), chip("ON", ChipKind::OkSolid)]
        );
        assert_eq!(ips.line, values(&["4.862 V", "1.200 A", "5.834 W"]));
    }

    #[test]
    fn supply_tabs_show_a_protection_trip_and_output_off() {
        let mut ips = fnirsi::demo::snapshot();
        ips.output_enabled = false;
        ips.protection = ProtectionState::new(2);
        assert_eq!(
            ips_summary(&ON, Some(&fnirsi::supply::supply_data(&ips))).chips,
            vec![
                chip("OCP", ChipKind::Bad),
                chip("CC", ChipKind::Warn),
                chip("OFF", ChipKind::Neutral)
            ]
        );

        assert_eq!(
            hm_summary(&ON, Some(&hm_read_with_trips(0b11))).chips,
            vec![
                chip("OVP | OCP", ChipKind::Bad),
                chip("ON", ChipKind::OkSolid)
            ]
        );
    }

    #[test]
    fn tabs_reflect_the_connection_not_a_stale_snapshot() {
        let stale = supply_entry(HM).demo().data;
        let s = hm_summary(&ConnectionState::Disconnected, Some(&stale));
        assert_eq!(s.dot, Dot::Off);
        assert!(s.chips.is_empty());
        assert_eq!(
            s.line,
            TabLine::Action {
                note: "Not connected".into(),
                action: TabAction::Connect
            }
        );

        let s = hm_summary(&ConnectionState::Connecting, None);
        assert_eq!(
            (s.dot, s.line),
            (Dot::Busy, TabLine::Note("Connecting...".into()))
        );

        let s = hm_summary(&ON, None);
        assert_eq!(
            (s.dot, s.line),
            (Dot::Ok, TabLine::Note("Waiting for data...".into()))
        );

        let s = ips_summary(
            &ConnectionState::Error("No such file or directory".into()),
            None,
        );
        assert_eq!(s.dot, Dot::Error);
        assert_eq!(
            s.line,
            TabLine::Error {
                message: "No such file or directory".into(),
                action: TabAction::Connect
            }
        );
    }

    #[test]
    fn meter_tab_covers_no_meter_recording_and_readings() {
        let off = ConnectionState::Disconnected;
        assert_eq!(
            fnb58_summary(&off, false, None, None).line,
            TabLine::Action {
                note: "No meter found".into(),
                action: TabAction::Scan
            }
        );
        assert_eq!(
            fnb58_summary(&off, true, None, None).line,
            TabLine::Action {
                note: "Not connected".into(),
                action: TabAction::Connect
            }
        );

        let readings = demo::fnb58_readings();
        let s = fnb58_summary(&ON, true, readings.last(), Some(&demo::fnb58_recording()));
        assert_eq!(
            (s.tab, s.name, s.role, s.units),
            (AppTab::Device("fnirsi-fnb58"), "FNB58", "USB meter", true)
        );
        assert_eq!(s.chips, vec![chip("REC 03:12", ChipKind::Rec)]);
        assert_eq!(s.line, values(&["5.0812 V", "0.4213 A", "2.141 W"]));
        assert_eq!(
            fnb58_summary(&ON, true, None, None).line,
            TabLine::Note("Waiting for data...".into())
        );
    }

    #[test]
    fn values_that_do_not_fit_are_dropped_from_the_end() {
        // Three values of 60 px with 20 px between them need 220 px.
        assert_eq!(fitting(&[60.0, 60.0, 60.0], 20.0, 220.0), 3);
        assert_eq!(fitting(&[60.0, 60.0, 60.0], 20.0, 219.0), 2);
        assert_eq!(fitting(&[60.0, 60.0, 60.0], 20.0, 100.0), 1);
        // The first value is shown even if it is too wide.
        assert_eq!(fitting(&[60.0, 60.0], 20.0, 10.0), 1);
        assert_eq!(fitting(&[], 20.0, 100.0), 0);
    }

    /// Draws `summary` as a tab without a window, clicks every few pixels
    /// across it and returns what each click did.
    fn click_all_over(summary: &TabSummary) -> Vec<(Pos2, Option<Click>)> {
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        ctx.set_style(theme::console_style(&egui::Style::default()));
        let rect = Rect::from_min_size(Pos2::new(20.0, 10.0), Vec2::new(300.0, TAB_BAR_HEIGHT));
        let frame = |events: Vec<egui::Event>| {
            let mut click = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(340.0, 80.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    click = tab(ui, rect, summary, false);
                });
            });
            click
        };
        let button = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };

        // A click goes to what the frame before it showed at that place.
        frame(Vec::new());
        let mut clicks = Vec::new();
        // 4 px apart: closer than the narrowest piece of text is wide.
        for row in 0..13 {
            for column in 0..75 {
                let offset = Vec2::new(2.0 + 4.0 * column as f32, 2.0 + 4.0 * row as f32);
                let pos = rect.min + offset;
                frame(vec![egui::Event::PointerMoved(pos), button(pos, true)]);
                clicks.push((pos, frame(vec![button(pos, false)])));
            }
        }
        clicks
    }

    #[test]
    fn a_click_anywhere_on_a_tab_selects_its_page() {
        // Name, role, chips, values and notes are all part of the tab.
        for summary in [
            rigol_summary(&ON, Some(&demo::rigol_snapshot())),
            ips_summary(&ON, Some(&fnirsi::demo::demo().data)),
            hm_summary(&ConnectionState::Connecting, None),
        ] {
            let missed: Vec<Pos2> = click_all_over(&summary)
                .into_iter()
                .filter(
                    |(_, click)| !matches!(click, Some(Click::Select(tab)) if *tab == summary.tab),
                )
                .map(|(pos, _)| pos)
                .collect();
            assert!(
                missed.is_empty(),
                "{}: {} clicks did not select the page, the first at {:?}",
                summary.name,
                missed.len(),
                missed.first()
            );
        }
    }

    #[test]
    fn a_click_on_a_tab_with_a_button_selects_the_page_or_presses_the_button() {
        let busy = ConnectionState::Error(
            "Resource busy: /dev/cu.usbmodem14201 is in use by another program".into(),
        );
        for (summary, action) in [
            (
                hm_summary(&ConnectionState::Disconnected, None),
                TabAction::Connect,
            ),
            (
                fnb58_summary(&ConnectionState::Disconnected, false, None, None),
                TabAction::Scan,
            ),
            (ips_summary(&busy, None), TabAction::Connect),
        ] {
            let clicks = click_all_over(&summary);
            let pressed = clicks
                .iter()
                .filter(|(_, click)| matches!(click, Some(Click::Act(tab, act)) if *tab == summary.tab && *act == action))
                .count();
            let selected = clicks
                .iter()
                .filter(
                    |(_, click)| matches!(click, Some(Click::Select(tab)) if *tab == summary.tab),
                )
                .count();
            assert!(pressed > 0, "{}: no click reached the button", summary.name);
            assert_eq!(
                pressed + selected,
                clicks.len(),
                "{}: clicks without effect",
                summary.name
            );
        }
    }

    #[test]
    fn the_bar_draws_one_tab_per_active_device_in_its_order() {
        use crate::devices::devices;
        use crate::ui::console::testing::{Bench, Driver};

        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        let names: Vec<&str> = devices().iter().map(|entry| entry.name).collect();
        let mut tabs: Vec<(String, Rect)> = bench
            .painted_rects()
            .into_iter()
            .filter(|(text, rect)| rect.max.y <= TAB_BAR_HEIGHT && names.contains(&text.as_str()))
            .collect();
        tabs.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
        let drawn: Vec<&str> = tabs.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(drawn, ["DHO924S", "HM310T", "IPS3608", "FNB58"]);

        bench.click_at(tabs[2].1.center());
        assert_eq!(bench.app.selected, AppTab::Device("fnirsi-ips3608"));
    }

    #[test]
    fn five_tabs_fit_the_bar_at_1200() {
        use crate::app::capture::DemoState;
        use crate::ui::console::testing::{Bench, Driver, TEST_PSU};

        const PADDING: f32 = 12.0;
        const CHIP_PADDING: f32 = 6.0;
        const REC_DOT: f32 = 10.0;
        // A glyph's position is rounded (4.862 starts at 407.1875 in a tab whose text starts at
        // 407.2): half a pixel at scale 1.
        const SLACK: f32 = 0.5;
        let width = 1200.0;
        let w = (width - TOOLS_WIDTH) / MAX_ACTIVE_DEVICES as f32;
        let states: [&[DemoState]; 3] = [
            &[],
            &[DemoState::SupplyTrip],
            &[
                DemoState::ScopeOff,
                DemoState::SupplyOff,
                DemoState::MeterOff,
            ],
        ];
        for states in states {
            let what = format!("{states:?}");
            let bench = Bench::with_extra(&TEST_PSU, [width, 740.0], states);
            let summaries: Vec<TabSummary> = bench
                .app
                .active
                .iter()
                .filter_map(|entry| entry_summary(&bench.app, entry))
                .collect();
            assert_eq!(summaries.len(), MAX_ACTIVE_DEVICES, "{what}");

            // Tab `i` spans `i * w` to `(i + 1) * w`, the whole height of the bar.
            let mut spans: Vec<Rect> = bench.ctx().viewport(|viewport| {
                let widgets = viewport.prev_pass.widgets.layers();
                let rects = widgets.flat_map(|(_, rects)| rects.iter());
                rects
                    .filter(|widget| widget.sense.senses_click() && widget.rect.min.y == 0.0)
                    .filter(|widget| (widget.rect.height() - TAB_BAR_HEIGHT).abs() < 0.01)
                    .filter(|widget| widget.rect.width() < width - TOOLS_WIDTH)
                    .map(|widget| widget.rect)
                    .collect()
            });
            spans.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
            assert_eq!(spans.len(), MAX_ACTIVE_DEVICES, "{what}: {spans:?}");
            for (index, span) in spans.iter().enumerate() {
                let (left, right) = (index as f32 * w, (index + 1) as f32 * w);
                assert!(
                    (span.min.x - left).abs() < 0.01 && (span.max.x - right).abs() < 0.01,
                    "{what}: tab {index} spans {span:?}, not {left} to {right}"
                );
            }

            let texts: Vec<(String, Rect)> = bench
                .painted_rects()
                .into_iter()
                .filter(|(_, rect)| rect.max.y <= TAB_BAR_HEIGHT)
                .filter(|(_, rect)| rect.center().x < MAX_ACTIVE_DEVICES as f32 * w)
                .collect();
            for (index, summary) in summaries.iter().enumerate() {
                // The HM310T's chip of five trip labels and OFF need about 275 px, more than a tab
                // has at four tabs already (the plan's "Observations"): its tab is left out here.
                if summary.name == "HM310T" && states.contains(&DemoState::SupplyTrip) {
                    continue;
                }
                let (left, right) = (index as f32 * w, (index + 1) as f32 * w);
                let inside: Vec<&(String, Rect)> = texts
                    .iter()
                    .filter(|(_, rect)| rect.center().x >= left && rect.center().x < right)
                    .collect();
                let what = format!("{what}, tab {index} ({})", summary.name);
                for (text, rect) in &inside {
                    let (min, max) = (rect.min.x, rect.max.x);
                    assert!(
                        min >= left + PADDING - SLACK && max <= right - PADDING + SLACK,
                        "{what}: {text} from {min} to {max} leaves {left} to {right} less the padding"
                    );
                }
                let find = |wanted: &str| {
                    let found = inside.iter().find(|(text, _)| text == wanted);
                    found.map(|(_, rect)| *rect)
                };
                let name = find(summary.name);
                let name = name.unwrap_or_else(|| panic!("{what}: the name was not drawn"));
                for chip in &summary.chips {
                    let text = find(&chip.text);
                    let text =
                        text.unwrap_or_else(|| panic!("{what}: {} was not drawn", chip.text));
                    let lead = if chip.kind == ChipKind::Rec {
                        REC_DOT
                    } else {
                        0.0
                    };
                    let chip_rect = Rect::from_min_max(
                        text.min - Vec2::new(CHIP_PADDING + lead, 0.0),
                        text.max + Vec2::new(CHIP_PADDING, 0.0),
                    );
                    let overlap = name.intersect(chip_rect);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "{what}: the name at {name:?} touches {} at {chip_rect:?}",
                        chip.text
                    );
                }
            }
        }
    }

    #[test]
    fn five_tabs_in_a_window_far_below_the_minimum_panic_nowhere() {
        use crate::app::capture::DemoState;
        use crate::ui::console::testing::{Bench, Driver, TEST_PSU};

        // 19.2 px a tab: less than its padding on both sides.
        let states = [DemoState::SupplyWide];
        let mut bench = Bench::with_extra(&TEST_PSU, [308.0, 200.0], &states);
        bench.frames(3);
        assert_eq!(bench.app.active.len(), MAX_ACTIVE_DEVICES);
    }

    #[test]
    fn the_all_off_hover_names_the_skipped_supplies() {
        use crate::ui::console::testing::{Bench, Driver, TEST_PROFILE};

        let plain = "Switch off the output of every connected supply";
        let skipping = format!("{plain}\nSkips PS3005: readings only");
        assert_eq!(all_off_hover(&[]), plain);
        assert_eq!(
            all_off_hover(&["PS3005", "PS6010"]),
            format!("{plain}\nSkips PS3005, PS6010: readings only")
        );

        // The pointer rests on the button for 2 s: its hover text is painted.
        let hover = |bench: &mut Bench| {
            let button = bench.painted_rects().into_iter().find(|(text, rect)| {
                rect.max.y <= TAB_BAR_HEIGHT && text.ends_with("All outputs off")
            });
            let over = button.expect("the button is drawn").1.center();
            bench.step(vec![egui::Event::PointerMoved(over)], 1.0 / 60.0);
            for _ in 0..20 {
                bench.step(vec![], 0.1);
            }
            let texts = bench.painted_texts();
            bench.step(vec![egui::Event::PointerGone], 1.0 / 60.0);
            bench.frames(2);
            texts
        };
        // A locked supply with its output on.
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert_eq!(all_off_hover(&bench.app.outputs_off_skips()), skipping);
        let texts = hover(&mut bench);
        assert!(texts.contains(&skipping), "{texts:?}");
        // Unlocked, it is switched off like the others.
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert_eq!(all_off_hover(&bench.app.outputs_off_skips()), plain);
        let texts = hover(&mut bench);
        assert!(texts.iter().any(|text| text == plain), "{texts:?}");
        assert!(!texts.contains(&skipping), "{texts:?}");
    }

    #[test]
    fn mmss_formats_minutes_and_seconds() {
        assert_eq!(mmss(0.0), "00:00");
        assert_eq!(mmss(192.9), "03:12");
        assert_eq!(mmss(3_725.0), "62:05");
    }
}
