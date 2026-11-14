//! Grid-snapping moveable/resizable card system.
//!
//! Each UI section is rendered as an `egui::Window` that snaps to a configurable
//! grid. Card positions and sizes are persisted across sessions via `AppSettings`.

use std::collections::HashMap;

use eframe::egui::{self, Context, Ui};
use serde::{Deserialize, Serialize};

use super::theme;

/// Grid cell size in logical pixels.
pub const GRID_SIZE: f32 = 20.0;

/// Left sidebar width — cards must not overlap this region.
const SIDEBAR_WIDTH: f32 = 180.0;

/// Small margin so cards don't sit flush against the sidebar edge.
const SAFE_MARGIN: f32 = 4.0;

/// Minimum X position for any card.
const MIN_X: f32 = SIDEBAR_WIDTH + SAFE_MARGIN;

/// Number of layout profile slots.
pub const PROFILE_COUNT: usize = 4;

/// Height of a collapsed card (title bar only) with the card frame below.
const TILE_HEIGHT: f32 = 2.0 * GRID_SIZE;

/// Distance kept between presets and the window edges.
const EDGE_MARGIN: f32 = 8.0;

/// Height of the control bar pinned above the cards on the oscilloscope page.
pub const SCOPE_BAR_HEIGHT: f32 = 32.0;

/// Window size the static factory default is computed for (matches the
/// initial viewport in `main.rs`, minus the 28 px status bar).
const REFERENCE_WIDTH: f32 = 1440.0;
const REFERENCE_HEIGHT: f32 = 1052.0;

/// Snap a value to the nearest grid cell.
fn snap(v: f32, grid: f32) -> f32 {
    (v / grid).round() * grid
}

fn snap_up(v: f32) -> f32 {
    (v / GRID_SIZE).ceil() * GRID_SIZE
}

fn snap_down(v: f32) -> f32 {
    (v / GRID_SIZE).floor() * GRID_SIZE
}

/// Position, size and collapse state for a single card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub collapsed: bool,
}

impl CardState {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            collapsed: false,
        }
    }

    /// Create a card that starts collapsed (title bar only).
    pub fn new_collapsed(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            collapsed: true,
        }
    }

    fn snapped(&self) -> Self {
        Self {
            x: snap(self.x.max(MIN_X), GRID_SIZE),
            y: snap(self.y.max(0.0), GRID_SIZE),
            w: snap(self.w, GRID_SIZE).max(GRID_SIZE * 5.0),
            h: snap(self.h, GRID_SIZE).max(GRID_SIZE * 3.0),
            collapsed: self.collapsed,
        }
    }
}

/// Layout state for one tab — maps card ID to its position/size.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabLayout {
    pub cards: HashMap<String, CardState>,
}

impl TabLayout {
    /// Get the card state for `id`, inserting `default` if absent.
    pub fn get_or_insert(&mut self, id: &str, default: CardState) -> &CardState {
        self.cards
            .entry(id.to_string())
            .or_insert_with(|| default.snapped())
    }

    /// Update a card's state after the user moved/resized it.
    pub fn set(&mut self, id: &str, state: CardState) {
        self.cards.insert(id.to_string(), state.snapped());
    }

    fn put(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        self.cards
            .insert(id.to_string(), CardState::new(x, y, w, h));
    }
}

/// Built-in layout presets. They are computed for the current window size so
/// they fit small and large screens alike. On the oscilloscope page the
/// control bar covers connection and run controls, so the Connection and
/// Acquisition cards always start collapsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPreset {
    /// Waveform plot with all everyday scope controls open beside it.
    Standard,
    /// Largest possible plot; only measurements stay open.
    ScopeFocus,
    /// Plot plus SCPI console, screen preview and instrument details.
    ScopeTools,
}

impl LayoutPreset {
    pub const ALL: [LayoutPreset; 3] = [Self::Standard, Self::ScopeFocus, Self::ScopeTools];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::ScopeFocus => "Scope Focus",
            Self::ScopeTools => "Scope + Tools",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Standard => "Plot with timebase, trigger and measurements open beside it",
            Self::ScopeFocus => "Largest plot; only measurements stay open",
            Self::ScopeTools => "Plot with SCPI console, screen preview and instrument details",
        }
    }
}

/// Grid-aligned region that preset cards are placed in.
#[derive(Debug, Clone, Copy)]
struct Area {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Area {
    /// Inset the free window area (right of the sidebar, above the status
    /// bar) to whole grid cells.
    fn from_rect(rect: egui::Rect) -> Self {
        let x0 = snap_up(rect.min.x.max(MIN_X));
        let y0 = snap_up(rect.min.y + EDGE_MARGIN);
        // Very small windows still get a usable layout; cards then overflow.
        let x1 = snap_down(rect.max.x - EDGE_MARGIN).max(x0 + 30.0 * GRID_SIZE);
        let y1 = snap_down(rect.max.y - EDGE_MARGIN).max(y0 + 20.0 * GRID_SIZE);
        Self { x0, y0, x1, y1 }
    }

    fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    fn height(&self) -> f32 {
        self.y1 - self.y0
    }
}

/// Stacks cards top to bottom in one column.
struct Column<'a> {
    tab: &'a mut TabLayout,
    x: f32,
    y: f32,
    w: f32,
}

impl<'a> Column<'a> {
    fn new(tab: &'a mut TabLayout, x: f32, y: f32, w: f32) -> Self {
        Self { tab, x, y, w }
    }

    /// Lay out `open` cards (id, height, rank) top to bottom, followed by
    /// the `collapsed` ones (id, height they open to). While that does not
    /// fit above `bottom`, the open card with the highest rank is collapsed
    /// as well, so short windows keep the most important cards open.
    fn fill(mut self, open: &[(&str, f32, u8)], collapsed: &[(&str, f32)], bottom: f32) {
        let mut open = open.to_vec();
        let mut demoted = Vec::new();
        let needed = |open: &[(&str, f32, u8)], tiles: usize| {
            open.iter().map(|(_, h, _)| h + GRID_SIZE).sum::<f32>() + tiles as f32 * TILE_HEIGHT
        };
        while !open.is_empty() && self.y + needed(&open, demoted.len() + collapsed.len()) > bottom {
            let Some(index) = (0..open.len()).max_by_key(|&i| open[i].2) else {
                break;
            };
            let (id, h, _) = open.remove(index);
            demoted.push((id, h));
        }

        for (id, h, _) in &open {
            self.tab.put(id, self.x, self.y, self.w, *h);
            self.y += h + GRID_SIZE;
        }

        // Demoted cards were removed least important first.
        demoted.reverse();
        let tiles: Vec<(&str, f32)> = demoted
            .into_iter()
            .chain(collapsed.iter().copied())
            .collect();
        let n = tiles.len() as f32;
        let loose = TILE_HEIGHT + GRID_SIZE;
        let step = if self.y + loose * (n - 1.0) + TILE_HEIGHT <= bottom {
            loose
        } else {
            TILE_HEIGHT
        };
        for (id, h) in tiles {
            self.tab.cards.insert(
                id.to_string(),
                CardState::new_collapsed(self.x, self.y, self.w, h),
            );
            self.y += step;
        }
    }
}

fn overview_preset(tab: &mut TabLayout, a: Area) {
    let three_columns = a.width() >= 3.0 * 340.0 + 2.0 * GRID_SIZE;
    let columns = if three_columns { 3.0 } else { 2.0 };
    let cw = snap_down((a.width() - (columns - 1.0) * GRID_SIZE) / columns);
    let col_x = |i: f32| a.x0 + i * (cw + GRID_SIZE);
    let device_h = 300.0;
    let actions_h = 160.0;
    let activity_h = 280.0;
    let row2 = a.y0 + device_h + GRID_SIZE;

    tab.put("overview_rigol", col_x(0.0), a.y0, cw, device_h);
    tab.put("overview_hanmatek", col_x(1.0), a.y0, cw, device_h);
    if three_columns {
        // Actions and activity share the two columns right of the FNB58.
        let wide = 2.0 * cw + GRID_SIZE;
        let (actions_h, activity_h) = (120.0, 260.0);
        tab.put("overview_fnirsi", col_x(2.0), a.y0, cw, device_h);
        tab.put("overview_fnb58", col_x(0.0), row2, cw, device_h);
        tab.put("overview_actions", col_x(1.0), row2, wide, actions_h);
        let activity_y = row2 + actions_h + GRID_SIZE;
        tab.put(
            "overview_activity",
            col_x(1.0),
            activity_y,
            wide,
            activity_h,
        );
    } else {
        tab.put("overview_fnirsi", col_x(0.0), row2, cw, device_h);
        tab.put("overview_fnb58", col_x(1.0), row2, cw, device_h);
        let row3 = row2 + device_h + GRID_SIZE;
        tab.put("overview_actions", col_x(0.0), row3, cw, actions_h);
        tab.put("overview_activity", col_x(1.0), row3, cw, activity_h);
    }
}

fn rigol_preset(tab: &mut TabLayout, preset: LayoutPreset, a: Area) {
    let right_w = snap_down((a.width() * 0.3).clamp(360.0, 460.0));
    let right_x = a.x1 - right_w;
    let left_w = right_x - GRID_SIZE - a.x0;
    // Four channel panels need ~940 px for two columns, otherwise they stack.
    let channels_h = if left_w >= 940.0 { 400.0 } else { 660.0 };

    match preset {
        LayoutPreset::Standard => {
            // Only open the channels below the plot if the plot stays large.
            let channels_open = a.height() - channels_h - GRID_SIZE >= 640.0;
            let plot_h = if channels_open {
                a.height() - channels_h - GRID_SIZE
            } else {
                a.height()
            };
            tab.put("rigol_waveform", a.x0, a.y0, left_w, plot_h);
            if channels_open {
                let y = a.y0 + plot_h + GRID_SIZE;
                tab.put("rigol_channels", a.x0, y, left_w, channels_h);
            }

            let mut drawer = vec![
                ("rigol_acquisition", 180.0),
                ("rigol_connection", 180.0),
                ("rigol_instrument", 280.0),
            ];
            if !channels_open {
                drawer.push(("rigol_channels", channels_h));
            }
            drawer.extend([
                ("rigol_screenshot", 360.0),
                ("rigol_export", 140.0),
                ("rigol_console", 340.0),
            ]);
            Column::new(tab, right_x, a.y0, right_w).fill(
                &[
                    ("rigol_timebase", 120.0, 3),
                    ("rigol_trigger", 160.0, 2),
                    ("rigol_measurements", 200.0, 1),
                ],
                &drawer,
                a.y1,
            );
        }
        LayoutPreset::ScopeFocus => {
            let right_w = 360.0;
            let right_x = a.x1 - right_w;
            tab.put(
                "rigol_waveform",
                a.x0,
                a.y0,
                right_x - GRID_SIZE - a.x0,
                a.height(),
            );

            Column::new(tab, right_x, a.y0, right_w).fill(
                &[("rigol_measurements", 200.0, 0)],
                &[
                    ("rigol_acquisition", 180.0),
                    ("rigol_connection", 180.0),
                    ("rigol_timebase", 120.0),
                    ("rigol_trigger", 160.0),
                    ("rigol_channels", 660.0),
                    ("rigol_instrument", 280.0),
                    ("rigol_screenshot", 360.0),
                    ("rigol_export", 140.0),
                    ("rigol_console", 340.0),
                ],
                a.y1,
            );
        }
        LayoutPreset::ScopeTools => {
            let console_h = 340.0;
            let plot_h = a.height() - console_h - GRID_SIZE;
            tab.put("rigol_waveform", a.x0, a.y0, left_w, plot_h);
            tab.put(
                "rigol_console",
                a.x0,
                a.y0 + plot_h + GRID_SIZE,
                left_w,
                console_h,
            );

            Column::new(tab, right_x, a.y0, right_w).fill(
                &[
                    ("rigol_instrument", 280.0, 1),
                    ("rigol_screenshot", 360.0, 0),
                ],
                &[
                    ("rigol_connection", 180.0),
                    ("rigol_acquisition", 180.0),
                    ("rigol_timebase", 120.0),
                    ("rigol_trigger", 160.0),
                    ("rigol_measurements", 200.0),
                    ("rigol_channels", channels_h),
                    ("rigol_export", 140.0),
                ],
                a.y1,
            );
        }
    }
}

/// Both power supply pages share one arrangement: setup and safety on the
/// left, live readings and setpoints on the right.
fn psu_preset(tab: &mut TabLayout, prefix: &str, a: Area, output_h: f32) {
    let cw = snap_down((a.width() - GRID_SIZE) / 2.0).clamp(380.0, 540.0);
    let right_x = a.x0 + cw + GRID_SIZE;
    let id = |card: &str| format!("{prefix}_{card}");
    let connection_h = 200.0;

    // Shown instead of the live cards while disconnected.
    let placeholder_y = a.y0 + connection_h + GRID_SIZE;
    tab.put(&id("placeholder"), a.x0, placeholder_y, cw, 100.0);

    let (connection, output, protection) = (id("connection"), id("output"), id("protection"));
    let details = id("details");
    Column::new(tab, a.x0, a.y0, cw).fill(
        &[
            (&connection, connection_h, 0),
            (&output, output_h, 1),
            (&protection, 260.0, 2),
        ],
        &[(&details, 320.0)],
        a.y1,
    );

    let (measurements, setpoints, presets) = (id("measurements"), id("setpoints"), id("presets"));
    Column::new(tab, right_x, a.y0, cw).fill(
        &[
            (&measurements, 160.0, 0),
            (&setpoints, 180.0, 1),
            (&presets, 280.0, 2),
        ],
        &[],
        a.y1,
    );
}

/// USB meter page: connection and totals on the left, live readings and
/// the trend plot (filling the height) on the right.
fn meter_preset(tab: &mut TabLayout, a: Area) {
    let cw = snap_down((a.width() - GRID_SIZE) / 3.0).clamp(380.0, 460.0);
    let right_x = a.x0 + cw + GRID_SIZE;
    let right_w = a.x1 - right_x;
    let connection_h = 180.0;
    let measurements_h = 200.0;

    // Shown instead of the live cards while no reading arrived yet.
    tab.put(
        "fnb58_placeholder",
        a.x0,
        a.y0 + connection_h + GRID_SIZE,
        cw,
        100.0,
    );
    Column::new(tab, a.x0, a.y0, cw).fill(
        &[
            ("fnb58_connection", connection_h, 0),
            ("fnb58_totals", 220.0, 1),
            ("fnb58_recording", 140.0, 2),
        ],
        &[("fnb58_details", 200.0)],
        a.y1,
    );

    tab.put("fnb58_measurements", right_x, a.y0, right_w, measurements_h);
    let trend_y = a.y0 + measurements_h + GRID_SIZE;
    tab.put(
        "fnb58_trend",
        right_x,
        trend_y,
        right_w,
        (a.y1 - trend_y).max(240.0),
    );
}

/// All card layouts, keyed by tab name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CardLayouts {
    #[serde(flatten)]
    pub tabs: HashMap<String, TabLayout>,
}

impl CardLayouts {
    pub fn tab_mut(&mut self, tab: &str) -> &mut TabLayout {
        self.tabs.entry(tab.to_string()).or_default()
    }

    /// Factory-default card layout for the initial window size. Used as the
    /// serde default; the running app applies `preset` with the real size.
    pub fn factory_default() -> Self {
        let area = egui::Rect::from_min_max(
            egui::pos2(SIDEBAR_WIDTH, 0.0),
            egui::pos2(REFERENCE_WIDTH, REFERENCE_HEIGHT),
        );
        Self::preset(LayoutPreset::Standard, area)
    }

    /// Build a built-in preset for `area`, the window region left of the
    /// sidebar and above the status bar. Presets differ only on the
    /// oscilloscope page; the other pages always get the standard arrangement.
    pub fn preset(preset: LayoutPreset, area: egui::Rect) -> Self {
        let a = Area::from_rect(area);
        let mut layouts = Self::default();
        overview_preset(layouts.tab_mut("overview"), a);
        // The scope control bar sits above the oscilloscope cards.
        let below_bar = area.with_min_y(area.min.y + SCOPE_BAR_HEIGHT);
        rigol_preset(layouts.tab_mut("rigol"), preset, Area::from_rect(below_bar));
        psu_preset(layouts.tab_mut("hanmatek"), "hanmatek", a, 140.0);
        psu_preset(layouts.tab_mut("fnirsi"), "fnirsi", a, 180.0);
        meter_preset(layouts.tab_mut("fnb58"), a);
        layouts
    }
}

/// Named layout profile — stores a full snapshot of all tab layouts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutProfile {
    /// User-visible name (e.g. "Default", "Wide Monitor").
    pub name: String,
    /// The saved layout data, or `None` if the slot is empty.
    pub layouts: Option<CardLayouts>,
}

/// Persistent storage for layout profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutProfiles {
    pub active: usize,
    pub slots: Vec<LayoutProfile>,
    /// Index of the profile to auto-load on startup, or `None` to use
    /// whatever layout was active when the app last closed.
    #[serde(default)]
    pub startup_profile: Option<usize>,
}

impl Default for LayoutProfiles {
    fn default() -> Self {
        Self {
            active: 0,
            slots: (1..=PROFILE_COUNT)
                .map(|i| LayoutProfile {
                    name: format!("Profile {i}"),
                    layouts: None,
                })
                .collect(),
            startup_profile: None,
        }
    }
}

impl LayoutProfiles {
    /// Save the current card layouts into the given slot.
    pub fn save_to_slot(&mut self, slot: usize, layouts: &CardLayouts) {
        if let Some(profile) = self.slots.get_mut(slot) {
            profile.layouts = Some(layouts.clone());
        }
    }

    /// Load layouts from the given slot (returns `None` if slot is empty).
    pub fn load_from_slot(&self, slot: usize) -> Option<&CardLayouts> {
        self.slots
            .get(slot)
            .and_then(|profile| profile.layouts.as_ref())
    }

    /// Delete (clear) a profile slot, keeping the name but removing data.
    /// If the deleted slot was the startup profile, clear that too.
    pub fn delete_slot(&mut self, slot: usize) {
        if let Some(profile) = self.slots.get_mut(slot) {
            profile.layouts = None;
        }
        if self.startup_profile == Some(slot) {
            self.startup_profile = None;
        }
    }

    /// Set or unset a slot as the startup default.
    pub fn toggle_startup(&mut self, slot: usize) {
        if self.startup_profile == Some(slot) {
            self.startup_profile = None;
        } else {
            self.startup_profile = Some(slot);
        }
    }

    /// If a startup profile is configured and has data, return a clone of
    /// its layouts for the app to apply during init.
    pub fn startup_layouts(&self) -> Option<CardLayouts> {
        self.startup_profile
            .and_then(|slot| self.load_from_slot(slot).cloned())
    }
}

/// Memory key of the counter that is part of every card's window id.
fn generation_id() -> egui::Id {
    egui::Id::new("card_layout_generation")
}

/// Memory key of the last measured card chrome (see `snapping_card`).
fn chrome_id() -> egui::Id {
    egui::Id::new("card_chrome")
}

/// Card chrome before the first card was measured: frame margins and stroke
/// around the content plus the title bar.
const DEFAULT_CHROME: egui::Vec2 = egui::vec2(26.0, 61.0);

/// Make egui forget the remembered size, position and collapse state of all
/// cards, so a newly applied layout (preset or profile) also sets card sizes.
pub fn reset_card_windows(ctx: &Context) {
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<u32>(generation_id()) += 1);
}

/// Render a single snapping card window.
///
/// - `default_open`: if `true` the card starts expanded; if `false` it starts
///   collapsed (title bar only). Only used when the card has no saved state.
/// - `force_reposition`: when `true`, overrides egui's remembered position
///   and collapse state with the stored values. Used after applying a preset
///   or loading a profile.
/// - The sidebar safe zone (left 184 px) is enforced: card X is clamped, and
///   card Y is clamped below top panels.
// Classic; the file goes with Classic.
#[allow(clippy::too_many_arguments)]
pub fn snapping_card<R>(
    ctx: &Context,
    layout: &mut TabLayout,
    id: &str,
    title: &str,
    icon: &str,
    default: CardState,
    default_open: bool,
    force_reposition: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let is_new_card = !layout.cards.contains_key(id);
    let state = layout.get_or_insert(id, default).clone();

    // For new cards, initialise `collapsed` from the caller's default_open.
    let state = if is_new_card {
        let mut s = state;
        s.collapsed = !default_open;
        layout.set(id, s.clone());
        s
    } else {
        state
    };

    let generation = ctx
        .data(|d| d.get_temp::<u32>(generation_id()))
        .unwrap_or_default();
    let window_id = egui::Id::new(id).with(generation);
    // Smaller than egui's 18 px heading so a collapsed card is one grid row
    // pair (TILE_HEIGHT) tall.
    let title_text = egui::RichText::new(format!("{icon}  {title}")).size(14.0);

    // Cards start below top panels such as the scope control bar; layouts
    // saved before the bar existed would otherwise cover it.
    let pos = egui::pos2(state.x.max(MIN_X), state.y.max(ctx.available_rect().min.y));
    // `CardState` holds the outer size the grid and presets work with; egui
    // wants the content size inside the frame and title bar.
    let chrome = ctx
        .data(|d| d.get_temp::<egui::Vec2>(chrome_id()))
        .unwrap_or(DEFAULT_CHROME);
    let size = (egui::vec2(state.w, state.h) - chrome).max(egui::Vec2::splat(GRID_SIZE));

    // Force egui's internal state to match our saved state when
    // loading a profile / resetting, or when the card is brand new.
    if force_reposition || is_new_card {
        let collapsing_id = window_id.with("collapsing");
        let mut collapsing = egui::collapsing_header::CollapsingState::load_with_default_open(
            ctx,
            collapsing_id,
            !state.collapsed,
        );
        collapsing.set_open(!state.collapsed);
        collapsing.store(ctx);
    }

    let mut win = egui::Window::new(title_text)
        .id(window_id)
        .default_size(size)
        .default_open(!state.collapsed)
        .resizable(true)
        .collapsible(true)
        .constrain(!force_reposition)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::CARD)
                .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 10)),
        );

    if force_reposition {
        // current_pos overrides egui's remembered position.
        win = win.current_pos(pos);
    } else {
        win = win.default_pos(pos);
    }

    let response = win.show(ctx, |ui| {
        // egui shrinks a window to its content. Filling the available space
        // keeps the card at its stored size and lets resizing work.
        ui.set_min_size(ui.available_size());
        let inner = add_contents(ui);
        (inner, ui.min_rect().size())
    });

    // Read back actual rect and collapse state for persistence.
    if let Some(resp) = &response {
        let rect = resp.response.rect;
        let is_collapsed = resp.inner.is_none();

        if let Some((_, content_size)) = &resp.inner {
            let chrome = rect.size() - *content_size;
            ctx.data_mut(|d| d.insert_temp(chrome_id(), chrome));
        }

        if is_collapsed {
            // Only update position; preserve saved w/h for when expanded again.
            let mut current = layout.cards.get(id).cloned().unwrap_or(state);
            current.x = rect.min.x;
            current.y = rect.min.y;
            current.collapsed = true;
            layout.set(id, current);
        } else {
            layout.set(
                id,
                CardState {
                    x: rect.min.x,
                    y: rect.min.y,
                    w: rect.width(),
                    h: rect.height(),
                    collapsed: false,
                },
            );
        }
    }

    response.and_then(|r| r.inner).map(|(inner, _)| inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small laptop, the 1200 px wide side display, the default viewport,
    /// full HD and 1440p.
    const WINDOWS: [(f32, f32); 5] = [
        (1280.0, 800.0),
        (1200.0, 1084.0),
        (1440.0, 1080.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
    ];

    /// Card area of a window this size: right of the sidebar, above the
    /// 28 px status bar.
    fn card_area(width: f32, height: f32) -> egui::Rect {
        egui::Rect::from_min_max(
            egui::pos2(SIDEBAR_WIDTH, 0.0),
            egui::pos2(width, height - 28.0),
        )
    }

    /// Rect a card covers right after the preset is applied.
    fn shown_rect(card: &CardState) -> egui::Rect {
        let h = if card.collapsed { TILE_HEIGHT } else { card.h };
        egui::Rect::from_min_size(egui::pos2(card.x, card.y), egui::vec2(card.w, h))
    }

    #[test]
    fn presets_fit_the_window_without_overlaps() {
        for (width, height) in WINDOWS {
            let area = card_area(width, height);
            for preset in LayoutPreset::ALL {
                let layouts = CardLayouts::preset(preset, area);
                for (tab, layout) in &layouts.tabs {
                    // Placeholders only show instead of the live PSU cards.
                    let cards: Vec<_> = layout
                        .cards
                        .iter()
                        .filter(|(id, _)| !id.ends_with("_placeholder"))
                        .map(|(id, card)| (id, shown_rect(card)))
                        .collect();
                    // Oscilloscope cards start below the scope control bar.
                    let top = if tab == "rigol" {
                        area.min.y + SCOPE_BAR_HEIGHT
                    } else {
                        area.min.y
                    };
                    for (id, rect) in &cards {
                        assert!(
                            rect.min.x >= MIN_X
                                && rect.min.y >= top
                                && rect.max.x <= area.max.x
                                && rect.max.y <= area.max.y,
                            "{preset:?} {width}x{height} {tab}: {id} {rect:?} leaves {area:?}"
                        );
                    }
                    for (i, (a_id, a)) in cards.iter().enumerate() {
                        for (b_id, b) in &cards[i + 1..] {
                            let overlap = a.intersect(*b);
                            assert!(
                                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                                "{preset:?} {width}x{height} {tab}: {a_id} overlaps {b_id}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn presets_are_grid_aligned() {
        let layouts = CardLayouts::preset(LayoutPreset::Standard, card_area(1440.0, 1080.0));
        for layout in layouts.tabs.values() {
            for (id, card) in &layout.cards {
                assert_eq!(card, &card.snapped(), "{id} is off-grid");
            }
        }
    }

    #[test]
    fn standard_preset_keeps_scope_controls_open() {
        for (width, height) in WINDOWS {
            let layouts = CardLayouts::preset(LayoutPreset::Standard, card_area(width, height));
            let rigol = &layouts.tabs["rigol"];
            for id in ["rigol_waveform", "rigol_measurements"] {
                assert!(
                    !rigol.cards[id].collapsed,
                    "{width}x{height}: {id} collapsed"
                );
            }
        }
    }

    #[test]
    fn scope_bar_replaces_connection_and_acquisition_cards() {
        for (width, height) in WINDOWS {
            for preset in LayoutPreset::ALL {
                let layouts = CardLayouts::preset(preset, card_area(width, height));
                let rigol = &layouts.tabs["rigol"];
                for id in ["rigol_connection", "rigol_acquisition"] {
                    assert!(
                        rigol.cards[id].collapsed,
                        "{preset:?} {width}x{height}: {id} open"
                    );
                }
            }
        }
    }
}
