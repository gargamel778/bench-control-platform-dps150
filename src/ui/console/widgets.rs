//! Small shared pieces of the new interface.

use std::sync::Arc;

use eframe::egui::{
    Align, Color32, CornerRadius, Galley, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, pos2, vec2,
};

use super::controls::{self, tip};
use super::theme::{self, MONO, UI, UI_SEMIBOLD, palette};

/// Hover text of every control that is off because its instrument is not connected.
pub const NOT_CONNECTED: &str = "Not connected";

/// Space inside a connection box at its ends, and between its parts.
const BOX_INSET: f32 = 9.0;
const BOX_GAP: f32 = 7.0;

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

/// `galley` vertically centred in `rect`, from its left edge.
pub(crate) fn paint_from(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, palette().text);
}

/// The connection box of a page header in `rect`, registered as the control `name`: `dot`, the
/// `state` and the `detail` (a port, a USB ID, an error text), which may be cut and shows in full
/// on hover. An empty `detail` is left out.
pub fn connection_box(ui: &mut Ui, rect: Rect, name: &str, dot: Dot, state: &str, detail: &str) {
    let p = palette();
    ui.interact(rect, controls::id(name), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        p.bg2,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    slot(
        ui,
        rect.shrink2(vec2(BOX_INSET, 0.0)),
        name,
        true,
        |inner| {
            inner.spacing_mut().item_spacing.x = 0.0;
            self::dot(inner, dot);
            inner.add_space(BOX_GAP);
            let font = theme::font(UI, 12.0);
            let state = controls::fitted(inner, state, font, p.text, inner.available_width());
            place(inner, state);
            if !detail.is_empty() {
                inner.add_space(BOX_GAP);
                let font = theme::font(MONO, 11.5);
                let width = inner.available_width();
                place(inner, controls::cut(inner, detail, font, p.text2, width));
            }
        },
    );
    tip(
        ui,
        &[controls::id(name)],
        (!detail.is_empty()).then_some(detail),
    );
}

/// `galley` as the next item of `ui`.
fn place(ui: &mut Ui, galley: Arc<Galley>) {
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, palette().text);
}
