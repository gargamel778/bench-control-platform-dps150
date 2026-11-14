use eframe::egui::{self, ComboBox, Context, RichText, Ui};
use egui_material_icons::icons::*;
use egui_plot::{Line, Plot, PlotPoints};

use crate::app::BenchControlApp;
use crate::devices::fnb58::driver::{USB_PID, USB_VID};
use crate::devices::fnb58::model::Fnb58Reading;
use crate::ui::card_layout::{CardState, snapping_card};
use crate::ui::rigol::axis_tick;
use crate::ui::theme;

const MIN_PLOT_HEIGHT: f32 = 120.0;

/// Trend windows offered in the plot toolbar (seconds, label).
const TREND_WINDOWS: [(f64, &str); 4] = [
    (30.0, "30 s"),
    (60.0, "1 min"),
    (300.0, "5 min"),
    (600.0, "10 min"),
];

/// Quantity shown in the trend plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendQuantity {
    Voltage,
    Current,
    Power,
}

impl TrendQuantity {
    const ALL: [Self; 3] = [Self::Voltage, Self::Current, Self::Power];

    fn label(self) -> &'static str {
        match self {
            Self::Voltage => "Voltage",
            Self::Current => "Current",
            Self::Power => "Power",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Voltage => "V",
            Self::Current => "A",
            Self::Power => "W",
        }
    }

    fn value(self, reading: &Fnb58Reading) -> f64 {
        match self {
            Self::Voltage => reading.voltage,
            Self::Current => reading.current,
            Self::Power => reading.power,
        }
    }
}

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let mut layout = app.settings.card_layouts.tab_mut("fnb58").clone();
    let force = app.card_layout_force_reposition;

    snapping_card(
        ctx,
        &mut layout,
        "fnb58_connection",
        "Connection",
        ICON_CABLE,
        CardState::new(200.0, 20.0, 400.0, 180.0),
        true,
        force,
        |ui| {
            connection_content(app, ui);
        },
    );

    // The last session's readings stay visible after a disconnect.
    if let Some(reading) = app.fnb58_reading {
        snapping_card(
            ctx,
            &mut layout,
            "fnb58_measurements",
            "Live Measurements",
            ICON_SPEED,
            CardState::new(620.0, 20.0, 600.0, 200.0),
            true,
            force,
            |ui| {
                measurements_content(&reading, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnb58_trend",
            "Trend",
            ICON_TIMELINE,
            CardState::new(620.0, 240.0, 600.0, 400.0),
            true,
            force,
            |ui| {
                trend_content(app, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnb58_totals",
            "Energy & Charge",
            ICON_BATTERY_CHARGING_FULL,
            CardState::new(200.0, 220.0, 400.0, 220.0),
            true,
            force,
            |ui| {
                totals_content(app, &reading, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnb58_recording",
            "Recording",
            ICON_FIBER_MANUAL_RECORD,
            CardState::new(200.0, 680.0, 400.0, 140.0),
            true,
            force,
            |ui| {
                recording_content(app, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnb58_details",
            "Device Details",
            ICON_INFO,
            CardState::new(200.0, 460.0, 400.0, 200.0),
            false,
            force,
            |ui| {
                details_content(app, ui);
            },
        );
    } else {
        snapping_card(
            ctx,
            &mut layout,
            "fnb58_placeholder",
            "Status",
            ICON_INFO,
            CardState::new(200.0, 220.0, 400.0, 100.0),
            true,
            force,
            |ui| {
                ui.label(
                    RichText::new("Connect to the FNB58 to see live readings.")
                        .size(13.0)
                        .color(theme::MUTED),
                );
            },
        );
    }

    let current = app.settings.card_layouts.tab_mut("fnb58");
    if *current != layout {
        *current = layout;
        app.mark_settings_dirty();
    }
}

pub(crate) fn connection_content(app: &mut BenchControlApp, ui: &mut Ui) {
    match app.fnb58_devices.as_slice() {
        [] => theme::kv_row(ui, "Device", "No FNB58 found"),
        [device, rest @ ..] => {
            theme::kv_row(
                ui,
                "Device",
                format!("{} ({})", device.product, device.serial),
            );
            if !rest.is_empty() {
                theme::muted(ui, "More than one FNB58 found; the first one is used.");
            }
        }
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let connected = app.fnb58_connection.is_connected();
        if ui
            .add_enabled(!connected, egui::Button::new("Connect"))
            .clicked()
        {
            app.connect_fnb58();
        }
        if ui
            .add_enabled(connected, egui::Button::new("Disconnect"))
            .clicked()
        {
            app.disconnect_fnb58();
        }
        if ui.button("Scan").clicked() {
            app.refresh_fnb58_devices();
        }
        ui.add_space(8.0);
        theme::status_badge(ui, &app.fnb58_connection);
    });

    ui.add_space(4.0);
    theme::muted(
        ui,
        "Streams 100 samples/s over USB HID; readings are 100 ms averages.",
    );
}

pub(crate) fn measurements_content(reading: &Fnb58Reading, ui: &mut Ui) {
    ui.columns(3, |cols| {
        theme::metric_card(
            &mut cols[0],
            "Voltage",
            &format!("{:.4}", reading.voltage),
            "V",
        );
        theme::metric_card(
            &mut cols[1],
            "Current",
            &format!("{:.4}", reading.current),
            "A",
        );
        theme::metric_card(&mut cols[2], "Power", &format!("{:.3}", reading.power), "W");
    });
    ui.add_space(4.0);
    ui.columns(3, |cols| {
        theme::metric_card(&mut cols[0], "D+", &format!("{:.3}", reading.dp), "V");
        theme::metric_card(&mut cols[1], "D-", &format!("{:.3}", reading.dn), "V");
        theme::metric_card(
            &mut cols[2],
            "Temperature",
            &format!("{:.1}", reading.temperature),
            "\u{00B0}C",
        );
    });
}

pub(crate) fn trend_content(app: &mut BenchControlApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for quantity in TrendQuantity::ALL {
            ui.selectable_value(&mut app.fnb58_trend_quantity, quantity, quantity.label());
        }
        ui.add_space(8.0);
        let selected = TREND_WINDOWS
            .iter()
            .find(|(seconds, _)| *seconds == app.fnb58_trend_window_s)
            .map_or("", |(_, label)| *label);
        ComboBox::from_id_salt("fnb58_trend_window")
            .selected_text(selected)
            .width(70.0)
            .show_ui(ui, |ui| {
                for (seconds, label) in TREND_WINDOWS {
                    ui.selectable_value(&mut app.fnb58_trend_window_s, seconds, label);
                }
            });
        if ui
            .button("Clear")
            .on_hover_text("Clear the trend; totals keep running")
            .clicked()
        {
            app.fnb58_history.clear();
        }
    });
    ui.add_space(4.0);

    // x is the age of a reading: 0 s is the latest one.
    let quantity = app.fnb58_trend_quantity;
    let window = app.fnb58_trend_window_s;
    let latest = app.fnb58_history.back().map_or(0.0, |reading| reading.t);
    let points: PlotPoints = app
        .fnb58_history
        .iter()
        .filter(|reading| latest - reading.t <= window)
        .map(|reading| [reading.t - latest, quantity.value(reading)])
        .collect();

    let unit = quantity.unit();
    let mut plot = Plot::new("fnb58_trend_plot")
        // The plot fills the rest of the card; nothing may follow it.
        .height(ui.available_height().max(MIN_PLOT_HEIGHT))
        .x_axis_formatter(|mark, range| axis_tick(mark.value, range, "s"))
        .y_axis_formatter(move |mark, range| axis_tick(mark.value, range, unit))
        .label_formatter(move |_, point| format!("{:.1} s\n{:.4} {unit}", point.x, point.y))
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .auto_bounds(egui::Vec2b::new(true, true))
        .include_x(-window)
        .include_x(0.0);
    if quantity != TrendQuantity::Voltage {
        plot = plot.include_y(0.0);
    }
    plot.show(ui, |plot_ui| {
        plot_ui.line(
            Line::new(points)
                .name(quantity.label())
                .color(theme::ACCENT)
                .width(1.5),
        );
    });
}

pub(crate) fn totals_content(app: &mut BenchControlApp, reading: &Fnb58Reading, ui: &mut Ui) {
    let totals = &reading.totals;
    theme::kv_row(
        ui,
        "Energy",
        format!("{:.3} mWh", totals.energy_wh * 1_000.0),
    );
    theme::kv_row(
        ui,
        "Capacity",
        format!("{:.3} mAh", totals.capacity_ah * 1_000.0),
    );
    theme::kv_row(ui, "Duration", format_duration(totals.elapsed_s));
    theme::kv_row(ui, "Peak Current", format!("{:.4} A", totals.peak_current));
    theme::kv_row(ui, "Peak Power", format!("{:.3} W", totals.peak_power));

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                app.fnb58_connection.is_connected(),
                egui::Button::new("Reset"),
            )
            .clicked()
        {
            app.reset_fnb58_totals();
        }
        theme::muted(ui, "From every 10 ms sample; reset on connect.");
    });
}

pub(crate) fn recording_content(app: &mut BenchControlApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if app.fnb58_recording.is_some() {
            if theme::danger_button(ui, "Stop").clicked() {
                app.stop_fnb58_recording();
            }
            ui.label(RichText::new("REC").size(12.0).color(theme::ERROR).strong());
        } else if ui
            .add_enabled(
                app.fnb58_connection.is_connected(),
                egui::Button::new("Record"),
            )
            .clicked()
        {
            app.start_fnb58_recording();
        }
    });

    ui.add_space(4.0);
    match &app.fnb58_recording {
        Some(status) => {
            // The activity log has the full path.
            let file = status.path.file_name().unwrap_or(status.path.as_os_str());
            theme::kv_row(ui, "File", file.to_string_lossy());
            theme::kv_row(ui, "Elapsed", format_duration(status.elapsed_s()));
            theme::kv_row(ui, "Rows", status.rows.to_string());
        }
        None => theme::muted(ui, "Writes every 10 ms sample to CSV; stops on disconnect."),
    }
}

pub(crate) fn details_content(app: &mut BenchControlApp, ui: &mut Ui) {
    let device = app.fnb58_devices.first();
    theme::kv_row(
        ui,
        "Product",
        device.map_or("-", |device| device.product.as_str()),
    );
    theme::kv_row(
        ui,
        "Serial",
        device.map_or("-", |device| device.serial.as_str()),
    );
    theme::kv_row(ui, "USB ID", format!("{USB_VID:04X}:{USB_PID:04X} (HID)"));
    theme::kv_row(ui, "Sample Rate", "100 S/s");
    theme::kv_row(ui, "Trend Points", app.fnb58_history.len().to_string());
}

fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!(
        "{:02}:{:02}:{:02}",
        total / 3_600,
        total / 60 % 60,
        total % 60
    )
}

#[cfg(test)]
mod tests {
    use super::format_duration;

    #[test]
    fn formats_duration_as_hms() {
        assert_eq!(format_duration(0.0), "00:00:00");
        assert_eq!(format_duration(3_725.9), "01:02:05");
    }
}
