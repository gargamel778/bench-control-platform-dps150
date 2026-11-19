//! Named, fixed-size controls of the new interface. Each control takes
//! exactly its size, whatever its text, and has a name: its egui id is
//! `id(name)`, so a test can find, measure and click it. Texts are drawn
//! through `fitted`, which records in tests every text it had to cut.

use std::sync::Arc;

use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, AboveOrBelow, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Galley, Key,
    Layout, Margin, PopupCloseBehavior, Pos2, Rangef, Rect, Response, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};
use egui_material_icons::icons::{ICON_ADD, ICON_CHECK, ICON_EXPAND_MORE, ICON_REMOVE};

use super::format::digit_size;
use super::theme::{self, ICONS, MONO, MONO_SEMIBOLD, UI, UI_MEDIUM, UI_SEMIBOLD, palette};

/// Height of a menu row.
const MENU_ROW: f32 = 24.0;
/// A menu list higher than this scrolls.
const MENU_MAX_HEIGHT: f32 = 264.0;
/// A held stepper button repeats after this many seconds ...
const REPEAT_DELAY: f64 = 0.4;
/// ... and then every this many seconds.
const REPEAT_INTERVAL: f64 = 0.1;

/// The egui id of the control called `name`. Parts of a control have the
/// ids `id(name).with("minus")`, `.with("plus")`, `.with("value")`, `.with("edit")`;
/// segments, tabs and menu rows have `id(name).with(index)` with a `usize` index.
pub fn id(name: &str) -> egui::Id {
    #[cfg(test)]
    NAMES.with_borrow_mut(|names| {
        if !names.contains(name) {
            names.insert(name.to_owned());
        }
    });
    egui::Id::new(name)
}

/// The ids of the parts of the stepper `name`.
pub fn stepper_parts(name: &str) -> [egui::Id; 3] {
    ["minus", "plus", "value"].map(|part| id(name).with(part))
}

/// The ids of the first `count` segments of the segmented control `name`.
pub fn segment_ids(name: &str, count: usize) -> Vec<egui::Id> {
    (0..count).map(|index| id(name).with(index)).collect()
}

/// `text` as the hover text of the widgets `ids` drawn this frame, also while
/// they are disabled.
pub fn tip(ui: &Ui, ids: &[egui::Id], text: Option<&str>) {
    let Some(text) = text else {
        return;
    };
    for id in ids {
        #[cfg(test)]
        if ui
            .ctx()
            .viewport(|viewport| viewport.this_pass.widgets.get(*id).is_none())
        {
            let name = name_of(*id).unwrap_or_else(|| format!("{id:?}"));
            UNTIPPED.with_borrow_mut(|names| names.push(name));
        }
        let Some(response) = ui.ctx().read_response(*id) else {
            continue;
        };
        if response.enabled() {
            response.on_hover_text(text);
        } else {
            response.on_disabled_hover_text(text);
        }
    }
}

/// A value being typed. The page keeps one: `ScopeUi::edit: Option<Edit>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub name: String,
    pub text: String,
    /// Enter was pressed on text that did not parse.
    pub invalid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    Selected,
    /// Red: a button that ends something ("Stop recording").
    Danger,
    /// Amber: a button armed by a first click that acts on the second ("Click again").
    Armed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipLook {
    Solid,
    Outline,
    Off,
}

/// Content of a segment: a text, or something painted into its rect in the
/// given color.
pub enum Seg<'a> {
    Text(&'a str),
    Paint(&'a dyn Fn(&egui::Painter, Rect, Color32)),
}

/// A value that can be stepped or typed.
pub struct ValueSpec<'a> {
    /// What is shown: "200 us/div".
    pub text: &'a str,
    /// What the field starts with: "200 us".
    pub edit_text: &'a str,
    /// Not confirmed by the scope yet: amber.
    pub pending: bool,
    pub parse: &'a dyn Fn(&str) -> Option<f64>,
}

/// What a stepper reports in a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stepped {
    None,
    Step(i32),
    Value(f64),
}

#[cfg(test)]
thread_local! {
    static CLIPPED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static ACTIVATED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static UNTIPPED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static NAMES: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// The name of the control whose id, or the id of one of its parts,
/// segments, tabs or menu rows, is `widget`; among the names `id` was asked
/// for on this thread.
#[cfg(test)]
pub(crate) fn name_of(widget: egui::Id) -> Option<String> {
    NAMES.with_borrow(|names| {
        names
            .iter()
            .find(|name| {
                let base = egui::Id::new(name.as_str());
                base == widget
                    || ["minus", "plus", "value", "edit", "popup"]
                        .iter()
                        .any(|part| base.with(part) == widget)
                    || (0..64usize).any(|index| base.with(index) == widget)
            })
            .cloned()
    })
}

/// Texts `fitted` had to cut on this thread since the last call.
#[cfg(test)]
pub(crate) fn take_clipped() -> Vec<String> {
    CLIPPED.with_borrow_mut(std::mem::take)
}

/// Controls (or parts) `tip` was asked to give a hover text but that were not
/// drawn in that frame, on this thread since the last call: by name where
/// `id` knows it, else the egui id.
#[cfg(test)]
pub(crate) fn take_untipped() -> Vec<String> {
    UNTIPPED.with_borrow_mut(std::mem::take)
}

/// Names of the controls that reported something on this thread since the
/// last call.
#[cfg(test)]
pub(crate) fn take_activated() -> Vec<String> {
    ACTIVATED.with_borrow_mut(std::mem::take)
}

#[cfg_attr(not(test), allow(unused_variables))]
fn activated(name: &str) {
    #[cfg(test)]
    ACTIVATED.with_borrow_mut(|names| names.push(name.to_owned()));
}

#[cfg_attr(not(test), allow(unused_variables))]
fn record_cut(text: &str, galley: &Galley) {
    #[cfg(test)]
    if galley.elided {
        CLIPPED.with_borrow_mut(|texts| texts.push(text.to_owned()));
    }
}

fn layout(ui: &Ui, text: &str, format: TextFormat, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.fonts(|fonts| fonts.layout_job(job))
}

/// `text` in one line of at most `width`, cut with egui's truncation mark if
/// it is wider. A cut is recorded in tests: a fixed slot must be wide enough
/// for every realistic value.
pub fn fitted(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    fitted_format(ui, text, TextFormat::simple(font, color), width)
}

/// As `fitted`, with a whole `TextFormat` (letter spacing). A cut is recorded in tests.
pub fn fitted_format(ui: &Ui, text: &str, format: TextFormat, width: f32) -> Arc<Galley> {
    let galley = layout(ui, text, format, width);
    record_cut(text, &galley);
    galley
}

/// As `fitted`, for free text that may be cut (an error text, an unknown state). Not recorded.
pub fn cut(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    layout(ui, text, TextFormat::simple(font, color), width)
}

/// Width of `text` in one line, rounded up to whole points.
fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER))
        .size()
        .x
        .ceil()
}

/// The distance from the top of `galley` to the baseline of its first row.
pub fn ascent(galley: &Galley) -> f32 {
    galley.rows.first().map_or(galley.size().y, |row| {
        row.rect.top()
            + row
                .glyphs
                .first()
                .map_or(row.rect.height(), |g| g.font_ascent)
    })
}

/// Between the slot of a reading's large digits and its unit.
const UNIT_GAP: f32 = 8.0;
/// Letter spacing of a reading's large digits, times their size.
const DIGIT_SPACING: f32 = -0.03;

/// The large digits of a reading and their unit: the size of the digits and the width of their
/// slot, the size of the unit and the width of its slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigitSlot {
    pub size: f32,
    pub width: f32,
    pub unit_size: f32,
    pub unit_width: f32,
}

impl DigitSlot {
    /// From the left edge of the digits' slot to the right edge of the unit's slot.
    pub fn span(&self) -> f32 {
        self.width + UNIT_GAP + self.unit_width
    }
}

/// One line of the digit font (`MONO_SEMIBOLD` at `size`) centred in the number row `row`: its
/// vertical range and its baseline. A reading drawn smaller on that baseline stays inside the line.
pub fn digit_line(ui: &Ui, row: Rangef, size: f32) -> (Rangef, f32) {
    let font = theme::font(MONO_SEMIBOLD, size);
    let zero = ui.fonts(|fonts| fonts.layout_no_wrap("0".to_owned(), font, Color32::PLACEHOLDER));
    let top = row.center() - zero.size().y / 2.0;
    (Rangef::new(top, top + zero.size().y), top + ascent(&zero))
}

/// The large `digits` of a reading in `color`, right-aligned in the slot of `slot` that starts at
/// `at.x`, smaller if they have more than `slot_chars` characters (`format::digit_size`); `unit`
/// after the slot in `text3`. Both with the baseline of their first row on `at.y`. A cut is
/// recorded in tests.
pub fn digits_and_unit(
    ui: &Ui,
    at: Pos2,
    slot: &DigitSlot,
    slot_chars: usize,
    digits: &str,
    unit: &str,
    color: Color32,
) {
    let size = digit_size(slot.size, slot_chars, digits.chars().count());
    let mut digits_format = TextFormat::simple(theme::font(MONO_SEMIBOLD, size), color);
    digits_format.extra_letter_spacing = DIGIT_SPACING * size;
    let galley = fitted_format(ui, digits, digits_format, slot.width);
    let pos = pos2(at.x + slot.width - galley.size().x, at.y - ascent(&galley));
    ui.painter().galley(pos, galley, color);

    let text3 = palette().text3;
    let font = theme::font(MONO, slot.unit_size);
    let unit = fitted(ui, unit, font, text3, slot.unit_width);
    let pos = pos2(at.x + slot.width + UNIT_GAP, at.y - ascent(&unit));
    ui.painter().galley(pos, unit, text3);
}

/// Steps a held stepper button owes after `held_seconds`.
pub fn repeats_due(held_seconds: f64) -> u32 {
    if held_seconds < REPEAT_DELAY {
        return 0;
    }
    // The epsilon keeps 0.65 s at three steps despite the float division.
    ((held_seconds - REPEAT_DELAY) / REPEAT_INTERVAL + 1e-9).floor() as u32 + 1
}

fn paint_centered(ui: &Ui, rect: Rect, galley: Arc<Galley>) {
    let pos = rect.center() - galley.size() / 2.0;
    ui.painter().galley(pos, galley, Color32::PLACEHOLDER);
}

/// `galley` vertically centred, starting at `x`.
fn paint_from(ui: &Ui, rect: Rect, x: f32, galley: Arc<Galley>) {
    let pos = pos2(x, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, Color32::PLACEHOLDER);
}

/// `galley` vertically centred, ending at `x`.
fn paint_to(ui: &Ui, rect: Rect, x: f32, galley: Arc<Galley>) {
    let pos = pos2(x - galley.size().x, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, Color32::PLACEHOLDER);
}

fn pointing(response: Response) -> Response {
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Takes `size` and senses clicks on all of it under `id(name)`.
fn clickable(ui: &mut Ui, name: &str, size: Vec2) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = pointing(ui.interact(rect, id(name), Sense::CLICK));
    (rect, response)
}

/// As `clickable`, and a click is recorded as a report.
fn simple(ui: &mut Ui, name: &str, size: Vec2) -> (Rect, Response) {
    let (rect, response) = clickable(ui, name, size);
    if response.clicked() {
        activated(name);
    }
    (rect, response)
}

/// Takes `size` and registers it under `id(name)` for its parts to sit on.
fn with_parts(ui: &mut Ui, name: &str, size: Vec2) -> Rect {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.interact(rect, id(name), Sense::hover());
    rect
}

/// Paints the frame of a button and returns its text color.
fn paint_button(ui: &Ui, rect: Rect, response: &Response, look: Look, radius: u8) -> Color32 {
    let p = palette();
    let (fill, stroke, text) = match look {
        Look::Plain if response.hovered() => (p.bg3, p.line, p.text),
        Look::Plain => (p.bg2, p.line, p.text),
        Look::Selected => (p.sel_bg, p.sel_line, p.sel_text),
        Look::Danger => (p.bad_bg, p.bad_line, p.bad),
        Look::Armed => (p.warn_bg, p.warn, p.warn),
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    text
}

pub fn button(ui: &mut Ui, name: &str, text: &str, width: f32, look: Look) -> Response {
    let (rect, response) = simple(ui, name, vec2(width, 26.0));
    let color = paint_button(ui, rect, &response, look, 6);
    let galley = fitted(ui, text, theme::font(UI_MEDIUM, 12.0), color, width - 8.0);
    paint_centered(ui, rect, galley);
    response
}

pub fn small_button(ui: &mut Ui, name: &str, text: &str, width: f32) -> Response {
    small_button_look(ui, name, text, width, Look::Plain)
}

/// A small button in `look`: 22 high, `width` wide.
pub fn small_button_look(ui: &mut Ui, name: &str, text: &str, width: f32, look: Look) -> Response {
    let (rect, response) = simple(ui, name, vec2(width, 22.0));
    let color = paint_button(ui, rect, &response, look, 5);
    let galley = fitted(ui, text, theme::font(UI_MEDIUM, 11.0), color, width - 8.0);
    paint_centered(ui, rect, galley);
    response
}

pub fn icon_button(ui: &mut Ui, name: &str, icon: &str, selected: bool) -> Response {
    let (rect, response) = simple(ui, name, Vec2::splat(26.0));
    let look = if selected {
        Look::Selected
    } else {
        Look::Plain
    };
    let color = paint_button(ui, rect, &response, look, 6);
    let galley = fitted(ui, icon, theme::font(ICONS, 16.0), color, 24.0);
    paint_centered(ui, rect, galley);
    response
}

/// A 22 x 22 button with an icon, as next to a stepper.
pub fn mini_button(ui: &mut Ui, name: &str, icon: &str, look: Look) -> Response {
    let (rect, response) = simple(ui, name, Vec2::splat(22.0));
    let color = paint_button(ui, rect, &response, look, 5);
    let galley = fitted(ui, icon, theme::font(ICONS, 14.0), color, 20.0);
    paint_centered(ui, rect, galley);
    response
}

/// With a label the label is part of the switch; with "" it is the bare 28 x 16 switch.
pub fn switch(ui: &mut Ui, name: &str, label: &str, on: bool) -> Response {
    let p = palette();
    let font = theme::font(UI, 12.0);
    let label_width = if label.is_empty() {
        0.0
    } else {
        text_width(ui, label, font.clone())
    };
    let size = if label.is_empty() {
        vec2(28.0, 16.0)
    } else {
        vec2(28.0 + 6.0 + label_width, 26.0)
    };
    let (rect, response) = simple(ui, name, size);

    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(28.0, 16.0));
    let (fill, knob, knob_x) = if on {
        (p.ok, Color32::WHITE, track.right() - 8.0)
    } else {
        (p.bg4, p.text3, track.left() + 8.0)
    };
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(8), fill);
    painter.circle_filled(pos2(knob_x, track.center().y), 6.0, knob);
    if !label.is_empty() {
        let galley = fitted(ui, label, font, p.text2, label_width);
        paint_from(ui, rect, track.right() + 6.0, galley);
    }
    response
}

pub fn toggle(ui: &mut Ui, name: &str, text: &str, width: f32, on: bool) -> Response {
    let p = palette();
    let (rect, response) = simple(ui, name, vec2(width, 18.0));
    let (fill, stroke, color) = if on {
        (p.sel_bg, p.sel_line, p.sel_text)
    } else {
        (Color32::TRANSPARENT, p.line, p.text3)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let galley = fitted(ui, text, theme::font(UI_MEDIUM, 10.5), color, width - 8.0);
    paint_centered(ui, rect, galley);
    response
}

pub fn checkbox(ui: &mut Ui, name: &str, text: &str, checked: bool) -> Response {
    let p = palette();
    let font = theme::font(UI, 11.5);
    let label_width = text_width(ui, text, font.clone());
    let (rect, response) = simple(ui, name, vec2(13.0 + 6.0 + label_width, 18.0));

    let check = Rect::from_min_size(pos2(rect.left(), rect.center().y - 6.5), Vec2::splat(13.0));
    if checked {
        ui.painter()
            .rect_filled(check, CornerRadius::same(3), p.accent);
        let mark = fitted(ui, ICON_CHECK, theme::font(ICONS, 12.0), p.accent_ink, 13.0);
        paint_centered(ui, check, mark);
    } else {
        ui.painter().rect(
            check,
            CornerRadius::same(3),
            p.bg0,
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
    }
    let galley = fitted(ui, text, font, p.text2, label_width);
    paint_from(ui, rect, check.right() + 6.0, galley);
    response
}

pub fn channel_chip(
    ui: &mut Ui,
    name: &str,
    text: &str,
    color: Color32,
    look: ChipLook,
) -> Response {
    let p = palette();
    let (rect, response) = simple(ui, name, vec2(31.0, 18.0));
    let (fill, stroke, ink) = match look {
        ChipLook::Solid => (color, Color32::TRANSPARENT, p.bg0),
        ChipLook::Outline => (Color32::TRANSPARENT, color, color),
        ChipLook::Off => (p.bg3, Color32::TRANSPARENT, p.text3),
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let galley = fitted(ui, text, theme::font(MONO_SEMIBOLD, 10.5), ink, 31.0 - 8.0);
    paint_centered(ui, rect, galley);
    response
}

/// `segments`: width and content of each. Returns the segment clicked this frame.
pub fn segmented(
    ui: &mut Ui,
    name: &str,
    segments: &[(f32, Seg<'_>)],
    selected: Option<usize>,
    small: bool,
) -> Option<usize> {
    let p = palette();
    let (height, radius, size) = if small {
        (20.0, 5, 10.5)
    } else {
        (26.0, 6, 11.5)
    };
    let total = segments.iter().map(|(width, _)| width).sum();
    let rect = with_parts(ui, name, vec2(total, height));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius), p.bg2);

    let last = segments.len().saturating_sub(1);
    let mut picked = None;
    let mut x = rect.left();
    for (index, (width, content)) in segments.iter().enumerate() {
        let segment = Rect::from_min_size(pos2(x, rect.top()), vec2(*width, height));
        x += width;
        let response = pointing(ui.interact(segment, id(name).with(index), Sense::CLICK));
        if response.clicked() {
            picked = Some(index);
        }

        let is_selected = selected == Some(index);
        let fill = if is_selected {
            p.sel_bg
        } else if response.hovered() {
            p.bg3
        } else {
            Color32::TRANSPARENT
        };
        let outer = |at_end: bool| if at_end { radius } else { 0 };
        let corners = CornerRadius {
            nw: outer(index == 0),
            sw: outer(index == 0),
            ne: outer(index == last),
            se: outer(index == last),
        };
        ui.painter().rect_filled(segment, corners, fill);
        if index > 0 {
            let divider = Rect::from_min_size(segment.min, vec2(1.0, height));
            ui.painter().rect_filled(divider, 0, p.line);
        }

        let color = if is_selected { p.sel_text } else { p.text2 };
        match content {
            Seg::Text(text) => {
                let font = theme::font(UI_MEDIUM, size);
                let galley = fitted(ui, text, font, color, width - 8.0);
                paint_centered(ui, segment, galley);
            }
            Seg::Paint(paint) => paint(ui.painter(), segment, color),
        }
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    if picked.is_some() {
        activated(name);
    }
    picked
}

pub fn tabs(ui: &mut Ui, name: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let p = palette();
    let font = theme::font(UI, 12.0);
    let rect = with_parts(ui, name, vec2(ui.available_width(), 32.0));
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.line),
    );

    let mut picked = None;
    let mut x = rect.left();
    for (index, label) in labels.iter().enumerate() {
        let label_width = text_width(ui, label, font.clone());
        let tab = Rect::from_min_size(pos2(x, rect.top()), vec2(label_width + 20.0, 32.0));
        x = tab.right();
        let response = pointing(ui.interact(tab, id(name).with(index), Sense::CLICK));
        if response.clicked() {
            picked = Some(index);
        }

        let color = if index == selected {
            let line = Rect::from_min_max(pos2(tab.left(), tab.bottom() - 2.0), tab.max);
            ui.painter().rect_filled(line, 0, p.accent);
            p.text
        } else if response.hovered() {
            p.text2
        } else {
            p.text3
        };
        let galley = fitted(ui, label, font.clone(), color, label_width);
        paint_centered(ui, tab, galley);
    }
    if picked.is_some() {
        activated(name);
    }
    picked
}

/// A popup list below `anchor`; a click on the anchor opens and closes it. Returns the row picked this frame.
pub fn menu(
    ui: &mut Ui,
    name: &str,
    anchor: &Response,
    rows: &[String],
    selected: Option<usize>,
) -> Option<usize> {
    let popup = id(name).with("popup");
    if !ui.is_enabled() {
        if ui.memory(|memory| memory.is_popup_open(popup)) {
            ui.memory_mut(|memory| memory.close_popup());
        }
        return None;
    }
    if anchor.clicked() {
        ui.memory_mut(|memory| memory.toggle_popup(popup));
    }

    let p = palette();
    let font = theme::font(UI_MEDIUM, 12.0);
    let margin = Frame::popup(ui.style()).total_margin().sum();
    let widest = rows
        .iter()
        .map(|row| text_width(ui, row, font.clone()))
        .fold(0.0, f32::max);
    let row_width = (widest + 18.0).max(anchor.rect.width() - margin.x);
    let list_height = rows.len() as f32 * MENU_ROW;
    let room_below = ui.ctx().screen_rect().bottom() - anchor.rect.bottom();
    let side = if list_height.min(MENU_MAX_HEIGHT) + margin.y > room_below {
        AboveOrBelow::Above
    } else {
        AboveOrBelow::Below
    };

    let draw_rows = |ui: &mut Ui| {
        let mut picked = None;
        for (index, row) in rows.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(row_width, MENU_ROW), Sense::hover());
            let response = pointing(ui.interact(rect, id(name).with(index), Sense::CLICK));
            if response.clicked() {
                picked = Some(index);
            }
            let is_selected = selected == Some(index);
            let fill = if is_selected {
                p.sel_bg
            } else if response.hovered() {
                p.bg3
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
            let color = if is_selected { p.sel_text } else { p.text };
            let galley = fitted(ui, row, font.clone(), color, row_width - 18.0);
            paint_from(ui, rect, rect.left() + 9.0, galley);
        }
        picked
    };
    let picked = egui::popup::popup_above_or_below_widget(
        ui,
        popup,
        anchor,
        side,
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if list_height > MENU_MAX_HEIGHT {
                ScrollArea::vertical()
                    .max_height(MENU_MAX_HEIGHT)
                    .show(ui, draw_rows)
                    .inner
            } else {
                draw_rows(ui)
            }
        },
    )
    .flatten();
    if picked.is_some() {
        ui.memory_mut(|memory| memory.close_popup());
        activated(name);
    }
    picked
}

/// A button of fixed width with the current text and a `menu`.
pub fn dropdown(
    ui: &mut Ui,
    name: &str,
    text: &str,
    width: f32,
    rows: &[String],
    selected: Option<usize>,
) -> Option<usize> {
    let p = palette();
    let (rect, response) = clickable(ui, name, vec2(width, 26.0));
    let fill = if response.hovered() { p.bg3 } else { p.bg2 };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        fill,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    let galley = fitted(ui, text, theme::font(UI_MEDIUM, 12.0), p.text, width - 29.0);
    paint_from(ui, rect, rect.left() + 9.0, galley);
    let icon = fitted(
        ui,
        ICON_EXPAND_MORE,
        theme::font(ICONS, 14.0),
        p.text3,
        14.0,
    );
    paint_to(ui, rect, rect.right() - 7.0, icon);
    menu(ui, name, &response, rows, selected)
}

/// The height of `chip_menu`, that of `widgets::big_chip`.
const CHIP_MENU_HEIGHT: f32 = 22.0;
/// From the chip's left edge to its text, as in `widgets::big_chip`.
const CHIP_MENU_PAD: f32 = 8.0;
/// Between the text and the expand mark, and from the mark to the right edge.
const CHIP_MENU_MARK_GAP: f32 = 4.0;
const CHIP_MENU_MARK_PAD: f32 = 5.0;
/// The width of the expand mark.
const CHIP_MENU_MARK: f32 = 14.0;

/// A chip under a large reading that opens a list: 22 high in the shape of `widgets::big_chip`
/// with the expand mark of `dropdown` at its right, as wide as its text and the mark. `text2` on
/// `bg3`, on `bg4` while hovered, and in no state amber: it shows what the instrument reports. A
/// click opens `menu` with `rows` and `selected`; returns the row picked this frame. Its id is
/// `id(name)`, its rows `id(name).with(index)`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the multimeter's band is its first caller")
)]
pub fn chip_menu(
    ui: &mut Ui,
    name: &str,
    text: &str,
    rows: &[String],
    selected: Option<usize>,
) -> Option<usize> {
    let p = palette();
    let font = theme::font(UI_SEMIBOLD, 11.0);
    let text_slot = text_width(ui, text, font.clone());
    let width =
        CHIP_MENU_PAD + text_slot + CHIP_MENU_MARK_GAP + CHIP_MENU_MARK + CHIP_MENU_MARK_PAD;
    let (rect, response) = clickable(ui, name, vec2(width, CHIP_MENU_HEIGHT));
    let fill = if response.hovered() { p.bg4 } else { p.bg3 };
    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    let galley = fitted(ui, text, font, p.text2, text_slot);
    paint_from(ui, rect, rect.left() + CHIP_MENU_PAD, galley);
    let mark = fitted(
        ui,
        ICON_EXPAND_MORE,
        theme::font(ICONS, 14.0),
        p.text3,
        CHIP_MENU_MARK,
    );
    paint_to(ui, rect, rect.right() - CHIP_MENU_MARK_PAD, mark);
    menu(ui, name, &response, rows, selected)
}

/// Opens the list of the menu `name`, as a click on its anchor does; for a demo state.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the multimeter's band is its first caller")
)]
pub fn open_menu(ui: &Ui, name: &str) {
    let popup = id(name).with("popup");
    ui.memory_mut(|memory| memory.open_popup(popup));
}

fn is_open(edit: &Option<Edit>, name: &str) -> bool {
    edit.as_ref().is_some_and(|edit| edit.name == name)
}

/// Turns the value of the control `name` into a text field from the next frame on.
fn open(ui: &Ui, name: &str, text: &str, edit: &mut Option<Edit>) {
    *edit = Some(Edit {
        name: name.to_owned(),
        text: text.to_owned(),
        invalid: false,
    });
    let fresh = id(name).with("edit").with("fresh");
    ui.data_mut(|data| data.insert_temp(fresh, true));
    activated(name);
}

/// Auto ids `open_field` takes from its `Ui`. A closed field skips as many,
/// so the widgets after it keep their ids when it opens or closes.
const OPEN_FIELD_AUTO_IDS: usize = 1;

/// The open text field of the control `name` in `rect`. Returns the value
/// applied this frame. It decides from the keys and the pointer alone, not
/// from egui's focus: Escape closes, Enter applies or marks the text (and
/// closes without applying anything while it is still `value.edit_text`), a
/// press outside closes.
fn open_field(
    ui: &mut Ui,
    name: &str,
    rect: Rect,
    font: FontId,
    align: Align,
    value: &ValueSpec<'_>,
    edit: &mut Option<Edit>,
) -> Option<f64> {
    let p = palette();
    let field = id(name).with("edit");
    let typing = edit.as_mut().filter(|edit| edit.name == name)?;
    let (escape, enter, pressed_at) = ui.input(|input| {
        let pressed = input.pointer.any_pressed();
        (
            input.key_pressed(Key::Escape),
            input.key_pressed(Key::Enter),
            input.pointer.interact_pos().filter(|_| pressed),
        )
    });

    let stroke = if typing.invalid { p.bad } else { p.accent };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        p.bg0,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let fresh = field.with("fresh");
    if ui.data_mut(|data| data.remove_temp::<bool>(fresh)) == Some(true) {
        // All text selected, so typing replaces it.
        let mut state = TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(typing.text.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), field);
    }
    if !ui.memory(|memory| memory.has_focus(field)) {
        ui.memory_mut(|memory| memory.request_focus(field));
    }
    let inner = rect.shrink2(vec2(4.0, 1.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let response = child.add_sized(
        inner.size(),
        TextEdit::singleline(&mut typing.text)
            .id(field)
            .frame(false)
            .margin(Margin::ZERO)
            .font(font)
            .text_color(p.text)
            .horizontal_align(align),
    );
    // The mark of a rejected Enter lasts until the text changes.
    if response.changed() {
        typing.invalid = false;
    }

    if escape {
        *edit = None;
    } else if enter && typing.text == value.edit_text {
        // Nothing was typed: the value it shows is not sent again.
        *edit = None;
    } else if enter {
        match (value.parse)(&typing.text) {
            Some(value) => {
                *edit = None;
                activated(name);
                return Some(value);
            }
            None => typing.invalid = true,
        }
    } else if pressed_at.is_some_and(|pos| !rect.contains(pos)) {
        *edit = None;
    }
    None
}

/// How long a stepper button has been held over it, when that was last
/// looked at, and the repeats reported so far.
#[derive(Clone, Copy)]
struct Hold {
    held: f64,
    seen: f64,
    reported: u32,
    /// When the press it belongs to began.
    since: Option<f64>,
}

/// The most time one frame adds to a hold: a stalled frame owes one repeat
/// at most.
const MAX_HOLD_FRAME: f64 = 0.1;

/// Steps the held or clicked stepper button `response` owes this frame. It
/// repeats only while the primary button is down on it and the pointer is
/// over it; time spent off the button does not count.
fn button_steps(ui: &Ui, response: &Response) -> u32 {
    let key = response.id.with("held");
    let (now, primary, pointer, since) = ui.input(|input| {
        (
            input.time,
            input.pointer.primary_down(),
            input.pointer.latest_pos(),
            input.pointer.press_start_time(),
        )
    });
    let down = ui.is_enabled() && primary && response.is_pointer_button_down_on();
    let previous: Option<Hold> = ui.data(|data| data.get_temp(key));
    let (mut steps, reported) = if down {
        let over = pointer.is_some_and(|pos| response.rect.contains(pos));
        // A hold of an earlier press, left over because the control was not
        // drawn when it ended, does not count.
        let mut hold = previous.filter(|hold| hold.since == since).unwrap_or(Hold {
            held: 0.0,
            seen: now,
            reported: 0,
            since,
        });
        if over {
            hold.held += (now - hold.seen).clamp(0.0, MAX_HOLD_FRAME);
        }
        hold.seen = now;
        let due = repeats_due(hold.held).max(hold.reported);
        let steps = due - hold.reported;
        hold.reported = due;
        ui.data_mut(|data| data.insert_temp(key, hold));
        ui.ctx().request_repaint();
        (steps, due)
    } else {
        ui.data_mut(|data| data.remove::<Hold>(key));
        (0, previous.map_or(0, |hold| hold.reported))
    };
    // A release after a repeat adds no step.
    if response.clicked() && reported == 0 {
        steps += 1;
    }
    steps
}

/// `- value +`; `slot` is the width of the value part.
pub fn stepper(
    ui: &mut Ui,
    name: &str,
    value: ValueSpec<'_>,
    slot: f32,
    small: bool,
    edit: &mut Option<Edit>,
) -> Stepped {
    let p = palette();
    let (side, height, size, icon_size) = if small {
        (18.0, 22.0, 11.5, 14.0)
    } else {
        (22.0, 26.0, 12.5, 16.0)
    };
    let rect = with_parts(ui, name, vec2(side + slot + side, height));
    if !ui.is_enabled() && is_open(edit, name) {
        *edit = None;
    }
    let minus = Rect::from_min_size(rect.min, vec2(side, height));
    let middle = Rect::from_min_size(pos2(minus.right(), rect.top()), vec2(slot, height));
    let plus = Rect::from_min_size(pos2(middle.right(), rect.top()), vec2(side, height));

    ui.painter().rect_filled(rect, CornerRadius::same(6), p.bg2);
    ui.painter().rect_filled(middle, 0, p.bg1);
    for x in [middle.left(), middle.right() - 1.0] {
        let line = Rect::from_min_size(pos2(x, rect.top()), vec2(1.0, height));
        ui.painter().rect_filled(line, 0, p.line);
    }

    let mut steps = 0;
    for (part, part_rect, icon, sign) in [
        ("minus", minus, ICON_REMOVE, -1),
        ("plus", plus, ICON_ADD, 1),
    ] {
        let response =
            pointing(ui.interact(part_rect, id(name).with(part), Sense::CLICK | Sense::DRAG));
        steps += sign * button_steps(ui, &response) as i32;
        let galley = fitted(ui, icon, theme::font(ICONS, icon_size), p.text2, side);
        paint_centered(ui, part_rect, galley);
    }

    let mut stepped = Stepped::None;
    if steps != 0 {
        activated(name);
        stepped = Stepped::Step(steps);
    }
    let font = theme::font(MONO_SEMIBOLD, size);
    let was_open = is_open(edit, name);
    if was_open {
        // Inside the frame's top and bottom line, so its stroke shows.
        let field = middle.shrink2(vec2(1.0, 1.0));
        if let Some(typed) = open_field(ui, name, field, font.clone(), Align::Center, &value, edit)
        {
            stepped = Stepped::Value(typed);
        }
    } else {
        ui.skip_ahead_auto_ids(OPEN_FIELD_AUTO_IDS);
    }
    if !was_open {
        let response = pointing(ui.interact(middle, id(name).with("value"), Sense::CLICK));
        if response.clicked() {
            open(ui, name, value.edit_text, edit);
        }
        let color = if value.pending { p.warn } else { p.text };
        let galley = fitted(ui, value.text, font, color, slot - 8.0);
        paint_centered(ui, middle, galley);
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    stepped
}

/// A value that a click turns into a text field. Returns the value applied this frame.
pub fn value_field(
    ui: &mut Ui,
    name: &str,
    label: &str,
    value: ValueSpec<'_>,
    width: f32,
    framed: bool,
    edit: &mut Option<Edit>,
) -> Option<f64> {
    let p = palette();
    let (height, inset, label_font, value_font) = if framed {
        (
            26.0,
            8.0,
            theme::font(UI, 11.5),
            theme::font(MONO_SEMIBOLD, 12.0),
        )
    } else {
        (22.0, 6.0, theme::font(UI, 11.0), theme::font(MONO, 11.0))
    };
    let rect = with_parts(ui, name, vec2(width, height));
    if !ui.is_enabled() && is_open(edit, name) {
        *edit = None;
    }
    if framed {
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            p.bg1,
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
    }
    let label_width = text_width(ui, label, label_font.clone()).min(width - 2.0 * inset);
    let galley = fitted(ui, label, label_font, p.text3, label_width);
    paint_from(ui, rect, rect.left() + inset, galley);
    let value_left = rect.left() + inset + label_width + 6.0;

    let mut typed = None;
    let was_open = is_open(edit, name);
    if was_open {
        let field = Rect::from_min_max(
            pos2(value_left - 4.0, rect.top() + 2.0),
            pos2(rect.right() - 2.0, rect.bottom() - 2.0),
        );
        typed = open_field(
            ui,
            name,
            field,
            value_font.clone(),
            Align::Max,
            &value,
            edit,
        );
    } else {
        ui.skip_ahead_auto_ids(OPEN_FIELD_AUTO_IDS);
    }
    if was_open {
        return typed;
    }
    let response = pointing(ui.interact(rect, id(name).with("value"), Sense::CLICK));
    if response.clicked() {
        open(ui, name, value.edit_text, edit);
    }
    if !framed && response.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
    }
    let color = if value.pending { p.warn } else { p.text };
    let value_width = rect.right() - inset - value_left;
    let galley = fitted(ui, value.text, value_font, color, value_width);
    paint_to(ui, rect, rect.right() - inset, galley);
    None
}

/// A heading above a group of controls.
pub fn section_label(ui: &mut Ui, text: &str) {
    let p = palette();
    let text = text.to_uppercase();
    let mut format = TextFormat::simple(theme::font(UI_SEMIBOLD, 10.0), p.text3);
    format.extra_letter_spacing = 0.9;
    let galley = layout(ui, &text, format, ui.available_width());
    record_cut(&text, &galley);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, p.text3);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Vec2};

    use super::*;
    use crate::ui::console::format::parse_value;
    use crate::ui::console::testing::{Driver, Stage};
    use crate::ui::console::theme::{self, MONO};

    #[derive(Default)]
    struct Seen {
        disabled: bool,
        clicks: Vec<&'static str>,
        steps: i32,
        value: Option<f64>,
        picked: Option<usize>,
        edit: Option<Edit>,
    }

    const SIMPLE: [&str; 7] = [
        "t.button", "t.small", "t.icon", "t.switch", "t.toggle", "t.check", "t.chip",
    ];

    fn seconds(text: &str) -> Option<f64> {
        parse_value(text, "s").filter(|value| *value > 0.0)
    }

    fn draw(ui: &mut egui::Ui, seen: &mut Seen) {
        if seen.disabled {
            ui.disable();
        }
        let responses = [
            button(ui, "t.button", "Single", 58.0, Look::Plain),
            small_button(ui, "t.small", "Reset", 44.0),
            icon_button(
                ui,
                "t.icon",
                egui_material_icons::icons::ICON_REFRESH,
                false,
            ),
            switch(ui, "t.switch", "Live", true),
            toggle(ui, "t.toggle", "BW 20M", 59.0, false),
            checkbox(ui, "t.check", "Auto-refresh", false),
            channel_chip(ui, "t.chip", "CH1", Color32::YELLOW, ChipLook::Solid),
        ];
        for (name, response) in SIMPLE.into_iter().zip(responses) {
            if response.clicked() {
                seen.clicks.push(name);
            }
        }

        let value = ValueSpec {
            text: "200 us/div",
            edit_text: "200 us",
            pending: false,
            parse: &seconds,
        };
        match stepper(ui, "t.stepper", value, 112.0, false, &mut seen.edit) {
            Stepped::Step(steps) => seen.steps += steps,
            Stepped::Value(value) => seen.value = Some(value),
            Stepped::None => {}
        }
        let segments = [
            (49.0, Seg::Text("Normal")),
            (56.0, Seg::Text("Average")),
            (37.0, Seg::Text("Peak")),
        ];
        if let Some(index) = segmented(ui, "t.segments", &segments, Some(0), true) {
            seen.picked = Some(index);
        }
        let rows: Vec<String> = ["Auto", "Normal", "Single"]
            .iter()
            .map(|row| row.to_string())
            .collect();
        if let Some(index) = dropdown(ui, "t.dropdown", "Auto", 76.0, &rows, Some(0)) {
            seen.picked = Some(index);
        }
    }

    fn stage() -> Stage<Seen> {
        Stage::new(Seen::default(), draw)
    }

    fn popup_open(stage: &Stage<Seen>) -> bool {
        stage.ctx().memory(|memory| memory.any_popup_open())
    }

    #[test]
    fn hold_repeats_start_after_a_delay() {
        assert_eq!(repeats_due(0.0), 0);
        assert_eq!(repeats_due(0.39), 0);
        assert_eq!(repeats_due(0.45), 1);
        assert_eq!(repeats_due(0.65), 3);
        assert_eq!(repeats_due(1.05), 7);
    }

    #[test]
    fn simple_controls_report_clicks_only_while_enabled() {
        let mut stage = stage();
        take_activated();
        for name in SIMPLE {
            stage.click(name);
        }
        assert_eq!(stage.state.clicks, SIMPLE);
        assert_eq!(take_activated(), SIMPLE);
        // The label of a switch is part of it.
        let switch = stage.rect("t.switch");
        stage.click_at(switch.right_center() - Vec2::new(3.0, 0.0));
        assert_eq!(stage.state.clicks.len(), 8);

        stage.state.disabled = true;
        stage.frame();
        for name in SIMPLE {
            stage.click(name);
        }
        stage.click_part("t.stepper", "plus");
        stage.click_item("t.segments", 1);
        stage.click("t.dropdown");
        stage.frames(2);
        assert_eq!(stage.state.clicks.len(), 8);
        assert_eq!((stage.state.steps, stage.state.picked), (0, None));
        assert!(!popup_open(&stage));
    }

    #[test]
    fn a_stepper_steps_once_per_click_and_repeats_while_held() {
        let mut stage = stage();
        stage.click_part("t.stepper", "minus");
        assert_eq!(stage.state.steps, -1);
        stage.click_part("t.stepper", "plus");
        stage.click_part("t.stepper", "plus");
        assert_eq!(stage.state.steps, 1);

        // Held for two seconds: it keeps stepping, long after egui stops calling it a click.
        let plus = stage.part("t.stepper", "plus").center();
        stage.hold(plus, 2.0);
        assert!(
            (14..=20).contains(&stage.state.steps),
            "{}",
            stage.state.steps
        );
        // A short press is one step.
        let before = stage.state.steps;
        stage.hold(plus, 0.2);
        assert_eq!(stage.state.steps, before + 1);
    }

    #[test]
    fn a_stepper_value_can_be_typed_cancelled_and_rejected() {
        let mut stage = stage();
        stage.click("t.stepper"); // its middle is the value
        stage.frame();
        let edit = stage.state.edit.clone().expect("the value became a field");
        assert_eq!(
            (edit.name.as_str(), edit.text.as_str(), edit.invalid),
            ("t.stepper", "200 us", false)
        );
        stage.key(Key::Escape);
        stage.frame();
        assert_eq!((stage.state.edit.clone(), stage.state.value), (None, None));

        // The text is selected when the field opens: typing replaces it.
        stage.type_into("t.stepper", "500u");
        assert!((stage.state.value.unwrap() - 500e-6).abs() < 1e-12);
        assert_eq!(stage.state.edit, None);

        // Enter on text that is not a time above zero: no value, the field stays and is marked.
        stage.state.value = None;
        stage.type_into("t.stepper", "abc");
        assert_eq!(stage.state.value, None);
        assert!(
            stage
                .state
                .edit
                .as_ref()
                .is_some_and(|edit| edit.invalid && edit.text == "abc")
        );
        // A click elsewhere drops it, and the other control still gets its click.
        stage.click("t.button");
        stage.frame();
        assert_eq!(stage.state.edit, None);
        assert_eq!(stage.state.clicks, ["t.button"]);
    }

    #[test]
    fn a_disabled_control_drops_its_open_field() {
        let mut stage = stage();
        stage.click("t.stepper");
        stage.frame();
        assert!(stage.state.edit.is_some());
        stage.state.disabled = true;
        stage.frame();
        assert_eq!(stage.state.edit, None);
    }

    #[test]
    fn every_spot_of_a_segmented_control_picks_a_segment() {
        let mut stage = stage();
        let rect = stage.rect("t.segments");
        assert_eq!(
            (rect.width(), stage.item("t.segments", 1).width()),
            (142.0, 56.0)
        );
        let mut picks = Vec::new();
        let mut x = rect.left() + 1.0;
        while x < rect.right() {
            stage.state.picked = None;
            stage.click_at(egui::pos2(x, rect.center().y));
            picks.push(
                stage
                    .state
                    .picked
                    .unwrap_or_else(|| panic!("dead spot at x = {x}")),
            );
            x += 3.0;
        }
        picks.dedup();
        assert_eq!(picks, [0, 1, 2]);
    }

    #[test]
    fn a_dropdown_opens_picks_and_closes() {
        let mut stage = stage();
        stage.pick("t.dropdown", 2);
        assert_eq!(stage.state.picked, Some(2));
        stage.frame();
        assert!(!popup_open(&stage));

        // Escape and a click outside close it without a pick.
        stage.state.picked = None;
        stage.click("t.dropdown");
        stage.frames(2);
        assert!(popup_open(&stage));
        stage.key(Key::Escape);
        stage.frame();
        assert!(!popup_open(&stage));
        stage.click("t.dropdown");
        stage.frames(2);
        stage.click("t.button");
        stage.frame();
        assert!(!popup_open(&stage));
        assert_eq!(stage.state.picked, None);
    }

    /// A chip with a list and a button beside it.
    struct ChipSeen {
        text: &'static str,
        disabled: bool,
        /// Opens the list with `open_menu` in the next frame, once.
        open: bool,
        /// What the chip returned in the last frame.
        last: Option<usize>,
    }

    fn chip_stage(text: &'static str) -> Stage<ChipSeen> {
        let state = ChipSeen {
            text,
            disabled: false,
            open: false,
            last: None,
        };
        Stage::new(state, |ui, seen| {
            if seen.disabled {
                ui.disable();
            }
            if std::mem::take(&mut seen.open) {
                open_menu(ui, "t.chip_menu");
            }
            ui.horizontal(|ui| {
                let rows: Vec<String> = ["AUTO", "100 mV", "1 V", "10 V"]
                    .iter()
                    .map(|row| row.to_string())
                    .collect();
                seen.last = chip_menu(ui, "t.chip_menu", seen.text, &rows, Some(3));
                button(ui, "t.beside", "Beside", 58.0, Look::Plain);
            });
        })
    }

    #[test]
    fn a_chip_menu_is_as_wide_as_its_text_and_22_high() {
        take_clipped();
        let narrow = chip_stage("RANGE 10 V");
        let wide = chip_stage("RANGE 100 kOhm");
        assert_eq!(take_clipped(), Vec::<String>::new());
        let (narrow, wide) = (narrow.rect("t.chip_menu"), wide.rect("t.chip_menu"));
        assert_eq!((narrow.height(), wide.height()), (22.0, 22.0));
        assert!(wide.width() > narrow.width(), "{narrow:?} {wide:?}");
    }

    #[test]
    fn a_chip_menu_opens_its_rows_and_reports_the_pick() {
        let mut stage = chip_stage("RANGE 10 V");
        stage.pick("t.chip_menu", 2);
        assert_eq!(stage.state.last, Some(2));
        stage.frame();
        assert_eq!(stage.state.last, None);
        assert!(!stage.ctx().memory(|memory| memory.any_popup_open()));

        // A click on the chip and then outside closes the list without a pick.
        stage.click("t.chip_menu");
        stage.frames(2);
        assert!(stage.ctx().memory(|memory| memory.any_popup_open()));
        let row = stage.item("t.chip_menu", 0);
        assert!(row.width() > 0.0);
        stage.click("t.beside");
        stage.frame();
        assert!(!stage.ctx().memory(|memory| memory.any_popup_open()));
        assert_eq!(stage.state.last, None);

        // A disabled one opens nothing.
        stage.state.disabled = true;
        stage.frame();
        stage.click("t.chip_menu");
        stage.frames(2);
        assert!(!stage.ctx().memory(|memory| memory.any_popup_open()));
        assert_eq!(stage.state.last, None);
    }

    #[test]
    fn open_menu_shows_the_rows_without_a_click() {
        let mut stage = chip_stage("RANGE 10 V");
        // Whether the row `index` of the list was drawn in the last frame.
        let shown = |stage: &Stage<ChipSeen>, index: usize| {
            let row = id("t.chip_menu").with(index);
            stage
                .ctx()
                .viewport(|viewport| viewport.prev_pass.widgets.get(row).is_some())
        };
        assert!(!shown(&stage, 0));
        stage.state.open = true;
        stage.frame();
        stage.frame();
        assert!(shown(&stage, 0) && shown(&stage, 3));
        assert_eq!(stage.state.last, None);
    }

    #[test]
    fn text_that_does_not_fit_is_cut_and_counted() {
        let mut stage = Stage::new((), |ui, _| {
            let font = theme::font(MONO, 12.0);
            let fits = fitted(ui, "200 us/div", font.clone(), Color32::WHITE, 120.0);
            let long = fitted(
                ui,
                "a value that is far too long",
                font.clone(),
                Color32::WHITE,
                60.0,
            );
            let free = cut(
                ui,
                "an error text that is far too long",
                font,
                Color32::WHITE,
                60.0,
            );
            assert!(fits.size().x <= 120.0 && long.size().x <= 60.0 && free.size().x <= 60.0);
        });
        take_clipped();
        stage.frame();
        assert_eq!(take_clipped(), ["a value that is far too long"]);
    }

    #[test]
    fn the_wheel_changes_nothing_on_a_stepper() {
        let mut stage = stage();
        let middle = stage.rect("t.stepper").center();
        stage.wheel(middle, Vec2::new(0.0, 120.0), Modifiers::NONE);
        stage.wheel(middle, Vec2::new(0.0, -120.0), Modifiers::SHIFT);
        assert_eq!(
            (
                stage.state.steps,
                stage.state.value,
                stage.state.edit.clone()
            ),
            (0, None, None)
        );
    }

    /// A stepper or a value field, then a plain egui button with an auto id.
    #[derive(Default)]
    struct Before {
        field: bool,
        edit: Option<Edit>,
        plain: Option<egui::Rect>,
        plain_clicks: usize,
    }

    fn stage_before(field: bool) -> Stage<Before> {
        let state = Before {
            field,
            ..Default::default()
        };
        Stage::new(state, |ui, before| {
            let value = ValueSpec {
                text: "200 us/div",
                edit_text: "200 us",
                pending: false,
                parse: &seconds,
            };
            if before.field {
                value_field(ui, "t.field", "Delay", value, 160.0, true, &mut before.edit);
            } else {
                stepper(ui, "t.field", value, 112.0, false, &mut before.edit);
            }
            let plain = ui.button("Plain");
            if plain.clicked() {
                before.plain_clicks += 1;
            }
            before.plain = Some(plain.rect);
        })
    }

    #[test]
    fn a_widget_after_an_open_field_keeps_its_click() {
        for field in [false, true] {
            let mut stage = stage_before(field);
            stage.click("t.field");
            stage.frame();
            assert!(stage.state.edit.is_some(), "field {field}");
            let plain = stage.state.plain.unwrap().center();
            stage.click_at(plain);
            stage.frame();
            assert_eq!(stage.state.edit, None, "field {field}");
            assert_eq!(stage.state.plain_clicks, 1, "field {field}");
        }
    }

    #[test]
    fn a_stepper_button_repeats_only_for_the_primary_button_over_it() {
        let mut stage = stage();
        let plus = stage.part("t.stepper", "plus").center();
        for button in [PointerButton::Secondary, PointerButton::Middle] {
            let press = |pressed| Event::PointerButton {
                pos: plus,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            stage.step(vec![Event::PointerMoved(plus), press(true)], 1.0 / 60.0);
            for _ in 0..20 {
                stage.step(vec![], 0.05);
            }
            stage.step(vec![press(false)], 1.0 / 60.0);
        }
        assert_eq!(stage.state.steps, 0);

        // Pressed, then moved off the button: no repeats, and the release
        // outside adds no step.
        let away = egui::pos2(560.0, 380.0);
        let primary = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        stage.step(
            vec![Event::PointerMoved(plus), primary(plus, true)],
            1.0 / 60.0,
        );
        stage.step(vec![Event::PointerMoved(away)], 1.0 / 60.0);
        for _ in 0..20 {
            stage.step(vec![], 0.05);
        }
        stage.step(vec![primary(away, false)], 1.0 / 60.0);
        assert_eq!(stage.state.steps, 0);
    }

    #[test]
    fn a_hover_text_for_a_control_that_was_not_drawn_is_recorded() {
        let mut stage = stage();
        take_untipped();
        stage.frame();
        assert_eq!(take_untipped(), Vec::<String>::new());
        let ctx = stage.ctx().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let drawn = button(ui, "t.drawn", "Drawn", 58.0, Look::Plain);
                tip(ui, &[drawn.id, id("t.typo")], Some("A hover text"));
                tip(ui, &[id("t.nothing")], None);
            });
        });
        assert_eq!(take_untipped(), ["t.typo"]);
    }

    #[test]
    fn enter_on_an_unchanged_value_closes_the_field_and_applies_nothing() {
        let mut stage = stage();
        stage.click("t.stepper");
        stage.frame();
        assert!(stage.state.edit.is_some());
        take_activated();
        stage.key(Key::Enter);
        assert_eq!(stage.state.edit, None);
        assert_eq!((stage.state.value, stage.state.steps), (None, 0));
        assert_eq!(take_activated(), Vec::<String>::new());

        let mut stage = stage_before(true);
        stage.click("t.field");
        stage.frame();
        assert!(stage.state.edit.is_some());
        take_activated();
        stage.key(Key::Enter);
        assert_eq!(stage.state.edit, None);
        assert_eq!(take_activated(), Vec::<String>::new());
    }

    #[test]
    fn a_long_frame_or_a_stale_hold_pays_out_at_most_one_step() {
        let mut stage = stage();
        let plus = stage.part("t.stepper", "plus").center();
        let primary = |pressed| Event::PointerButton {
            pos: plus,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        // One frame of 5 s with the button held.
        stage.step(vec![Event::PointerMoved(plus), primary(true)], 1.0 / 60.0);
        stage.step(vec![], 5.0);
        stage.step(vec![primary(false)], 1.0 / 60.0);
        assert!(stage.state.steps <= 1, "{} steps", stage.state.steps);

        // A hold left over from a press whose end the control did not see,
        // found while the button is down again.
        stage.state.steps = 0;
        stage.step(vec![Event::PointerMoved(plus), primary(true)], 1.0 / 60.0);
        let key = id("t.stepper").with("plus").with("held");
        let stale = Hold {
            held: 1.0,
            seen: 0.0,
            reported: 7,
            since: Some(0.0),
        };
        stage.ctx().data_mut(|data| data.insert_temp(key, stale));
        for _ in 0..4 {
            stage.step(vec![], 0.05); // 0.2 s: below the repeat delay
        }
        assert_eq!(stage.state.steps, 0);
        stage.step(vec![primary(false)], 1.0 / 60.0);
        assert_eq!(stage.state.steps, 1); // the click
    }

    #[test]
    fn the_mark_of_a_rejected_value_goes_when_the_text_changes() {
        let mut stage = stage();
        stage.type_into("t.stepper", "abc");
        assert!(stage.state.edit.as_ref().is_some_and(|edit| edit.invalid));
        stage.step(vec![Event::Text("d".into())], 1.0 / 60.0);
        let edit = stage.state.edit.clone().expect("the field stays open");
        assert_eq!((edit.text.as_str(), edit.invalid), ("abcd", false));
    }
}
