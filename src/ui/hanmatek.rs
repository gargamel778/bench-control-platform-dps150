use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};

use crate::app::HomeControlApp;
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Power Supply", "Hanmatek HM310T");

    ScrollArea::vertical().show(ui, |ui| {
        // ── Connection ──
        theme::section(ui, "Connection", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Port").size(12.0).color(theme::MUTED));
                ComboBox::from_id_salt("hanmatek_port_select")
                    .selected_text(if app.settings.hanmatek_port.is_empty() {
                        "Select Port".to_string()
                    } else {
                        app.settings.hanmatek_port.clone()
                    })
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        let ports = app.hanmatek_ports.clone();
                        for port in ports {
                            if ui
                                .selectable_label(app.settings.hanmatek_port == port, &port)
                                .clicked()
                            {
                                app.settings.hanmatek_port = port;
                                app.mark_settings_dirty();
                            }
                        }
                    });
                if ui.button("Scan Ports").clicked() {
                    app.refresh_hanmatek_ports();
                }
            });

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("or type path").size(11.0).color(theme::MUTED));
                if ui
                    .add(TextEdit::singleline(&mut app.settings.hanmatek_port).desired_width(200.0))
                    .changed()
                {
                    app.mark_settings_dirty();
                }
            });

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Baud").size(12.0).color(theme::MUTED));
                if ui
                    .add(
                        egui::DragValue::new(&mut app.settings.hanmatek_baud)
                            .range(1_200..=115_200),
                    )
                    .changed()
                {
                    app.mark_settings_dirty();
                }
                ui.label(RichText::new("Slave").size(12.0).color(theme::MUTED));
                if ui
                    .add(egui::DragValue::new(&mut app.settings.hanmatek_slave).range(1..=247))
                    .changed()
                {
                    app.mark_settings_dirty();
                }
                ui.label(RichText::new("Timeout").size(12.0).color(theme::MUTED));
                if ui
                    .add(
                        egui::DragValue::new(&mut app.settings.hanmatek_timeout_ms)
                            .speed(10)
                            .range(100..=5_000)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    app.mark_settings_dirty();
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !app.hanmatek_connection.is_connected(),
                        egui::Button::new("Connect"),
                    )
                    .clicked()
                {
                    app.connect_hanmatek();
                }
                if ui
                    .add_enabled(
                        app.hanmatek_connection.is_connected(),
                        egui::Button::new("Disconnect"),
                    )
                    .clicked()
                {
                    app.disconnect_hanmatek();
                }
                if ui.button("Refresh").clicked() {
                    app.refresh_hanmatek();
                }
                ui.add_space(8.0);
                theme::status_badge(ui, &app.hanmatek_connection);
            });
        });

        if let Some(snapshot) = &app.hanmatek_snapshot {
            let snapshot = snapshot.clone();

            // ── Output state (prominent) ──
            theme::section(ui, "Output State", |ui| {
                let (output_color, output_bg, output_text) = if snapshot.output_enabled {
                    (theme::OK, theme::OK_DIM, "OUTPUT  ON")
                } else {
                    (theme::ERROR, theme::ERROR_DIM, "OUTPUT  OFF")
                };

                ui.horizontal(|ui| {
                    let response = egui::Frame::group(ui.style())
                        .fill(output_bg)
                        .stroke(egui::Stroke::new(1.5, output_color))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(output_text)
                                    .size(18.0)
                                    .strong()
                                    .color(output_color),
                            );
                        });
                    let _ = response;

                    ui.add_space(12.0);
                    if snapshot.output_enabled {
                        if theme::danger_button(ui, "Turn OFF").clicked() {
                            app.set_hanmatek_output(false);
                        }
                    } else {
                        if theme::success_button(ui, "Turn ON").clicked() {
                            app.set_hanmatek_output(true);
                        }
                    }
                });
            });

            // ── Live measurements ──
            theme::section(ui, "Live Measurements", |ui| {
                ui.columns(3, |cols| {
                    theme::metric_card(
                        &mut cols[0],
                        "Voltage",
                        &format!("{:.2}", snapshot.voltage_display),
                        "V",
                    );
                    theme::metric_card(
                        &mut cols[1],
                        "Current",
                        &format!("{:.3}", snapshot.current_display),
                        "A",
                    );
                    theme::metric_card(
                        &mut cols[2],
                        "Power",
                        &format!("{:.3}", snapshot.power_display),
                        "W",
                    );
                });
            });

            // ── Setpoints ──
            theme::section(ui, "Setpoints", |ui| {
                theme::muted(
                    ui,
                    "Values are only applied when you click the Apply button.",
                );
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Voltage").size(12.0).color(theme::MUTED));
                    let valid = app.hanmatek_voltage_input.is_empty()
                        || app.hanmatek_voltage_input.trim().parse::<f32>().is_ok();
                    let text_color = if valid { theme::TEXT } else { theme::ERROR };
                    ui.add(
                        TextEdit::singleline(&mut app.hanmatek_voltage_input)
                            .desired_width(80.0)
                            .text_color(text_color),
                    );
                    ui.label(RichText::new("V").size(12.0).color(theme::MUTED));
                    if ui
                        .add_enabled(valid && !app.hanmatek_voltage_input.is_empty(), egui::Button::new(RichText::new("Apply").color(theme::ACCENT).strong())
                            .stroke(egui::Stroke::new(1.0, theme::ACCENT_DIM)))
                        .clicked()
                    {
                        app.apply_hanmatek_voltage();
                    }
                    ui.add_space(8.0);
                    theme::muted(ui, &format!("Set: {:.2} V", snapshot.voltage_setpoint));
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Current").size(12.0).color(theme::MUTED));
                    let valid = app.hanmatek_current_input.is_empty()
                        || app.hanmatek_current_input.trim().parse::<f32>().is_ok();
                    let text_color = if valid { theme::TEXT } else { theme::ERROR };
                    ui.add(
                        TextEdit::singleline(&mut app.hanmatek_current_input)
                            .desired_width(80.0)
                            .text_color(text_color),
                    );
                    ui.label(RichText::new("A").size(12.0).color(theme::MUTED));
                    if ui
                        .add_enabled(valid && !app.hanmatek_current_input.is_empty(), egui::Button::new(RichText::new("Apply").color(theme::ACCENT).strong())
                            .stroke(egui::Stroke::new(1.0, theme::ACCENT_DIM)))
                        .clicked()
                    {
                        app.apply_hanmatek_current();
                    }
                    ui.add_space(8.0);
                    theme::muted(ui, &format!("Set: {:.3} A", snapshot.current_setpoint));
                });
            });

            // ── Protection settings ──
            theme::section_collapsible(ui, "Protection Settings", true, |ui| {
                theme::muted(ui, "Over-voltage and over-current protection thresholds.");
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("OVP").size(12.0).color(theme::MUTED));
                    let valid = app.hanmatek_ovp_input.is_empty()
                        || app.hanmatek_ovp_input.trim().parse::<f32>().is_ok();
                    let text_color = if valid { theme::TEXT } else { theme::ERROR };
                    ui.add(
                        TextEdit::singleline(&mut app.hanmatek_ovp_input)
                            .desired_width(80.0)
                            .text_color(text_color),
                    );
                    ui.label(RichText::new("V").size(12.0).color(theme::MUTED));
                    if ui
                        .add_enabled(
                            valid && !app.hanmatek_ovp_input.is_empty(),
                            egui::Button::new(RichText::new("Apply").color(theme::ACCENT).strong())
                                .stroke(egui::Stroke::new(1.0, theme::ACCENT_DIM)),
                        )
                        .clicked()
                    {
                        app.apply_hanmatek_ovp();
                    }
                    ui.add_space(8.0);
                    theme::muted(ui, &format!("Set: {:.2} V", snapshot.ovp));
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new("OCP").size(12.0).color(theme::MUTED));
                    let valid = app.hanmatek_ocp_input.is_empty()
                        || app.hanmatek_ocp_input.trim().parse::<f32>().is_ok();
                    let text_color = if valid { theme::TEXT } else { theme::ERROR };
                    ui.add(
                        TextEdit::singleline(&mut app.hanmatek_ocp_input)
                            .desired_width(80.0)
                            .text_color(text_color),
                    );
                    ui.label(RichText::new("A").size(12.0).color(theme::MUTED));
                    if ui
                        .add_enabled(
                            valid && !app.hanmatek_ocp_input.is_empty(),
                            egui::Button::new(RichText::new("Apply").color(theme::ACCENT).strong())
                                .stroke(egui::Stroke::new(1.0, theme::ACCENT_DIM)),
                        )
                        .clicked()
                    {
                        app.apply_hanmatek_ocp();
                    }
                    ui.add_space(8.0);
                    theme::muted(ui, &format!("Set: {:.2} A", snapshot.ocp));
                });

                ui.add_space(4.0);
                theme::kv_row(ui, "OPP", format!("{:.2} W (read-only)", snapshot.opp));
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [140.0, 18.0],
                        egui::Label::new(
                            RichText::new("Protection Status").size(12.0).color(theme::MUTED),
                        ),
                    );
                    if snapshot.protection_status.is_ok() {
                        ui.label(
                            RichText::new("OK").size(12.0).strong().color(theme::OK),
                        );
                    } else {
                        for label in snapshot.protection_status.active_labels() {
                            let color = match label {
                                "OVP" | "OCP" | "OPP" => theme::ERROR,
                                _ => theme::WARN,
                            };
                            egui::Frame::NONE
                                .fill(theme::ERROR_DIM)
                                .corner_radius(egui::CornerRadius::same(3))
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(label)
                                            .size(11.0)
                                            .strong()
                                            .color(color),
                                    );
                                });
                        }
                    }
                });
            });

            // ── Device info ──
            theme::section_collapsible(ui, "Device Details", false, |ui| {
                theme::kv_row(
                    ui,
                    "Comm Address",
                    snapshot.communication_address.to_string(),
                );
                theme::kv_row(ui, "Serial Port", app.settings.hanmatek_port.clone());
                theme::kv_row(ui, "Baud Rate", app.settings.hanmatek_baud.to_string());
            });
        } else {
            // Not connected placeholder
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Connect to the power supply to see live data and controls.")
                        .size(13.0)
                        .color(theme::MUTED),
                );
            });
        }
    });
}
