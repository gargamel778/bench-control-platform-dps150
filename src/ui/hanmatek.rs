use eframe::egui::{self, ComboBox, RichText, TextEdit, Ui};

use crate::app::HomeControlApp;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    ui.heading("Hanmatek HM310T");
    ui.add_space(10.0);

    crate::ui::theme::section(ui, "Connection", |ui| {
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_label("Detected Ports")
                .selected_text(if app.settings.hanmatek_port.is_empty() {
                    "Select Port".to_string()
                } else {
                    app.settings.hanmatek_port.clone()
                })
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
            if ui.button("Refresh Ports").clicked() {
                app.refresh_hanmatek_ports();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Manual Port");
            if ui
                .add(TextEdit::singleline(&mut app.settings.hanmatek_port).desired_width(240.0))
                .changed()
            {
                app.mark_settings_dirty();
            }
            ui.label("Baud");
            if ui
                .add(egui::DragValue::new(&mut app.settings.hanmatek_baud).range(1_200..=115_200))
                .changed()
            {
                app.mark_settings_dirty();
            }
            ui.label("Slave");
            if ui
                .add(egui::DragValue::new(&mut app.settings.hanmatek_slave).range(1..=247))
                .changed()
            {
                app.mark_settings_dirty();
            }
            ui.label("Timeout (ms)");
            if ui
                .add(
                    egui::DragValue::new(&mut app.settings.hanmatek_timeout_ms)
                        .speed(10)
                        .range(100..=5_000),
                )
                .changed()
            {
                app.mark_settings_dirty();
            }
            crate::ui::theme::status_badge(ui, &app.hanmatek_connection);
        });
        ui.add_space(8.0);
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
            if ui.button("Refresh Live Values").clicked() {
                app.refresh_hanmatek();
            }
        });
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Live Status", |ui| {
        if let Some(snapshot) = &app.hanmatek_snapshot {
            let output_text = if snapshot.output_enabled {
                RichText::new("OUTPUT ON")
                    .strong()
                    .color(crate::ui::theme::OK)
            } else {
                RichText::new("OUTPUT OFF")
                    .strong()
                    .color(crate::ui::theme::ERROR)
            };
            ui.label(output_text);
            ui.add_space(6.0);
            crate::ui::theme::kv_row(
                ui,
                "Voltage Setpoint",
                format!("{:.2} V", snapshot.voltage_setpoint),
            );
            crate::ui::theme::kv_row(
                ui,
                "Current Setpoint",
                format!("{:.3} A", snapshot.current_setpoint),
            );
            crate::ui::theme::kv_row(
                ui,
                "Measured Voltage",
                format!("{:.2} V", snapshot.voltage_display),
            );
            crate::ui::theme::kv_row(
                ui,
                "Measured Current",
                format!("{:.3} A", snapshot.current_display),
            );
            crate::ui::theme::kv_row(
                ui,
                "Measured Power",
                format!("{:.3} W", snapshot.power_display),
            );
            crate::ui::theme::kv_row(
                ui,
                "Protection Status",
                snapshot.protection_status.to_string(),
            );
            crate::ui::theme::kv_row(
                ui,
                "Comm Address",
                snapshot.communication_address.to_string(),
            );
            crate::ui::theme::kv_row(
                ui,
                "OPP",
                format!("{:.2} W (read-only in v1)", snapshot.opp),
            );
        } else {
            crate::ui::theme::muted(
                ui,
                "Connect to the PSU to see live measurements and output state.",
            );
        }
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Output and Setpoints", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Output ON").clicked() {
                app.set_hanmatek_output(true);
            }
            if ui.button("Output OFF").clicked() {
                app.set_hanmatek_output(false);
            }
        });
        crate::ui::theme::muted(
            ui,
            "Writes are always explicit. The PSU will not change state until you click an apply button.",
        );

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Voltage (V)");
            ui.add(TextEdit::singleline(&mut app.hanmatek_voltage_input).desired_width(100.0));
            if ui.button("Apply Voltage").clicked() {
                app.apply_hanmatek_voltage();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Current (A)");
            ui.add(TextEdit::singleline(&mut app.hanmatek_current_input).desired_width(100.0));
            if ui.button("Apply Current").clicked() {
                app.apply_hanmatek_current();
            }
        });
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Protection Controls", |ui| {
        ui.horizontal(|ui| {
            ui.label("OVP (V)");
            ui.add(TextEdit::singleline(&mut app.hanmatek_ovp_input).desired_width(100.0));
            if ui.button("Apply OVP").clicked() {
                app.apply_hanmatek_ovp();
            }
        });
        ui.horizontal(|ui| {
            ui.label("OCP (A)");
            ui.add(TextEdit::singleline(&mut app.hanmatek_ocp_input).desired_width(100.0));
            if ui.button("Apply OCP").clicked() {
                app.apply_hanmatek_ocp();
            }
        });
        crate::ui::theme::muted(
            ui,
            "OVP and OCP are exposed in v1 because they are stable in the prototype. OPP remains read-only until its scaling is validated on this hardware.",
        );
    });
}
