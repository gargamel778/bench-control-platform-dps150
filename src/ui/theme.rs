use eframe::egui::{self, Color32, Context, CornerRadius, Frame, RichText, Stroke, Ui};

use crate::core::types::ConnectionState;

pub const SURFACE: Color32 = Color32::from_rgb(16, 21, 31);
pub const CARD: Color32 = Color32::from_rgb(20, 26, 37);
pub const BORDER: Color32 = Color32::from_rgb(47, 58, 77);
pub const ACCENT: Color32 = Color32::from_rgb(255, 93, 32);
pub const ACCENT_WARM: Color32 = Color32::from_rgb(255, 154, 86);
pub const TEXT: Color32 = Color32::from_rgb(232, 236, 239);
pub const MUTED: Color32 = Color32::from_rgb(176, 185, 198);
pub const OK: Color32 = Color32::from_rgb(87, 196, 126);
pub const WARN: Color32 = Color32::from_rgb(255, 208, 96);
pub const ERROR: Color32 = Color32::from_rgb(255, 118, 118);

pub fn apply_theme(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.indent = 14.0;
    style.spacing.text_edit_width = 200.0;

    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = SURFACE;
    visuals.window_fill = CARD;
    visuals.faint_bg_color = Color32::from_rgb(28, 34, 47);
    visuals.extreme_bg_color = Color32::from_rgb(11, 15, 22);
    visuals.code_bg_color = Color32::from_rgb(15, 19, 28);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_WARM);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(37, 45, 62);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(37, 45, 62);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    visuals.widgets.active.bg_fill = Color32::from_rgb(61, 42, 35);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(61, 42, 35);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    ctx.set_style(style);
}

pub fn section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::group(ui.style())
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .show(ui, |ui| {
            ui.label(RichText::new(title).strong().color(TEXT));
            ui.add_space(8.0);
            add_contents(ui)
        })
        .inner
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(MUTED));
}

pub fn status_badge(ui: &mut Ui, state: &ConnectionState) {
    let (fill, text) = match state {
        ConnectionState::Disconnected => (Color32::from_rgb(32, 39, 52), "Disconnected"),
        ConnectionState::Connecting => (Color32::from_rgb(79, 57, 28), "Connecting"),
        ConnectionState::Connected => (Color32::from_rgb(30, 64, 44), "Connected"),
        ConnectionState::Error(_) => (Color32::from_rgb(84, 32, 32), "Error"),
    };

    let response = Frame::group(ui.style())
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(255))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(TEXT));
        })
        .response;
    if let Some(detail) = state.detail() {
        response.on_hover_text(detail);
    }
}

pub fn kv_row(ui: &mut Ui, label: &str, value: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [160.0, 18.0],
            egui::Label::new(RichText::new(label).color(MUTED)),
        );
        ui.label(value.into());
    });
}
