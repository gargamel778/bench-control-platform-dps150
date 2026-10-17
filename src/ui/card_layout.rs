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

/// Snap a value to the nearest grid cell.
fn snap(v: f32, grid: f32) -> f32 {
    (v / grid).round() * grid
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

    /// Factory-default card layout — the curated arrangement for a fresh install.
    /// Used by `Default` and by "Reset Layout".
    pub fn factory_default() -> Self {
        let mut layouts = Self::default();

        // ── Overview ──────────────────────────────────────────────
        let ov = layouts.tab_mut("overview");
        ov.cards.insert("overview_rigol".into(),      CardState::new(200.0, 20.0, 280.0, 280.0));
        ov.cards.insert("overview_hanmatek".into(),    CardState::new(680.0, 20.0, 320.0, 260.0));
        ov.cards.insert("overview_fnirsi".into(),      CardState::new(1020.0, 20.0, 320.0, 300.0));
        ov.cards.insert("overview_actions".into(),     CardState::new(200.0, 380.0, 480.0, 100.0));
        ov.cards.insert("overview_activity".into(),    CardState::new(680.0, 380.0, 540.0, 200.0));

        // ── Rigol / Oscilloscope ──────────────────────────────────
        let ri = layouts.tab_mut("rigol");
        ri.cards.insert("rigol_connection".into(),     CardState::new(200.0, 20.0, 480.0, 140.0));
        ri.cards.insert("rigol_instrument".into(),     CardState::new_collapsed(700.0, 20.0, 560.0, 300.0));
        ri.cards.insert("rigol_waveform".into(),       CardState::new(200.0, 220.0, 920.0, 620.0));
        ri.cards.insert("rigol_acquisition".into(),    CardState::new_collapsed(980.0, 20.0, 220.0, 220.0));
        ri.cards.insert("rigol_trigger".into(),        CardState::new_collapsed(1200.0, 20.0, 180.0, 160.0));
        ri.cards.insert("rigol_timebase".into(),       CardState::new_collapsed(1200.0, 80.0, 200.0, 160.0));
        ri.cards.insert("rigol_measurements".into(),   CardState::new_collapsed(1160.0, 220.0, 300.0, 300.0));
        ri.cards.insert("rigol_screenshot".into(),     CardState::new_collapsed(420.0, 880.0, 260.0, 340.0));
        ri.cards.insert("rigol_export".into(),         CardState::new_collapsed(200.0, 880.0, 340.0, 140.0));
        ri.cards.insert("rigol_console".into(),        CardState::new_collapsed(680.0, 880.0, 620.0, 340.0));
        ri.cards.insert("rigol_channels".into(),       CardState::new_collapsed(900.0, 880.0, 500.0, 400.0));

        // ── Hanmatek / Power Supply ──────────────────────────────
        let hm = layouts.tab_mut("hanmatek");
        hm.cards.insert("hanmatek_connection".into(),  CardState::new(200.0, 20.0, 360.0, 200.0));
        hm.cards.insert("hanmatek_measurements".into(),CardState::new(760.0, 20.0, 500.0, 140.0));
        hm.cards.insert("hanmatek_output".into(),      CardState::new(200.0, 260.0, 260.0, 120.0));
        hm.cards.insert("hanmatek_setpoints".into(),   CardState::new(760.0, 200.0, 320.0, 160.0));
        hm.cards.insert("hanmatek_protection".into(),  CardState::new(200.0, 420.0, 340.0, 200.0));
        hm.cards.insert("hanmatek_presets".into(),     CardState::new(760.0, 400.0, 300.0, 280.0));
        hm.cards.insert("hanmatek_details".into(),     CardState::new_collapsed(200.0, 700.0, 220.0, 240.0));

        // ── FNIRSI IPS3608 / Power Supply ────────────────────────
        let fn_ = layouts.tab_mut("fnirsi");
        fn_.cards.insert("fnirsi_connection".into(),   CardState::new(200.0, 20.0, 380.0, 200.0));
        fn_.cards.insert("fnirsi_measurements".into(), CardState::new(760.0, 20.0, 500.0, 140.0));
        fn_.cards.insert("fnirsi_output".into(),       CardState::new(200.0, 260.0, 340.0, 160.0));
        fn_.cards.insert("fnirsi_setpoints".into(),    CardState::new(760.0, 200.0, 320.0, 160.0));
        fn_.cards.insert("fnirsi_protection".into(),   CardState::new(200.0, 460.0, 340.0, 240.0));
        fn_.cards.insert("fnirsi_presets".into(),      CardState::new(760.0, 400.0, 300.0, 280.0));
        fn_.cards.insert("fnirsi_details".into(),      CardState::new_collapsed(200.0, 740.0, 300.0, 320.0));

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

/// Render a single snapping card window.
///
/// - `default_open`: if `true` the card starts expanded; if `false` it starts
///   collapsed (title bar only). Only used when the card has no saved state.
/// - `force_reposition`: when `true`, overrides egui's remembered position
///   and collapse state with the stored values. Used after Reset Layout or
///   Load Profile.
/// - The sidebar safe zone (left 184 px) is enforced: card X is clamped.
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

    let window_id = egui::Id::new(id);
    let title_text = format!("{icon}  {title}");

    let pos = egui::pos2(state.x.max(MIN_X), state.y.max(0.0));
    let size = egui::vec2(state.w, state.h);

    // Force egui's internal state to match our saved state when
    // loading a profile / resetting, or when the card is brand new.
    if force_reposition || is_new_card {
        let collapsing_id = window_id.with("collapsing");
        let mut collapsing =
            egui::collapsing_header::CollapsingState::load_with_default_open(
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
                .inner_margin(egui::Margin::same(14)),
        );

    if force_reposition {
        // current_pos overrides egui's remembered position.
        win = win.current_pos(pos);
    } else {
        win = win.default_pos(pos);
    }

    let response = win.show(ctx, add_contents);

    // Read back actual rect and collapse state for persistence.
    if let Some(resp) = &response {
        let rect = resp.response.rect;
        let is_collapsed = resp.inner.is_none();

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

    response.and_then(|r| r.inner)
}
