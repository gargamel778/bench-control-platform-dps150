//! Status bar of the interface: the latest log entry, the shortcuts of the
//! oscilloscope page and the version.

use eframe::egui::{
    self, Align, Color32, Context, CornerRadius, CursorIcon, Frame, Layout, Margin, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::theme::{self, MONO, UI, palette};
use crate::app::BenchControlApp;
use crate::core::logging::{LogEntry, LogLevel, LogStore};
use crate::core::types::AppTab;

pub const STATUS_BAR_HEIGHT: f32 = 24.0;

/// Shortcuts of the oscilloscope page, as `scope::shortcuts::handle_shortcuts`
/// handles them.
const SHORTCUTS: [(&str, &str); 6] = [
    ("Space", "Run/Stop"),
    ("S", "Single"),
    ("F", "Force"),
    ("R", "Refresh"),
    ("1-4", "Channels"),
    ("Esc", "Disarm cursor"),
];
/// The hints are only shown if this much width stays for the log entry.
const MIN_LOG_WIDTH: f32 = 320.0;

/// The entry the status bar shows: the newest one.
pub fn status_line(logs: &LogStore) -> Option<&LogEntry> {
    logs.entries().back()
}

/// Color of a log level, shared with the Logs page.
pub fn level_color(level: LogLevel) -> Color32 {
    let p = palette();
    match level {
        LogLevel::Info => p.text3,
        LogLevel::Warn => p.warn,
        LogLevel::Error => p.bad,
    }
}

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let p = palette();
    let on_scope = app
        .selected_entry()
        .is_some_and(|entry| entry.kind.is_scope());
    let mut open_logs = false;

    egui::TopBottomPanel::bottom("console_status_bar")
        .exact_height(STATUS_BAR_HEIGHT)
        .frame(
            Frame::new()
                .fill(p.bg0)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show_separator_line(false)
        .show(ctx, |ui| {
            let top = ui.max_rect().min.y + 0.5;
            ui.painter()
                .hline(ctx.screen_rect().x_range(), top, Stroke::new(1.0, p.line));

            // Right to left, so the log entry gets whatever stays free.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .font(theme::font(UI, 11.0))
                        .color(p.text3),
                );
                if on_scope && ui.available_width() >= hints_width(ui) + MIN_LOG_WIDTH {
                    hints(ui);
                }

                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    open_logs = log_entry(ui, status_line(&app.logs));
                });
            });
        });

    if open_logs {
        app.select(AppTab::Logs);
    }
}

/// The newest log entry; returns whether it was clicked.
fn log_entry(ui: &mut Ui, entry: Option<&LogEntry>) -> bool {
    let p = palette();
    ui.spacing_mut().item_spacing.x = 8.0;
    let Some(entry) = entry else {
        ui.label(
            RichText::new("No activity yet.")
                .font(theme::font(UI, 11.0))
                .color(p.text3),
        );
        return false;
    };

    let group = ui
        .scope(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 3.5, level_color(entry.level));
            let text = |text: &str, family: &str, size: f32, color: Color32| {
                egui::Label::new(
                    RichText::new(text)
                        .font(theme::font(family, size))
                        .color(color),
                )
                .selectable(false)
            };
            ui.add(text(&entry.timestamp, MONO, 10.5, p.text3));
            ui.add(text(&entry.source, UI, 11.0, p.text3));
            ui.add(text(&entry.message, UI, 11.0, p.text2).truncate());
        })
        .response;
    // Clicks only, like every control of the shell: not a keyboard focus stop.
    ui.interact(group.rect, ui.id().with("status_log"), Sense::CLICK)
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Open the log")
        .clicked()
}

const KEY_PADDING: f32 = 4.0;
const KEY_GAP: f32 = 4.0;
const HINT_GAP: f32 = 10.0;

fn hint_fonts() -> (egui::FontId, egui::FontId) {
    (theme::font(MONO, 10.0), theme::font(UI, 11.0))
}

/// Width the shortcut hints need.
fn hints_width(ui: &Ui) -> f32 {
    let (key_font, label_font) = hint_fonts();
    let width = |text: &str, font: &egui::FontId| {
        ui.painter()
            .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    SHORTCUTS
        .iter()
        .map(|(key, label)| {
            width(key, &key_font) + 2.0 * KEY_PADDING + KEY_GAP + width(label, &label_font)
        })
        .sum::<f32>()
        + HINT_GAP * SHORTCUTS.len() as f32
}

/// The shortcut hints, drawn in a right-to-left layout.
fn hints(ui: &mut Ui) {
    let p = palette();
    let (key_font, label_font) = hint_fonts();
    for (key, label) in SHORTCUTS.iter().rev() {
        ui.spacing_mut().item_spacing.x = KEY_GAP;
        ui.add(
            egui::Label::new(
                RichText::new(*label)
                    .font(label_font.clone())
                    .color(p.text3),
            )
            .selectable(false),
        );
        let galley = ui
            .painter()
            .layout_no_wrap((*key).to_string(), key_font.clone(), p.text2);
        let size = Vec2::new(galley.size().x + 2.0 * KEY_PADDING, 15.0);
        ui.spacing_mut().item_spacing.x = HINT_GAP;
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        let pos = rect.left_center() + Vec2::new(KEY_PADDING, -galley.size().y / 2.0);
        ui.painter().galley(pos, galley, p.text2);
    }
}

#[cfg(test)]
mod tests {
    use super::status_line;
    use crate::core::logging::{LogEntry, LogLevel, LogStore};

    #[test]
    fn status_line_is_the_newest_entry() {
        let mut logs = LogStore::default();
        assert!(status_line(&logs).is_none());
        logs.push(LogEntry::new("rigol-dho924s", LogLevel::Info, "Connected"));
        logs.push(LogEntry::new(
            "fnirsi-ips3608",
            LogLevel::Warn,
            "Regulation changed to CC",
        ));
        let line = status_line(&logs).unwrap();
        assert_eq!(
            (line.level, line.source.as_str(), line.message.as_str()),
            (LogLevel::Warn, "fnirsi-ips3608", "Regulation changed to CC")
        );
    }

    #[test]
    fn the_status_bar_shows_the_scope_hints_on_the_scope_page_only() {
        use eframe::egui::{Rect, pos2};

        use super::STATUS_BAR_HEIGHT;
        use crate::core::types::AppTab;
        use crate::devices::fnb58;
        use crate::ui::console::testing::{Bench, Driver, HM, IPS};

        const HINTS: [&str; 6] = [
            "Run/Stop",
            "Single",
            "Force",
            "Refresh",
            "Channels",
            "Disarm cursor",
        ];
        const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
        let size = [1440.0, 900.0];
        let bar = Rect::from_min_max(
            pos2(0.0, size[1] - STATUS_BAR_HEIGHT),
            pos2(size[0], size[1]),
        );
        let mut bench = Bench::scope(size, &[]);
        let texts = bench.texts_in(bar);
        for hint in HINTS.into_iter().chain([VERSION]) {
            assert!(texts.iter().any(|text| text == hint), "{hint}: {texts:?}");
        }
        for tab in [
            AppTab::Device(HM),
            AppTab::Device(IPS),
            AppTab::Device(fnb58::ENTRY.id),
            AppTab::Logs,
        ] {
            bench.app.select(tab);
            bench.frame();
            let texts = bench.texts_in(bar);
            // The status bar is there, without the hints.
            assert!(
                texts.iter().any(|text| text == VERSION),
                "{tab:?}: {texts:?}"
            );
            for hint in HINTS {
                assert!(!texts.iter().any(|text| text == hint), "{tab:?}: {hint}");
            }
        }
    }
}
