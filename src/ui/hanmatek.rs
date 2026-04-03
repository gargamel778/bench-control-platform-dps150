use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};
use egui_material_icons::icons::*;

use crate::app::HomeControlApp;
use crate::devices::hanmatek::model::PRESET_COUNT;
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Power Supply", "Hanmatek HM310T");

    ScrollArea::vertical().show(ui, |ui| {
        if let Some(snapshot) = &app.hanmatek_snapshot {
            let snapshot = snapshot.clone();

            measurements_section(&snapshot, ui);

            if ui.available_width() >= 800.0 {
                ui.columns(2, |cols| {
                    connection_section(app, &mut cols[0]);
                    output_state_section(app, &snapshot, &mut cols[0]);
                    presets_section(app, &snapshot, &mut cols[0]);

                    setpoints_section(app, &snapshot, &mut cols[1]);
                    protection_section(app, &snapshot, &mut cols[1]);
                    device_details_section(app, &snapshot, &mut cols[1]);
                });
            } else {
                connection_section(app, ui);
                output_state_section(app, &snapshot, ui);
                setpoints_section(app, &snapshot, ui);
                protection_section(app, &snapshot, ui);
                presets_section(app, &snapshot, ui);
                device_details_section(app, &snapshot, ui);
            }
        } else {
            connection_section(app, ui);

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

fn connection_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_CABLE, "Connection", |ui| {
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
}

fn output_state_section(
    app: &mut HomeControlApp,
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section(ui, ICON_POWER_SETTINGS_NEW, "Output State", |ui| {
        let (output_color, output_bg, output_text) = if snapshot.output_enabled {
            (theme::OK, theme::OK_DIM, "OUTPUT  ON")
        } else {
            (theme::ERROR, theme::ERROR_DIM, "OUTPUT  OFF")
        };

        ui.horizontal(|ui| {
            egui::Frame::group(ui.style())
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
}

fn measurements_section(
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section(ui, ICON_SPEED, "Live Measurements", |ui| {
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
}

fn setpoints_section(
    app: &mut HomeControlApp,
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section(ui, ICON_TUNE, "Setpoints", |ui| {
        theme::muted(
            ui,
            "Values are only applied when you click the Apply button.",
        );
        ui.add_space(4.0);

        if setpoint_row(
            ui,
            "Voltage",
            "V",
            &mut app.hanmatek_voltage_input,
            format!("Set: {:.2} V", snapshot.voltage_setpoint),
        ) {
            app.apply_hanmatek_voltage();
        }

        if setpoint_row(
            ui,
            "Current",
            "A",
            &mut app.hanmatek_current_input,
            format!("Set: {:.3} A", snapshot.current_setpoint),
        ) {
            app.apply_hanmatek_current();
        }
    });
}

fn protection_section(
    app: &mut HomeControlApp,
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section(ui, ICON_SHIELD, "Protection Settings", |ui| {
        if setpoint_row(
            ui,
            "OVP",
            "V",
            &mut app.hanmatek_ovp_input,
            format!("Set: {:.2} V", snapshot.ovp),
        ) {
            app.apply_hanmatek_ovp();
        }

        if setpoint_row(
            ui,
            "OCP",
            "A",
            &mut app.hanmatek_ocp_input,
            format!("Set: {:.2} A", snapshot.ocp),
        ) {
            app.apply_hanmatek_ocp();
        }

        if setpoint_row(
            ui,
            "OPP",
            "W",
            &mut app.hanmatek_opp_input,
            format!("Set: {:.2} W", snapshot.opp),
        ) {
            app.apply_hanmatek_opp();
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_sized(
                [140.0, 18.0],
                egui::Label::new(
                    RichText::new("Protection Status")
                        .size(12.0)
                        .color(theme::MUTED),
                ),
            );
            if snapshot.protection_status.is_ok() {
                ui.label(RichText::new("OK").size(12.0).strong().color(theme::OK));
            } else {
                for label in snapshot.protection_status.active_labels() {
                    let color = match label {
                        "OVP" | "OCP" | "OPP" | "OTP" | "SCP" => theme::ERROR,
                        _ => theme::WARN,
                    };
                    egui::Frame::NONE
                        .fill(theme::ERROR_DIM)
                        .corner_radius(egui::CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(label).size(11.0).strong().color(color),
                            );
                        });
                }
            }
        });
    });
}

fn presets_section(
    app: &mut HomeControlApp,
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section(ui, ICON_SAVE, "Memory Presets", |ui| {
        theme::muted(
            ui,
            "Save current setpoints or recall stored presets (M1–M6).",
        );
        ui.add_space(4.0);

        for i in 0..PRESET_COUNT {
            let preset = &snapshot.presets[i];
            ui.horizontal(|ui| {
                ui.add_sized(
                    [32.0, 18.0],
                    egui::Label::new(
                        RichText::new(format!("M{}", i + 1))
                            .size(12.0)
                            .strong()
                            .color(theme::ACCENT),
                    ),
                );
                ui.label(
                    RichText::new(format!("{:.2} V / {:.3} A", preset.voltage, preset.current))
                        .size(12.0)
                        .color(theme::TEXT),
                );
                ui.add_space(8.0);
                if ui.button("Recall").clicked() {
                    app.recall_hanmatek_preset(i as u8);
                }
                if ui.button("Save").clicked() {
                    app.save_hanmatek_preset(i as u8);
                }
            });
        }
    });
}

fn device_details_section(
    app: &mut HomeControlApp,
    snapshot: &crate::devices::hanmatek::model::HanmatekSnapshot,
    ui: &mut Ui,
) {
    theme::section_collapsible(ui, ICON_INFO, "Device Details", false, |ui| {
        theme::kv_row(ui, "Model", format!("{}", snapshot.model_id));
        theme::kv_row(
            ui,
            "Comm Address",
            snapshot.communication_address.to_string(),
        );
        theme::kv_row(ui, "Serial Port", app.settings.hanmatek_port.clone());
        theme::kv_row(ui, "Baud Rate", app.settings.hanmatek_baud.to_string());

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_sized(
                [140.0, 18.0],
                egui::Label::new(RichText::new("Buzzer").size(12.0).color(theme::MUTED)),
            );
            match snapshot.buzzer_enabled {
                Some(enabled) => {
                    let (label, color) = if enabled {
                        ("ON", theme::OK)
                    } else {
                        ("OFF", theme::MUTED)
                    };
                    if ui
                        .button(RichText::new(label).size(12.0).color(color))
                        .clicked()
                    {
                        app.set_hanmatek_buzzer(!enabled);
                    }
                }
                None => {
                    ui.label(
                        RichText::new("not available")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                }
            }
        });
    });
}

/// Reusable row for a validated numeric input with Apply button.
/// Returns `true` when the Apply button is clicked with valid input.
fn setpoint_row(
    ui: &mut Ui,
    label: &str,
    unit: &str,
    input: &mut String,
    current_text: String,
) -> bool {
    let mut applied = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            [56.0, 18.0],
            egui::Label::new(RichText::new(label).size(12.0).color(theme::MUTED)),
        );
        let valid = input.is_empty() || input.trim().parse::<f32>().is_ok();
        let text_color = if valid { theme::TEXT } else { theme::ERROR };
        ui.add(
            TextEdit::singleline(input)
                .desired_width(80.0)
                .text_color(text_color),
        );
        ui.label(RichText::new(unit).size(12.0).color(theme::MUTED));
        if ui
            .add_enabled(
                valid && !input.is_empty(),
                egui::Button::new(RichText::new("Apply").color(theme::ACCENT).strong())
                    .stroke(egui::Stroke::new(1.0, theme::ACCENT_DIM)),
            )
            .clicked()
        {
            applied = true;
        }
        ui.add_space(4.0);
        theme::muted(ui, &current_text);
    });
    applied
}
