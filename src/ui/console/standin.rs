//! Stand-in pages of the new interface: the card bodies of the Classic
//! pages in fixed places, all open. Each one goes away when its instrument
//! gets a console (docs/superpowers/specs/2026-11-11-static-ui-consoles-design.md,
//! section 12).

use eframe::egui::{self, Context, Frame, Margin, RichText, ScrollArea, Ui};
use egui_material_icons::icons::{
    ICON_ACCESS_TIME, ICON_BATTERY_CHARGING_FULL, ICON_BOLT, ICON_CABLE, ICON_DOWNLOAD,
    ICON_FIBER_MANUAL_RECORD, ICON_GRAPHIC_EQ, ICON_INFO, ICON_MONITOR, ICON_POWER_SETTINGS_NEW,
    ICON_SAVE, ICON_SHIELD, ICON_SHOW_CHART, ICON_SPEED, ICON_TERMINAL, ICON_TIMELINE, ICON_TUNE,
};

use super::theme::palette;
use super::widgets::pinned_card;
use crate::app::HomeControlApp;
use crate::core::types::AppTab;
use crate::ui::{fnb58, fnirsi, hanmatek, rigol};

/// Gap between cards and margin around a page.
const GAP: i8 = 8;
/// Width of the card column next to a plot. The widest Classic card body,
/// a channel row, needs a little more than 400 px.
const SIDE_WIDTH: f32 = 420.0;
/// From this page width on a supply page has three columns.
const THREE_COLUMNS_FROM: f32 = 1300.0;

/// A card of a supply page: icon, title and the body that draws it.
type Card<'a> = (
    &'static str,
    &'static str,
    Box<dyn FnOnce(&mut HomeControlApp, &mut Ui) + 'a>,
);

/// Number of card columns of a supply page that is `width` wide.
pub fn columns_for(width: f32) -> usize {
    if width >= THREE_COLUMNS_FROM { 3 } else { 2 }
}

/// The page of the selected instrument tab.
pub fn show(app: &mut HomeControlApp, ctx: &Context) {
    match app.settings.selected_tab {
        AppTab::Rigol => scope(app, ctx),
        AppTab::Hanmatek => hanmatek_page(app, ctx),
        AppTab::Fnirsi => fnirsi_page(app, ctx),
        AppTab::Fnb58 => meter(app, ctx),
        AppTab::Overview | AppTab::Logs => {}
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

fn scope(app: &mut HomeControlApp, ctx: &Context) {
    rigol::show_control_bar(app, ctx);

    egui::SidePanel::right("standin_scope_cards")
        .exact_width(SIDE_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(page_frame(Margin {
            left: 0,
            right: GAP,
            top: GAP,
            bottom: GAP,
        }))
        .show(ctx, |ui| {
            card_column(ui, |ui| {
                pinned_card(ui, ICON_SPEED, "Live Measurements", |ui| {
                    rigol::render_measurements_content(app, ui);
                });
                pinned_card(ui, ICON_BOLT, "Trigger", |ui| {
                    rigol::render_trigger_content(app, ui);
                });
                pinned_card(ui, ICON_ACCESS_TIME, "Timebase", |ui| {
                    rigol::render_timebase_content(app, ui);
                });
                pinned_card(ui, ICON_GRAPHIC_EQ, "Channels", |ui| {
                    // The row of a channel that is off is wider than the
                    // column ("-- (channel disabled)"); it scrolls sideways
                    // instead of being cut off.
                    let width = ui.available_width();
                    ScrollArea::horizontal()
                        .id_salt("standin_scope_channels")
                        .show(ui, |ui| {
                            ui.set_max_width(width);
                            rigol::render_channels_content(app, ui);
                        });
                });
                pinned_card(ui, ICON_TUNE, "Acquisition", |ui| {
                    rigol::acquisition_content(app, ui);
                });
                pinned_card(ui, ICON_MONITOR, "Screen Preview", |ui| {
                    rigol::render_screenshot_toolbar(app, ui);
                    ui.add_space(6.0);
                    rigol::render_screenshot_image(app, ui, 360.0, 240.0);
                });
                pinned_card(ui, ICON_DOWNLOAD, "Data Export", |ui| {
                    rigol::export_content(app, ui);
                });
                pinned_card(ui, ICON_TERMINAL, "SCPI Console", |ui| {
                    rigol::console_content(app, ui);
                });
                pinned_card(ui, ICON_CABLE, "Connection", |ui| {
                    rigol::connection_content(app, ui);
                });
                pinned_card(ui, ICON_INFO, "Identity and Status", |ui| {
                    rigol::instrument_content(app, ui);
                });
            });
        });

    egui::CentralPanel::default()
        .frame(page_frame(Margin::same(GAP)))
        .show(ctx, |ui| {
            pinned_card(ui, ICON_SHOW_CHART, "Waveform Plot", |ui| {
                rigol::render_waveform_toolbar(app, ui);
                ui.add_space(6.0);
                // The plot fills the rest of the card; nothing may follow it.
                let height = ui.available_height().max(rigol::MIN_PLOT_HEIGHT);
                rigol::render_waveform_plot(app, ui, "rigol_waveform_plot", height);
            });
        });
}

/// A supply page: its cards in two or three columns of equal width.
fn supply_page<'a>(
    app: &mut HomeControlApp,
    ctx: &Context,
    arrange: impl FnOnce(usize) -> Vec<Vec<Card<'a>>>,
) {
    egui::CentralPanel::default()
        .frame(page_frame(Margin::same(GAP)))
        .show(ctx, |ui| {
            let columns = arrange(columns_for(ui.available_width()));
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.columns(columns.len(), |uis| {
                        for (ui, cards) in uis.iter_mut().zip(columns) {
                            ui.spacing_mut().item_spacing.y = f32::from(GAP);
                            for (icon, title, body) in cards {
                                pinned_card(ui, icon, title, |ui| body(app, ui));
                            }
                        }
                    });
                });
        });
}

/// Seven cards in the fixed arrangement of a supply page.
fn arrange_supply<'a>(
    columns: usize,
    [
        connection,
        output,
        measurements,
        setpoints,
        protection,
        presets,
        details,
    ]: [Card<'a>; 7],
) -> Vec<Vec<Card<'a>>> {
    if columns >= 3 {
        vec![
            vec![output, measurements, setpoints],
            vec![protection, presets],
            vec![connection, details],
        ]
    } else {
        vec![
            vec![output, measurements, setpoints, connection],
            vec![protection, presets, details],
        ]
    }
}

/// Without data a supply page shows its connection and a status note only.
fn arrange_disconnected<'a>(
    columns: usize,
    connection: Card<'a>,
    note: &'static str,
) -> Vec<Vec<Card<'a>>> {
    let status: Card<'a> = (
        ICON_INFO,
        "Status",
        Box::new(move |_, ui| placeholder(ui, note)),
    );
    let mut arranged = vec![vec![connection, status]];
    arranged.resize_with(columns, Vec::new);
    arranged
}

fn hanmatek_page(app: &mut HomeControlApp, ctx: &Context) {
    let snapshot = app.hanmatek_snapshot.clone();
    let connection: Card = (
        ICON_CABLE,
        "Connection",
        Box::new(|app, ui| hanmatek::connection_content(app, ui)),
    );
    let Some(snapshot) = snapshot.as_ref() else {
        let note = "Connect to the power supply to see live data and controls.";
        return supply_page(app, ctx, |columns| {
            arrange_disconnected(columns, connection, note)
        });
    };
    let cards: [Card; 7] = [
        connection,
        (
            ICON_POWER_SETTINGS_NEW,
            "Output State",
            Box::new(|app, ui| hanmatek::output_state_content(app, snapshot, ui)),
        ),
        (
            ICON_SPEED,
            "Live Measurements",
            Box::new(|_, ui| hanmatek::measurements_content(snapshot, ui)),
        ),
        (
            ICON_TUNE,
            "Setpoints",
            Box::new(|app, ui| hanmatek::setpoints_content(app, snapshot, ui)),
        ),
        (
            ICON_SHIELD,
            "Protection Settings",
            Box::new(|app, ui| hanmatek::protection_content(app, snapshot, ui)),
        ),
        (
            ICON_SAVE,
            "Memory Presets",
            Box::new(|app, ui| hanmatek::presets_content(app, snapshot, ui)),
        ),
        (
            ICON_INFO,
            "Device Details",
            Box::new(|app, ui| hanmatek::device_details_content(app, snapshot, ui)),
        ),
    ];
    supply_page(app, ctx, |columns| arrange_supply(columns, cards));
}

fn fnirsi_page(app: &mut HomeControlApp, ctx: &Context) {
    let snapshot = app.fnirsi_snapshot.clone();
    let connection: Card = (
        ICON_CABLE,
        "Connection",
        Box::new(|app, ui| fnirsi::connection_content(app, ui)),
    );
    let Some(snapshot) = snapshot.as_ref() else {
        let note = "Connect to the IPS3608 to see live data and controls.";
        return supply_page(app, ctx, |columns| {
            arrange_disconnected(columns, connection, note)
        });
    };
    let cards: [Card; 7] = [
        connection,
        (
            ICON_POWER_SETTINGS_NEW,
            "Output State",
            Box::new(|app, ui| fnirsi::output_state_content(app, snapshot, ui)),
        ),
        (
            ICON_SPEED,
            "Live Measurements",
            Box::new(|_, ui| fnirsi::measurements_content(snapshot, ui)),
        ),
        (
            ICON_TUNE,
            "Setpoints",
            Box::new(|app, ui| fnirsi::setpoints_content(app, snapshot, ui)),
        ),
        (
            ICON_SHIELD,
            "Protection Settings",
            Box::new(|app, ui| fnirsi::protection_content(app, snapshot, ui)),
        ),
        (
            ICON_SAVE,
            "Memory Presets",
            Box::new(|app, ui| fnirsi::presets_content(app, snapshot, ui)),
        ),
        (
            ICON_INFO,
            "Device Details",
            Box::new(|app, ui| fnirsi::device_details_content(app, snapshot, ui)),
        ),
    ];
    supply_page(app, ctx, |columns| arrange_supply(columns, cards));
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

#[cfg(test)]
mod tests {
    use super::columns_for;

    #[test]
    fn supply_stand_in_uses_two_columns_on_narrow_windows() {
        assert_eq!(columns_for(1440.0), 3);
        assert_eq!(columns_for(1300.0), 3);
        assert_eq!(columns_for(1299.0), 2);
        assert_eq!(columns_for(1200.0), 2);
    }
}
