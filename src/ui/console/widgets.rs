//! Small shared pieces of the new interface.

use eframe::egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
    UiBuilder, Vec2,
};

use super::controls;
use super::theme::{self, UI_SEMIBOLD, palette};

/// Connection state of an instrument, drawn as a dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    Off,
    Busy,
    Ok,
    Error,
}

/// Meaning of a state chip; it decides the colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipKind {
    Ok,
    /// Filled: something is live (an output that is on).
    OkSolid,
    Warn,
    Bad,
    /// Recording; drawn with a leading dot.
    Rec,
    Neutral,
}

/// A short, non-interactive state label such as `RUN`, `CC` or `ON`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub text: String,
    pub kind: ChipKind,
}

pub fn dot(ui: &mut Ui, dot: Dot) {
    let p = palette();
    let color = match dot {
        Dot::Off => p.text3,
        Dot::Busy => p.warn,
        Dot::Ok => p.ok,
        Dot::Error => p.bad,
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn chip(ui: &mut Ui, chip: &Chip) {
    const HEIGHT: f32 = 18.0;
    const PADDING: f32 = 6.0;
    const REC_DOT: f32 = 10.0;

    let p = palette();
    let (text, fill) = match chip.kind {
        ChipKind::Ok => (p.ok, p.ok_bg),
        ChipKind::OkSolid => (p.ok_ink, p.ok),
        ChipKind::Warn => (p.warn, p.warn_bg),
        ChipKind::Bad | ChipKind::Rec => (p.bad, p.bad_bg),
        ChipKind::Neutral => (p.text2, p.bg3),
    };
    let galley =
        ui.painter()
            .layout_no_wrap(chip.text.clone(), theme::font(UI_SEMIBOLD, 10.0), text);
    let lead = if chip.kind == ChipKind::Rec {
        REC_DOT
    } else {
        0.0
    };
    let size = Vec2::new(galley.size().x + 2.0 * PADDING + lead, HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    if lead > 0.0 {
        let center = rect.left_center() + Vec2::new(PADDING + 3.0, 0.0);
        painter.circle_filled(center, 3.0, text);
    }
    let text_pos = rect.left_center() + Vec2::new(PADDING + lead, -galley.size().y / 2.0);
    painter.galley(text_pos, galley, text);
}

/// A fixed card: a framed area with an icon and a title above its content.
/// It takes the full available width and cannot be moved, resized or
/// collapsed.
pub fn pinned_card(ui: &mut Ui, icon: &str, title: &str, add_contents: impl FnOnce(&mut Ui)) {
    let p = palette();
    Frame::new()
        .fill(p.bg2)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(14.0).color(p.text2));
                ui.label(
                    RichText::new(title)
                        .font(theme::font(UI_SEMIBOLD, 12.5))
                        .color(p.text),
                );
            });
            ui.add_space(6.0);
            add_contents(ui);
        });
}

/// Which edges of a region carry a 1 px separator line.
#[derive(Clone, Copy, Default)]
pub struct Edges {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
}

/// One region of a page: its background and separator lines, registered as
/// the control `name` (`"scope.region.toolbar"`), and `add_contents` in a
/// child `Ui` whose max rect and clip rect are `rect`.
pub fn region(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    fill: Color32,
    edges: Edges,
    add_contents: impl FnOnce(&mut Ui),
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.interact(rect, controls::id(name), Sense::hover());

    let painter = child.painter();
    painter.rect_filled(rect, 0.0, fill);
    let stroke = Stroke::new(1.0, palette().line);
    if edges.top {
        painter.hline(rect.x_range(), rect.top() + 0.5, stroke);
    }
    if edges.bottom {
        painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
    }
    if edges.left {
        painter.vline(rect.left() + 0.5, rect.y_range(), stroke);
    }

    add_contents(&mut child);
}

/// A child `Ui` of `rect` for one control, laid out left to right and
/// vertically centred, disabled unless `enabled`. A disabled `Ui` also
/// paints faded.
pub fn slot(
    ui: &mut Ui,
    rect: Rect,
    salt: impl std::hash::Hash,
    enabled: bool,
    add: impl FnOnce(&mut Ui),
) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(salt)
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    if !enabled {
        child.disable();
    }
    add(&mut child);
}
