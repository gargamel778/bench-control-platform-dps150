use std::fmt::Display;
use std::ops::RangeInclusive;

use eframe::egui::{self, ComboBox, Context, RichText, ScrollArea, TextEdit, Ui};
use egui_material_icons::icons::*;
use egui_plot::{
    HLine, Legend, Line, LineStyle, Plot, PlotBounds, PlotPoint, PlotPoints, VLine,
    uniform_grid_spacer,
};

use crate::app::{
    BenchControlApp, ScreenshotStatus, SteppedSetting, WaveformCursorTarget, WaveformStatus,
};
use crate::core::types::ConnectionState;
use crate::devices::rigol::model::{
    AcquireType, BandwidthLimit, ChannelCoupling, Field, MeasurementKind, MeasurementSlotConfig,
    MemoryDepth, RigolWaveform, RunState, TriggerSlope, TriggerSource, TriggerSweep,
    format_measurement_value, format_sample_rate, format_time,
};
use crate::ui::card_layout::{CardState, SCOPE_BAR_HEIGHT, snapping_card};
use crate::ui::theme;

/// The waveform plot stops shrinking with its card below this height.
pub(crate) const MIN_PLOT_HEIGHT: f32 = 240.0;

/// Fixed width so cursor buttons don't jump around while their values change.
const CURSOR_BUTTON_WIDTH: f32 = 112.0;

/// Fixed width so the Run/Stop toggle doesn't jump when the run state changes.
const RUN_TOGGLE_WIDTH: f32 = 64.0;

/// Fixed width so the V/div stepper doesn't jump as the value changes.
const SCALE_LABEL_WIDTH: f32 = 84.0;

/// Fixed widths so the control bar steppers don't jump as values change.
const TIMEBASE_LABEL_WIDTH: f32 = 72.0;
const TRIGGER_LABEL_WIDTH: f32 = 84.0;

/// Scroll distance over the plot for one V/div or timebase step (a mouse
/// wheel notch is several times this on macOS; trackpads deliver many small
/// deltas).
const SCROLL_PER_SCALE_STEP: f32 = 40.0;

/// The scope screen is 10 divisions wide and 8 divisions high.
const SCREEN_DIVISIONS_X: f64 = 10.0;
const SCREEN_DIVISIONS_Y: f64 = 8.0;

/// Keyboard shortcuts of the oscilloscope page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    RunStop,
    Single,
    ForceTrigger,
    RefreshWaveform,
    ToggleChannel(u8),
    DisarmCursor,
}

const SHORTCUTS: [(egui::Key, Shortcut); 9] = [
    (egui::Key::Space, Shortcut::RunStop),
    (egui::Key::S, Shortcut::Single),
    (egui::Key::F, Shortcut::ForceTrigger),
    (egui::Key::R, Shortcut::RefreshWaveform),
    (egui::Key::Num1, Shortcut::ToggleChannel(1)),
    (egui::Key::Num2, Shortcut::ToggleChannel(2)),
    (egui::Key::Num3, Shortcut::ToggleChannel(3)),
    (egui::Key::Num4, Shortcut::ToggleChannel(4)),
    (egui::Key::Escape, Shortcut::DisarmCursor),
];

/// Shortcuts pressed this frame. Nothing fires while a widget has keyboard
/// focus: a focused text field takes the keys as text, and a button focused
/// with Tab would also click on Space.
fn pressed_shortcuts(ctx: &Context) -> Vec<Shortcut> {
    if ctx.wants_keyboard_input() {
        return Vec::new();
    }
    ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                // Repeats are ignored so holding Space doesn't toggle Run/Stop.
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none() => SHORTCUTS
                    .iter()
                    .find(|(shortcut_key, _)| shortcut_key == key)
                    .map(|(_, shortcut)| *shortcut),
                _ => None,
            })
            .collect()
    })
}

/// Run the scope page shortcuts. Scope commands only fire while connected,
/// like their buttons.
pub fn handle_shortcuts(app: &mut BenchControlApp, ctx: &Context) {
    let connected = app.rigol_connection.is_connected();
    for shortcut in pressed_shortcuts(ctx) {
        match shortcut {
            Shortcut::RunStop if connected => toggle_run_stop(app),
            Shortcut::Single if connected => app.rigol_single(),
            Shortcut::ForceTrigger if connected => app.rigol_force_trigger(),
            Shortcut::RefreshWaveform if connected => app.refresh_rigol_waveform(),
            Shortcut::ToggleChannel(channel) => {
                let visible = app.is_rigol_waveform_channel_visible(channel);
                app.set_rigol_waveform_channel_visible(channel, !visible);
            }
            Shortcut::DisarmCursor => app.set_rigol_waveform_cursor_target(None),
            _ => {}
        }
    }
}

/// The Run/Stop toggle stops an acquiring scope and starts a stopped one.
pub(crate) fn run_toggle_stops(state: Option<&RunState>) -> bool {
    matches!(
        state,
        Some(RunState::Run | RunState::Auto | RunState::Single)
    )
}

pub(crate) fn current_run_state(app: &BenchControlApp) -> Option<&RunState> {
    app.rigol_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.run_state.value.as_ref())
}

pub(crate) fn toggle_run_stop(app: &mut BenchControlApp) {
    if run_toggle_stops(current_run_state(app)) {
        app.rigol_stop();
    } else {
        app.rigol_run();
    }
}

/// Slim bar above the oscilloscope cards: connection, run controls and a
/// summary of the acquisition settings. Must be shown before the central
/// panel; the presets reserve `SCOPE_BAR_HEIGHT` for it.
pub fn show_control_bar(app: &mut BenchControlApp, ctx: &Context) {
    egui::TopBottomPanel::top("rigol_control_bar")
        .exact_height(SCOPE_BAR_HEIGHT)
        .frame(
            egui::Frame::new()
                .fill(theme::SURFACE_RAISED)
                .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(12, 0)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(10.0, 2.0);
            ui.horizontal_centered(|ui| {
                control_bar_connection(app, ui);
                ui.separator();
                control_bar_run_controls(app, ui);
                ui.separator();
                control_bar_summary(app, ui);
            });
        });
}

fn control_bar_connection(app: &mut BenchControlApp, ui: &mut Ui) {
    let state = app.rigol_connection.clone();
    let dot_color = match &state {
        ConnectionState::Disconnected => theme::MUTED,
        ConnectionState::Connecting => theme::WARN,
        ConnectionState::Connected => theme::OK,
        ConnectionState::Error(_) => theme::ERROR,
    };
    let mut hover = state.label().to_string();
    if let Some(detail) = state.detail() {
        hover = format!("{hover}: {detail}");
    }
    hover.push_str("\nHost, port and timeout are in the Connection card.");

    let host = app.settings.rigol_host.trim();
    let host_text = if host.is_empty() {
        RichText::new("No host set").size(12.0).color(theme::MUTED)
    } else {
        RichText::new(host).size(12.0).color(theme::TEXT_SECONDARY)
    };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, dot_color);
        ui.label(host_text);
    })
    .response
    .on_hover_text(hover);

    match state {
        ConnectionState::Connected => {
            if ui.button("Disconnect").clicked() {
                app.disconnect_rigol();
            }
        }
        ConnectionState::Connecting => {
            ui.add_enabled(false, egui::Button::new("Connecting..."));
        }
        ConnectionState::Disconnected | ConnectionState::Error(_) => {
            if theme::accent_button(ui, "Connect").clicked() {
                app.connect_rigol();
            }
        }
    }
}

fn control_bar_run_controls(app: &mut BenchControlApp, ui: &mut Ui) {
    let connected = app.rigol_connection.is_connected();
    let state = current_run_state(app).cloned();

    // Label and color follow the scope's own run status display.
    let (text, color, fill, hover) = match &state {
        Some(RunState::Run) => ("RUN".to_string(), theme::OK, theme::OK_DIM, "Running"),
        Some(RunState::Auto) => ("AUTO".to_string(), theme::OK, theme::OK_DIM, "Running"),
        Some(RunState::Single) => (
            "SINGLE".to_string(),
            theme::WARN,
            theme::ACCENT_DIM,
            "Waiting for a single trigger",
        ),
        Some(RunState::Stop) => (
            "STOP".to_string(),
            theme::ERROR,
            theme::ERROR_DIM,
            "Stopped",
        ),
        Some(RunState::Unknown(raw)) => (
            raw.clone(),
            theme::MUTED,
            theme::SURFACE,
            "Run state unknown",
        ),
        None => (
            "RUN/STOP".to_string(),
            theme::MUTED,
            theme::SURFACE,
            "Run state unknown",
        ),
    };
    let action = if run_toggle_stops(state.as_ref()) {
        "stop"
    } else {
        "run"
    };
    let hover = format!("{hover}. Click to {action} (Space)");
    let toggle = egui::Button::new(RichText::new(text).strong().color(color))
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, color))
        .min_size(egui::vec2(RUN_TOGGLE_WIDTH, 0.0));
    if ui
        .add_enabled(connected, toggle)
        .on_hover_text(hover.as_str())
        .on_disabled_hover_text("Run/Stop (Space)")
        .clicked()
    {
        toggle_run_stop(app);
    }

    if ui
        .add_enabled(connected, egui::Button::new("Single"))
        .on_hover_text("Acquire one trigger, then stop (S)")
        .clicked()
    {
        app.rigol_single();
    }
    if ui
        .add_enabled(connected, egui::Button::new("Auto"))
        .on_hover_text("Autoset: the scope picks timebase, V/div and trigger")
        .clicked()
    {
        app.rigol_autoset();
    }
    if ui
        .add_enabled(connected, egui::Button::new("Force"))
        .on_hover_text("Force a trigger (F)")
        .clicked()
    {
        app.rigol_force_trigger();
    }
}

fn control_bar_summary(app: &mut BenchControlApp, ui: &mut Ui) {
    let Some(snapshot) = app.rigol_snapshot.clone() else {
        toolbar_note(ui, "No scope data", theme::MUTED);
        return;
    };
    let connected = app.rigol_connection.is_connected();
    readout(
        ui,
        "Rate",
        Some(field_text_with(&snapshot.sample_rate, |v| {
            format_sample_rate(*v)
        })),
    );

    let timebase = app.rigol_stepped_value(SteppedSetting::TimebaseScale);
    let steps = stepper(
        ui,
        "Time",
        timebase.map(|seconds| format!("{}/div", compact_time(seconds))),
        TIMEBASE_LABEL_WIDTH,
        theme::TEXT,
        connected && timebase.is_some(),
        "Timebase, 1-2-5 steps. Shift+scroll over the plot steps it too.",
    );
    if steps != 0 {
        app.step_rigol_timebase_scale(steps);
    }

    let trigger_channel = app.rigol_trigger_channel();
    let level = app.rigol_stepped_value(SteppedSetting::TriggerLevel);
    let slope = match snapshot.trigger.slope.value {
        Some(TriggerSlope::Rising) => ICON_ARROW_UPWARD,
        Some(TriggerSlope::Falling) => ICON_ARROW_DOWNWARD,
        Some(TriggerSlope::Either) => ICON_SWAP_VERT,
        Some(TriggerSlope::Unknown) | None => "",
    };
    let source_color = trigger_channel.map_or(theme::TEXT, theme::channel_color);
    let steps = stepper(
        ui,
        &format!("Trig {}", field_text(&snapshot.trigger.source)),
        level.map(format_volts),
        TRIGGER_LABEL_WIDTH,
        source_color,
        connected && trigger_channel.is_some() && level.is_some(),
        "Trigger level in 1/10 division steps of the trigger channel.",
    );
    if steps != 0 {
        app.step_rigol_trigger_level(steps);
    }
    ui.label(RichText::new(slope).size(13.0).color(theme::TEXT));
}

/// `label - value +`; returns -1, 0 or +1 for the button clicked this frame.
fn stepper(
    ui: &mut Ui,
    label: &str,
    value: Option<String>,
    value_width: f32,
    value_color: egui::Color32,
    enabled: bool,
    hover: &str,
) -> i32 {
    let mut steps = 0;
    ui.label(RichText::new(label).size(12.0).color(theme::MUTED));
    if ui
        .add_enabled(enabled, egui::Button::new("-"))
        .on_hover_text(hover)
        .clicked()
    {
        steps = -1;
    }
    let color = if enabled { value_color } else { theme::MUTED };
    ui.add_sized(
        [value_width, ui.spacing().interact_size.y],
        egui::Label::new(
            RichText::new(value.unwrap_or_else(|| "--".to_string()))
                .size(13.0)
                .strong()
                .color(color),
        ),
    )
    .on_hover_text(hover);
    if ui
        .add_enabled(enabled, egui::Button::new("+"))
        .on_hover_text(hover)
        .clicked()
    {
        steps = 1;
    }
    steps
}

/// `format_time` without trailing zeros: "500.000 us" becomes "500 us".
pub(crate) fn compact_time(seconds: f64) -> String {
    let text = format_time(seconds);
    match text.split_once(' ') {
        Some((number, unit)) if number.contains('.') => {
            format!(
                "{} {unit}",
                number.trim_end_matches('0').trim_end_matches('.')
            )
        }
        _ => text,
    }
}

pub fn show(app: &mut BenchControlApp, ctx: &Context) {
    let mut layout = app.settings.card_layouts.tab_mut("rigol").clone();
    let force = app.card_layout_force_reposition;

    // Row 1 — open: connection + identity side by side
    snapping_card(
        ctx,
        &mut layout,
        "rigol_connection",
        "Connection",
        ICON_CABLE,
        CardState::new(200.0, 20.0, 500.0, 180.0),
        true,
        force,
        |ui| {
            connection_content(app, ui);
        },
    );

    snapping_card(
        ctx,
        &mut layout,
        "rigol_instrument",
        "Identity and Status",
        ICON_INFO,
        CardState::new(720.0, 20.0, 520.0, 300.0),
        true,
        force,
        |ui| {
            instrument_content(app, ui);
        },
    );

    // Row 2 — open: waveform plot (main working area)
    snapping_card(
        ctx,
        &mut layout,
        "rigol_waveform",
        "Waveform Plot",
        ICON_SHOW_CHART,
        CardState::new(200.0, 220.0, 860.0, 560.0),
        true,
        force,
        |ui| {
            render_waveform_toolbar(app, ui);
            ui.add_space(6.0);
            // The plot fills the rest of the card, so resizing the card resizes
            // the plot. Nothing may follow it or the card grows every frame.
            let plot_height = ui.available_height().max(MIN_PLOT_HEIGHT);
            render_waveform_plot(app, ui, "rigol_waveform_plot", plot_height);
        },
    );

    // Right-aligned collapsed cards — pinned to right window edge.
    let collapsed_w = 400.0;
    let col_x = (ctx.screen_rect().width() - collapsed_w - 8.0).max(1080.0);
    let mut row_y = 220.0;
    let row_step = 40.0;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_acquisition",
        "Acquisition",
        ICON_TUNE,
        CardState::new(col_x, row_y, 400.0, 220.0),
        false,
        force,
        |ui| {
            acquisition_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_measurements",
        "Live Measurements",
        ICON_SPEED,
        CardState::new(col_x, row_y, 400.0, 300.0),
        false,
        force,
        |ui| {
            render_measurements_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_timebase",
        "Timebase",
        ICON_ACCESS_TIME,
        CardState::new(col_x, row_y, 400.0, 160.0),
        false,
        force,
        |ui| {
            render_timebase_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_trigger",
        "Trigger",
        ICON_BOLT,
        CardState::new(col_x, row_y, 400.0, 160.0),
        false,
        force,
        |ui| {
            render_trigger_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_channels",
        "Channels",
        ICON_GRAPHIC_EQ,
        CardState::new(col_x, row_y, 400.0, 400.0),
        false,
        force,
        |ui| {
            render_channels_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_screenshot",
        "Screen Preview",
        ICON_MONITOR,
        CardState::new(col_x, row_y, 400.0, 340.0),
        false,
        force,
        |ui| {
            render_screenshot_toolbar(app, ui);
            ui.add_space(6.0);
            render_screenshot_image(app, ui, 360.0, 240.0);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_export",
        "Data Export",
        ICON_DOWNLOAD,
        CardState::new(col_x, row_y, 400.0, 140.0),
        false,
        force,
        |ui| {
            export_content(app, ui);
        },
    );
    row_y += row_step;

    snapping_card(
        ctx,
        &mut layout,
        "rigol_console",
        "SCPI Console",
        ICON_TERMINAL,
        CardState::new(col_x, row_y, 400.0, 340.0),
        false,
        force,
        |ui| {
            console_content(app, ui);
        },
    );

    let current = app.settings.card_layouts.tab_mut("rigol");
    if *current != layout {
        *current = layout;
        app.mark_settings_dirty();
    }
}

pub(crate) fn connection_content(app: &mut BenchControlApp, ui: &mut Ui) {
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
        // First in the row: a nested group cannot wrap and would widen the card.
        theme::status_badge(ui, &app.rigol_connection);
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
}

pub(crate) fn acquisition_content(app: &mut BenchControlApp, ui: &mut Ui) {
    let connected = app.rigol_connection.is_connected();
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(connected, egui::Button::new("Run"))
            .on_hover_text("Shortcut: Space toggles Run/Stop")
            .clicked()
        {
            app.rigol_run();
        }
        if ui
            .add_enabled(connected, egui::Button::new("Stop"))
            .on_hover_text("Shortcut: Space toggles Run/Stop")
            .clicked()
        {
            app.rigol_stop();
        }
        if ui
            .add_enabled(connected, egui::Button::new("Single"))
            .on_hover_text("Shortcut: S")
            .clicked()
        {
            app.rigol_single();
        }
        if ui
            .add_enabled(connected, egui::Button::new("Force Trigger"))
            .on_hover_text("Shortcut: F")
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

    if matches!(current_acquire.as_ref(), Some(AcquireType::Average)) {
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
}

pub(crate) fn instrument_content(app: &mut BenchControlApp, ui: &mut Ui) {
    if let Some(snapshot) = &app.rigol_snapshot {
        if let Some(identity) = &snapshot.identity {
            theme::kv_row(
                ui,
                "Model",
                format!("{} {}", identity.manufacturer, identity.model),
            );
            theme::kv_row(ui, "Serial", &identity.serial);
            theme::kv_row(ui, "Firmware", &identity.firmware);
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
        theme::kv_row(ui, "Memory Depth", field_text(&snapshot.memory_depth));
        if matches!(
            snapshot.acquire_type.value.as_ref(),
            Some(AcquireType::Average)
        ) {
            theme::kv_row(ui, "Averages", field_text(&snapshot.averages));
        }
    } else {
        theme::muted(ui, "Connect to start live Rigol polling and controls.");
    }
}

pub(crate) fn render_waveform_toolbar(app: &mut BenchControlApp, ui: &mut Ui) {
    let connected = app.rigol_connection.is_connected();
    let focus_enabled = app.is_rigol_channel_enabled(app.rigol_waveform_channel);
    let has_visible_enabled_channels = !app.visible_enabled_rigol_waveform_channels().is_empty();
    let has_cached_waveforms = app.primary_rigol_waveform().is_some();

    ui.horizontal_wrapped(|ui| {
        if !connected && theme::accent_button(ui, "Connect").clicked() {
            app.connect_rigol();
        }

        // Label and combo are separate widgets: `from_label` groups them,
        // and a group cannot wrap, so it would widen the card.
        ui.label(RichText::new("Focus").size(12.0).color(theme::MUTED));
        ComboBox::from_id_salt("rigol_waveform_focus")
            .width(64.0)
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
        vertical_scale_stepper(app, ui);
        if ui
            .add(egui::Button::new("Screen").selected(app.rigol_waveform_screen_view))
            .on_hover_text(
                "On: show the scope screen, 8 divisions of the focused channel's V/div \
                 around its offset. Off: fit the data. Middle-click resets the view.",
            )
            .clicked()
        {
            app.rigol_waveform_screen_view = !app.rigol_waveform_screen_view;
            app.rigol_waveform_user_panned = false;
            app.rigol_waveform_auto_fit = true;
        }

        ui.separator();
        if ui
            .add_enabled(
                connected
                    && has_visible_enabled_channels
                    && app.rigol_waveform_status != WaveformStatus::Fetching,
                egui::Button::new("Refresh"),
            )
            .on_hover_text("Fetch the visible channels once (R)")
            .clicked()
        {
            app.refresh_rigol_waveform();
        }

        let live_response = ui.add_enabled(
            has_visible_enabled_channels,
            egui::Checkbox::new(&mut app.rigol_waveform_live, "Live"),
        );
        if !has_visible_enabled_channels {
            live_response
                .on_hover_text("Make at least one enabled channel visible to plot waveforms.");
        }
        waveform_rate_selector(app, ui);

        ui.separator();
        for channel in 1..=4 {
            let visible = app.is_rigol_waveform_channel_visible(channel);
            let enabled = app.is_rigol_channel_enabled(channel);
            let color = theme::channel_color(channel);
            let label = if enabled {
                RichText::new(format!("CH{channel}")).color(color)
            } else {
                RichText::new(format!("CH{channel} off")).color(theme::MUTED)
            };
            if ui
                .add(
                    egui::Button::new(label)
                        .selected(visible)
                        .stroke(egui::Stroke::new(1.0, color)),
                )
                .on_hover_text(format!("Show or hide this channel in the plot ({channel})"))
                .clicked()
            {
                app.set_rigol_waveform_channel_visible(channel, !visible);
            }
        }
        if !focus_enabled {
            toolbar_note(
                ui,
                &format!(
                    "Focused CH{} is off on the scope",
                    app.rigol_waveform_channel
                ),
                theme::MUTED,
            );
        }

        ui.separator();
        waveform_status_label(app, ui);
    });

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Cursors").size(12.0).color(theme::MUTED));

        let [t1, t2] = app.rigol_waveform_time_cursors;
        let [v1, v2] = app.rigol_waveform_voltage_cursors;
        for (target, value) in [
            (WaveformCursorTarget::TimeA, t1.map(format_time)),
            (WaveformCursorTarget::TimeB, t2.map(format_time)),
            (WaveformCursorTarget::VoltageA, v1.map(format_volts)),
            (WaveformCursorTarget::VoltageB, v2.map(format_volts)),
        ] {
            let selected = app.rigol_waveform_cursor_target == Some(target);
            let text = match value {
                Some(value) => format!("{} {value}", target.short_label()),
                None => target.short_label().to_string(),
            };
            if ui
                .add_enabled(
                    has_cached_waveforms,
                    egui::Button::new(text)
                        .selected(selected)
                        .min_size(egui::vec2(CURSOR_BUTTON_WIDTH, 0.0)),
                )
                .on_hover_text(
                    "Arm, then click or drag in the plot to place this cursor (Esc disarms)",
                )
                .clicked()
            {
                app.set_rigol_waveform_cursor_target(Some(target));
            }
        }

        if ui
            .add_enabled(has_cached_waveforms, egui::Button::new("Reset"))
            .clicked()
        {
            app.reset_rigol_waveform_cursors();
        }

        let dt = t1.zip(t2).map(|(a, b)| (b - a).abs());
        let dv = v1.zip(v2).map(|(a, b)| (b - a).abs());
        readout(ui, "dT", dt.map(format_time));
        readout(
            ui,
            "1/dT",
            dt.filter(|value| *value > 0.0)
                .map(|value| format_measurement_value(MeasurementKind::Frequency, 1.0 / value)),
        );
        readout(ui, "dV", dv.map(format_volts));

        if let Some(target) = app.rigol_waveform_cursor_target {
            toolbar_note(
                ui,
                &format!(
                    "{} armed: click or drag in the plot, Esc disarms",
                    target.short_label()
                ),
                theme::MUTED,
            );
        }
    });
}

/// One label so the wrapping toolbar moves it to the next row as a whole
/// instead of letting it overflow (which would widen the card).
fn readout(ui: &mut Ui, label: &str, value: Option<String>) {
    let Some(value) = value else {
        return;
    };
    let mut job = egui::text::LayoutJob::default();
    let style = ui.style().clone();
    for text in [
        RichText::new(format!("{label} "))
            .size(12.0)
            .color(theme::MUTED),
        RichText::new(value).size(13.0).strong().color(theme::TEXT),
    ] {
        text.append_to(
            &mut job,
            &style,
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    }
    ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
}

fn format_volts(value: f64) -> String {
    format_measurement_value(MeasurementKind::Vrms, value)
}

/// Tick label with one SI prefix for the whole visible range, so all ticks
/// on an axis share a unit (e.g. "-10 us", "0 us", "10 us").
pub(crate) fn axis_tick(value: f64, range: &RangeInclusive<f64>, unit: &str) -> String {
    let span = range.start().abs().max(range.end().abs());
    let (scale, prefix) = if span >= 1.0 {
        (1.0, "")
    } else if span >= 1e-3 {
        (1e3, "m")
    } else if span >= 1e-6 {
        (1e6, "u")
    } else {
        (1e9, "n")
    };
    let scaled = value * scale;
    if scaled.abs() < 1e-9 {
        return format!("0 {prefix}{unit}");
    }
    let text = format!("{scaled:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {prefix}{unit}")
}

/// `- 50 mV/div +` for the focused channel. Steps go through 1-2-5 and are
/// sent to the scope shortly after the last one.
fn vertical_scale_stepper(app: &mut BenchControlApp, ui: &mut Ui) {
    let channel = app.rigol_waveform_channel;
    let scale = app.rigol_channel_scale(channel);
    let steps = stepper(
        ui,
        "",
        scale.map(|volts| format!("{}/div", format_volts(volts))),
        SCALE_LABEL_WIDTH,
        theme::channel_color(channel),
        app.rigol_connection.is_connected() && scale.is_some(),
        &format!(
            "V/div of CH{channel} (Focus), 1-2-5 steps. Scrolling over the plot steps it too."
        ),
    );
    if steps != 0 {
        app.step_rigol_channel_scale(channel, steps);
    }
}

/// The scope screen for the plot: the waveform's time range with timebase
/// divisions, and 8 divisions of the focused channel's V/div around its
/// offset. Returns the bounds and the (time, volts) per division.
fn scope_screen(app: &BenchControlApp, waveform: &RigolWaveform) -> Option<(PlotBounds, f64, f64)> {
    let snapshot = app.rigol_snapshot.as_ref()?;
    let channel = app.rigol_waveform_channel;
    let volts_per_div = app.rigol_channel_scale(channel)?;
    let offset = snapshot
        .channels
        .iter()
        .find(|snapshot| snapshot.channel == channel)?
        .offset_volts
        .value
        .unwrap_or(0.0);
    // NORMal waveform reads cover exactly the screen width.
    let (start, end) = waveform.time_range()?;
    let seconds_per_div = snapshot
        .timebase
        .scale_seconds
        .value
        .unwrap_or((end - start) / SCREEN_DIVISIONS_X);
    // A positive offset moves the trace up, so the screen centre shows -offset.
    let center = -offset;
    let half_height = volts_per_div * SCREEN_DIVISIONS_Y / 2.0;
    let bounds =
        PlotBounds::from_min_max([start, center - half_height], [end, center + half_height]);
    Some((bounds, seconds_per_div, volts_per_div))
}

/// Turn scroll over the plot into steps: vertical scroll steps the focused
/// channel's V/div, horizontal scroll (or Shift+wheel) the timebase.
/// Scrolling up or left zooms in (smaller V/div or s/div).
pub(crate) fn scroll_plot_scales(app: &mut BenchControlApp, ui: &Ui, hovered: bool) {
    if !hovered {
        app.rigol_plot_scroll = egui::Vec2::ZERO;
        return;
    }
    let scroll = ui.input(|input| input.raw_scroll_delta);
    if scroll == egui::Vec2::ZERO {
        return;
    }
    app.rigol_plot_scroll += scroll;
    let steps = app.rigol_plot_scroll / SCROLL_PER_SCALE_STEP;
    let steps = egui::vec2(steps.x.trunc(), steps.y.trunc());
    app.rigol_plot_scroll -= steps * SCROLL_PER_SCALE_STEP;
    if steps.y != 0.0 {
        app.step_rigol_channel_scale(app.rigol_waveform_channel, -(steps.y as i32));
    }
    if steps.x != 0.0 {
        app.step_rigol_timebase_scale(-(steps.x as i32));
    }
}

pub(crate) fn render_waveform_plot(
    app: &mut BenchControlApp,
    ui: &mut Ui,
    plot_id: &str,
    plot_height: f32,
) {
    let visible_waveforms: Vec<RigolWaveform> =
        app.visible_rigol_waveforms().into_iter().cloned().collect();
    let primary_waveform = app.primary_rigol_waveform().cloned();
    let visible_enabled_channels = app.visible_enabled_rigol_waveform_channels();

    match primary_waveform {
        Some(waveform) if !visible_waveforms.is_empty() => {
            let time_cursors = app.rigol_waveform_time_cursors;
            let voltage_cursors = app.rigol_waveform_voltage_cursors;
            let active_cursor = app.rigol_waveform_cursor_target;
            let screen = app
                .rigol_waveform_screen_view
                .then(|| scope_screen(app, &waveform))
                .flatten();
            // Until the user pans, the screen view pins the plot to the scope
            // screen instead of fitting the data.
            let pinned_screen = screen
                .map(|(bounds, _, _)| bounds)
                .filter(|_| !app.rigol_waveform_user_panned);

            let auto_fit = app.rigol_waveform_auto_fit && pinned_screen.is_none();
            app.rigol_waveform_auto_fit = false;

            let mut plot = Plot::new(plot_id)
                .height(plot_height)
                .legend(Legend::default())
                .x_axis_formatter(|mark, range| axis_tick(mark.value, range, "s"))
                .y_axis_formatter(|mark, range| axis_tick(mark.value, range, "V"))
                .label_formatter(|name, point| {
                    let coords = format!("{}  {}", format_time(point.x), format_volts(point.y));
                    if name.is_empty() {
                        coords
                    } else {
                        format!("{name}\n{coords}")
                    }
                })
                .allow_boxed_zoom(false)
                .allow_drag(active_cursor.is_none())
                .allow_scroll(false)
                .allow_zoom(false)
                .auto_bounds(egui::Vec2b::new(auto_fit, auto_fit));
            if auto_fit {
                plot = plot.reset();
            }
            if let Some((_, seconds_per_div, volts_per_div)) = screen {
                // Grid lines on the scope divisions; thicker at the centre lines.
                plot = plot
                    .x_grid_spacer(uniform_grid_spacer(move |_| {
                        [
                            seconds_per_div / 5.0,
                            seconds_per_div,
                            seconds_per_div * 5.0,
                        ]
                    }))
                    .y_grid_spacer(uniform_grid_spacer(move |_| {
                        [volts_per_div / 5.0, volts_per_div, volts_per_div * 4.0]
                    }));
            }
            // Marker for the trigger level when its channel is in the plot.
            let trigger_marker = app
                .rigol_trigger_channel()
                .filter(|channel| visible_waveforms.iter().any(|w| w.channel == *channel))
                .zip(app.rigol_stepped_value(SteppedSetting::TriggerLevel));
            let plot_response = plot.show(ui, |plot_ui| {
                if let Some(bounds) = pinned_screen {
                    plot_ui.set_plot_bounds(bounds);
                }
                if let Some((channel, level)) = trigger_marker {
                    let color = theme::channel_color(channel);
                    plot_ui.hline(
                        HLine::new(level)
                            .allow_hover(false)
                            .width(1.0)
                            .color(color.gamma_multiply(0.7))
                            .style(LineStyle::dotted_loose()),
                    );
                }
                for trace in &visible_waveforms {
                    if trace.points.is_empty() {
                        continue;
                    }
                    let points = PlotPoints::from_iter(trace.points.iter().copied());
                    plot_ui.line(
                        Line::new(points)
                            .name(format!("CH{}", trace.channel))
                            .color(theme::channel_color(trace.channel))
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

            // The "T" label at the left edge is painted over the plot, not
            // added as a plot item: an item's position counts towards the
            // automatic bounds, and at the left bound it pushed the time axis
            // out by the bounds' margin on every frame.
            if let Some((channel, level)) = trigger_marker {
                let transform = &plot_response.transform;
                let frame = *transform.frame();
                let y = transform.position_from_point(&PlotPoint::new(0.0, level)).y;
                let galley = egui::WidgetText::from(RichText::new("T").size(12.0).strong())
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Small,
                    );
                let rect = egui::Align2::LEFT_BOTTOM
                    .anchor_size(egui::pos2(frame.left(), y), galley.size());
                ui.painter_at(frame)
                    .galley(rect.min, galley, theme::channel_color(channel));
            }

            if let Some((target, x, y)) = plot_response.inner {
                app.place_rigol_waveform_cursor(target, x, y);
            }

            // Dragging with an armed cursor places the cursor, not a pan.
            if active_cursor.is_none()
                && plot_response
                    .response
                    .dragged_by(egui::PointerButton::Primary)
            {
                app.rigol_waveform_user_panned = true;
            }

            if plot_response
                .response
                .clicked_by(egui::PointerButton::Middle)
            {
                app.rigol_waveform_user_panned = false;
                app.rigol_waveform_auto_fit = true;
            }

            app.rigol_waveform_plot_hovered = plot_response.response.contains_pointer();
            scroll_plot_scales(app, ui, app.rigol_waveform_plot_hovered);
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

fn waveform_rate_selector(app: &mut BenchControlApp, ui: &mut Ui) {
    ui.label(RichText::new("Rate").size(12.0).color(theme::MUTED));
    ComboBox::from_id_salt("rigol_waveform_rate")
        .width(64.0)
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

fn waveform_status_label(app: &BenchControlApp, ui: &mut Ui) {
    match app.rigol_waveform_status {
        WaveformStatus::Idle => {
            toolbar_note(ui, "No waveform yet", theme::MUTED);
        }
        WaveformStatus::Fetching => {
            toolbar_note(ui, "Fetching waveform...", theme::WARN);
        }
        WaveformStatus::Ready => {
            let suffix = app
                .rigol_waveform_last_fetch
                .map(|last| format!("Updated {} ms ago", last.elapsed().as_millis()))
                .unwrap_or_else(|| "Waveform ready".to_string());
            let response = toolbar_note(ui, &suffix, theme::OK);
            if let Some(meta) = waveform_meta_text(app) {
                response.on_hover_text(meta);
            }
        }
        WaveformStatus::Error => {
            let error = app
                .rigol_waveform_error
                .as_deref()
                .unwrap_or("Waveform failed");
            ui.add(
                egui::Label::new(RichText::new(error).size(11.0).color(theme::ERROR)).truncate(),
            )
            .on_hover_text(error);
        }
    }
}

/// Small status text that the wrapping toolbar keeps on one line.
fn toolbar_note(ui: &mut Ui, text: &str, color: egui::Color32) -> egui::Response {
    ui.add(
        egui::Label::new(RichText::new(text).size(11.0).color(color))
            .wrap_mode(egui::TextWrapMode::Extend),
    )
}

/// Acquisition details of the focused waveform, shown on hover over the
/// waveform status.
pub(crate) fn waveform_meta_text(app: &BenchControlApp) -> Option<String> {
    let waveform = app.primary_rigol_waveform()?;
    let channels = app
        .visible_rigol_waveforms()
        .iter()
        .map(|trace| format!("CH{}", trace.channel))
        .collect::<Vec<_>>()
        .join(", ");
    let mut lines = vec![
        format!("Visible: {channels}"),
        format!("Samples: {}", waveform.sample_count),
        format!(
            "dt: {}   dv: {:.4} V",
            format_time(waveform.x_increment),
            waveform.y_increment
        ),
        format!(
            "Origin: {}, {:.3} V",
            format_time(waveform.x_origin),
            waveform.y_origin
        ),
    ];
    if let Some((start, end)) = waveform.time_range() {
        lines.push(format!(
            "Range: {} to {}",
            format_time(start),
            format_time(end)
        ));
    }
    if let Some((min, max)) = waveform.voltage_range() {
        lines.push(format!("Voltage: {min:.3} V to {max:.3} V"));
    }
    Some(lines.join("\n"))
}

pub(crate) fn render_timebase_content(app: &mut BenchControlApp, ui: &mut Ui) {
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

pub(crate) fn render_trigger_content(app: &mut BenchControlApp, ui: &mut Ui) {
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

pub(crate) fn render_channels_content(app: &mut BenchControlApp, ui: &mut Ui) {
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

pub(crate) fn render_measurements_content(app: &mut BenchControlApp, ui: &mut Ui) {
    let slots = app.settings.rigol_measurement_slots.clone();
    egui::Grid::new("rigol_measurement_grid")
        .num_columns(3)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            for (index, slot_config) in slots.into_iter().enumerate() {
                render_measurement_row(app, ui, index, slot_config);
                ui.end_row();
            }
        });
}

pub(crate) fn render_screenshot_toolbar(app: &mut BenchControlApp, ui: &mut Ui) {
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

        ui.checkbox(&mut app.screenshot_auto_refresh, "Auto-refresh");
        screenshot_status_label(app, ui);
    });
}

fn screenshot_status_label(app: &BenchControlApp, ui: &mut Ui) {
    match app.screenshot_status {
        ScreenshotStatus::Idle => {
            toolbar_note(ui, "No preview yet", theme::MUTED);
        }
        ScreenshotStatus::Fetching => {
            toolbar_note(ui, "Fetching screenshot...", theme::WARN);
        }
        ScreenshotStatus::Ready => {
            let label = app
                .screenshot_last_fetch
                .map(|last| format!("Updated {} s ago", last.elapsed().as_secs()))
                .unwrap_or_else(|| "Ready".to_string());
            toolbar_note(ui, &label, theme::OK);
        }
        ScreenshotStatus::Error => {
            let msg = app.screenshot_error.as_deref().unwrap_or("Unknown error");
            ui.add(egui::Label::new(RichText::new(msg).size(11.0).color(theme::ERROR)).truncate())
                .on_hover_text(msg);
        }
    }
}

pub(crate) fn render_screenshot_image(
    app: &BenchControlApp,
    ui: &mut Ui,
    max_width: f32,
    empty_height: f32,
) {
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

pub(crate) fn export_content(app: &mut BenchControlApp, ui: &mut Ui) {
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
}

pub(crate) fn console_content(app: &mut BenchControlApp, ui: &mut Ui) {
    // Buttons are laid out right to left first, so the input can take
    // exactly the remaining width and never widens the card. The row is
    // bounded to one button height or it would claim the whole card.
    let row_height =
        ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
    let row_size = egui::vec2(ui.available_width(), row_height);
    let row_layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(row_size, row_layout, |ui| {
        if ui.button("Clear").clicked() {
            app.rigol_console_history.clear();
        }
        if ui.button("Send").clicked() {
            app.send_rigol_command();
        }
        if ui.button("Query").clicked() {
            app.send_rigol_query();
        }
        let response = ui.add(
            TextEdit::singleline(&mut app.rigol_console_input)
                .desired_width(f32::INFINITY)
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
}

fn render_channel_card(
    app: &mut BenchControlApp,
    ui: &mut Ui,
    channel: &crate::devices::rigol::model::ChannelSnapshot,
) {
    let index = usize::from(channel.channel.saturating_sub(1));
    let ch_color = theme::channel_color(channel.channel);
    egui::Frame::group(ui.style())
        .fill(theme::SURFACE_RAISED)
        .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::new(3.0, 18.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(1), ch_color);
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

fn render_measurement_row(
    app: &mut BenchControlApp,
    ui: &mut Ui,
    index: usize,
    slot_config: MeasurementSlotConfig,
) {
    let slot = app
        .rigol_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.measurements.get(index))
        .cloned();
    let value_text = slot
        .as_ref()
        .and_then(|slot| slot.result.value.as_ref())
        .map(|value| format_measurement_value(value.kind, value.value))
        .unwrap_or_else(|| "--".to_string());
    // The result can lag behind a slot change, so say what it was measured as.
    let value_hover = slot.map(|slot| match (&slot.result.value, slot.result.error) {
        (Some(value), _) => format!("{} on CH{}", value.kind, value.channel),
        (None, Some(error)) => error,
        (None, None) => format!("{} on CH{}", slot.config.kind, slot.config.channel),
    });

    ComboBox::from_id_salt(format!("rigol_measure_channel_{index}"))
        .width(64.0)
        .selected_text(
            RichText::new(format!("CH{}", slot_config.channel))
                .color(theme::channel_color(slot_config.channel)),
        )
        .show_ui(ui, |ui| {
            for channel in 1..=4 {
                if ui
                    .selectable_label(slot_config.channel == channel, format!("CH{channel}"))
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
        .width(130.0)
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

    let value = ui.label(
        RichText::new(value_text)
            .size(15.0)
            .strong()
            .color(theme::TEXT),
    );
    if let Some(text) = value_hover {
        value.on_hover_text(text);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Shortcuts seen in the last of these frames of input events.
    /// `with_text_field` shows a text field that holds keyboard focus.
    fn shortcuts_for(frames: Vec<Vec<egui::Event>>, with_text_field: bool) -> Vec<Shortcut> {
        let ctx = Context::default();
        let mut text = String::new();
        let mut frame = |events: Vec<egui::Event>| {
            let mut found = Vec::new();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                found = pressed_shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    if with_text_field {
                        ui.add(TextEdit::singleline(&mut text)).request_focus();
                    }
                });
            });
            found
        };
        // Focus requested in the first frame applies from the next one.
        let mut found = frame(Vec::new());
        for events in frames {
            found = frame(events);
        }
        found
    }

    #[test]
    fn keys_map_to_shortcuts() {
        let none = egui::Modifiers::NONE;
        let events = SHORTCUTS
            .iter()
            .map(|(key, _)| key_press(*key, none))
            .collect();
        let expected: Vec<_> = SHORTCUTS.iter().map(|(_, shortcut)| *shortcut).collect();
        assert_eq!(shortcuts_for(vec![events], false), expected);
    }

    #[test]
    fn shortcuts_ignore_text_fields_modifiers_and_repeats() {
        let none = egui::Modifiers::NONE;
        let s = key_press(egui::Key::S, none);
        assert!(shortcuts_for(vec![vec![s.clone()]], true).is_empty());
        let command_s = key_press(egui::Key::S, egui::Modifiers::COMMAND);
        assert!(shortcuts_for(vec![vec![command_s]], false).is_empty());
        // A second press without release is a key repeat.
        let space = key_press(egui::Key::Space, none);
        assert!(shortcuts_for(vec![vec![space.clone()], vec![space]], false).is_empty());
    }

    #[test]
    fn run_toggle_stops_only_an_acquiring_scope() {
        assert!(run_toggle_stops(Some(&RunState::Run)));
        assert!(run_toggle_stops(Some(&RunState::Auto)));
        assert!(run_toggle_stops(Some(&RunState::Single)));
        assert!(!run_toggle_stops(Some(&RunState::Stop)));
        assert!(!run_toggle_stops(Some(&RunState::Unknown("X".to_string()))));
        assert!(!run_toggle_stops(None));
    }

    #[test]
    fn compact_time_drops_trailing_zeros() {
        assert_eq!(compact_time(500e-6), "500 us");
        assert_eq!(compact_time(1.25e-3), "1.25 ms");
        assert_eq!(compact_time(2.0), "2 s");
    }

    /// The painted texts that read as a time: a number, a space and a unit
    /// of seconds, as the plot's time axis labels its ticks.
    fn time_labels(texts: &[String]) -> Vec<String> {
        texts
            .iter()
            .filter(|text| {
                text.rsplit_once(' ').is_some_and(|(number, unit)| {
                    number.parse::<f64>().is_ok() && ["s", "ms", "us", "ns"].contains(&unit)
                })
            })
            .cloned()
            .collect()
    }

    #[test]
    fn the_fit_view_keeps_its_time_axis_with_the_trigger_marker() {
        use crate::app::capture::DemoState;
        use crate::ui::console::testing::{Bench, Driver};
        // Fit view, the trigger channel CH1 shown: the "T" label is drawn.
        let mut bench = Bench::classic_scope([1440.0, 900.0], &[DemoState::Fit]);
        bench.frames(18);
        let early = time_labels(&bench.painted_texts());
        assert!(!early.is_empty());
        bench.frames(40);
        assert_eq!(time_labels(&bench.painted_texts()), early);
        assert!(bench.painted_texts().iter().any(|text| text == "T"));
    }
}
