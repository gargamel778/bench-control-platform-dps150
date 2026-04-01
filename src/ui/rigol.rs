use std::fmt::Display;

use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};

use crate::app::HomeControlApp;
use crate::devices::rigol::model::{Field, MeasurementResult, format_time};

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    ui.heading("Rigol DHO924S");
    ui.add_space(10.0);

    crate::ui::theme::section(ui, "Connection", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Host / IP");
            if ui
                .add(TextEdit::singleline(&mut app.settings.rigol_host).desired_width(180.0))
                .changed()
            {
                app.mark_settings_dirty();
            }
            ui.label("Port");
            if ui
                .add(egui::DragValue::new(&mut app.settings.rigol_port).range(1..=65535))
                .changed()
            {
                app.mark_settings_dirty();
            }
            ui.label("Timeout (ms)");
            if ui
                .add(
                    egui::DragValue::new(&mut app.settings.rigol_timeout_ms)
                        .speed(10)
                        .range(100..=20_000),
                )
                .changed()
            {
                app.mark_settings_dirty();
            }
            crate::ui::theme::status_badge(ui, &app.rigol_connection);
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !app.rigol_connection.is_connected(),
                    egui::Button::new("Connect"),
                )
                .clicked()
            {
                app.connect_rigol();
            }
            if ui
                .add_enabled(
                    app.rigol_connection.is_connected(),
                    egui::Button::new("Disconnect"),
                )
                .clicked()
            {
                app.disconnect_rigol();
            }
            if ui.button("Refresh Status").clicked() {
                app.refresh_rigol();
            }
        });
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Identity and Status", |ui| {
        if let Some(snapshot) = &app.rigol_snapshot {
            if let Some(identity) = &snapshot.identity {
                crate::ui::theme::kv_row(ui, "Identity", identity.to_string());
            }
            crate::ui::theme::kv_row(ui, "Run State", field_text(&snapshot.run_state));
            crate::ui::theme::kv_row(ui, "Acquire Type", field_text(&snapshot.acquire_type));
            crate::ui::theme::kv_row(
                ui,
                "Timebase",
                format!(
                    "{}/div | {}",
                    field_text_with(&snapshot.timebase.scale_seconds, |value| format_time(
                        *value
                    )),
                    field_text_with(&snapshot.timebase.offset_seconds, |value| format_time(
                        *value
                    ))
                ),
            );
            crate::ui::theme::kv_row(
                ui,
                "Trigger",
                format!(
                    "{} | {} | {}",
                    field_text(&snapshot.trigger.source),
                    field_text_with(&snapshot.trigger.level_volts, |value| format!(
                        "{value:.3} V"
                    )),
                    field_text(&snapshot.trigger.mode)
                ),
            );
            ui.add_space(8.0);
            ui.label(RichText::new("Channels").strong());
            for channel in &snapshot.channels {
                crate::ui::theme::kv_row(
                    ui,
                    &format!("CH{}", channel.channel),
                    format!(
                        "{} | {} | {} | {} | {}",
                        field_text_with(&channel.enabled, |value| if *value {
                            "ON".to_string()
                        } else {
                            "OFF".to_string()
                        }),
                        field_text_with(&channel.scale_volts, |value| format!("{value:.3} V/div")),
                        field_text_with(&channel.offset_volts, |value| format!("{value:.3} V")),
                        field_text(&channel.coupling),
                        field_text_with(&channel.probe_ratio, |value| format!("{value:.0}x"))
                    ),
                );
            }

            ui.add_space(8.0);
            ui.label(RichText::new("Readouts").strong());
            crate::ui::theme::kv_row(
                ui,
                "Frequency CH1",
                measurement_text(&snapshot.measurements.frequency_ch1),
            );
            crate::ui::theme::kv_row(
                ui,
                "Vpp CH1",
                measurement_text(&snapshot.measurements.vpp_ch1),
            );
            crate::ui::theme::kv_row(
                ui,
                "Vrms CH1",
                measurement_text(&snapshot.measurements.vrms_ch1),
            );
        } else {
            crate::ui::theme::muted(ui, "Connect and refresh to load Rigol status.");
        }
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "SCPI Console", |ui| {
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut app.rigol_console_input).desired_width(460.0));
            if ui.button("Query").clicked() {
                app.send_rigol_query();
            }
            if ui.button("Send").clicked() {
                app.send_rigol_command();
            }
        });
        crate::ui::theme::muted(
            ui,
            "Use Query for commands ending in '?' and Send for explicit write/debug commands you trust.",
        );
        ui.add_space(8.0);
        ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            if app.rigol_console_history.is_empty() {
                crate::ui::theme::muted(ui, "No SCPI console history yet.");
            }
            for entry in app.rigol_console_history.iter().rev() {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.timestamp).monospace().small());
                        ui.label(RichText::new(&entry.command).monospace());
                    });
                    if let Some(response) = &entry.response {
                        ui.label(RichText::new(response).monospace());
                    }
                    if let Some(error) = &entry.error {
                        ui.label(RichText::new(error).small().color(crate::ui::theme::ERROR));
                    }
                });
                ui.add_space(6.0);
            }
        });
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Exports", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Save Screenshot").clicked() {
                app.save_rigol_screenshot();
            }
            ComboBox::from_label("Waveform Channel")
                .selected_text(format!("CH{}", app.rigol_waveform_channel))
                .show_ui(ui, |ui| {
                    for channel in 1..=4 {
                        ui.selectable_value(
                            &mut app.rigol_waveform_channel,
                            channel,
                            format!("CH{channel}"),
                        );
                    }
                });
            if ui.button("Export Waveform CSV").clicked() {
                app.export_rigol_waveform();
            }
        });
        crate::ui::theme::muted(
            ui,
            "Waveform export explicitly stops acquisition, reads the selected channel memory, writes a CSV file, and then resumes acquisition.",
        );
    });
}

fn field_text<T: Display>(field: &Field<T>) -> String {
    field_text_with(field, |value| value.to_string())
}

fn field_text_with<T>(field: &Field<T>, formatter: impl FnOnce(&T) -> String) -> String {
    match (&field.value, &field.error) {
        (Some(value), _) => formatter(value),
        (None, Some(error)) => format!("Unavailable ({error})"),
        (None, None) => "Unavailable".to_string(),
    }
}

fn measurement_text(field: &Field<MeasurementResult>) -> String {
    field_text_with(field, |value| {
        format!("{} CH{} = {:.6}", value.item, value.channel, value.value)
    })
}
