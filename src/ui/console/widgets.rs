//! Small shared pieces of the new interface.

use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, EventFilter, FontId, Galley, Layout, Rangef, Rect, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::controls::{self, tip};
use super::theme::{self, MONO, UI, UI_SEMIBOLD, palette};

/// Hover text of every control that is off because its instrument is not connected.
pub const NOT_CONNECTED: &str = "Not connected";

/// Space inside a connection box at its ends, and between its parts.
const BOX_INSET: f32 = 9.0;
const BOX_GAP: f32 = 7.0;

/// The slot of the label of a key-value row of a right column.
pub(crate) const KV_LABEL: f32 = 96.0;
/// Between the label slot and the value of a key-value row.
const KV_GAP: f32 = 12.0;

/// Whether a page drawn last in the pass `shown_in` (`Context::cumulative_pass_nr`) was drawn in
/// the pass before `pass`. A page never drawn counts as drawn: its first show drops nothing.
pub fn shown_before(shown_in: Option<u64>, pass: u64) -> bool {
    shown_in.is_none_or(|last| last.checked_add(1) == Some(pass))
}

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

/// The height of `chip`, the space between its text and its edges, and the room of the dot of
/// `ChipKind::Rec` before the text.
const CHIP_HEIGHT: f32 = 18.0;
const CHIP_PADDING: f32 = 6.0;
const REC_DOT: f32 = 10.0;

/// The width `chip` takes for `chip`.
pub fn chip_width(ui: &Ui, chip: &Chip) -> f32 {
    let font = theme::font(UI_SEMIBOLD, 10.0);
    let galley = ui
        .painter()
        .layout_no_wrap(chip.text.clone(), font, palette().text);
    let lead = if chip.kind == ChipKind::Rec {
        REC_DOT
    } else {
        0.0
    };
    galley.size().x + 2.0 * CHIP_PADDING + lead
}

pub fn chip(ui: &mut Ui, chip: &Chip) {
    const HEIGHT: f32 = CHIP_HEIGHT;
    const PADDING: f32 = CHIP_PADDING;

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

/// A chip in the colours of `chip`, larger: 22 high, for the chips under a large reading. It has
/// no leading dot, also for `ChipKind::Rec`.
pub fn big_chip(ui: &mut Ui, chip: &Chip) {
    const HEIGHT: f32 = 22.0;
    const PADDING: f32 = 8.0;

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
            .layout_no_wrap(chip.text.clone(), theme::font(UI_SEMIBOLD, 11.0), text);
    let size = Vec2::new(galley.size().x + 2.0 * PADDING, HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    let text_pos = rect.left_center() + Vec2::new(PADDING, -galley.size().y / 2.0);
    ui.painter().galley(text_pos, galley, text);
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

/// `galley` vertically centred in `rect`, ending at its right edge.
pub(crate) fn paint_to(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let pos = pos2(
        rect.right() - galley.size().x,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, palette().text);
}

/// Hands out the rows of a right column from the top.
pub(crate) struct Rows {
    pub(crate) x: RangeInclusive<f32>,
    pub(crate) y: f32,
}

impl Rows {
    pub(crate) fn next(&mut self, height: f32) -> Rect {
        let rect = Rect::from_x_y_ranges(self.x.clone(), self.y..=self.y + height);
        self.y += height;
        rect
    }
}

/// The 1 px line across `x` between two sections of a right column, the upper one ending at `y`.
pub(crate) fn separator(ui: &Ui, x: Rangef, y: f32) {
    let stroke = Stroke::new(1.0, palette().line);
    ui.painter().hline(x, y - 0.5, stroke);
}

/// A section label at the left of `rect`, and `chip` at its right, registered as its name.
pub(crate) fn section_header(ui: &mut Ui, rect: Rect, label: &str, chip: Option<(&str, &Chip)>) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("side.section", label))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls::section_label(&mut child, label);
    let Some((name, chip)) = chip else {
        return;
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    self::chip(&mut child, chip);
    ui.interact(child.min_rect(), controls::id(name), Sense::hover());
}

/// A label at the left of `rect` and `value` at its right.
pub(crate) fn kv_row(ui: &Ui, rect: Rect, label: &str, value: &str, font: FontId, color: Color32) {
    let p = palette();
    let galley = controls::fitted(ui, label, theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let width = rect.width() - KV_LABEL - KV_GAP;
    let galley = controls::fitted(ui, value, font, color, width);
    paint_to(ui, rect, galley);
}

/// A key-value row whose `value` (`MONO` 12) may be cut: a text an instrument reports, a file
/// name. The value is registered as the control `name` and shows `hover` on hover.
pub(crate) fn cut_row(
    ui: &Ui,
    rect: Rect,
    name: &str,
    label: &str,
    value: &str,
    hover: Option<&str>,
    color: Color32,
) {
    let p = palette();
    let galley = controls::fitted(ui, label, theme::font(UI, 12.0), p.text3, KV_LABEL);
    paint_from(ui, rect, galley);
    let value_rect = Rect::from_x_y_ranges(
        rect.left() + KV_LABEL + KV_GAP..=rect.right(),
        rect.y_range(),
    );
    let font = theme::font(MONO, 12.0);
    let galley = controls::cut(ui, value, font, color, value_rect.width());
    paint_to(ui, value_rect, galley);
    let id = controls::id(name);
    ui.interact(value_rect, id, Sense::hover());
    tip(ui, &[id], hover);
}

/// The part of an error text a person can act on, which a tab and a page header show first: for
/// "<what>: <cause>" the cause after the last ": ", else the whole text.
pub fn error_cause(message: &str) -> &str {
    match message.rsplit_once(": ") {
        Some((_, cause)) if !cause.trim().is_empty() => cause,
        _ => message,
    }
}

/// The connection box of a page header in `rect`, registered as the control `name`: `dot`, the
/// `state` and the `detail` (a port, a USB ID, the cause of an error), which may be cut. The box's
/// hover text is `whole`: the detail, or the whole error text whose cause the detail is. An empty
/// `detail` is left out, and an empty `whole` gives no hover text.
pub fn connection_box(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    dot: Dot,
    state: &str,
    detail: &str,
    whole: &str,
) {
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
        (!whole.is_empty()).then_some(whole),
    );
}

/// `galley` as the next item of `ui`.
fn place(ui: &mut Ui, galley: Arc<Galley>) {
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, palette().text);
}

/// While `button` is pressed, the field `id` keeps the keyboard if it had it
/// in the frame before: the press takes the focus away from the field, and
/// on release the lock of `keep_keyboard` only takes if the field still had
/// the focus in the frame before.
pub fn hold_keyboard_while_pressed(ui: &Ui, button: &egui::Response, id: egui::Id) {
    if button.is_pointer_button_down_on() && ui.memory(|memory| memory.had_focus_last_frame(id)) {
        keep_keyboard(ui, id);
    }
}

/// Give the keyboard to the field `id` and keep the arrow keys in it.
/// egui creates the focus without a key filter, and the field only sets its
/// own in the next frame; without the lock an arrow key in between would move
/// the focus to another control. The lock takes only if the field had the
/// focus in the frame before: after Enter, and after a click on Query or Send
/// started while the field had the focus (`hold_keyboard_while_pressed`). In
/// the drawer's first frame the field sets it one frame later.
pub fn keep_keyboard(ui: &Ui, id: egui::Id) {
    let filter = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| {
        memory.request_focus(id);
        memory.set_focus_lock_filter(id, filter);
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui::Rect;

    use super::{Chip, ChipKind, big_chip, chip, error_cause, shown_before};
    use crate::ui::console::testing::Stage;

    #[test]
    fn a_big_chip_is_22_high_and_wider_than_a_chip() {
        let stage = Stage::new([Rect::NOTHING; 2], |ui, rects| {
            let shown = Chip {
                text: "DC VOLTAGE".to_string(),
                kind: ChipKind::Neutral,
            };
            rects[0] = ui.scope(|ui| chip(ui, &shown)).response.rect;
            rects[1] = ui.scope(|ui| big_chip(ui, &shown)).response.rect;
        });
        let [small, big] = stage.state;
        assert_eq!((small.height(), big.height()), (18.0, 22.0));
        assert!(big.width() > small.width(), "{big:?} next to {small:?}");
    }

    #[test]
    fn the_cause_of_an_error_is_the_part_after_the_last_colon() {
        let open = "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
        assert_eq!(error_cause(open), "No such file or directory (os error 2)");
        let refused = "connection failed: scope.local:5025: Connection refused (os error 61)";
        assert_eq!(error_cause(refused), "Connection refused (os error 61)");
        assert_eq!(error_cause("no answer"), "no answer");
        assert_eq!(error_cause("Error: "), "Error: ");
        // A serial port that is gone: the cause has no ": " of its own and stays whole.
        let gone = "serial I/O failed: the port is gone (No such device or address)";
        assert_eq!(
            error_cause(gone),
            "the port is gone (No such device or address)"
        );
    }

    #[test]
    fn a_page_was_shown_before_only_in_the_pass_right_before() {
        assert!(shown_before(None, 0), "never shown: the first show");
        assert!(shown_before(None, 7));
        assert!(shown_before(Some(7), 8));
        assert!(!shown_before(Some(7), 9), "pass 8 showed something else");
        assert!(!shown_before(Some(7), 7));
        assert!(!shown_before(Some(8), 7));
        assert!(!shown_before(Some(u64::MAX), 0), "no wrap at the end");
    }
}
