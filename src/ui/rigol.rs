use std::fmt::Display;

use eframe::egui::{self, ComboBox, RichText, ScrollArea, TextEdit, Ui};

use crate::app::{HomeControlApp, ScreenshotStatus};
use crate::devices::rigol::model::{
    AcquireType, ChannelCoupling, Field, MeasurementKind, MeasurementResult, TriggerSource,
    TriggerSweep, format_measurement_value, format_time,
};
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Oscilloscope", "Rigol DHO924S");

    ScrollArea::vertical().show(ui, |ui| {
        connection_section(app, ui);
        if ui.available_width() >= 1100.0 {
            ui.columns(2, |cols| {
                acquisition_section(app, &mut cols[0]);
                screenshot_section(app, &mut cols[1]);
                timebase_section(app, &mut cols[0]);
                export_section(app, &mut cols[1]);
                trigger_section(app, &mut cols[0]);
            });
        } else {
            acquisition_section(app, ui);
            timebase_section(app, ui);
            trigger_section(app, ui);
            screenshot_section(app, ui);
            export_section(app, ui);
        }
        channel_controls_section(app, ui);
        measurements_section(app, ui);
        console_section(app, ui);
    });
}

fn connection_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Connection & Status", |ui| {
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

        theme::muted(
            ui,
            "Live polling runs automatically every 1 second while connected.",
        );
        ui.add_space(6.0);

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
                    field_text(&snapshot.trigger.sweep_mode)
                ),
            );
        } else {
            theme::muted(ui, "Connect to start live Rigol polling and controls.");
        }
    });
}

fn acquisition_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Acquisition Controls", |ui| {
        let connected = app.rigol_connection.is_connected();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(connected, egui::Button::new("Run"))
                .clicked()
            {
                app.rigol_run();
            }
            if ui
                .add_enabled(connected, egui::Button::new("Stop"))
                .clicked()
            {
                app.rigol_stop();
            }
            if ui
                .add_enabled(connected, egui::Button::new("Single"))
                .clicked()
            {
                app.rigol_single();
            }
            if ui
                .add_enabled(connected, egui::Button::new("Force Trigger"))
                .clicked()
            {
                app.rigol_force_trigger();
            }
            if ui
                .add_enabled(connected, egui::Button::new("Autoset"))
                .clicked()
            {
                app.rigol_autoset();
            }
        });

        ui.add_space(6.0);
        let current_acquire = app
            .rigol_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.acquire_type.value.clone());

        ui.horizontal(|ui| {
            ui.label(RichText::new("Acquire Type").size(12.0).color(theme::MUTED));
            ComboBox::from_id_salt("rigol_acquire_type")
                .selected_text(
                    current_acquire
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| "--".to_string()),
                )
                .show_ui(ui, |ui| {
                    for acquire_type in [
                        AcquireType::Normal,
                        AcquireType::Average,
                        AcquireType::Peak,
                        AcquireType::Ultra,
                    ] {
                        if ui
                            .add_enabled(
                                connected,
                                egui::Button::new(acquire_type.to_string())
                                    .selected(current_acquire.as_ref() == Some(&acquire_type)),
                            )
                            .clicked()
                        {
                            app.set_rigol_acquire_type(acquire_type);
                            ui.close_menu();
                        }
                    }
                });
        });
    });
}

fn channel_controls_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Channel Controls", |ui| {
        let Some(snapshot) = app.rigol_snapshot.clone() else {
            theme::muted(ui, "Connect to configure channels.");
            return;
        };

        if ui.available_width() >= 900.0 {
            ui.columns(2, |cols| {
                for (index, channel) in snapshot.channels.iter().enumerate() {
                    render_channel_card(app, &mut cols[index % 2], channel);
                }
            });
        } else {
            for channel in &snapshot.channels {
                render_channel_card(app, ui, channel);
            }
        }
    });
}

fn timebase_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Timebase Controls", |ui| {
        let current_scale = app
            .rigol_snapshot
            .as_ref()
            .map(|snapshot| field_text_with(&snapshot.timebase.scale_seconds, |v| format_time(*v)))
            .unwrap_or_else(|| "--".to_string());
        let current_offset = app
            .rigol_snapshot
            .as_ref()
            .map(|snapshot| field_text_with(&snapshot.timebase.offset_seconds, |v| format_time(*v)))
            .unwrap_or_else(|| "--".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Scale").size(12.0).color(theme::MUTED));
            ui.add(TextEdit::singleline(&mut app.rigol_timebase_scale_input).desired_width(120.0));
            if theme::accent_button(ui, "Apply").clicked() {
                app.apply_rigol_timebase_scale();
            }
            theme::muted(ui, &format!("Current {current_scale}"));
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Offset").size(12.0).color(theme::MUTED));
            ui.add(TextEdit::singleline(&mut app.rigol_timebase_offset_input).desired_width(120.0));
            if theme::accent_button(ui, "Apply").clicked() {
                app.apply_rigol_timebase_offset();
            }
            theme::muted(ui, &format!("Current {current_offset}"));
        });
    });
}

fn trigger_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Trigger Controls", |ui| {
        let snapshot = app.rigol_snapshot.clone();
        let current_source = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.trigger.source.value.clone());
        let current_sweep = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.trigger.sweep_mode.value);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Source").size(12.0).color(theme::MUTED));
            ComboBox::from_id_salt("rigol_trigger_source")
                .selected_text(
                    current_source
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| "--".to_string()),
                )
                .show_ui(ui, |ui| {
                    for channel in 1..=4 {
                        let source = TriggerSource::Channel(channel);
                        if ui
                            .add_enabled(
                                app.rigol_connection.is_connected(),
                                egui::Button::new(source.to_string())
                                    .selected(current_source.as_ref() == Some(&source)),
                            )
                            .clicked()
                        {
                            app.set_rigol_trigger_source(source);
                            ui.close_menu();
                        }
                    }
                });

            ui.label(RichText::new("Level").size(12.0).color(theme::MUTED));
            ui.add(TextEdit::singleline(&mut app.rigol_trigger_level_input).desired_width(100.0));
            if theme::accent_button(ui, "Apply").clicked() {
                app.apply_rigol_trigger_level();
            }
            theme::muted(
                ui,
                &format!(
                    "Current {}",
                    snapshot
                        .as_ref()
                        .map(|snapshot| {
                            field_text_with(&snapshot.trigger.level_volts, |v| format!("{v:.3} V"))
                        })
                        .unwrap_or_else(|| "--".to_string())
                ),
            );
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Sweep").size(12.0).color(theme::MUTED));
            ComboBox::from_id_salt("rigol_trigger_sweep")
                .selected_text(
                    current_sweep
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "--".to_string()),
                )
                .show_ui(ui, |ui| {
                    for sweep in [
                        TriggerSweep::Auto,
                        TriggerSweep::Normal,
                        TriggerSweep::Single,
                    ] {
                        if ui
                            .add_enabled(
                                app.rigol_connection.is_connected(),
                                egui::Button::new(sweep.to_string())
                                    .selected(current_sweep == Some(sweep)),
                            )
                            .clicked()
                        {
                            app.set_rigol_trigger_sweep(sweep);
                            ui.close_menu();
                        }
                    }
                });
        });
    });
}

fn measurements_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Live Measurements", |ui| {
        let slots = app.settings.rigol_measurement_slots.clone();
        if ui.available_width() >= 900.0 {
            ui.columns(2, |cols| {
                for (index, slot_config) in slots.iter().cloned().enumerate() {
                    render_measurement_card(app, &mut cols[index % 2], index, slot_config);
                }
            });
        } else {
            for (index, slot_config) in slots.iter().cloned().enumerate() {
                render_measurement_card(app, ui, index, slot_config);
            }
        }
    });
}

fn screenshot_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, "Screen Preview", |ui| {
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

            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| match app.screenshot_status {
                    ScreenshotStatus::Idle => {
                        theme::muted(ui, "No preview yet");
                    }
                    ScreenshotStatus::Fetching => {
                        ui.label(RichText::new("Fetching...").size(11.0).color(theme::WARN));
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
                        let msg = app.screenshot_error.as_deref().unwrap_or("Unknown error");
                        ui.label(RichText::new(msg).size(11.0).color(theme::ERROR));
                    }
                },
            );
        });

        ui.add_space(4.0);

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
            let available_width = ui.available_width();
            let height = (available_width * 0.6).min(340.0);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(available_width, height), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), theme::SURFACE_RAISED);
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
}

fn export_section(app: &mut HomeControlApp, ui: &mut Ui) {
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
                        ui.selectable_value(&mut app.rigol_waveform_channel, ch, format!("CH{ch}"));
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
}

fn console_section(app: &mut HomeControlApp, ui: &mut Ui) {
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
        theme::muted(
            ui,
            "Press Enter to auto-detect query vs command. Use Query for '?' commands, Send for writes.",
        );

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
}

fn render_channel_card(
    app: &mut HomeControlApp,
    ui: &mut Ui,
    channel: &crate::devices::rigol::model::ChannelSnapshot,
) {
    let index = usize::from(channel.channel.saturating_sub(1));
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("CH{}", channel.channel))
                    .size(14.0)
                    .strong()
                    .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(8.0);

            let enabled_now = channel.enabled.value.unwrap_or(false);
            if ui
                .add_enabled(
                    app.rigol_connection.is_connected(),
                    egui::Button::new(if enabled_now { "Enabled" } else { "Disabled" })
                        .selected(enabled_now),
                )
                .clicked()
            {
                app.set_rigol_channel_enabled(channel.channel, !enabled_now);
            }

            ComboBox::from_id_salt(format!("rigol_coupling_{}", channel.channel))
                .selected_text(field_text(&channel.coupling))
                .show_ui(ui, |ui| {
                    for coupling in [
                        ChannelCoupling::Dc,
                        ChannelCoupling::Ac,
                        ChannelCoupling::Gnd,
                    ] {
                        if ui
                            .add_enabled(
                                app.rigol_connection.is_connected(),
                                egui::Button::new(coupling.to_string())
                                    .selected(channel.coupling.value == Some(coupling)),
                            )
                            .clicked()
                        {
                            app.set_rigol_channel_coupling(channel.channel, coupling);
                            ui.close_menu();
                        }
                    }
                });
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Scale").size(12.0).color(theme::MUTED));
            ui.add(
                TextEdit::singleline(&mut app.rigol_channel_scale_inputs[index])
                    .desired_width(110.0),
            );
            if theme::accent_button(ui, "Apply").clicked() {
                app.apply_rigol_channel_scale(channel.channel);
            }
            theme::muted(
                ui,
                &format!(
                    "Current {}",
                    field_text_with(&channel.scale_volts, |v| format!("{v:.3} V/div"))
                ),
            );
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Offset").size(12.0).color(theme::MUTED));
            ui.add(
                TextEdit::singleline(&mut app.rigol_channel_offset_inputs[index])
                    .desired_width(110.0),
            );
            if theme::accent_button(ui, "Apply").clicked() {
                app.apply_rigol_channel_offset(channel.channel);
            }
            theme::muted(
                ui,
                &format!(
                    "Current {}",
                    field_text_with(&channel.offset_volts, |v| format!("{v:.3} V"))
                ),
            );
        });

        ui.add_space(4.0);
        theme::muted(
            ui,
            &format!(
                "Probe {}",
                field_text_with(&channel.probe_ratio, |v| format!("{v:.0}x"))
            ),
        );
    });
}

fn render_measurement_card(
    app: &mut HomeControlApp,
    ui: &mut Ui,
    index: usize,
    slot_config: crate::devices::rigol::model::MeasurementSlotConfig,
) {
    let result_text = app
        .rigol_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.measurements.get(index))
        .map(|slot| measurement_text(Some(slot)))
        .unwrap_or_else(|| "--".to_string());
    let result_meta = app
        .rigol_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.measurements.get(index))
        .map(|slot| {
            slot.result
                .value
                .as_ref()
                .map(|value| format!("{} on CH{}", value.kind, value.channel))
                .unwrap_or_else(|| format!("{} on CH{}", slot.config.kind, slot.config.channel))
        })
        .unwrap_or_else(|| "Waiting for live data".to_string());

    theme::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Slot {}", index + 1))
                    .size(13.0)
                    .strong()
                    .color(theme::TEXT_SECONDARY),
            );

            ComboBox::from_id_salt(format!("rigol_measure_channel_{index}"))
                .selected_text(format!("CH{}", slot_config.channel))
                .show_ui(ui, |ui| {
                    for channel in 1..=4 {
                        if ui
                            .selectable_label(
                                slot_config.channel == channel,
                                format!("CH{channel}"),
                            )
                            .clicked()
                        {
                            let mut next = slot_config.clone();
                            next.channel = channel;
                            app.update_rigol_measurement_slot(index, next);
                            ui.close_menu();
                        }
                    }
                });

            ComboBox::from_id_salt(format!("rigol_measure_kind_{index}"))
                .selected_text(slot_config.kind.to_string())
                .show_ui(ui, |ui| {
                    for kind in MeasurementKind::ALL {
                        if ui
                            .selectable_label(slot_config.kind == kind, kind.to_string())
                            .clicked()
                        {
                            let mut next = slot_config.clone();
                            next.kind = kind;
                            app.update_rigol_measurement_slot(index, next);
                            ui.close_menu();
                        }
                    }
                });
        });

        ui.add_space(8.0);
        ui.label(
            RichText::new(result_text)
                .size(18.0)
                .strong()
                .color(theme::TEXT),
        );
        theme::muted(ui, &result_meta);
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

fn measurement_text(slot: Option<&crate::devices::rigol::model::MeasurementSlotResult>) -> String {
    let Some(slot) = slot else {
        return "--".to_string();
    };

    field_text_with(&slot.result, |value: &MeasurementResult| {
        format_measurement_value(value.kind, value.value)
    })
}
