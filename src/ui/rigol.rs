use std::fmt::Display;

use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};

use crate::app::{HomeControlApp, ScreenshotStatus};
use crate::devices::rigol::model::{Field, MeasurementResult, format_time};
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Oscilloscope", "Rigol DHO924S");

    ScrollArea::vertical().show(ui, |ui| {
        // ── Connection ──
        theme::section(ui, "Connection", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Host").size(12.0).color(theme::MUTED));
                if ui
                    .add(TextEdit::singleline(&mut app.settings.rigol_host).desired_width(160.0))
                    .changed()
                {
                    app.mark_settings_dirty();
                }
                ui.label(RichText::new("Port").size(12.0).color(theme::MUTED));
                if ui
                    .add(egui::DragValue::new(&mut app.settings.rigol_port).range(1..=65535))
                    .changed()
                {
                    app.mark_settings_dirty();
                }
                ui.label(RichText::new("Timeout").size(12.0).color(theme::MUTED));
                if ui
                    .add(
                        egui::DragValue::new(&mut app.settings.rigol_timeout_ms)
                            .speed(10)
                            .range(100..=20_000)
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
                ui.add_space(8.0);
                theme::status_badge(ui, &app.rigol_connection);
            });
        });

        // ── Screenshot preview (central feature) ──
        theme::section(ui, "Screen Preview", |ui| {
            // Action row
            ui.horizontal(|ui| {
                let can_fetch = app.rigol_connection.is_connected()
                    && app.screenshot_status != ScreenshotStatus::Fetching;

                if ui
                    .add_enabled(can_fetch, egui::Button::new("\u{21BB} Capture"))
                    .clicked()
                {
                    app.fetch_screenshot();
                }

                let has_image = app.screenshot_png_cache.is_some();
                if ui
                    .add_enabled(has_image, egui::Button::new("\u{1F4BE} Save PNG"))
                    .clicked()
                {
                    app.save_screenshot_to_file();
                }

                ui.add_space(8.0);
                ui.checkbox(&mut app.screenshot_auto_refresh, "Auto-refresh");
                if app.screenshot_auto_refresh {
                    theme::muted(ui, "(every 2s)");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match app.screenshot_status {
                        ScreenshotStatus::Idle => {
                            theme::muted(ui, "No preview yet");
                        }
                        ScreenshotStatus::Fetching => {
                            ui.label(
                                RichText::new("Fetching...")
                                    .size(11.0)
                                    .color(theme::WARN),
                            );
                        }
                        ScreenshotStatus::Ready => {
                            if let Some(last) = app.screenshot_last_fetch {
                                let ago = last.elapsed().as_secs();
                                ui.label(
                                    RichText::new(format!("Updated {ago}s ago"))
                                        .size(11.0)
                                        .color(theme::OK),
                                );
                            }
                        }
                        ScreenshotStatus::Error => {
                            let msg = app
                                .screenshot_error
                                .as_deref()
                                .unwrap_or("Unknown error");
                            ui.label(
                                RichText::new(msg).size(11.0).color(theme::ERROR),
                            );
                        }
                    }
                });
            });

            ui.add_space(4.0);

            // Preview area
            if let Some(texture) = &app.screenshot_texture {
                let available_width = ui.available_width();
                let tex_size = texture.size_vec2();
                let aspect = tex_size.x / tex_size.y;
                let display_width = available_width.min(900.0);
                let display_height = display_width / aspect;

                let image = egui::Image::new(texture)
                    .fit_to_exact_size(egui::vec2(display_width, display_height))
                    .corner_radius(egui::CornerRadius::same(4));
                ui.add(image);
            } else {
                // Empty preview placeholder
                let available_width = ui.available_width();
                let height = (available_width * 0.6).min(340.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(available_width, height), egui::Sense::hover());
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::same(4),
                    theme::SURFACE_RAISED,
                );
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if app.rigol_connection.is_connected() {
                        "Click Capture to fetch the oscilloscope screen"
                    } else {
                        "Connect to the Rigol to enable screen preview"
                    },
                    egui::FontId::proportional(13.0),
                    theme::MUTED,
                );
            }
        });

        // ── Identity & Status ──
        theme::section_collapsible(ui, "Instrument Status", true, |ui| {
            if let Some(snapshot) = &app.rigol_snapshot {
                if let Some(identity) = &snapshot.identity {
                    theme::kv_row(ui, "Identity", identity.to_string());
                }
                theme::kv_row(ui, "Run State", field_text(&snapshot.run_state));
                theme::kv_row(ui, "Acquire Type", field_text(&snapshot.acquire_type));
                theme::kv_row(
                    ui,
                    "Timebase",
                    format!(
                        "{}/div  offset {}",
                        field_text_with(&snapshot.timebase.scale_seconds, |v| format_time(*v)),
                        field_text_with(&snapshot.timebase.offset_seconds, |v| format_time(*v))
                    ),
                );
                theme::kv_row(
                    ui,
                    "Trigger",
                    format!(
                        "{} | {} | {}",
                        field_text(&snapshot.trigger.source),
                        field_text_with(&snapshot.trigger.level_volts, |v| format!("{v:.3} V")),
                        field_text(&snapshot.trigger.mode)
                    ),
                );

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Channels")
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                );
                for ch in &snapshot.channels {
                    let enabled = field_text_with(&ch.enabled, |v| {
                        if *v { "ON" } else { "OFF" }.to_string()
                    });
                    theme::kv_row(
                        ui,
                        &format!("CH{}", ch.channel),
                        format!(
                            "{} | {} | {} | {} | {}",
                            enabled,
                            field_text_with(&ch.scale_volts, |v| format!("{v:.3} V/div")),
                            field_text_with(&ch.offset_volts, |v| format!("{v:.3} V")),
                            field_text(&ch.coupling),
                            field_text_with(&ch.probe_ratio, |v| format!("{v:.0}x"))
                        ),
                    );
                }

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Measurements")
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                );
                theme::kv_row(
                    ui,
                    "Freq CH1",
                    measurement_text(&snapshot.measurements.frequency_ch1),
                );
                theme::kv_row(
                    ui,
                    "Vpp CH1",
                    measurement_text(&snapshot.measurements.vpp_ch1),
                );
                theme::kv_row(
                    ui,
                    "Vrms CH1",
                    measurement_text(&snapshot.measurements.vrms_ch1),
                );
            } else {
                theme::muted(ui, "Connect and refresh to load status.");
            }
        });

        // ── Exports ──
        theme::section_collapsible(ui, "Data Export", true, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Save Screenshot to File").clicked() {
                    app.save_rigol_screenshot();
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ComboBox::from_label("Channel")
                    .selected_text(format!("CH{}", app.rigol_waveform_channel))
                    .show_ui(ui, |ui| {
                        for ch in 1..=4 {
                            ui.selectable_value(
                                &mut app.rigol_waveform_channel,
                                ch,
                                format!("CH{ch}"),
                            );
                        }
                    });
                if ui.button("Export Waveform CSV").clicked() {
                    app.export_rigol_waveform();
                }
            });
            theme::muted(
                ui,
                "Waveform export stops acquisition, reads memory, writes CSV, then resumes.",
            );
        });

        // ── SCPI Console ──
        theme::section_collapsible(ui, "SCPI Console", false, |ui| {
            ui.horizontal(|ui| {
                let response = ui.add(
                    TextEdit::singleline(&mut app.rigol_console_input)
                        .desired_width(400.0)
                        .hint_text("Enter SCPI command..."),
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if app.rigol_console_input.trim().ends_with('?') {
                        app.send_rigol_query();
                    } else {
                        app.send_rigol_command();
                    }
                }
                if ui.button("Query").clicked() {
                    app.send_rigol_query();
                }
                if ui.button("Send").clicked() {
                    app.send_rigol_command();
                }
            });
            theme::muted(ui, "Press Enter to auto-detect query vs command. Use Query for '?' commands, Send for writes.");

            ui.add_space(4.0);
            ScrollArea::vertical()
                .max_height(200.0)
                .id_salt("scpi_console")
                .show(ui, |ui| {
                    if app.rigol_console_history.is_empty() {
                        theme::muted(ui, "No console history yet.");
                    }
                    for entry in app.rigol_console_history.iter().rev() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&entry.timestamp)
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::MUTED),
                            );
                            ui.label(
                                RichText::new(&entry.command)
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::ACCENT_WARM),
                            );
                        });
                        if let Some(response) = &entry.response {
                            ui.label(
                                RichText::new(format!("  {response}"))
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::TEXT_SECONDARY),
                            );
                        }
                        if let Some(error) = &entry.error {
                            ui.label(
                                RichText::new(format!("  {error}"))
                                    .size(11.0)
                                    .monospace()
                                    .color(theme::ERROR),
                            );
                        }
                        ui.add_space(2.0);
                    }
                });
        });
    });
}

fn field_text<T: Display>(field: &Field<T>) -> String {
    field_text_with(field, |value| value.to_string())
}

fn field_text_with<T>(field: &Field<T>, formatter: impl FnOnce(&T) -> String) -> String {
    match (&field.value, &field.error) {
        (Some(value), _) => formatter(value),
        (None, Some(error)) => format!("-- ({error})"),
        (None, None) => "--".to_string(),
    }
}

fn measurement_text(field: &Field<MeasurementResult>) -> String {
    field_text_with(field, |value| {
        format!("{} CH{} = {:.6}", value.item, value.channel, value.value)
    })
}
