//! The tab bar of the new interface: one tab per active device, in tab order,
//! with its key state and values, and the global tools. What a tab says is
//! decided by the summary functions next to the pages (`scope::summary`,
//! `supply::summary`, `meter::summary`), which need no egui and are unit
//! tested.

use eframe::egui::{
    self, Align, Color32, Context, CursorIcon, Frame, Layout, Rect, RichText, Sense, Stroke, Ui,
    UiBuilder, Vec2,
};
use egui_material_icons::icons::{ICON_POWER_SETTINGS_NEW, ICON_RECEIPT_LONG};

use super::theme::{self, MONO, MONO_SEMIBOLD, UI, UI_MEDIUM, UI_SEMIBOLD, palette};
use super::widgets::{self, Chip, ChipKind, Dot};
use crate::app::BenchControlApp;
use crate::app::instrument::READINGS_ONLY;
use crate::core::types::{AppTab, ConnectionState};
use crate::devices::DeviceEntry;

pub const TAB_BAR_HEIGHT: f32 = 52.0;

/// The most devices that get a tab: at 1200 px a tab still holds a supply's
/// first line with a trip, CC and ON, and "No meter found" with Connect.
pub const MAX_ACTIVE_DEVICES: usize = 5;

/// Width of the tools at the right end of the bar.
const TOOLS_WIDTH: f32 = 212.0;
/// Below this tab width the role label is left out.
const ROLE_MIN_TAB_WIDTH: f32 = 250.0;

/// What the button in a tab without a connection does: the same as the page's Connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Connect,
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
    /// The chips for a tab too narrow for `chips` beside the name, such as one short chip for a
    /// trip in place of its bits; `None` if `chips` have no shorter form.
    pub short_chips: Option<Vec<Chip>>,
    pub line: TabLine,
}

pub(crate) fn chip(text: &str, kind: ChipKind) -> Chip {
    Chip {
        text: text.to_string(),
        kind,
    }
}

/// The summary of the tab of `entry` for a connection state. `data` is what a
/// connected instrument reported, or `None` before its first report. The
/// connection decides: a snapshot left over from an earlier session is never
/// shown as current.
pub(crate) fn summary(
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
        short_chips: None,
        line,
    }
}

pub(crate) const NOT_CONNECTED: (&str, TabAction) = ("Not connected", TabAction::Connect);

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

/// The summary of the tab of `entry`, from its instrument; `None` for a device without one.
fn entry_summary(app: &BenchControlApp, entry: &'static DeviceEntry) -> Option<TabSummary> {
    let mut instruments = app.instruments.iter();
    let instrument = instruments.find(|instrument| instrument.entry().id == entry.id)?;
    Some(instrument.summary())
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
        .filter_map(|&entry| entry_summary(app, entry))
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
        Some(Click::Act(AppTab::Device(id), action)) => app.tab_action(id, action),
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
                let name = RichText::new(summary.name)
                    .font(theme::font(UI_SEMIBOLD, 12.0))
                    .color(p.text);
                let role = RichText::new(summary.role)
                    .font(theme::font(UI, 11.0))
                    .color(p.text3);
                let (chips, show_role) = first_line_chips(ui, rect.width(), summary);
                widgets::dot(ui, summary.dot);
                ui.label(name);
                if show_role {
                    ui.label(role);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = CHIP_GAP;
                    for chip in chips.iter().rev() {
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

/// Between two chips of a tab.
const CHIP_GAP: f32 = 4.0;
/// The dot before the name and the space after it.
const DOT_WIDTH: f32 = 8.0;

/// The chips of the first line of a tab `tab_width` wide, drawn in `ui`, and whether the role
/// label is shown: the name always stays. The chips are `summary.chips` if they fit beside the
/// name, else its `short_chips` if it has them; the role only from `ROLE_MIN_TAB_WIDTH` on and if
/// the chips leave room for it.
fn first_line_chips<'a>(ui: &Ui, tab_width: f32, summary: &'a TabSummary) -> (&'a [Chip], bool) {
    let spacing = ui.spacing().item_spacing.x;
    let text_width = |text: &str, font: egui::FontId| {
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
        galley.size().x
    };
    let chips_width = |chips: &[Chip]| {
        let widths = chips.iter().map(|chip| widgets::chip_width(ui, chip));
        let gaps = chips.len().saturating_sub(1) as f32 * CHIP_GAP;
        widths.sum::<f32>() + gaps
    };
    let available = ui.available_width();
    let name = DOT_WIDTH + spacing + text_width(summary.name, theme::font(UI_SEMIBOLD, 12.0));
    let role = spacing + text_width(summary.role, theme::font(UI, 11.0));
    let room = |chips: &[Chip], used: f32| chips_width(chips) + spacing + used <= available;

    let chips = match &summary.short_chips {
        Some(short) if !room(&summary.chips, name) => short.as_slice(),
        _ => summary.chips.as_slice(),
    };
    let show_role = tab_width >= ROLE_MIN_TAB_WIDTH && room(chips, name + role);
    (chips, show_role)
}

/// Values, a note, or a note with the button that connects.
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
            // The cause first, in what the button leaves, cut at its end; the whole text on hover
            // and in the log.
            let width = (ui.available_width() - BUTTON_WIDTH - 6.0).max(0.0);
            ui.allocate_ui_with_layout(
                Vec2::new(width, 18.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(error_cause(message))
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

/// The part of an error text a person can act on, which a tab shows first: for "<what>: <cause>"
/// the cause after the last ": ", else the whole text.
fn error_cause(message: &str) -> &str {
    match message.rsplit_once(": ") {
        Some((_, cause)) if !cause.trim().is_empty() => cause,
        _ => message,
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
        let skips = app.outputs_off_skips();
        let hover = all_off_hover(&skips);
        let disabled_hover = all_off_disabled_hover(&skips, &app.outputs_left_on());
        if ui
            .add_enabled(app.any_output_live(), all_off)
            .on_hover_text(hover)
            .on_disabled_hover_text(disabled_hover)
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

/// The hover text of "All outputs off" while it is disabled: why, and the names of the supplies
/// whose output it cannot reach, those in readings only with the output on (`locked`) and those
/// whose connection ended while their output was last reported on (`ended`).
fn all_off_disabled_hover(locked: &[&str], ended: &[&str]) -> String {
    let mut lines = vec![if locked.is_empty() {
        "No connected supply has its output on".to_string()
    } else {
        format!("In readings only with the output on: {}", locked.join(", "))
    }];
    if !ended.is_empty() {
        let names = ended.join(", ");
        lines.push(format!("Connection ended with the output on: {names}"));
    }
    if !locked.is_empty() || !ended.is_empty() {
        lines.push("Switch these off at the supply itself".to_string());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::fnirsi::model::ProtectionState;
    use crate::devices::rigol::{self, demo};
    use crate::devices::{find, fnb58, fnirsi};
    use crate::kinds::supply::SupplyData;
    use crate::ui::console::meter;
    use crate::ui::console::scope;
    use crate::ui::console::supply;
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

    /// The tab of the HM310T for `connection` and `data`.
    fn hm_summary(connection: &ConnectionState, data: Option<&SupplyData>) -> TabSummary {
        let entry = find(HM).expect("the HM310T is in the list");
        supply::summary(entry, supply_entry(HM).info, connection, data, false)
    }

    /// The tab of the IPS3608 for `connection` and `data`.
    fn ips_summary(connection: &ConnectionState, data: Option<&SupplyData>) -> TabSummary {
        supply::summary(&fnirsi::ENTRY, &fnirsi::INFO, connection, data, false)
    }

    #[test]
    fn the_tab_of_a_supply_in_readings_only_says_so() {
        use crate::ui::console::testing::{Bench, TEST_PROFILE};

        let entry = find(HM).expect("the HM310T is in the list");
        let info = supply_entry(HM).info;
        let data = supply_entry(HM).demo().data;
        let locked = supply::summary(entry, info, &ON, Some(&data), true);
        assert_eq!(
            locked.chips,
            [
                chip("R/O", ChipKind::Neutral),
                chip("ON", ChipKind::OkSolid)
            ]
        );
        // Only while connected: a tab without a connection has no chips.
        let off = ConnectionState::Disconnected;
        assert!(
            supply::summary(entry, info, &off, Some(&data), true)
                .chips
                .is_empty()
        );

        // The tab of the bench's locked test profile, until the user unlocks it.
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        let chips = |bench: &Bench| entry_summary(&bench.app, &TEST_PROFILE).unwrap().chips;
        assert_eq!(chips(&bench)[0], chip("R/O", ChipKind::Neutral));
        let painted = bench.painted_rects();
        let drawn = painted
            .iter()
            .any(|(text, rect)| text == "R/O" && rect.max.y <= TAB_BAR_HEIGHT);
        assert!(drawn, "{painted:?}");
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert!(!chips(&bench).iter().any(|chip| chip.text == "R/O"));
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

        // Where the bits do not fit beside the name: one chip says there is a trip, without the
        // regulation mode; the page shows the bits.
        let short = |chips: &[(&str, ChipKind)]| {
            Some(chips.iter().map(|(text, kind)| chip(text, *kind)).collect())
        };
        let data = fnirsi::supply::supply_data(&ips);
        let tripped = ips_summary(&ON, Some(&data));
        let expected = [("TRIP", ChipKind::Bad), ("OFF", ChipKind::Neutral)];
        assert_eq!(tripped.short_chips, short(&expected));
        let entry = find(HM).expect("the HM310T is in the list");
        let info = supply_entry(HM).info;
        let locked = supply::summary(entry, info, &ON, Some(&hm_read_with_trips(0b11)), true);
        let expected = [
            ("R/O", ChipKind::Neutral),
            ("TRIP", ChipKind::Bad),
            ("ON", ChipKind::OkSolid),
        ];
        assert_eq!(locked.short_chips, short(&expected));
        // Without a trip, or without a connection, there is no short form.
        let fine = ips_summary(&ON, Some(&fnirsi::demo::demo().data));
        assert_eq!(fine.short_chips, None);
        let off = ConnectionState::Disconnected;
        assert_eq!(ips_summary(&off, Some(&data)).short_chips, None);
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
    fn a_tab_shows_the_cause_of_an_error_first_and_the_whole_text_on_hover() {
        use crate::ui::console::testing::Bench;

        let open = "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
        let cause = "No such file or directory (os error 2)";
        assert_eq!(error_cause(open), cause);
        let refused = "connection failed: scope.local:5025: Connection refused (os error 61)";
        assert_eq!(error_cause(refused), "Connection refused (os error 61)");
        assert_eq!(error_cause("no answer"), "no answer");
        assert_eq!(error_cause("Error: "), "Error: ");

        // The mixed demo: the IPS3608 failed to open its port. At 1200 its tab shows the cause,
        // and the whole text on hover.
        let mut bench = Bench::meter_mixed([1200.0, 740.0]);
        let painted = bench.painted_rects();
        let shown = painted
            .iter()
            .find(|(text, rect)| text == cause && rect.max.y <= TAB_BAR_HEIGHT);
        let (_, rect) = shown.unwrap_or_else(|| panic!("{painted:?}"));
        assert!(!painted.iter().any(|(text, _)| text == open), "{painted:?}");
        let texts = bench.hover_texts(rect.center());
        assert!(texts.iter().any(|text| text == open), "{texts:?}");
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
            scope::summary(&rigol::ENTRY, &ON, Some(&demo::snapshot())),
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
                meter::summary(
                    &fnb58::ENTRY,
                    &ConnectionState::Disconnected,
                    false,
                    None,
                    None,
                ),
                TabAction::Connect,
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
    fn the_meter_tab_offers_connect_as_its_page_does_and_sends_it_alone() {
        use crate::devices::fnb58::runtime::Fnb58Command;
        use crate::devices::rigol::runtime::RigolCommand;
        use crate::ui::console::testing::{Bench, Driver};

        // No meter found: the meter's tab says so, with Connect, the word and the action of the
        // page's header. Every instrument of the bench has a probe in place of its worker.
        let mut bench = Bench::meter_mixed([1440.0, 900.0]);
        let painted = bench.painted_rects();
        let in_bar = |text: &str| {
            let found = painted
                .iter()
                .filter(|(each, rect)| each == text && rect.max.y <= TAB_BAR_HEIGHT);
            found.map(|(_, rect)| *rect).collect::<Vec<Rect>>()
        };
        let note = in_bar("No meter found");
        assert_eq!(note.len(), 1, "{painted:?}");
        let note = note[0];
        let beside = in_bar("Connect").into_iter().filter(|rect| {
            rect.min.x > note.max.x && (rect.center().y - note.center().y).abs() < 4.0
        });
        let connect = beside.min_by(|a, b| a.min.x.total_cmp(&b.min.x));
        let connect = connect.unwrap_or_else(|| panic!("{painted:?}"));
        assert!(
            !painted
                .iter()
                .any(|(text, rect)| text == "Scan" && rect.max.y <= TAB_BAR_HEIGHT)
        );
        assert_eq!(bench.texts_in(bench.rect("meter.connect")), ["Connect"]);
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        let logged = bench.app.logs.entries().len();

        bench.click_at(connect.center());
        // The meter's probe gets the connect alone, no other instrument gets anything, and the
        // click logs nothing.
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect]);
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new());
        let active = bench.app.active.clone();
        let supplies = active.iter().filter(|entry| entry.kind.supply().is_some());
        let supplies: Vec<&str> = supplies.map(|entry| entry.id).collect();
        assert!(!supplies.is_empty(), "the bench has no supply");
        for id in supplies {
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
        }
        assert_eq!(bench.app.logs.entries().len(), logged);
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
        let states: [&[DemoState]; 5] = [
            &[],
            &[DemoState::SupplyTrip],
            // A trip in readings only: the chip R/O beside the trip.
            &[DemoState::SupplyTrip, DemoState::SupplyLocked],
            &[
                DemoState::ScopeOff,
                DemoState::SupplyOff,
                DemoState::MeterOff,
            ],
            // Every supply in readings only, its tab with the chip that says so.
            &[DemoState::SupplyLocked],
        ];
        for states in states {
            let what = format!("{states:?}");
            let bench = Bench::with_extra(&TEST_PSU, [width, 740.0], states);
            let summaries: Vec<TabSummary> = bench
                .app
                .active
                .iter()
                .filter_map(|&entry| entry_summary(&bench.app, entry))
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
                // The chips, or their short form where they do not fit beside the name.
                let drawn = |chips: &[Chip]| chips.iter().all(|chip| find(&chip.text).is_some());
                let chips = match &summary.short_chips {
                    Some(short) if !drawn(&summary.chips) => short,
                    _ => &summary.chips,
                };
                if summary.name == "HM310T" && states.contains(&DemoState::SupplyTrip) {
                    // Five trip bits do not fit a tab at 1200: one chip says there is a trip.
                    assert!(chips.iter().any(|chip| chip.text == "TRIP"), "{what}");
                }
                for chip in chips {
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

    /// The texts painted while the pointer rests on "All outputs off" for 2 s, its hover text
    /// among them.
    fn all_off_hover_texts(bench: &mut crate::ui::console::testing::Bench) -> Vec<String> {
        use crate::ui::console::testing::Driver;

        let button = bench
            .painted_rects()
            .into_iter()
            .find(|(text, rect)| rect.max.y <= TAB_BAR_HEIGHT && text.ends_with("All outputs off"));
        let over = button.expect("the button is drawn").1.center();
        bench.step(vec![egui::Event::PointerMoved(over)], 1.0 / 60.0);
        for _ in 0..20 {
            bench.step(vec![], 0.1);
        }
        let texts = bench.painted_texts();
        bench.step(vec![egui::Event::PointerGone], 1.0 / 60.0);
        bench.frames(2);
        texts
    }

    #[test]
    fn the_all_off_hover_names_the_skipped_supplies() {
        use crate::ui::console::testing::{Bench, TEST_PROFILE};

        let plain = "Switch off the output of every connected supply";
        let skipping = format!("{plain}\nSkips PS3005: readings only");
        assert_eq!(all_off_hover(&[]), plain);
        assert_eq!(
            all_off_hover(&["PS3005", "PS6010"]),
            format!("{plain}\nSkips PS3005, PS6010: readings only")
        );

        // A locked supply with its output on, beside the others.
        let id = TEST_PROFILE.id;
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        assert_eq!(all_off_hover(&bench.app.outputs_off_skips()), skipping);
        let texts = all_off_hover_texts(&mut bench);
        assert!(texts.contains(&skipping), "{texts:?}");
        // Unlocked, it is switched off like the others.
        bench.with_supply(id, |inst, shell| inst.unlock(shell));
        assert_eq!(all_off_hover(&bench.app.outputs_off_skips()), plain);
        let texts = all_off_hover_texts(&mut bench);
        assert!(texts.iter().any(|text| text == plain), "{texts:?}");
        assert!(!texts.contains(&skipping), "{texts:?}");
    }

    #[test]
    fn the_disabled_all_off_hover_says_why_and_names_the_supplies() {
        use crate::ui::console::testing::{Bench, Driver, HM, IPS, REAL_SUPPLIES, TEST_PROFILE};

        let none = "No connected supply has its output on";
        let at_the_supply = "Switch these off at the supply itself";
        let locked = format!("In readings only with the output on: PS3005\n{at_the_supply}");
        let ended = format!(
            "{none}\nConnection ended with the output on: HM310T, IPS3608\n{at_the_supply}"
        );
        assert_eq!(all_off_disabled_hover(&[], &[]), none);
        assert_eq!(all_off_disabled_hover(&["PS3005"], &[]), locked);
        assert_eq!(all_off_disabled_hover(&[], &["HM310T", "IPS3608"]), ended);
        assert_eq!(
            all_off_disabled_hover(&["PS3005"], &["IPS3608"]),
            format!(
                "In readings only with the output on: PS3005\nConnection ended with the output \
                 on: IPS3608\n{at_the_supply}"
            )
        );

        // Only the locked supply has its output on: the button is disabled and says why.
        let mut bench = Bench::with_extra(&TEST_PROFILE, [1440.0, 900.0], &[]);
        for supply in REAL_SUPPLIES {
            bench.report_output(supply, false);
        }
        assert!(!bench.app.any_output_live());
        let texts = all_off_hover_texts(&mut bench);
        assert!(texts.contains(&locked), "{texts:?}");

        // No supply has its output on, and none lost its connection with it on.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        for supply in REAL_SUPPLIES {
            bench.report_output(supply, false);
        }
        assert!(!bench.app.any_output_live());
        assert_eq!(bench.app.outputs_left_on(), Vec::<&str>::new());
        let texts = all_off_hover_texts(&mut bench);
        assert!(texts.iter().any(|text| text == none), "{texts:?}");

        // Both connections ended while their outputs were last reported on.
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        bench.deliver_connection(HM, ConnectionState::Disconnected);
        let failed = ConnectionState::Error("no answer from the supply".into());
        bench.deliver_connection(IPS, failed);
        bench.frame();
        assert!(!bench.app.any_output_live());
        assert_eq!(bench.app.outputs_left_on(), ["HM310T", "IPS3608"]);
        let texts = all_off_hover_texts(&mut bench);
        assert!(texts.contains(&ended), "{texts:?}");
    }
}
