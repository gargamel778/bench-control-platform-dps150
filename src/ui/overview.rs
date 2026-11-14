use eframe::egui::{self, Context, RichText, Ui};
use egui_material_icons::icons::*;

use crate::app::BenchControlApp;
use crate::ui::card_layout::{CardState, snapping_card};
use crate::ui::theme;

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let mut layout = app.settings.card_layouts.tab_mut("overview").clone();
    let force = app.card_layout_force_reposition;

    snapping_card(
        ctx,
        &mut layout,
        "overview_rigol",
        "Rigol DHO924S",
        ICON_SHOW_CHART,
        CardState::new(200.0, 20.0, 460.0, 340.0),
        true,
        force,
        |ui| {
            rigol_content(app, ui);
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "overview_hanmatek",
        "Hanmatek HM310T",
        ICON_ELECTRIC_BOLT,
        CardState::new(680.0, 20.0, 460.0, 340.0),
        true,
        force,
        |ui| {
            hanmatek_content(app, ui);
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "overview_fnirsi",
        "FNIRSI IPS3608",
        ICON_POWER,
        CardState::new(1020.0, 20.0, 460.0, 340.0),
        true,
        force,
        |ui| {
            fnirsi_content(app, ui);
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "overview_fnb58",
        "FNIRSI FNB58",
        ICON_USB,
        CardState::new(200.0, 340.0, 460.0, 300.0),
        true,
        force,
        |ui| {
            fnb58_content(app, ui);
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "overview_actions",
        "Quick Actions",
        ICON_PLAY_ARROW,
        CardState::new(200.0, 380.0, 460.0, 100.0),
        true,
        force,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Connect Rigol").clicked() {
                    app.connect_rigol();
                }
                if ui.button("Connect Hanmatek").clicked() {
                    app.connect_hanmatek();
                }
                if ui.button("Connect IPS3608").clicked() {
                    app.connect_fnirsi();
                }
                if ui.button("Connect FNB58").clicked() {
                    app.connect_fnb58();
                }
                if ui.button("Refresh All").clicked() {
                    app.refresh_rigol();
                    app.refresh_hanmatek();
                    app.refresh_fnirsi();
                }
                if ui.button("Refresh Ports").clicked() {
                    app.refresh_hanmatek_ports();
                    app.refresh_fnirsi_ports();
                    app.refresh_fnb58_devices();
                }
            });
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "overview_activity",
        "Recent Activity",
        ICON_SCHEDULE,
        CardState::new(680.0, 380.0, 460.0, 300.0),
        true,
        force,
        |ui| {
            let entries = app.logs.entries();
            if entries.is_empty() {
                theme::muted(ui, "No activity yet.");
            } else {
                let recent: Vec<_> = entries.iter().rev().take(8).collect();
                for entry in recent {
                    ui.horizontal(|ui| {
                        let color = match entry.level {
                            crate::core::logging::LogLevel::Info => theme::MUTED,
                            crate::core::logging::LogLevel::Warn => theme::WARN,
                            crate::core::logging::LogLevel::Error => theme::ERROR,
                        };
                        ui.label(
                            RichText::new(&entry.timestamp)
                                .size(11.0)
                                .monospace()
                                .color(theme::MUTED),
                        );
                        ui.label(
                            RichText::new(&entry.source)
                                .size(11.0)
                                .monospace()
                                .color(color),
                        );
                        // Truncated (full text on hover) so long messages don't
                        // widen the card over its neighbours.
                        ui.add(
                            egui::Label::new(
                                RichText::new(&entry.message)
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    });
                }
            }
        },
    );

    let current = app.settings.card_layouts.tab_mut("overview");
    if *current != layout {
        *current = layout;
        app.mark_settings_dirty();
    }
}

fn rigol_content(app: &mut BenchControlApp, ui: &mut Ui) {
    theme::status_badge(ui, &app.rigol_connection);
    ui.add_space(4.0);

    theme::kv_row(
        ui,
        "Target",
        format!("{}:{}", app.settings.rigol_host, app.settings.rigol_port),
    );

    if let Some(snapshot) = &app.rigol_snapshot {
        if let Some(identity) = &snapshot.identity {
            theme::kv_row(ui, "Model", &identity.model);
            theme::kv_row(ui, "Serial", &identity.serial);
            theme::kv_row(ui, "Firmware", &identity.firmware);
        }
        if let Some(state) = &snapshot.run_state.value {
            theme::kv_row(ui, "Run State", state.to_string());
        }
        if let Some(acq) = &snapshot.acquire_type.value {
            theme::kv_row(ui, "Acquire", acq.to_string());
        }
    } else {
        ui.add_space(4.0);
        theme::muted(ui, "Not connected or no data.");
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !app.rigol_connection.is_connected() {
            if ui.button("Connect").clicked() {
                app.connect_rigol();
            }
        } else {
            if ui.button("Refresh").clicked() {
                app.refresh_rigol();
            }
            if ui.button("Disconnect").clicked() {
                app.disconnect_rigol();
            }
        }
    });
}

fn hanmatek_content(app: &mut BenchControlApp, ui: &mut Ui) {
    theme::status_badge(ui, &app.hanmatek_connection);
    ui.add_space(4.0);

    theme::kv_row(ui, "Port", &app.settings.hanmatek_port);

    if let Some(snapshot) = &app.hanmatek_snapshot {
        let output_color = if snapshot.output_enabled {
            theme::OK
        } else {
            theme::ERROR
        };
        let output_text = if snapshot.output_enabled { "ON" } else { "OFF" };
        ui.horizontal(|ui| {
            ui.add_sized(
                [140.0, 18.0],
                egui::Label::new(RichText::new("Output").size(12.0).color(theme::MUTED)),
            );
            ui.label(
                RichText::new(output_text)
                    .size(12.0)
                    .strong()
                    .color(output_color),
            );
        });

        theme::kv_row(ui, "Voltage", format!("{:.2} V", snapshot.voltage_display));
        theme::kv_row(ui, "Current", format!("{:.3} A", snapshot.current_display));
        theme::kv_row(ui, "Power", format!("{:.3} W", snapshot.power_display));
    } else {
        ui.add_space(4.0);
        theme::muted(ui, "Not connected or no data.");
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !app.hanmatek_connection.is_connected() {
            if ui.button("Connect").clicked() {
                app.connect_hanmatek();
            }
        } else {
            if ui.button("Refresh").clicked() {
                app.refresh_hanmatek();
            }
            if ui.button("Disconnect").clicked() {
                app.disconnect_hanmatek();
            }
        }
    });
}

fn fnirsi_content(app: &mut BenchControlApp, ui: &mut Ui) {
    theme::status_badge(ui, &app.fnirsi_connection);
    ui.add_space(4.0);

    theme::kv_row(ui, "Port", &app.settings.fnirsi_port);

    if let Some(snapshot) = &app.fnirsi_snapshot {
        let output_color = if snapshot.output_enabled {
            theme::OK
        } else {
            theme::ERROR
        };
        let output_text = if snapshot.output_enabled { "ON" } else { "OFF" };
        ui.horizontal(|ui| {
            ui.add_sized(
                [140.0, 18.0],
                egui::Label::new(RichText::new("Output").size(12.0).color(theme::MUTED)),
            );
            ui.label(
                RichText::new(output_text)
                    .size(12.0)
                    .strong()
                    .color(output_color),
            );
        });

        theme::kv_row(ui, "Voltage", format!("{:.3} V", snapshot.voltage_output));
        theme::kv_row(ui, "Current", format!("{:.3} A", snapshot.current_output));
        theme::kv_row(ui, "Power", format!("{:.3} W", snapshot.power_output));
        theme::kv_row(ui, "Mode", snapshot.regulation_mode.to_string());
        theme::kv_row(ui, "Protection", snapshot.protection.to_string());
    } else {
        ui.add_space(4.0);
        theme::muted(ui, "Not connected or no data.");
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !app.fnirsi_connection.is_connected() {
            if ui.button("Connect").clicked() {
                app.connect_fnirsi();
            }
        } else {
            if ui.button("Refresh").clicked() {
                app.refresh_fnirsi();
            }
            if ui.button("Disconnect").clicked() {
                app.disconnect_fnirsi();
            }
        }
    });
}

fn fnb58_content(app: &mut BenchControlApp, ui: &mut Ui) {
    theme::status_badge(ui, &app.fnb58_connection);
    ui.add_space(4.0);

    let device = app
        .fnb58_devices
        .first()
        .map_or_else(|| "Not found".to_string(), |device| device.serial.clone());
    theme::kv_row(ui, "Serial", device);

    if let Some(reading) = &app.fnb58_reading {
        theme::kv_row(ui, "Voltage", format!("{:.4} V", reading.voltage));
        theme::kv_row(ui, "Current", format!("{:.4} A", reading.current));
        theme::kv_row(ui, "Power", format!("{:.3} W", reading.power));
        theme::kv_row(
            ui,
            "Energy",
            format!("{:.3} mWh", reading.totals.energy_wh * 1_000.0),
        );
    } else {
        ui.add_space(4.0);
        theme::muted(ui, "Not connected or no data.");
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if !app.fnb58_connection.is_connected() {
            if ui.button("Connect").clicked() {
                app.connect_fnb58();
            }
        } else if ui.button("Disconnect").clicked() {
            app.disconnect_fnb58();
        }
    });
}
