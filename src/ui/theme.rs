use eframe::egui::{self, Color32, Context, CornerRadius, Frame, RichText, Stroke, Ui, Vec2};

use crate::core::types::ConnectionState;

// ── Color palette ──

pub const SURFACE: Color32 = Color32::from_rgb(14, 18, 27);
pub const SURFACE_RAISED: Color32 = Color32::from_rgb(18, 23, 33);
pub const CARD: Color32 = Color32::from_rgb(22, 28, 40);
pub const BORDER: Color32 = Color32::from_rgb(40, 50, 68);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(32, 40, 55);
pub const ACCENT: Color32 = Color32::from_rgb(255, 93, 32);
pub const ACCENT_WARM: Color32 = Color32::from_rgb(255, 154, 86);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(120, 60, 20);
pub const TEXT: Color32 = Color32::from_rgb(232, 236, 239);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(200, 208, 218);
pub const MUTED: Color32 = Color32::from_rgb(140, 150, 168);
pub const OK: Color32 = Color32::from_rgb(87, 196, 126);
pub const OK_DIM: Color32 = Color32::from_rgb(25, 55, 38);
pub const WARN: Color32 = Color32::from_rgb(255, 208, 96);
pub const ERROR: Color32 = Color32::from_rgb(255, 118, 118);
pub const ERROR_DIM: Color32 = Color32::from_rgb(70, 28, 28);

pub fn apply_theme(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.indent = 14.0;
    style.spacing.text_edit_width = 200.0;

    let visuals = &mut style.visuals;
    *visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = SURFACE;
    visuals.window_fill = CARD;
    visuals.faint_bg_color = Color32::from_rgb(24, 30, 42);
    visuals.extreme_bg_color = Color32::from_rgb(10, 13, 20);
    visuals.code_bg_color = Color32::from_rgb(14, 18, 26);
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 35, 48);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(28, 35, 48);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 46, 62);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 46, 62);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_WARM);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = Color32::from_rgb(55, 40, 32);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(55, 40, 32);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_style(style);
}

// ── Layout helpers ──

pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(20.0).strong().color(TEXT));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
    }
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
}

pub fn section<R>(ui: &mut Ui, icon: &str, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(2.0);
    let result = Frame::group(ui.style())
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(15.0).color(ACCENT));
                ui.label(
                    RichText::new(title)
                        .size(13.0)
                        .strong()
                        .color(TEXT_SECONDARY),
                );
            });
            ui.add_space(6.0);
            add_contents(ui)
        })
        .inner;
    ui.add_space(4.0);
    result
}

pub fn section_collapsible<R>(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    default_open: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    use egui_material_icons::icons::{ICON_CHEVRON_RIGHT, ICON_EXPAND_MORE};

    ui.add_space(2.0);
    let id = ui.make_persistent_id(title);
    let mut is_open = ui
        .ctx()
        .data_mut(|data| *data.get_persisted_mut_or(id, default_open));

    let result = Frame::group(ui.style())
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let arrow = if is_open { ICON_EXPAND_MORE } else { ICON_CHEVRON_RIGHT };
            let button = egui::Button::new(
                RichText::new(format!("{arrow}  {icon}  {title}"))
                    .size(13.0)
                    .strong()
                    .color(TEXT_SECONDARY),
            )
            .frame(false)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .min_size(egui::vec2(ui.available_width(), 22.0));
            if ui.add(button).clicked() {
                is_open = !is_open;
                ui.ctx().data_mut(|data| data.insert_persisted(id, is_open));
            }

            if is_open {
                ui.add_space(6.0);
                Some(add_contents(ui))
            } else {
                None
            }
        })
        .inner;

    ui.add_space(4.0);
    result
}

pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::group(ui.style())
        .fill(SURFACE_RAISED)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents)
        .inner
}

pub fn metric_card(ui: &mut Ui, label: &str, value: &str, unit: &str) {
    card(ui, |ui| {
        ui.label(RichText::new(label).size(11.0).color(MUTED));
        ui.horizontal(|ui| {
            ui.label(RichText::new(value).size(22.0).strong().color(TEXT));
            if !unit.is_empty() {
                ui.label(RichText::new(unit).size(13.0).color(MUTED));
            }
        });
    });
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(MUTED));
}

pub fn status_badge(ui: &mut Ui, state: &ConnectionState) {
    let (dot_color, text) = match state {
        ConnectionState::Disconnected => (MUTED, "Disconnected"),
        ConnectionState::Connecting => (WARN, "Connecting"),
        ConnectionState::Connected => (OK, "Connected"),
        ConnectionState::Error(_) => (ERROR, "Error"),
    };

    let response = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, dot_color);
        ui.label(RichText::new(text).size(12.0).color(dot_color).strong());
    });

    if let Some(detail) = state.detail() {
        response.response.on_hover_text(detail);
    }
}

pub fn connection_indicator(ui: &mut Ui, device: &str, state: &ConnectionState) {
    let dot_color = match state {
        ConnectionState::Disconnected => MUTED,
        ConnectionState::Connecting => WARN,
        ConnectionState::Connected => OK,
        ConnectionState::Error(_) => ERROR,
    };

    let response = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.5, dot_color);
        ui.label(RichText::new(device).size(12.0).color(TEXT_SECONDARY));
    });

    if let Some(detail) = state.detail() {
        response.response.on_hover_text(detail);
    }
}

pub fn kv_row(ui: &mut Ui, label: &str, value: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [140.0, 18.0],
            egui::Label::new(RichText::new(label).size(12.0).color(MUTED)),
        );
        ui.label(RichText::new(value.into()).size(12.0).color(TEXT));
    });
}

pub fn danger_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ERROR).strong())
            .stroke(Stroke::new(1.0, ERROR_DIM)),
    )
}

pub fn success_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(OK).strong()).stroke(Stroke::new(1.0, OK_DIM)),
    )
}

pub fn accent_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(ACCENT).strong())
            .stroke(Stroke::new(1.0, ACCENT_DIM)),
    )
}
