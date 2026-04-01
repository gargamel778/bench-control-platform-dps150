use eframe::egui::{self, RichText, ScrollArea, Ui};

use crate::app::HomeControlApp;
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Overview", "Bench instrument dashboard");

    ScrollArea::vertical().show(ui, |ui| {
        // ── Device cards ──
        ui.columns(2, |cols| {
            rigol_card(app, &mut cols[0]);
            hanmatek_card(app, &mut cols[1]);
        });

        ui.add_space(4.0);

        // ── Quick actions ──
        theme::section(ui, "Quick Actions", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Connect Rigol").clicked() {
                    app.connect_rigol();
                }
                if ui.button("Connect Hanmatek").clicked() {
                    app.connect_hanmatek();
                }
                if ui.button("Refresh All").clicked() {
                    app.refresh_rigol();
                    app.refresh_hanmatek();
                }
                if ui.button("Refresh Ports").clicked() {
                    app.refresh_hanmatek_ports();
                }
            });
        });

        // ── Recent activity ──
        theme::section(ui, "Recent Activity", |ui| {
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
                        ui.label(
                            RichText::new(&entry.message)
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                }
            }
        });
    });
}

fn rigol_card(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Rigol DHO924S  \u{223F}", |ui| {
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
    });
}

fn hanmatek_card(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Hanmatek HM310T  \u{26A1}", |ui| {
        theme::status_badge(ui, &app.hanmatek_connection);
        ui.add_space(4.0);

        theme::kv_row(ui, "Port", &app.settings.hanmatek_port);

        if let Some(snapshot) = &app.hanmatek_snapshot {
            let output_color = if snapshot.output_enabled {
                theme::OK
            } else {
                theme::ERROR
            };
            let output_text = if snapshot.output_enabled {
                "ON"
            } else {
                "OFF"
            };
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

            theme::kv_row(
                ui,
                "Voltage",
                format!("{:.2} V", snapshot.voltage_display),
            );
            theme::kv_row(
                ui,
                "Current",
                format!("{:.3} A", snapshot.current_display),
            );
            theme::kv_row(
                ui,
                "Power",
                format!("{:.3} W", snapshot.power_display),
            );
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
    });
}
