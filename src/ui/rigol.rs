use std::fmt::Display;

use eframe::egui::{self, ComboBox, Context, RichText, ScrollArea, TextEdit, Ui};
use egui_material_icons::icons::*;
use egui_plot::{HLine, Legend, Line, LineStyle, Plot, PlotPoints, VLine};

use crate::app::{HomeControlApp, ScreenshotStatus, WaveformCursorTarget, WaveformStatus};
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, Field, MeasurementKind, MeasurementResult,
    MeasurementSlotConfig, MemoryDepth, RigolWaveform, RunState, TriggerSlope, TriggerSource,
    TriggerSweep, format_measurement_value, format_sample_rate, format_time,
};
use crate::ui::theme;

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::page_header(ui, "Oscilloscope", "Rigol DHO924S");

    let disable_outer_scroll = app.rigol_waveform_plot_hovered;
    ScrollArea::vertical()
        .enable_scrolling(!disable_outer_scroll)
        .show(ui, |ui| {
            if ui.available_width() >= 1000.0 {
                ui.columns(2, |cols| {
                    connection_section(app, &mut cols[0]);
                    acquisition_section(app, &mut cols[0]);
                    instrument_section(app, &mut cols[1]);
                });
            } else {
                connection_section(app, ui);
                acquisition_section(app, ui);
                instrument_section(app, ui);
            }

            waveform_section(app, ui);
            measurements_section(app, ui);

            if ui.available_width() >= 1100.0 {
                ui.columns(2, |cols| {
                    timebase_section(app, &mut cols[0]);
                    trigger_section(app, &mut cols[0]);
                    channel_controls_section(app, &mut cols[0]);
                    screenshot_section(app, &mut cols[1]);
                    export_section(app, &mut cols[1]);
                    console_section(app, &mut cols[1]);
                });
            } else {
                timebase_section(app, ui);
                trigger_section(app, ui);
                channel_controls_section(app, ui);
                screenshot_section(app, ui);
                export_section(app, ui);
                console_section(app, ui);
            }
        });
}

pub fn show_waveform_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.rigol_waveform_popout_open {
        return;
    }

    let mut open = app.rigol_waveform_popout_open;
    egui::Window::new("Rigol Waveform")
        .open(&mut open)
        .default_size(egui::vec2(980.0, 720.0))
        .vscroll(false)
        .show(ctx, |ui| {
            render_waveform_toolbar(app, ui);
            ui.add_space(8.0);
            render_waveform_plot(app, ui, "rigol_waveform_plot_popout", 700.0);
        });
    app.rigol_waveform_popout_open = open;
}

pub fn show_screenshot_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.screenshot_popout_open {
        return;
    }

    let mut open = app.screenshot_popout_open;
    egui::Window::new("Rigol Screen Preview")
        .open(&mut open)
        .default_size(egui::vec2(960.0, 700.0))
        .vscroll(false)
        .show(ctx, |ui| {
            render_screenshot_toolbar(app, ui);
            ui.add_space(8.0);
            render_screenshot_image(app, ui, 860.0, 620.0);
        });
    app.screenshot_popout_open = open;
}

pub fn show_channels_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.rigol_channels_popout_open {
        return;
    }
    let mut open = app.rigol_channels_popout_open;
    egui::Window::new("Rigol Channels")
        .open(&mut open)
        .default_size(egui::vec2(700.0, 500.0))
        .vscroll(true)
        .show(ctx, |ui| {
            render_channels_content(app, ui);
        });
    app.rigol_channels_popout_open = open;
}

pub fn show_timebase_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.rigol_timebase_popout_open {
        return;
    }
    let mut open = app.rigol_timebase_popout_open;
    egui::Window::new("Rigol Timebase")
        .open(&mut open)
        .default_size(egui::vec2(500.0, 200.0))
        .vscroll(false)
        .show(ctx, |ui| {
            render_timebase_content(app, ui);
        });
    app.rigol_timebase_popout_open = open;
}

pub fn show_trigger_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.rigol_trigger_popout_open {
        return;
    }
    let mut open = app.rigol_trigger_popout_open;
    egui::Window::new("Rigol Trigger")
        .open(&mut open)
        .default_size(egui::vec2(600.0, 250.0))
        .vscroll(false)
        .show(ctx, |ui| {
            render_trigger_content(app, ui);
        });
    app.rigol_trigger_popout_open = open;
}

pub fn show_measurements_window(app: &mut HomeControlApp, ctx: &Context) {
    if !app.rigol_measurements_popout_open {
        return;
    }
    let mut open = app.rigol_measurements_popout_open;
    egui::Window::new("Rigol Live Measurements")
        .open(&mut open)
        .default_size(egui::vec2(800.0, 500.0))
        .vscroll(true)
        .show(ctx, |ui| {
            render_measurements_content(app, ui);
        });
    app.rigol_measurements_popout_open = open;
}

fn popout_placeholder(ui: &mut Ui, message: &str, popout_open: &mut bool) {
    theme::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            theme::muted(ui, message);
            if ui.button("Bring Back Inline").clicked() {
                *popout_open = false;
            }
        });
    });
}

fn connection_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_CABLE, "Connection", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Host").size(12.0).color(theme::MUTED));
            if ui
                .add(TextEdit::singleline(&mut app.settings.rigol_host).desired_width(180.0))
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
        ui.horizontal_wrapped(|ui| {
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
}

fn acquisition_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_TUNE, "Acquisition", |ui| {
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

        let current_mdepth = app
            .rigol_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.memory_depth.value);

        ui.horizontal_wrapped(|ui| {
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

            ui.label(RichText::new("Memory").size(12.0).color(theme::MUTED));
            ComboBox::from_id_salt("rigol_memory_depth")
                .selected_text(
                    current_mdepth
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "--".to_string()),
                )
                .show_ui(ui, |ui| {
                    for depth in [
                        MemoryDepth::Auto,
                        MemoryDepth::K1,
                        MemoryDepth::K10,
                        MemoryDepth::K100,
                        MemoryDepth::M1,
                        MemoryDepth::M10,
                        MemoryDepth::M25,
                        MemoryDepth::M50,
                    ] {
                        if ui
                            .add_enabled(
                                connected,
                                egui::Button::new(depth.to_string())
                                    .selected(current_mdepth == Some(depth)),
                            )
                            .clicked()
                        {
                            app.set_rigol_memory_depth(depth);
                            ui.close_menu();
                        }
                    }
                });
        });

        if matches!(
            current_acquire.as_ref(),
            Some(AcquireType::Average)
        ) {
            let current_averages = app
                .rigol_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.averages.value);

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Averages").size(12.0).color(theme::MUTED));
                ComboBox::from_id_salt("rigol_averages")
                    .selected_text(
                        current_averages
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "--".to_string()),
                    )
                    .show_ui(ui, |ui| {
                        for n in 1..=16u32 {
                            let count = 1u32 << n;
                            if ui
                                .add_enabled(
                                    connected,
                                    egui::Button::new(count.to_string())
                                        .selected(current_averages == Some(count)),
                                )
                                .clicked()
                            {
                                app.set_rigol_averages(count);
                                ui.close_menu();
                            }
                        }
                    });
            });
        }
    });
}

fn instrument_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_INFO, "Identity and Status", |ui| {
        if let Some(snapshot) = &app.rigol_snapshot {
            if let Some(identity) = &snapshot.identity {
                theme::kv_row(ui, "Identity", identity.to_string());
            }
            ui.horizontal(|ui| {
                ui.add_sized(
                    [140.0, 18.0],
                    egui::Label::new(RichText::new("Run State").size(12.0).color(theme::MUTED)),
                );
                let (color, text) = match &snapshot.run_state.value {
                    Some(RunState::Run) => (theme::OK, "Run"),
                    Some(RunState::Auto) => (theme::OK, "Auto"),
                    Some(RunState::Single) => (theme::WARN, "Single"),
                    Some(RunState::Stop) => (theme::ERROR, "Stop"),
                    Some(RunState::Unknown(raw)) => (theme::MUTED, raw.as_str()),
                    None => (theme::MUTED, "--"),
                };
                ui.label(RichText::new(text).size(12.0).strong().color(color));
            });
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
                    "{} | {} | {} | {}",
                    field_text(&snapshot.trigger.source),
                    field_text_with(&snapshot.trigger.level_volts, |v| format!("{v:.3} V")),
                    field_text(&snapshot.trigger.sweep_mode),
                    field_text(&snapshot.trigger.slope)
                ),
            );
            theme::kv_row(
                ui,
                "Sample Rate",
                field_text_with(&snapshot.sample_rate, |v| format_sample_rate(*v)),
            );
            theme::kv_row(
                ui,
                "Memory Depth",
                field_text(&snapshot.memory_depth),
            );
            if matches!(
                snapshot.acquire_type.value.as_ref(),
                Some(AcquireType::Average)
            ) {
                theme::kv_row(
                    ui,
                    "Averages",
                    field_text(&snapshot.averages),
                );
            }
        } else {
            theme::muted(ui, "Connect to start live Rigol polling and controls.");
        }
    });
}

fn waveform_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_SHOW_CHART, "Waveform Plot", |ui| {
        render_waveform_toolbar(app, ui);

        if app.rigol_waveform_popout_open {
            ui.add_space(8.0);
            popout_placeholder(ui, "Waveform plot is open in a separate window.", &mut app.rigol_waveform_popout_open);
            return;
        }

        ui.add_space(8.0);
        let plot_height = if ui.available_width() >= 1100.0 {
            520.0
        } else {
            430.0
        };
        render_waveform_plot(app, ui, "rigol_waveform_plot", plot_height);
    });
}

fn render_waveform_toolbar(app: &mut HomeControlApp, ui: &mut Ui) {
    let focus_enabled = app.is_rigol_channel_enabled(app.rigol_waveform_channel);
    let has_visible_enabled_channels = !app.visible_enabled_rigol_waveform_channels().is_empty();
    let has_cached_waveforms = app.primary_rigol_waveform().is_some();

    ui.horizontal_wrapped(|ui| {
        ComboBox::from_label("Focus")
            .selected_text(format!("CH{}", app.rigol_waveform_channel))
            .show_ui(ui, |ui| {
                for ch in 1..=4 {
                    let selected = app.rigol_waveform_channel == ch;
                    if ui.selectable_label(selected, format!("CH{ch}")).clicked() {
                        app.set_rigol_waveform_channel(ch);
                        ui.close_menu();
                    }
                }
            });

        if ui
            .add_enabled(
                app.rigol_connection.is_connected()
                    && has_visible_enabled_channels
                    && app.rigol_waveform_status != WaveformStatus::Fetching,
                egui::Button::new("Refresh Waveforms"),
            )
            .clicked()
        {
            app.refresh_rigol_waveform();
        }

        let live_response = ui.add_enabled(
            has_visible_enabled_channels,
            egui::Checkbox::new(&mut app.rigol_waveform_live, "Live plot"),
        );
        if !has_visible_enabled_channels {
            live_response
                .on_hover_text("Make at least one enabled channel visible to plot waveforms.");
        }
        if app.rigol_waveform_live {
            theme::muted(ui, &format!("({} Hz)", app.rigol_waveform_rate_hz()));
        }
        waveform_rate_selector(app, ui);
        if !app.rigol_waveform_popout_open && ui.button("Pop Out").clicked() {
            app.rigol_waveform_popout_open = true;
        }
        if app.rigol_waveform_popout_open && ui.button("Show Inline").clicked() {
            app.rigol_waveform_popout_open = false;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            waveform_status_label(app, ui);
        });
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Visible").size(12.0).color(theme::MUTED));
        for channel in 1..=4 {
            let visible = app.is_rigol_waveform_channel_visible(channel);
            let enabled = app.is_rigol_channel_enabled(channel);
            let label = if enabled {
                format!("CH{channel}")
            } else {
                format!("CH{channel} off")
            };
            if ui
                .add(
                    egui::Button::new(label)
                        .selected(visible)
                        .stroke(egui::Stroke::new(1.0, waveform_trace_color(channel))),
                )
                .clicked()
            {
                app.set_rigol_waveform_channel_visible(channel, !visible);
            }
        }
        if !focus_enabled {
            theme::muted(
                ui,
                &format!(
                    "Focused CH{} is disabled on the Rigol",
                    app.rigol_waveform_channel
                ),
            );
        }
    });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Cursors").size(12.0).color(theme::MUTED));

        let can_place_cursors = has_cached_waveforms;
        for target in [
            WaveformCursorTarget::TimeA,
            WaveformCursorTarget::TimeB,
            WaveformCursorTarget::VoltageA,
            WaveformCursorTarget::VoltageB,
        ] {
            let selected = app.rigol_waveform_cursor_target == Some(target);
            if ui
                .add_enabled(
                    can_place_cursors,
                    egui::Button::new(target.short_label()).selected(selected),
                )
                .clicked()
            {
                app.set_rigol_waveform_cursor_target(Some(target));
            }
        }

        if ui
            .add_enabled(can_place_cursors, egui::Button::new("Reset"))
            .clicked()
        {
            app.reset_rigol_waveform_cursors();
        }

        let hint = match app.rigol_waveform_cursor_target {
            Some(target) => format!("{} armed: click or drag in the plot", target.short_label()),
            None => "Arm a cursor to place it without panning the plot".to_string(),
        };
        theme::muted(ui, &hint);
    });
}

fn render_waveform_plot(app: &mut HomeControlApp, ui: &mut Ui, plot_id: &str, plot_height: f32) {
    let visible_waveforms: Vec<RigolWaveform> =
        app.visible_rigol_waveforms().into_iter().cloned().collect();
    let primary_waveform = app.primary_rigol_waveform().cloned();
    let visible_enabled_channels = app.visible_enabled_rigol_waveform_channels();

    match primary_waveform {
        Some(waveform) if !visible_waveforms.is_empty() => {
            let time_cursors = app.rigol_waveform_time_cursors;
            let voltage_cursors = app.rigol_waveform_voltage_cursors;
            let active_cursor = app.rigol_waveform_cursor_target;

            let auto_fit = app.rigol_waveform_auto_fit;
            if auto_fit {
                app.rigol_waveform_auto_fit = false;
            }

            let mut plot = Plot::new(plot_id)
                .height(plot_height)
                .legend(Legend::default())
                .allow_boxed_zoom(false)
                .allow_drag(active_cursor.is_none())
                .allow_scroll(false)
                .allow_zoom(false)
                .auto_bounds(egui::Vec2b::new(auto_fit, auto_fit));
            if auto_fit {
                plot = plot.reset();
            }
            let plot_response = plot.show(ui, |plot_ui| {
                for trace in &visible_waveforms {
                    if trace.points.is_empty() {
                        continue;
                    }
                    let points = PlotPoints::from_iter(trace.points.iter().copied());
                    plot_ui.line(
                        Line::new(points)
                            .name(format!("CH{}", trace.channel))
                            .color(waveform_trace_color(trace.channel))
                            .width(if trace.channel == app.rigol_waveform_channel {
                                2.2
                            } else {
                                1.5
                            }),
                    );
                }
                render_plot_cursors(plot_ui, time_cursors, voltage_cursors, active_cursor);

                if let Some(target) = active_cursor {
                    if let Some(pointer) = plot_ui.pointer_coordinate() {
                        let response = plot_ui.response();
                        if response.dragged_by(egui::PointerButton::Primary)
                            || response.clicked_by(egui::PointerButton::Primary)
                        {
                            return Some((target, pointer.x, pointer.y));
                        }
                    }
                }

                None
            });

            if let Some((target, x, y)) = plot_response.inner {
                app.place_rigol_waveform_cursor(target, x, y);
            }

            if plot_response.response.dragged_by(egui::PointerButton::Primary) {
                app.rigol_waveform_user_panned = true;
            }

            if plot_response.response.clicked_by(egui::PointerButton::Middle) {
                app.rigol_waveform_user_panned = false;
                app.rigol_waveform_auto_fit = true;
            }

            app.rigol_waveform_plot_hovered =
                plot_response.response.contains_pointer();

            ui.add_space(6.0);
            render_waveform_meta(ui, &waveform, &visible_waveforms);
            ui.add_space(8.0);
            render_waveform_cursor_readouts(app, ui, &waveform);
        }
        _ => {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), plot_height),
                egui::Sense::hover(),
            );
            app.rigol_waveform_plot_hovered = response.contains_pointer();
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(6), theme::SURFACE_RAISED);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if app.rigol_connection.is_connected() && visible_enabled_channels.is_empty() {
                    "Enable and show at least one Rigol channel to render an overlay".to_string()
                } else if app.rigol_connection.is_connected() {
                    "Refresh the waveform or enable live plot to render native traces".to_string()
                } else {
                    "Connect to the Rigol to start waveform plotting".to_string()
                },
                egui::FontId::proportional(13.0),
                theme::MUTED,
            );
        }
    }
}

fn render_plot_cursors(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    time_cursors: [Option<f64>; 2],
    voltage_cursors: [Option<f64>; 2],
    active_cursor: Option<WaveformCursorTarget>,
) {
    for (index, value) in time_cursors.into_iter().enumerate() {
        if let Some(value) = value {
            let is_active = active_cursor
                == Some(if index == 0 {
                    WaveformCursorTarget::TimeA
                } else {
                    WaveformCursorTarget::TimeB
                });
            plot_ui.vline(
                VLine::new(value)
                    .allow_hover(false)
                    .width(if is_active { 2.0 } else { 1.25 })
                    .color(theme::ACCENT)
                    .style(LineStyle::dashed_dense()),
            );
        }
    }

    for (index, value) in voltage_cursors.into_iter().enumerate() {
        if let Some(value) = value {
            let is_active = active_cursor
                == Some(if index == 0 {
                    WaveformCursorTarget::VoltageA
                } else {
                    WaveformCursorTarget::VoltageB
                });
            plot_ui.hline(
                HLine::new(value)
                    .allow_hover(false)
                    .width(if is_active { 2.0 } else { 1.25 })
                    .color(theme::OK)
                    .style(LineStyle::dashed_dense()),
            );
        }
    }
}

fn waveform_rate_selector(app: &mut HomeControlApp, ui: &mut Ui) {
    ComboBox::from_label("Rate")
        .selected_text(format!("{} Hz", app.rigol_waveform_rate_hz()))
        .show_ui(ui, |ui| {
            for rate_hz in [2_u8, 4, 8, 12, 20] {
                let selected = app.rigol_waveform_rate_hz() == rate_hz;
                if ui
                    .selectable_label(selected, format!("{rate_hz} Hz"))
                    .clicked()
                {
                    app.set_rigol_waveform_rate_hz(rate_hz);
                    ui.close_menu();
                }
            }
        });
}

fn render_waveform_meta(
    ui: &mut Ui,
    waveform: &RigolWaveform,
    visible_waveforms: &[RigolWaveform],
) {
    ui.horizontal_wrapped(|ui| {
        let channels = visible_waveforms
            .iter()
            .map(|trace| format!("CH{}", trace.channel))
            .collect::<Vec<_>>()
            .join(", ");
        theme::muted(ui, &format!("Visible: {channels}"));
        theme::muted(ui, &format!("Samples: {}", waveform.sample_count));
        theme::muted(ui, &format!("dt: {}", format_time(waveform.x_increment)));
        theme::muted(ui, &format!("dv: {:.4} V", waveform.y_increment));
        theme::muted(
            ui,
            &format!(
                "Origin: {}, {:.3} V",
                format_time(waveform.x_origin),
                waveform.y_origin
            ),
        );
        if let Some((start, end)) = waveform.time_range() {
            theme::muted(
                ui,
                &format!("Range: {} to {}", format_time(start), format_time(end)),
            );
        }
        if let Some((min, max)) = waveform.voltage_range() {
            theme::muted(ui, &format!("Voltage: {min:.3} V to {max:.3} V"));
        }
    });
}

fn waveform_trace_color(channel: u8) -> egui::Color32 {
    match channel {
        1 => theme::ACCENT_WARM,
        2 => egui::Color32::from_rgb(92, 208, 132),
        3 => egui::Color32::from_rgb(104, 182, 255),
        4 => egui::Color32::from_rgb(232, 210, 92),
        _ => theme::TEXT_SECONDARY,
    }
}

fn render_waveform_cursor_readouts(app: &HomeControlApp, ui: &mut Ui, waveform: &RigolWaveform) {
    let t1 = app.rigol_waveform_time_cursors[0];
    let t2 = app.rigol_waveform_time_cursors[1];
    let v1 = app.rigol_waveform_voltage_cursors[0];
    let v2 = app.rigol_waveform_voltage_cursors[1];
    let dt = match (t1, t2) {
        (Some(a), Some(b)) => Some((b - a).abs()),
        _ => None,
    };
    let dv = match (v1, v2) {
        (Some(a), Some(b)) => Some((b - a).abs()),
        _ => None,
    };

    theme::card(ui, |ui| {
        if ui.available_width() >= 720.0 {
            ui.columns(2, |cols| {
                render_cursor_group(
                    &mut cols[0],
                    "Time Cursors",
                    [
                        (
                            "T1",
                            t1.map(format_time).unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "T2",
                            t2.map(format_time).unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "dT",
                            dt.map(format_time).unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "1/dT",
                            dt.filter(|value| *value > 0.0)
                                .map(|value| {
                                    format_measurement_value(
                                        MeasurementKind::Frequency,
                                        1.0 / value,
                                    )
                                })
                                .unwrap_or_else(|| "--".to_string()),
                        ),
                    ],
                );
                render_cursor_group(
                    &mut cols[1],
                    "Voltage Cursors",
                    [
                        (
                            "V1",
                            v1.map(|value| format_measurement_value(MeasurementKind::Vrms, value))
                                .unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "V2",
                            v2.map(|value| format_measurement_value(MeasurementKind::Vrms, value))
                                .unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "dV",
                            dv.map(|value| format_measurement_value(MeasurementKind::Vpp, value))
                                .unwrap_or_else(|| "--".to_string()),
                        ),
                        (
                            "Span",
                            waveform
                                .voltage_range()
                                .map(|(min, max)| {
                                    format_measurement_value(
                                        MeasurementKind::Vpp,
                                        (max - min).abs(),
                                    )
                                })
                                .unwrap_or_else(|| "--".to_string()),
                        ),
                    ],
                );
            });
        } else {
            render_cursor_group(
                ui,
                "Time Cursors",
                [
                    (
                        "T1",
                        t1.map(format_time).unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "T2",
                        t2.map(format_time).unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "dT",
                        dt.map(format_time).unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "1/dT",
                        dt.filter(|value| *value > 0.0)
                            .map(|value| {
                                format_measurement_value(MeasurementKind::Frequency, 1.0 / value)
                            })
                            .unwrap_or_else(|| "--".to_string()),
                    ),
                ],
            );
            ui.add_space(6.0);
            render_cursor_group(
                ui,
                "Voltage Cursors",
                [
                    (
                        "V1",
                        v1.map(|value| format_measurement_value(MeasurementKind::Vrms, value))
                            .unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "V2",
                        v2.map(|value| format_measurement_value(MeasurementKind::Vrms, value))
                            .unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "dV",
                        dv.map(|value| format_measurement_value(MeasurementKind::Vpp, value))
                            .unwrap_or_else(|| "--".to_string()),
                    ),
                    (
                        "Span",
                        waveform
                            .voltage_range()
                            .map(|(min, max)| {
                                format_measurement_value(MeasurementKind::Vpp, (max - min).abs())
                            })
                            .unwrap_or_else(|| "--".to_string()),
                    ),
                ],
            );
        }
    });
}

fn render_cursor_group(ui: &mut Ui, title: &str, values: [(&str, String); 4]) {
    ui.label(
        RichText::new(title)
            .size(12.5)
            .strong()
            .color(theme::TEXT_SECONDARY),
    );
    ui.add_space(4.0);

    for (label, value) in values {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(label).size(12.0).color(theme::MUTED));
            ui.label(RichText::new(value).size(14.0).strong().color(theme::TEXT));
        });
    }
}

fn waveform_status_label(app: &HomeControlApp, ui: &mut Ui) {
    match app.rigol_waveform_status {
        WaveformStatus::Idle => theme::muted(ui, "No waveform yet"),
        WaveformStatus::Fetching => {
            ui.label(
                RichText::new("Fetching waveform...")
                    .size(11.0)
                    .color(theme::WARN),
            );
        }
        WaveformStatus::Ready => {
            let suffix = app
                .rigol_waveform_last_fetch
                .map(|last| format!("Updated {} ms ago", last.elapsed().as_millis()))
                .unwrap_or_else(|| "Waveform ready".to_string());
            ui.label(RichText::new(suffix).size(11.0).color(theme::OK));
        }
        WaveformStatus::Error => {
            ui.label(
                RichText::new(
                    app.rigol_waveform_error
                        .as_deref()
                        .unwrap_or("Waveform failed"),
                )
                .size(11.0)
                .color(theme::ERROR),
            );
        }
    }
}

fn timebase_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section_collapsible(ui, ICON_ACCESS_TIME, "Timebase", true, |ui| {
        if app.rigol_timebase_popout_open {
            popout_placeholder(ui, "Timebase is open in a separate window.", &mut app.rigol_timebase_popout_open);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Pop Out").clicked() {
                app.rigol_timebase_popout_open = true;
            }
        });
        ui.add_space(4.0);
        render_timebase_content(app, ui);
    });
}

fn render_timebase_content(app: &mut HomeControlApp, ui: &mut Ui) {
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
}

fn trigger_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section_collapsible(ui, ICON_BOLT, "Trigger", true, |ui| {
        if app.rigol_trigger_popout_open {
            popout_placeholder(ui, "Trigger is open in a separate window.", &mut app.rigol_trigger_popout_open);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Pop Out").clicked() {
                app.rigol_trigger_popout_open = true;
            }
        });
        ui.add_space(4.0);
        render_trigger_content(app, ui);
    });
}

fn render_trigger_content(app: &mut HomeControlApp, ui: &mut Ui) {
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

        let current_slope = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.trigger.slope.value);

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

            ui.label(RichText::new("Slope").size(12.0).color(theme::MUTED));
            ComboBox::from_id_salt("rigol_trigger_slope")
                .selected_text(
                    current_slope
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "--".to_string()),
                )
                .show_ui(ui, |ui| {
                    for slope in [
                        TriggerSlope::Rising,
                        TriggerSlope::Falling,
                        TriggerSlope::Either,
                    ] {
                        if ui
                            .add_enabled(
                                app.rigol_connection.is_connected(),
                                egui::Button::new(slope.to_string())
                                    .selected(current_slope == Some(slope)),
                            )
                            .clicked()
                        {
                            app.set_rigol_trigger_slope(slope);
                            ui.close_menu();
                        }
                    }
                });
        });
}

fn channel_controls_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section_collapsible(ui, ICON_GRAPHIC_EQ, "Channels", true, |ui| {
        if app.rigol_channels_popout_open {
            popout_placeholder(ui, "Channels is open in a separate window.", &mut app.rigol_channels_popout_open);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Pop Out").clicked() {
                app.rigol_channels_popout_open = true;
            }
        });
        ui.add_space(4.0);
        render_channels_content(app, ui);
    });
}

fn render_channels_content(app: &mut HomeControlApp, ui: &mut Ui) {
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
}

fn measurements_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_SPEED, "Live Measurements", |ui| {
        if app.rigol_measurements_popout_open {
            popout_placeholder(ui, "Live Measurements is open in a separate window.", &mut app.rigol_measurements_popout_open);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Pop Out").clicked() {
                app.rigol_measurements_popout_open = true;
            }
        });
        ui.add_space(4.0);
        render_measurements_content(app, ui);
    });
}

fn render_measurements_content(app: &mut HomeControlApp, ui: &mut Ui) {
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
}

fn screenshot_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section(ui, ICON_MONITOR, "Screen Preview", |ui| {
        render_screenshot_toolbar(app, ui);
        ui.add_space(6.0);
        render_screenshot_image(app, ui, 560.0, 240.0);
    });
}

fn render_screenshot_toolbar(app: &mut HomeControlApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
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

        if ui
            .add_enabled(has_image, egui::Button::new("Pop Out"))
            .clicked()
        {
            app.screenshot_popout_open = true;
        }

        ui.checkbox(&mut app.screenshot_auto_refresh, "Auto-refresh");

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            screenshot_status_label(app, ui);
        });
    });
}

fn screenshot_status_label(app: &HomeControlApp, ui: &mut Ui) {
    match app.screenshot_status {
        ScreenshotStatus::Idle => theme::muted(ui, "No preview yet"),
        ScreenshotStatus::Fetching => {
            ui.label(
                RichText::new("Fetching screenshot...")
                    .size(11.0)
                    .color(theme::WARN),
            );
        }
        ScreenshotStatus::Ready => {
            let label = app
                .screenshot_last_fetch
                .map(|last| format!("Updated {} s ago", last.elapsed().as_secs()))
                .unwrap_or_else(|| "Ready".to_string());
            ui.label(RichText::new(label).size(11.0).color(theme::OK));
        }
        ScreenshotStatus::Error => {
            let msg = app.screenshot_error.as_deref().unwrap_or("Unknown error");
            ui.label(RichText::new(msg).size(11.0).color(theme::ERROR));
        }
    }
}

fn render_screenshot_image(app: &HomeControlApp, ui: &mut Ui, max_width: f32, empty_height: f32) {
    if let Some(texture) = &app.screenshot_texture {
        let available_width = ui.available_width();
        let tex_size = texture.size_vec2();
        let aspect = tex_size.x / tex_size.y;
        let display_width = available_width.min(max_width);
        let display_height = display_width / aspect;
        ui.add(
            egui::Image::new(texture)
                .fit_to_exact_size(egui::vec2(display_width, display_height))
                .corner_radius(egui::CornerRadius::same(4)),
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), empty_height),
            egui::Sense::hover(),
        );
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
}

fn export_section(app: &mut HomeControlApp, ui: &mut Ui) {
    theme::section_collapsible(ui, ICON_DOWNLOAD, "Data Export", true, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Save Screenshot to File").clicked() {
                app.save_rigol_screenshot();
            }
            ComboBox::from_label("Channel")
                .selected_text(format!("CH{}", app.rigol_waveform_channel))
                .show_ui(ui, |ui| {
                    for ch in 1..=4 {
                        if ui
                            .selectable_label(app.rigol_waveform_channel == ch, format!("CH{ch}"))
                            .clicked()
                        {
                            app.set_rigol_waveform_channel(ch);
                            ui.close_menu();
                        }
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
    theme::section_collapsible(ui, ICON_TERMINAL, "SCPI Console", false, |ui| {
        ui.horizontal(|ui| {
            let response = ui.add(
                TextEdit::singleline(&mut app.rigol_console_input)
                    .desired_width(400.0)
                    .hint_text("Enter SCPI command..."),
            );
            if response.has_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    app.console_history_up();
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    app.console_history_down();
                }
            }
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
            if ui.button("Clear").clicked() {
                app.rigol_console_history.clear();
            }
        });
        theme::muted(
            ui,
            "Press Enter to auto-detect query vs command. Use Query for '?' commands, Send for writes.",
        );

        ui.add_space(4.0);
        ScrollArea::vertical()
            .max_height(240.0)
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
    let ch_color = match channel.channel {
        1 => egui::Color32::from_rgb(255, 220, 50),  // yellow
        2 => egui::Color32::from_rgb(80, 220, 255),   // cyan
        3 => egui::Color32::from_rgb(220, 100, 255),  // magenta
        _ => egui::Color32::from_rgb(80, 140, 255),   // blue
    };
    egui::Frame::group(ui.style())
        .fill(theme::SURFACE_RAISED)
        .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(3.0, 18.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, egui::CornerRadius::same(1), ch_color);
            ui.label(
                RichText::new(format!("CH{}", channel.channel))
                    .size(14.0)
                    .strong()
                    .color(ch_color),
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

            let bw_limited = channel.bandwidth_limit.value == Some(BandwidthLimit::Mhz20);
            if ui
                .add_enabled(
                    app.rigol_connection.is_connected(),
                    egui::Button::new(if bw_limited { "BW: 20M" } else { "BW: Full" })
                        .selected(bw_limited),
                )
                .clicked()
            {
                let next = if bw_limited {
                    BandwidthLimit::Off
                } else {
                    BandwidthLimit::Mhz20
                };
                app.set_rigol_channel_bandwidth_limit(channel.channel, next);
            }

            let inverted_now = channel.inverted.value.unwrap_or(false);
            if ui
                .add_enabled(
                    app.rigol_connection.is_connected(),
                    egui::Button::new(if inverted_now { "Inv: On" } else { "Inv: Off" })
                        .selected(inverted_now),
                )
                .clicked()
            {
                app.set_rigol_channel_inverted(channel.channel, !inverted_now);
            }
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
    slot_config: MeasurementSlotConfig,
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
                    for &kind in MeasurementKind::ALL {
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
