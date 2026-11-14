//! Stand-in page of the new interface for the meter: the card bodies of the
//! Classic page in fixed places, all open. It goes away when the meter gets a
//! console (docs/superpowers/specs/2026-11-11-static-ui-consoles-design.md,
//! section 12).

use eframe::egui::{self, Context, Frame, Margin, RichText, ScrollArea, Ui};
use egui_material_icons::icons::{
    ICON_BATTERY_CHARGING_FULL, ICON_CABLE, ICON_FIBER_MANUAL_RECORD, ICON_INFO, ICON_SPEED,
    ICON_TIMELINE,
};

use super::theme::palette;
use super::widgets::pinned_card;
use crate::app::HomeControlApp;
use crate::core::types::AppTab;
use crate::ui::fnb58;

/// Gap between cards and margin around a page.
const GAP: i8 = 8;
/// Width of the card column next to a plot. The widest Classic card body,
/// a channel row, needs a little more than 400 px.
const SIDE_WIDTH: f32 = 420.0;

/// The page of the selected instrument tab.
pub fn show(app: &mut HomeControlApp, ctx: &Context) {
    match app.settings.selected_tab {
        AppTab::Fnb58 => meter(app, ctx),
        AppTab::Rigol | AppTab::Hanmatek | AppTab::Fnirsi | AppTab::Overview | AppTab::Logs => {}
    }
}

fn page_frame(margin: Margin) -> Frame {
    Frame::new().fill(palette().bg1).inner_margin(margin)
}

fn card_column(ui: &mut Ui, add_cards: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = f32::from(GAP);
            add_cards(ui);
        });
}

fn placeholder(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(palette().text3));
}

fn meter(app: &mut HomeControlApp, ctx: &Context) {
    // The last session's readings stay visible after a disconnect.
    let reading = app.fnb58_reading;

    egui::SidePanel::left("standin_meter_cards")
        .exact_width(SIDE_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(page_frame(Margin {
            left: GAP,
            right: 0,
            top: GAP,
            bottom: GAP,
        }))
        .show(ctx, |ui| {
            card_column(ui, |ui| {
                pinned_card(ui, ICON_CABLE, "Connection", |ui| {
                    fnb58::connection_content(app, ui);
                });
                let Some(reading) = &reading else {
                    pinned_card(ui, ICON_INFO, "Status", |ui| {
                        placeholder(ui, "Connect to the FNB58 to see live readings.");
                    });
                    return;
                };
                pinned_card(ui, ICON_BATTERY_CHARGING_FULL, "Energy & Charge", |ui| {
                    fnb58::totals_content(app, reading, ui);
                });
                pinned_card(ui, ICON_FIBER_MANUAL_RECORD, "Recording", |ui| {
                    fnb58::recording_content(app, ui);
                });
                pinned_card(ui, ICON_INFO, "Device Details", |ui| {
                    fnb58::details_content(app, ui);
                });
            });
        });

    egui::CentralPanel::default()
        .frame(page_frame(Margin::same(GAP)))
        .show(ctx, |ui| {
            let Some(reading) = &reading else {
                return;
            };
            ui.spacing_mut().item_spacing.y = f32::from(GAP);
            pinned_card(ui, ICON_SPEED, "Live Measurements", |ui| {
                fnb58::measurements_content(reading, ui);
            });
            pinned_card(ui, ICON_TIMELINE, "Trend", |ui| {
                // The plot fills the rest of the card; nothing may follow it.
                fnb58::trend_content(app, ui);
            });
        });
}
