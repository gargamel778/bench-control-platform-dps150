use eframe::egui::{self, Color32, ComboBox, Context, RichText, TextEdit, Ui};
use egui_material_icons::icons::*;

use crate::app::BenchControlApp;
use crate::devices::fnirsi::model::{FnirsiSnapshot, PRESET_COUNT, RegulationMode};
use crate::ui::card_layout::{CardState, snapping_card};
use crate::ui::theme;

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let mut layout = app.settings.card_layouts.tab_mut("fnirsi").clone();
    let force = app.card_layout_force_reposition;

    snapping_card(
        ctx,
        &mut layout,
        "fnirsi_connection",
        "Connection",
        ICON_CABLE,
        CardState::new(200.0, 20.0, 540.0, 200.0),
        true,
        force,
        |ui| {
            connection_content(app, ui);
        },
    );

    if let Some(snapshot) = &app.fnirsi_snapshot {
        let snapshot = snapshot.clone();

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_measurements",
            "Live Measurements",
            ICON_SPEED,
            CardState::new(760.0, 20.0, 500.0, 140.0),
            true,
            force,
            |ui| {
                measurements_content(&snapshot, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_output",
            "Output State",
            ICON_POWER_SETTINGS_NEW,
            CardState::new(200.0, 260.0, 340.0, 140.0),
            true,
            force,
            |ui| {
                output_state_content(app, &snapshot, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_setpoints",
            "Setpoints",
            ICON_TUNE,
            CardState::new(760.0, 200.0, 320.0, 160.0),
            true,
            force,
            |ui| {
                setpoints_content(app, &snapshot, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_protection",
            "Protection Settings",
            ICON_SHIELD,
            CardState::new(200.0, 440.0, 340.0, 240.0),
            true,
            force,
            |ui| {
                protection_content(app, &snapshot, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_presets",
            "Memory Presets",
            ICON_SAVE,
            CardState::new(760.0, 400.0, 300.0, 280.0),
            true,
            force,
            |ui| {
                presets_content(app, &snapshot, ui);
            },
        );

        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_details",
            "Device Details",
            ICON_INFO,
            CardState::new(200.0, 720.0, 300.0, 320.0),
            false,
            force,
            |ui| {
                device_details_content(app, &snapshot, ui);
            },
        );
    } else {
        snapping_card(
            ctx,
            &mut layout,
            "fnirsi_placeholder",
            "Status",
            ICON_INFO,
            CardState::new(200.0, 280.0, 560.0, 100.0),
            true,
            force,
            |ui| {
                ui.label(
                    RichText::new("Connect to the IPS3608 to see live data and controls.")
                        .size(13.0)
                        .color(theme::MUTED),
                );
            },
        );
    }

    let current = app.settings.card_layouts.tab_mut("fnirsi");
    if *current != layout {
        *current = layout;
        app.mark_settings_dirty();
    }
}

pub(crate) fn connection_content(app: &mut BenchControlApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Port").size(12.0).color(theme::MUTED));
        ComboBox::from_id_salt("fnirsi_port_select")
            .selected_text(if app.settings.fnirsi_port.is_empty() {
                "Select Port".to_string()
            } else {
                app.settings.fnirsi_port.clone()
            })
            .width(220.0)
            .show_ui(ui, |ui| {
                let ports = app.fnirsi_ports.clone();
                for port in ports {
                    if ui
                        .selectable_label(app.settings.fnirsi_port == port, &port)
                        .clicked()
                    {
                        app.settings.fnirsi_port = port;
                        app.mark_settings_dirty();
                    }
                }
            });
        if ui.button("Scan Ports").clicked() {
            app.refresh_fnirsi_ports();
        }
    });

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("or type path").size(11.0).color(theme::MUTED));
        if ui
            .add(TextEdit::singleline(&mut app.settings.fnirsi_port).desired_width(200.0))
            .changed()
        {
            app.mark_settings_dirty();
        }
    });

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Timeout").size(12.0).color(theme::MUTED));
        if ui
            .add(
                egui::DragValue::new(&mut app.settings.fnirsi_timeout_ms)
                    .speed(10)
                    .range(200..=5_000)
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
                !app.fnirsi_connection.is_connected(),
                egui::Button::new("Connect"),
            )
            .clicked()
        {
            app.connect_fnirsi();
        }
        if ui
            .add_enabled(
                app.fnirsi_connection.is_connected(),
                egui::Button::new("Disconnect"),
            )
            .clicked()
        {
            app.disconnect_fnirsi();
        }
        if ui.button("Refresh").clicked() {
            app.refresh_fnirsi();
        }
        ui.add_space(8.0);
        theme::status_badge(ui, &app.fnirsi_connection);
    });

    ui.add_space(4.0);
    theme::muted(ui, "Disconnect hands control back to the front panel.");
}

pub(crate) fn output_state_content(
    app: &mut BenchControlApp,
    snapshot: &FnirsiSnapshot,
    ui: &mut Ui,
) {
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
                app.set_fnirsi_output(false);
            }
        } else if theme::success_button(ui, "Turn ON").clicked() {
            app.set_fnirsi_output(true);
        }
    });

    ui.add_space(6.0);
    let mode_color = match (snapshot.output_enabled, snapshot.regulation_mode) {
        (false, _) => theme::MUTED,
        (true, RegulationMode::ConstantVoltage) => theme::OK,
        (true, RegulationMode::ConstantCurrent) => theme::WARN,
        (true, RegulationMode::Unknown(_)) => theme::MUTED,
    };
    status_row(
        ui,
        "Regulation",
        snapshot.regulation_mode.to_string(),
        mode_color,
    );
    status_row(
        ui,
        "Protection",
        snapshot.protection.to_string(),
        if snapshot.protection.is_ok() {
            theme::OK
        } else {
            theme::ERROR
        },
    );
}

pub(crate) fn measurements_content(snapshot: &FnirsiSnapshot, ui: &mut Ui) {
    ui.columns(3, |cols| {
        theme::metric_card(
            &mut cols[0],
            "Voltage",
            &format!("{:.3}", snapshot.voltage_output),
            "V",
        );
        theme::metric_card(
            &mut cols[1],
            "Current",
            &format!("{:.3}", snapshot.current_output),
            "A",
        );
        theme::metric_card(
            &mut cols[2],
            "Power",
            &format!("{:.3}", snapshot.power_output),
            "W",
        );
    });
}

pub(crate) fn setpoints_content(app: &mut BenchControlApp, snapshot: &FnirsiSnapshot, ui: &mut Ui) {
    theme::muted(
        ui,
        "Values are only applied when you click the Apply button.",
    );
    ui.add_space(4.0);

    if theme::setpoint_row(
        ui,
        "Voltage",
        "V",
        &mut app.fnirsi_voltage_input,
        format!("Set: {:.2} V", snapshot.voltage_setpoint),
    ) {
        app.apply_fnirsi_voltage();
    }

    if theme::setpoint_row(
        ui,
        "Current",
        "A",
        &mut app.fnirsi_current_input,
        format!("Set: {:.3} A", snapshot.current_setpoint),
    ) {
        app.apply_fnirsi_current();
    }
}

pub(crate) fn protection_content(
    app: &mut BenchControlApp,
    snapshot: &FnirsiSnapshot,
    ui: &mut Ui,
) {
    if theme::setpoint_row(
        ui,
        "OVP",
        "V",
        &mut app.fnirsi_ovp_input,
        format!("Set: {:.2} V", snapshot.ovp),
    ) {
        app.apply_fnirsi_ovp();
    }

    if theme::setpoint_row(
        ui,
        "OCP",
        "A",
        &mut app.fnirsi_ocp_input,
        format!("Set: {:.3} A", snapshot.ocp),
    ) {
        app.apply_fnirsi_ocp();
    }

    if theme::setpoint_row(
        ui,
        "OPP",
        "W",
        &mut app.fnirsi_opp_input,
        format!("Set: {:.1} W", snapshot.opp),
    ) {
        app.apply_fnirsi_opp();
    }

    ui.add_space(4.0);
    theme::kv_row(ui, "OTP", format!("{:.0} \u{00B0}C", snapshot.otp));
    theme::kv_row(ui, "LVP", format!("{:.1} V", snapshot.lvp));
    status_row(
        ui,
        "Protection Status",
        snapshot.protection.to_string(),
        if snapshot.protection.is_ok() {
            theme::OK
        } else {
            theme::ERROR
        },
    );
}

pub(crate) fn presets_content(app: &mut BenchControlApp, snapshot: &FnirsiSnapshot, ui: &mut Ui) {
    theme::muted(
        ui,
        "Save current setpoints or recall stored presets (M1\u{2013}M6).",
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
                app.recall_fnirsi_preset(i as u8);
            }
            if ui.button("Save").clicked() {
                app.save_fnirsi_preset(i as u8);
            }
        });
    }
}

pub(crate) fn device_details_content(
    app: &mut BenchControlApp,
    snapshot: &FnirsiSnapshot,
    ui: &mut Ui,
) {
    theme::kv_row(ui, "Model", snapshot.model.clone());
    theme::kv_row(
        ui,
        "Temperature",
        format!("{:.1} \u{00B0}C", snapshot.temperature),
    );
    theme::kv_row(
        ui,
        "Internal Rail",
        format!("{:.2} V", snapshot.input_voltage),
    );
    theme::kv_row(
        ui,
        "Limits",
        format!(
            "{:.1} V / {:.2} A",
            snapshot.max_voltage, snapshot.max_current
        ),
    );
    theme::kv_row(
        ui,
        "Metering",
        if snapshot.metering_enabled {
            "ON"
        } else {
            "OFF"
        },
    );
    theme::kv_row(ui, "Capacity", format!("{:.4} Ah", snapshot.capacity_ah));
    theme::kv_row(ui, "Energy", format!("{:.4} Wh", snapshot.energy_wh));
    theme::kv_row(ui, "Brightness", snapshot.brightness.to_string());
    theme::kv_row(ui, "Volume", snapshot.volume.to_string());
    theme::kv_row(ui, "Serial Port", app.settings.fnirsi_port.clone());
}

fn status_row(ui: &mut Ui, label: &str, value: String, color: Color32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [140.0, 18.0],
            egui::Label::new(RichText::new(label).size(12.0).color(theme::MUTED)),
        );
        ui.label(RichText::new(value).size(12.0).strong().color(color));
    });
}
