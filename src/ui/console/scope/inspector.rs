//! The inspector of the oscilloscope page: measurements, cursors and
//! acquisition at the top; the tab group below them.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use super::instrument::{ScopeInstrument, ScreenshotStatus, WaveformCursorTarget};
use super::texts::measurement;
use super::{InspectorTab, connection_fields, slot};
use crate::app::instrument::{Instrument, Shell};
use crate::core::types::ConnectionState;
use crate::devices::rigol::model::{
    AcquireType, Field, MeasurementKind, MeasurementSlotConfig, MemoryDepth, format_sample_rate,
};
use crate::ui::console::controls::{self, ChipLook, Look, Seg, segment_ids, tip};
use crate::ui::console::format::si;
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, channel_color, palette};

/// Space at the left and right of a section.
const PADDING: f32 = 12.0;
/// Height of the heading row of a section ...
const HEADER: f32 = 32.0;
/// ... and the space under its last row.
const BOTTOM: f32 = 10.0;
/// Space between cursor buttons and between result cells.
const GAP: f32 = 6.0;
const MEASUREMENT_ROW: f32 = 28.0;
/// Width of the slot of a measured value.
const VALUE_SLOT: f32 = 96.0;
const KIND_WIDTH: f32 = 112.0;
const CURSOR_ROW: f32 = 30.0;
const CELL_HEIGHT: f32 = 44.0;
/// Padding inside a cursor button and a result cell.
const CURSOR_INSET: f32 = 9.0;
const CELL_INSET: f32 = 6.0;
const FORM_ROW: f32 = 30.0;
const LABEL_COLUMN: f32 = 58.0;
/// Space between the label column and the control of a form row.
const LABEL_GAP: f32 = 8.0;
const FORM_DROPDOWN: f32 = 96.0;
/// Height of the tab row.
const TABS_HEIGHT: f32 = 32.0;
/// Space between the rows of a tab body.
const TAB_GAP: f32 = 8.0;
/// Height of a row of the Device tab.
const IDENTITY_ROW: f32 = 22.0;
const TABS: [(InspectorTab, &str); 3] = [
    (InspectorTab::Screen, "Screen"),
    (InspectorTab::Export, "Export"),
    (InspectorTab::Device, "Device"),
];
const MEASUREMENTS_HEIGHT: f32 = HEADER + 4.0 * MEASUREMENT_ROW + BOTTOM;
const CURSORS_HEIGHT: f32 = HEADER + CURSOR_ROW + GAP + CURSOR_ROW + GAP + CELL_HEIGHT + BOTTOM;

const ACQUIRE_TYPES: [AcquireType; 4] = [
    AcquireType::Normal,
    AcquireType::Average,
    AcquireType::Peak,
    AcquireType::Ultra,
];
const DEPTHS: [MemoryDepth; 8] = [
    MemoryDepth::Auto,
    MemoryDepth::K1,
    MemoryDepth::K10,
    MemoryDepth::K100,
    MemoryDepth::M1,
    MemoryDepth::M10,
    MemoryDepth::M25,
    MemoryDepth::M50,
];
/// The cursors in the order of `CursorModel::values`: target, name, label.
const CURSORS: [(WaveformCursorTarget, &str, &str); 4] = [
    (WaveformCursorTarget::TimeA, "scope.cursor.t1", "T1"),
    (WaveformCursorTarget::TimeB, "scope.cursor.t2", "T2"),
    (WaveformCursorTarget::VoltageA, "scope.cursor.v1", "V1"),
    (WaveformCursorTarget::VoltageB, "scope.cursor.v2", "V2"),
];

const NOT_CONNECTED: &str = "Not connected";

#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementRow {
    pub channel: u8,
    pub kind: MeasurementKind,
    pub value: String,
    pub hover: Option<String>,
}

/// One row per configured slot (four), also without a snapshot.
pub(crate) fn measurement_rows(inst: &ScopeInstrument) -> Vec<MeasurementRow> {
    let results = inst
        .snapshot
        .as_ref()
        .filter(|_| inst.connection.is_connected())
        .map_or(&[][..], |snapshot| snapshot.measurements.as_slice());
    inst.settings
        .measurement_slots
        .iter()
        .enumerate()
        .map(|(index, slot)| {
            let reported = results.get(index);
            // A result measured as another kind or on another channel than the
            // slot now asks for is not shown.
            let value = reported
                .and_then(|reported| reported.result.value.as_ref())
                .filter(|result| result.kind == slot.kind && result.channel == slot.channel)
                .map_or("--".to_string(), |result| {
                    measurement(result.kind, result.value)
                });
            // The result can lag behind a slot change, so say what it was measured as.
            let hover = reported.map(|reported| {
                let config = &reported.config;
                match (&reported.result.value, &reported.result.error) {
                    (Some(result), _) => format!("{} on CH{}", result.kind, result.channel),
                    (None, Some(error)) => error.clone(),
                    (None, None) => format!("{} on CH{}", config.kind, config.channel),
                }
            });
            MeasurementRow {
                channel: slot.channel,
                kind: slot.kind,
                value,
                hover,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct CursorModel {
    /// A waveform is there to measure on.
    pub enabled: bool,
    /// T1, T2, V1, V2.
    pub values: [Option<String>; 4],
    /// Index into `values`.
    pub armed: Option<usize>,
    /// "--" when a cursor is missing.
    pub dt: String,
    pub inverse_dt: String,
    pub dv: String,
}

pub(crate) fn cursors(inst: &ScopeInstrument) -> CursorModel {
    let [t1, t2] = inst.waveform_time_cursors;
    let [v1, v2] = inst.waveform_voltage_cursors;
    let dt = t1.zip(t2).map(|(a, b)| (b - a).abs());
    let dv = v1.zip(v2).map(|(a, b)| (b - a).abs());
    let text = |value: Option<f64>, unit: &str| value.map_or("--".to_string(), |v| si(v, unit));
    CursorModel {
        enabled: inst.primary_waveform().is_some(),
        values: [
            t1.map(|t| si(t, "s")),
            t2.map(|t| si(t, "s")),
            v1.map(|v| si(v, "V")),
            v2.map(|v| si(v, "V")),
        ],
        armed: inst
            .waveform_cursor_target
            .and_then(|target| CURSORS.iter().position(|(each, ..)| *each == target)),
        dt: text(dt, "s"),
        inverse_dt: text(dt.filter(|dt| *dt > 0.0).map(|dt| 1.0 / dt), "Hz"),
        dv: text(dv, "V"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AcquireModel {
    /// `format_sample_rate`, or "--".
    pub rate: String,
    /// Index of Normal, Average, Peak, Ultra; `None` for anything else.
    pub kind: Option<usize>,
    /// "The scope reports: <type>" for anything else, or the read error.
    pub kind_hover: Option<String>,
    /// Index of Auto, 1k, 10k, 100k, 1M, 10M, 25M, 50M.
    pub depth: Option<usize>,
    /// The read error of the memory depth.
    pub depth_hover: Option<String>,
    /// Only while the type is Average: the count, or "--".
    pub averages: Option<String>,
    /// Only while the type is Average: the read error of the count.
    pub averages_hover: Option<String>,
}

pub(crate) fn acquire(inst: &ScopeInstrument) -> AcquireModel {
    let snapshot = inst
        .snapshot
        .as_ref()
        .filter(|_| inst.connection.is_connected());
    let reported = snapshot.and_then(|snapshot| snapshot.acquire_type.value.as_ref());
    let kind = reported.and_then(|reported| ACQUIRE_TYPES.iter().position(|each| each == reported));
    let kind_hover = match (reported, kind) {
        (Some(reported), None) => Some(format!("The scope reports: {reported}")),
        (Some(_), Some(_)) => None,
        (None, _) => snapshot.and_then(|snapshot| snapshot.acquire_type.error.clone()),
    };
    let averaging = reported == Some(&AcquireType::Average);
    AcquireModel {
        rate: snapshot
            .and_then(|snapshot| snapshot.sample_rate.value)
            .filter(|rate| rate.is_finite())
            .map_or("--".to_string(), format_sample_rate),
        kind,
        kind_hover,
        depth: snapshot
            .and_then(|snapshot| snapshot.memory_depth.value)
            .and_then(|depth| DEPTHS.iter().position(|each| *each == depth)),
        depth_hover: snapshot.and_then(|snapshot| read_error(&snapshot.memory_depth)),
        averages: averaging.then(|| {
            snapshot
                .and_then(|snapshot| snapshot.averages.value)
                .map_or("--".to_string(), |count| count.to_string())
        }),
        averages_hover: snapshot
            .filter(|_| averaging)
            .and_then(|snapshot| read_error(&snapshot.averages)),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceModel {
    pub model: String,
    pub serial: String,
    pub firmware: String,
}

/// The identity the scope reported; "--" without one.
pub(crate) fn device(inst: &ScopeInstrument) -> DeviceModel {
    let identity = inst
        .snapshot
        .as_ref()
        .filter(|_| inst.connection.is_connected())
        .and_then(|snapshot| snapshot.identity.as_ref());
    let text = |value: Option<String>| value.unwrap_or_else(|| "--".to_string());
    DeviceModel {
        model: text(identity.map(|id| format!("{} {}", id.manufacturer, id.model))),
        serial: text(identity.map(|id| id.serial.clone())),
        firmware: text(identity.map(|id| id.firmware.clone())),
    }
}

/// The read error of `field` if it has no value.
fn read_error<T>(field: &Field<T>) -> Option<String> {
    field.value.is_none().then(|| field.error.clone()).flatten()
}

/// The sections from the top, each with a 1 px line under it; the tab group
/// takes what they leave.
pub(crate) fn show(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let area = ui.max_rect();
    let acquire = acquire(inst);
    let acquire_height = HEADER
        + 2.0 * FORM_ROW
        + if acquire.averages.is_some() {
            FORM_ROW
        } else {
            0.0
        }
        + BOTTOM;
    let mut top = area.top();
    let mut section = |ui: &mut Ui, height: f32| {
        let rect = Rect::from_min_max(pos2(area.left(), top), pos2(area.right(), top + height));
        top = rect.bottom();
        let stroke = Stroke::new(1.0, palette().line);
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 0.5, stroke);
        rect.shrink2(vec2(PADDING, 0.0))
    };
    let inner = section(ui, MEASUREMENTS_HEIGHT);
    measurements(inst, shell, ui, inner);
    let inner = section(ui, CURSORS_HEIGHT);
    cursor_section(inst, ui, inner);
    let inner = section(ui, acquire_height);
    acquire_section(inst, ui, inner, &acquire);
    tab_group(
        inst,
        shell,
        ui,
        Rect::from_min_max(pos2(area.left(), top), area.max),
    );
}

/// The tab row at the top of `area`, the body of the selected tab below it.
/// The body scrolls when it is higher than what is left.
fn tab_group(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui, area: Rect) {
    let row = Rect::from_min_size(area.min, vec2(area.width(), TABS_HEIGHT));
    let stroke = Stroke::new(1.0, palette().line);
    ui.painter()
        .hline(row.x_range(), row.bottom() - 0.5, stroke);
    slot(ui, row.shrink2(vec2(PADDING, 0.0)), "tabs", true, |ui| {
        let labels = TABS.map(|(_, label)| label);
        let selected = TABS
            .iter()
            .position(|(tab, _)| *tab == inst.ui.tab)
            .unwrap_or(0);
        if let Some(index) = controls::tabs(ui, "scope.tabs", &labels, selected) {
            inst.ui.tab = TABS[index].0;
        }
    });

    let body = Rect::from_min_max(pos2(area.left(), row.bottom()), area.max);
    if body.height() <= 0.0 {
        return;
    }
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt("tab.body")
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    // The scroll area would clip a few points outside the body.
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    ScrollArea::vertical()
        .id_salt("scope.tab.scroll")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            Frame::new()
                .inner_margin(Margin::same(PADDING as i8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, TAB_GAP);
                    match inst.ui.tab {
                        InspectorTab::Screen => screen_tab(inst, shell, ui),
                        InspectorTab::Export => export_tab(inst, shell, ui),
                        InspectorTab::Device => device_tab(inst, shell, ui),
                    }
                });
        });
}

fn screen_tab(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let p = palette();
    let connected = inst.connection.is_connected();
    let width = ui.available_width();
    let radius = CornerRadius::same(6);
    let stroke = Stroke::new(1.0, p.line);
    if let Some(texture) = &inst.screenshot_texture {
        let size = texture.size_vec2();
        let height = width * size.y / size.x.max(1.0);
        let response = ui.add(
            egui::Image::new(texture)
                .fit_to_exact_size(vec2(width, height))
                .corner_radius(radius),
        );
        ui.painter()
            .rect_stroke(response.rect, radius, stroke, StrokeKind::Inside);
    } else {
        let (rect, _) = ui.allocate_exact_size(vec2(width, width * 0.6), Sense::hover());
        ui.painter()
            .rect(rect, radius, p.plot_bg, stroke, StrokeKind::Inside);
        let text = if connected {
            "No capture yet"
        } else {
            NOT_CONNECTED
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            theme::font(UI, 12.0),
            p.text3,
        );
    }

    let off = (!connected).then_some(NOT_CONNECTED);
    ui.horizontal(|ui| {
        let can_capture = connected && inst.screenshot_status != ScreenshotStatus::Fetching;
        let clicked = ui
            .add_enabled_ui(can_capture, |ui| {
                controls::small_button(ui, "scope.screen.capture", "Capture", 62.0).clicked()
            })
            .inner;
        if clicked {
            inst.fetch_screenshot();
        }
        tip(ui, &[controls::id("scope.screen.capture")], off);
        let clicked = ui
            .add_enabled_ui(inst.screenshot_png_cache.is_some(), |ui| {
                controls::small_button(ui, "scope.screen.save", "Save PNG", 72.0).clicked()
            })
            .inner;
        if clicked {
            inst.save_screenshot_to_file(shell);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let auto = inst.screenshot_auto_refresh;
            if controls::checkbox(ui, "scope.screen.auto", "Auto-refresh", auto).clicked() {
                inst.screenshot_auto_refresh = !auto;
            }
        });
    });

    let (text, color) = match inst.screenshot_status {
        ScreenshotStatus::Idle => ("No preview yet".to_string(), p.text3),
        ScreenshotStatus::Fetching => ("Fetching screenshot...".to_string(), p.warn),
        ScreenshotStatus::Ready => {
            let text = inst
                .screenshot_last_fetch
                .map_or("Ready".to_string(), |last| {
                    format!("Updated {} s ago", last.elapsed().as_secs())
                });
            (text, p.ok)
        }
        ScreenshotStatus::Error => {
            let error = inst.screenshot_error.as_deref().unwrap_or("Unknown error");
            (error.to_string(), p.bad)
        }
    };
    let text = RichText::new(text).font(theme::font(UI, 11.0)).color(color);
    ui.add(Label::new(text).truncate());
}

fn export_tab(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let p = palette();
    let connected = inst.connection.is_connected();
    let off = (!connected).then_some(NOT_CONNECTED);
    let name = "scope.export.screenshot";
    let clicked = ui
        .add_enabled_ui(connected, |ui| {
            controls::button(ui, name, "Save screenshot to file", 200.0, Look::Plain).clicked()
        })
        .inner;
    if clicked {
        inst.save_screenshot(shell);
    }
    tip(ui, &[controls::id(name)], off);
    let name = "scope.export.csv";
    let text = format!("Export CH{} as CSV", inst.waveform_channel);
    let clicked = ui
        .add_enabled_ui(connected, |ui| {
            controls::button(ui, name, &text, 200.0, Look::Plain).clicked()
        })
        .inner;
    if clicked {
        inst.export_waveform(shell);
    }
    tip(ui, &[controls::id(name)], off);
    let note = "Waveform export stops acquisition, reads memory, writes CSV, then resumes.";
    let note = RichText::new(note)
        .font(theme::font(UI, 11.0))
        .color(p.text3);
    ui.add(Label::new(note).wrap());
}

fn device_tab(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let p = palette();
    let model = device(inst);
    ui.scope(|ui| {
        ui.style_mut().interaction.selectable_labels = true;
        for (label, value) in [
            ("Model", &model.model),
            ("Serial", &model.serial),
            ("Firmware", &model.firmware),
        ] {
            let size = vec2(ui.available_width(), IDENTITY_ROW);
            let layout = Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                let label = RichText::new(label)
                    .font(theme::font(UI, 12.0))
                    .color(p.text3);
                ui.add(Label::new(label).selectable(false));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let value = RichText::new(value.as_str())
                        .font(theme::font(MONO, 12.0))
                        .color(p.text);
                    ui.add(Label::new(value).truncate());
                });
            });
        }
    });

    connection_fields(inst, shell, ui, "scope.device");

    let connected = inst.connection.is_connected();
    let idle = matches!(
        inst.connection,
        ConnectionState::Disconnected | ConnectionState::Error(_)
    );
    let off = (!connected).then_some(NOT_CONNECTED);
    ui.horizontal_wrapped(|ui| {
        type DeviceButton = (
            &'static str,
            &'static str,
            f32,
            bool,
            fn(&mut ScopeInstrument, &mut Shell<'_>),
        );
        let buttons: [DeviceButton; 3] = [
            (
                "scope.device.connect",
                "Connect",
                80.0,
                idle,
                |inst, shell| inst.connect(shell),
            ),
            (
                "scope.device.disconnect",
                "Disconnect",
                96.0,
                connected,
                |inst, _| inst.disconnect(),
            ),
            (
                "scope.device.refresh",
                "Refresh status",
                116.0,
                connected,
                |inst, _| inst.refresh(),
            ),
        ];
        for (name, text, width, enabled, action) in buttons {
            // `add_enabled_ui` places its child without the wrap check.
            if ui.available_size_before_wrap().x < width {
                ui.end_row();
            }
            let clicked = ui
                .add_enabled_ui(enabled, |ui| {
                    controls::button(ui, name, text, width, Look::Plain).clicked()
                })
                .inner;
            if clicked {
                action(inst, shell);
            }
            if name != "scope.device.connect" {
                tip(ui, &[controls::id(name)], off);
            }
        }
    });
}

/// The heading row of a section in `inner`, with `text` at the left.
fn header(ui: &mut Ui, inner: Rect, salt: &str, text: &str) -> Rect {
    let rect = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER));
    slot(ui, rect, salt, true, |ui| controls::section_label(ui, text));
    rect
}

/// `rect` of `size`, vertically centred in `row`, from `x` on.
fn centred(row: Rect, x: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(x, row.center().y - height / 2.0), vec2(width, height))
}

fn measurements(inst: &mut ScopeInstrument, shell: &mut Shell<'_>, ui: &mut Ui, inner: Rect) {
    let p = palette();
    header(ui, inner, "measurements", "Measurements");
    let kinds: Vec<String> = MeasurementKind::ALL
        .iter()
        .map(|kind| kind.label().to_string())
        .collect();
    let channels: Vec<String> = (1..=4).map(|channel| format!("CH{channel}")).collect();
    for (index, row) in measurement_rows(inst).into_iter().enumerate() {
        let name = |part: &str| format!("scope.meas{}.{part}", index + 1);
        let rect = Rect::from_min_size(
            pos2(
                inner.left(),
                inner.top() + HEADER + index as f32 * MEASUREMENT_ROW,
            ),
            vec2(inner.width(), MEASUREMENT_ROW),
        );
        if index > 0 {
            let stroke = Stroke::new(1.0, p.line2);
            ui.painter().hline(rect.x_range(), rect.top() + 0.5, stroke);
        }

        let chip = centred(rect, rect.left(), 31.0, 18.0);
        slot(ui, chip, ("channel", index), true, |ui| {
            let name = name("channel");
            let color = channel_color(row.channel);
            let text = format!("CH{}", row.channel);
            let anchor = controls::channel_chip(ui, &name, &text, color, ChipLook::Solid);
            let selected = Some(usize::from(row.channel) - 1);
            if let Some(picked) = controls::menu(ui, &name, &anchor, &channels, selected) {
                let channel = picked as u8 + 1;
                inst.update_measurement_slot(
                    shell,
                    index,
                    MeasurementSlotConfig {
                        channel,
                        kind: row.kind,
                    },
                );
            }
        });
        let kind = centred(rect, chip.right() + 8.0, KIND_WIDTH, 26.0);
        slot(ui, kind, ("kind", index), true, |ui| {
            let selected = MeasurementKind::ALL
                .iter()
                .position(|each| *each == row.kind);
            let name = name("kind");
            let text = row.kind.label();
            if let Some(picked) = controls::dropdown(ui, &name, text, KIND_WIDTH, &kinds, selected)
            {
                let kind = MeasurementKind::ALL[picked];
                inst.update_measurement_slot(
                    shell,
                    index,
                    MeasurementSlotConfig {
                        channel: row.channel,
                        kind,
                    },
                );
            }
        });

        let value = Rect::from_min_max(pos2(rect.right() - VALUE_SLOT, rect.top()), rect.max);
        let font = theme::font(MONO_SEMIBOLD, 14.0);
        let galley = controls::fitted(ui, &row.value, font, p.text, VALUE_SLOT);
        let at = pos2(
            value.right() - galley.size().x,
            value.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(at, galley, Color32::PLACEHOLDER);
        let id = controls::id(&name("value"));
        let response = ui.interact(value, id, Sense::hover());
        if let Some(hover) = &row.hover {
            response.on_hover_text(hover);
        }
    }
}

fn cursor_section(inst: &mut ScopeInstrument, ui: &mut Ui, inner: Rect) {
    let p = palette();
    let model = cursors(inst);
    let off = (!model.enabled).then_some("No waveform to place cursors on");
    let head = header(ui, inner, "cursors", "Cursors");
    let reset = centred(head, head.right() - 48.0, 48.0, 22.0);
    slot(ui, reset, "reset", model.enabled, |ui| {
        if controls::small_button(ui, "scope.cursor.reset", "Reset", 48.0).clicked() {
            inst.reset_waveform_cursors();
        }
        let hint = "Put the cursors back to their default places";
        tip(
            ui,
            &[controls::id("scope.cursor.reset")],
            off.or(Some(hint)),
        );
    });

    let width = inner.width() / 2.0 - GAP / 2.0;
    for (index, (target, name, label)) in CURSORS.into_iter().enumerate() {
        let column = (index % 2) as f32;
        let row = (index / 2) as f32;
        let rect = Rect::from_min_size(
            pos2(
                inner.left() + column * (width + GAP),
                head.bottom() + row * (CURSOR_ROW + GAP),
            ),
            vec2(width, CURSOR_ROW),
        );
        let value = model.values[index].as_deref();
        let armed = model.armed == Some(index);
        slot(ui, rect, name, model.enabled, |ui| {
            if cursor_button(ui, name, label, value, armed).clicked() {
                inst.set_waveform_cursor_target(Some(target));
            }
            let hint = "Arm, then click or drag in the plot to place this cursor (Esc disarms)";
            tip(ui, &[controls::id(name)], off.or(Some(hint)));
        });
    }

    let cells_top = head.bottom() + 2.0 * CURSOR_ROW + 2.0 * GAP;
    let cell_width = (inner.width() - 2.0 * GAP) / 3.0;
    let results = [
        ("dT", &model.dt),
        ("1/dT", &model.inverse_dt),
        ("dV", &model.dv),
    ];
    for (index, (label, value)) in results.into_iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(inner.left() + index as f32 * (cell_width + GAP), cells_top),
            vec2(cell_width, CELL_HEIGHT),
        );
        let painter = ui.painter();
        painter.rect_filled(cell, CornerRadius::same(6), p.bg0);
        let room = cell_width - 2.0 * CELL_INSET;
        let label = controls::fitted(ui, label, theme::font(UI, 10.5), p.text3, room);
        let color = if value == "--" { p.text3 } else { p.text };
        let value = controls::fitted(ui, value, theme::font(MONO_SEMIBOLD, 12.0), color, room);
        let painter = ui.painter();
        let left = cell.left() + CELL_INSET;
        painter.galley(pos2(left, cell.top() + 7.0), label, Color32::PLACEHOLDER);
        let value_top = cell.bottom() - 8.0 - value.size().y;
        painter.galley(pos2(left, value_top), value, Color32::PLACEHOLDER);
    }
}

/// A cursor button filling `ui`: its label at the left, its value or "place"
/// at the right; armed with a 2 px accent frame.
fn cursor_button(
    ui: &mut Ui,
    name: &str,
    label: &str,
    value: Option<&str>,
    armed: bool,
) -> egui::Response {
    let p = palette();
    let (rect, _) = ui.allocate_exact_size(ui.max_rect().size(), Sense::hover());
    let response = ui
        .interact(rect, controls::id(name), Sense::CLICK)
        .on_hover_cursor(CursorIcon::PointingHand);
    let stroke = if armed {
        Stroke::new(2.0, p.accent)
    } else {
        Stroke::new(1.0, p.line)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        p.bg2,
        stroke,
        StrokeKind::Inside,
    );
    let room = rect.width() - 2.0 * CURSOR_INSET;
    let label = controls::fitted(ui, label, theme::font(MONO_SEMIBOLD, 10.5), p.text3, room);
    let room = room - label.size().x - GAP;
    let (text, color) = value.map_or(("place", p.text3), |value| (value, p.text));
    let value = controls::fitted(ui, text, theme::font(MONO_SEMIBOLD, 12.0), color, room);
    let middle = rect.center().y;
    let painter = ui.painter();
    let label_at = pos2(rect.left() + CURSOR_INSET, middle - label.size().y / 2.0);
    let value_at = pos2(
        rect.right() - CURSOR_INSET - value.size().x,
        middle - value.size().y / 2.0,
    );
    painter.galley(label_at, label, Color32::PLACEHOLDER);
    painter.galley(value_at, value, Color32::PLACEHOLDER);
    response
}

fn acquire_section(inst: &mut ScopeInstrument, ui: &mut Ui, inner: Rect, model: &AcquireModel) {
    let p = palette();
    let connected = inst.connection.is_connected();
    let off = (!connected).then_some(NOT_CONNECTED);
    let head = header(ui, inner, "acquire", "Acquire");
    let rate = controls::fitted(
        ui,
        &model.rate,
        theme::font(MONO, 11.0),
        p.text2,
        head.width() / 2.0,
    );
    let at = pos2(
        head.right() - rate.size().x,
        head.center().y - rate.size().y / 2.0,
    );
    ui.painter().galley(at, rate, Color32::PLACEHOLDER);

    let row = |index: usize| {
        Rect::from_min_size(
            pos2(inner.left(), head.bottom() + index as f32 * FORM_ROW),
            vec2(inner.width(), FORM_ROW),
        )
    };
    let field_left = inner.left() + LABEL_COLUMN + LABEL_GAP;

    form_label(ui, row(0), "Type");
    let segments = [
        (49.0, Seg::Text("Normal")),
        (56.0, Seg::Text("Average")),
        (37.0, Seg::Text("Peak")),
        (38.0, Seg::Text("Ultra")),
    ];
    let kind = centred(row(0), field_left, 180.0, 20.0);
    slot(ui, kind, "type", connected, |ui| {
        let name = "scope.acquire.type";
        if let Some(index) = controls::segmented(ui, name, &segments, model.kind, true) {
            inst.set_acquire_type(ACQUIRE_TYPES[index].clone());
        }
        tip(
            ui,
            &segment_ids(name, 4),
            off.or(model.kind_hover.as_deref()),
        );
    });

    form_label(ui, row(1), "Memory");
    let depth = centred(row(1), field_left, FORM_DROPDOWN, 26.0);
    slot(ui, depth, "depth", connected, |ui| {
        let name = "scope.acquire.depth";
        let rows: Vec<String> = DEPTHS.iter().map(ToString::to_string).collect();
        let text = model
            .depth
            .map_or("--".to_string(), |index| rows[index].clone());
        if let Some(index) = controls::dropdown(ui, name, &text, FORM_DROPDOWN, &rows, model.depth)
        {
            inst.set_memory_depth(DEPTHS[index]);
        }
        tip(
            ui,
            &[controls::id(name)],
            off.or(model.depth_hover.as_deref()),
        );
    });

    if let Some(averages) = &model.averages {
        form_label(ui, row(2), "Averages");
        let rect = centred(row(2), field_left, FORM_DROPDOWN, 26.0);
        slot(ui, rect, "averages", connected, |ui| {
            let name = "scope.acquire.averages";
            let rows: Vec<String> = (0..16).map(|row| (2u32 << row).to_string()).collect();
            let selected = rows.iter().position(|row| row == averages);
            if let Some(index) =
                controls::dropdown(ui, name, averages, FORM_DROPDOWN, &rows, selected)
            {
                inst.set_averages(2 << index);
            }
            tip(
                ui,
                &[controls::id(name)],
                off.or(model.averages_hover.as_deref()),
            );
        });
    }
}

/// The label of a form row, in the label column.
fn form_label(ui: &Ui, row: Rect, text: &str) {
    let p = palette();
    let galley = controls::fitted(ui, text, theme::font(UI, 12.0), p.text3, LABEL_COLUMN);
    let at = pos2(row.left(), row.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, Color32::PLACEHOLDER);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect, Vec2};

    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::ConnectionState;
    use crate::devices::rigol::model::{
        AcquireType, Field, MeasurementKind, MeasurementResult, MemoryDepth,
    };
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::scope::InspectorTab;
    use crate::ui::console::scope::instrument::{ScreenshotStatus, WaveformCursorTarget};
    use crate::ui::console::testing::{Bench, Driver, SCALES, assert_laid_out};

    const SIZES: [[f32; 2]; 4] = [
        [1200.0, 740.0],
        [1280.0, 800.0],
        [1440.0, 900.0],
        [1920.0, 1080.0],
    ];
    const CONTROLS: [&str; 15] = [
        "scope.meas1.channel",
        "scope.meas1.kind",
        "scope.meas2.channel",
        "scope.meas2.kind",
        "scope.meas3.channel",
        "scope.meas3.kind",
        "scope.meas4.channel",
        "scope.meas4.kind",
        "scope.cursor.reset",
        "scope.cursor.t1",
        "scope.cursor.t2",
        "scope.cursor.v1",
        "scope.cursor.v2",
        "scope.acquire.type",
        "scope.acquire.depth",
    ];

    fn demo(states: &[DemoState]) -> Bench {
        Bench::scope([1440.0, 900.0], states)
    }

    #[test]
    fn measurements_show_four_slots_with_four_digits() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        let rows = measurement_rows(inst);
        let shown: Vec<(u8, &str, &str)> = rows
            .iter()
            .map(|row| (row.channel, row.kind.label(), row.value.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (1, "Frequency", "1.000 kHz"),
                (1, "Vpp", "3.360 V"),
                (1, "VRMS", "2.330 V"),
                (1, "+Duty", "50.00 %")
            ]
        );
        assert_eq!(rows[0].hover.as_deref(), Some("Frequency on CH1"));

        // A failed read shows dashes and says why; so does the scope's "no value" marker.
        let snapshot = inst.snapshot.as_mut().unwrap();
        snapshot.measurements[1].result = Field::err("timeout");
        snapshot.measurements[0].result = Field::ok(MeasurementResult {
            kind: MeasurementKind::Frequency,
            channel: 1,
            value: 9.9e37,
        });
        let rows = measurement_rows(inst);
        assert_eq!(
            (rows[1].value.as_str(), rows[1].hover.as_deref()),
            ("--", Some("timeout"))
        );
        assert_eq!(rows[0].value, "--");
        // Without a snapshot the four slots are still there.
        inst.snapshot = None;
        let rows = measurement_rows(inst);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.value == "--"));
    }

    #[test]
    fn a_result_of_another_slot_setting_shows_dashes() {
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        // Slot 2 measured Vpp on CH1; it now asks for Vmax on CH1, slot 3 for VRMS on CH2.
        inst.settings.measurement_slots[1].kind = MeasurementKind::Vmax;
        inst.settings.measurement_slots[2].channel = 2;
        let rows = measurement_rows(inst);
        assert_eq!(
            (rows[1].value.as_str(), rows[1].hover.as_deref()),
            ("--", Some("Vpp on CH1"))
        );
        assert_eq!(
            (rows[2].value.as_str(), rows[2].hover.as_deref()),
            ("--", Some("VRMS on CH1"))
        );
        // The other slots are unchanged.
        assert_eq!(
            (rows[0].value.as_str(), rows[3].value.as_str()),
            ("1.000 kHz", "50.00 %")
        );
    }

    #[test]
    fn cursor_values_and_differences() {
        // T1 at -500 us, T2 at 500 us, no voltage cursors.
        let model = cursors(demo(&[]).scope_inst());
        assert!(model.enabled);
        assert_eq!(
            model.values,
            [
                Some("-500.0 us".to_string()),
                Some("500.0 us".to_string()),
                None,
                None
            ]
        );
        assert_eq!(
            (
                model.dt.as_str(),
                model.inverse_dt.as_str(),
                model.dv.as_str()
            ),
            ("1.000 ms", "1.000 kHz", "--")
        );
        assert_eq!(model.armed, None);

        let armed = cursors(demo(&[DemoState::Armed]).scope_inst());
        assert_eq!(armed.armed, Some(1));
        assert!(armed.values.iter().all(Option::is_some));
        assert_eq!(armed.dv, "1.017 V"); // 30 % of CH1's 3.39 V span
        assert!(!cursors(demo(&[DemoState::NoWaveform]).scope_inst()).enabled);
    }

    #[test]
    fn acquire_shows_rate_type_depth_and_averages() {
        let model = acquire(demo(&[]).scope_inst());
        assert_eq!(
            (
                model.rate.as_str(),
                model.kind,
                model.depth,
                model.averages.as_deref()
            ),
            ("5 MSa/s", Some(0), Some(2), None)
        );
        let wide = acquire(demo(&[DemoState::Wide]).scope_inst());
        assert_eq!(
            (
                wide.rate.as_str(),
                wide.kind,
                wide.depth,
                wide.averages.as_deref()
            ),
            ("1.25 GSa/s", Some(1), Some(3), Some("65536"))
        );

        // A type that is none of the four selects no segment and is named on hover.
        let mut bench = demo(&[]);
        let inst = bench.scope_inst_mut();
        inst.snapshot.as_mut().unwrap().acquire_type = Field::ok(AcquireType::HighResolution);
        let model = acquire(inst);
        assert_eq!(
            (model.kind, model.kind_hover.as_deref()),
            (None, Some("The scope reports: High Resolution"))
        );
        assert_eq!(
            acquire(demo(&[DemoState::ScopeOff]).scope_inst()).rate,
            "--"
        );
    }

    #[test]
    fn inspector_sections_fit_at_every_size_with_short_and_long_values() {
        for (scale, size) in SCALES
            .into_iter()
            .flat_map(|scale| SIZES.map(|size| (scale, size)))
        {
            for states in [&[][..], &[DemoState::Wide, DemoState::Armed][..]] {
                let averaging = !states.is_empty();
                let mut bench = Bench::scope_at(size, states, scale);
                let region = bench.rect("scope.region.inspector");
                let mut names = CONTROLS.to_vec();
                if averaging {
                    names.push("scope.acquire.averages");
                }
                assert_laid_out(&bench, region, &names);
                assert_eq!(bench.shown("scope.acquire.averages"), averaging);
                assert_eq!(
                    bench.clipped(),
                    Vec::<String>::new(),
                    "{scale} {size:?} {states:?}"
                );
            }
        }
    }

    #[test]
    fn failed_reads_of_the_acquire_settings_show_on_hover() {
        let mut bench = demo(&[DemoState::Wide]); // averaging
        let inst = bench.scope_inst_mut();
        let snapshot = inst.snapshot.as_mut().unwrap();
        snapshot.memory_depth = Field::err("depth timeout");
        snapshot.averages = Field::err("averages timeout");
        let model = acquire(inst);
        assert_eq!(
            (model.depth, model.depth_hover.as_deref()),
            (None, Some("depth timeout"))
        );
        assert_eq!(
            (model.averages.as_deref(), model.averages_hover.as_deref()),
            (Some("--"), Some("averages timeout"))
        );
        // A value that was read has no hover text.
        let model = acquire(demo(&[DemoState::Wide]).scope_inst());
        assert_eq!((model.depth_hover, model.averages_hover), (None, None));
    }

    #[test]
    fn a_disconnected_scope_shows_no_measurement_and_takes_no_acquire_setting() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Wide]);
        // The last snapshot is still there.
        bench.scope_inst_mut().connection = ConnectionState::Disconnected;
        bench.frame();
        assert!(bench.scope_inst().snapshot.is_some());
        let rows = measurement_rows(bench.scope_inst());
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.value == "--"), "{rows:?}");

        // Nothing is known about the acquisition, so there is no Averages row.
        assert!(!bench.shown("scope.acquire.averages"));
        bench.click_item("scope.acquire.type", 1);
        bench.click("scope.acquire.depth");
        bench.frames(2);
        assert!(!bench.ctx().memory(|memory| memory.any_popup_open()));
        assert!(bench.sent().is_empty());
    }

    #[test]
    fn measurement_slots_cursor_buttons_and_acquire_controls_do_their_job() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        // A slot's channel and kind are stored in the settings and sent to the worker.
        bench.pick("scope.meas2.channel", 2);
        bench.pick("scope.meas2.kind", 1);
        let slots = bench.scope_inst().settings.measurement_slots.clone();
        assert_eq!(
            (slots[1].channel, slots[1].kind),
            (3, MeasurementKind::Period)
        );
        assert_eq!(
            bench.sent().last(),
            Some(&RigolCommand::SetMeasurementSlots(slots))
        );

        // A cursor button arms its cursor; a second click disarms it.
        bench.click("scope.cursor.t1");
        assert_eq!(
            bench.scope_inst().waveform_cursor_target,
            Some(WaveformCursorTarget::TimeA)
        );
        bench.click("scope.cursor.v2");
        assert_eq!(
            bench.scope_inst().waveform_cursor_target,
            Some(WaveformCursorTarget::VoltageB)
        );
        bench.click("scope.cursor.v2");
        assert_eq!(bench.scope_inst().waveform_cursor_target, None);
        bench.click("scope.cursor.reset");
        assert!(
            bench
                .scope_inst()
                .waveform_voltage_cursors
                .iter()
                .all(Option::is_some)
        );

        bench.click_item("scope.acquire.type", 1);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetAcquireType(AcquireType::Average)]
        );
        bench.pick("scope.acquire.depth", 3);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::SetMemoryDepth(MemoryDepth::K100)]
        );

        // Without a waveform the cursor buttons do nothing.
        let mut empty = Bench::scope([1440.0, 900.0], &[DemoState::NoWaveform]);
        empty.click("scope.cursor.t1");
        empty.click("scope.cursor.reset");
        assert_eq!(empty.scope_inst().waveform_cursor_target, None);

        // In the smallest window the list of averages opens upwards and stays inside it.
        let mut small = Bench::scope([1200.0, 740.0], &[DemoState::Wide]);
        small.click("scope.acquire.averages");
        small.frames(2);
        let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 740.0));
        assert!(window.contains_rect(small.item("scope.acquire.averages", 0)));
        small.click_item("scope.acquire.averages", 0);
        assert_eq!(small.sent(), vec![RigolCommand::SetAverages(2)]);
    }

    #[test]
    fn the_device_tab_shows_identity_or_dashes() {
        let shown = device(demo(&[]).scope_inst());
        assert_eq!(
            (
                shown.model.as_str(),
                shown.serial.as_str(),
                shown.firmware.as_str()
            ),
            ("RIGOL TECHNOLOGIES DHO924S", "DHO9S254400123", "00.01.04")
        );
        let off = device(demo(&[DemoState::ScopeOff]).scope_inst());
        assert_eq!(
            (
                off.model.as_str(),
                off.serial.as_str(),
                off.firmware.as_str()
            ),
            ("--", "--", "--")
        );
        // A connection error keeps the last snapshot; the identity is not shown.
        let mut failed = demo(&[]);
        let inst = failed.scope_inst_mut();
        inst.connection = ConnectionState::Error("timeout".to_string());
        assert!(inst.snapshot.is_some());
        let failed = device(inst);
        assert_eq!(
            (
                failed.model.as_str(),
                failed.serial.as_str(),
                failed.firmware.as_str()
            ),
            ("--", "--", "--")
        );
    }

    #[test]
    fn tabs_switch_and_their_controls_do_their_job() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        // Screen is the first tab.
        assert!(bench.shown("scope.screen.capture") && !bench.shown("scope.export.csv"));
        bench.click("scope.screen.save"); // nothing captured yet: disabled
        bench.click("scope.screen.capture");
        assert_eq!(bench.sent(), vec![RigolCommand::FetchScreenshot]);
        assert_eq!(
            bench.scope_inst().screenshot_status,
            ScreenshotStatus::Fetching
        );
        bench.click("scope.screen.auto");
        assert!(bench.scope_inst().screenshot_auto_refresh);

        bench.click_item("scope.tabs", 1);
        bench.frame();
        assert_eq!(bench.scope_inst().ui.tab, InspectorTab::Export);
        assert!(bench.shown("scope.export.csv") && !bench.shown("scope.screen.capture"));
        // Demo mode: no file dialog, one log line per click.
        let logged = bench.app.logs.entries().len();
        bench.click("scope.export.screenshot");
        bench.click("scope.export.csv");
        assert_eq!(bench.app.logs.entries().len(), logged + 2);
        assert!(bench.sent().is_empty());

        bench.click_item("scope.tabs", 2);
        bench.frame();
        bench.click("scope.device.connect"); // connected: disabled
        bench.click("scope.device.refresh");
        bench.click("scope.device.disconnect");
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::RefreshStatus, RigolCommand::Disconnect]
        );

        // Not connected: of the three only Connect works, and nothing can be exported.
        let mut off = Bench::scope(
            [1440.0, 900.0],
            &[DemoState::ScopeOff, DemoState::TabDevice],
        );
        off.click("scope.device.refresh");
        off.click("scope.device.disconnect");
        off.click("scope.device.connect");
        assert!(matches!(off.sent().as_slice(), [RigolCommand::Connect(_)]));
        off.click_item("scope.tabs", 1);
        off.frame();
        let logged = off.app.logs.entries().len();
        off.click("scope.export.csv");
        off.click("scope.export.screenshot");
        assert_eq!(off.app.logs.entries().len(), logged);
    }

    #[test]
    fn the_tab_body_scrolls_instead_of_pushing_the_sections() {
        // The smallest window while averaging: about 100 px are left for the tab body.
        for scale in SCALES {
            let states = [DemoState::Wide, DemoState::TabDevice];
            let mut bench = Bench::scope_at([1200.0, 740.0], &states, scale);
            let region = bench.rect("scope.region.inspector");
            let tabs = bench.rect("scope.tabs");
            assert!(region.contains_rect(tabs));
            assert!(tabs.top() >= bench.rect("scope.acquire.averages").bottom());
            assert_eq!(bench.clipped(), Vec::<String>::new(), "{scale}");
        }

        // At the reference size the whole Device tab is visible.
        let bench = Bench::scope([1440.0, 900.0], &[DemoState::TabDevice]);
        let region = bench.rect("scope.region.inspector");
        for name in [
            "scope.device.host",
            "scope.device.connect",
            "scope.device.disconnect",
            "scope.device.refresh",
        ] {
            assert!(region.contains_rect(bench.rect(name)), "{name}");
        }
    }

    #[test]
    fn the_device_buttons_wrap_inside_the_padding() {
        for size in [[1200.0, 740.0], [1440.0, 900.0]] {
            let bench = Bench::scope(size, &[DemoState::TabDevice]);
            let inner = bench
                .rect("scope.region.inspector")
                .shrink2(Vec2::new(PADDING, 0.0));
            for name in [
                "scope.device.connect",
                "scope.device.disconnect",
                "scope.device.refresh",
            ] {
                let rect = bench.rect(name);
                assert!(
                    inner.left() <= rect.left() && rect.right() <= inner.right(),
                    "{size:?} {name} at {rect:?} leaves {inner:?}"
                );
            }
        }
    }
}
