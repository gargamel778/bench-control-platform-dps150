//! The inspector of the oscilloscope page: measurements, cursors and
//! acquisition at the top; the tab group below them.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::slot;
use crate::app::{HomeControlApp, WaveformCursorTarget};
use crate::devices::rigol::model::{
    AcquireType, Field, MeasurementKind, MeasurementSlotConfig, MemoryDepth, format_sample_rate,
};
use crate::ui::console::controls::{self, ChipLook, Seg, segment_ids, tip};
use crate::ui::console::format::{measurement, si};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, palette};
use crate::ui::theme::channel_color;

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
const VALUE_SLOT: f32 = 92.0;
const KIND_WIDTH: f32 = 112.0;
const CURSOR_ROW: f32 = 30.0;
const CELL_HEIGHT: f32 = 44.0;
/// Padding inside a cursor button and a result cell.
const CURSOR_INSET: f32 = 9.0;
const CELL_INSET: f32 = 8.0;
const FORM_ROW: f32 = 30.0;
const LABEL_COLUMN: f32 = 58.0;
/// Space between the label column and the control of a form row.
const LABEL_GAP: f32 = 8.0;
const FORM_DROPDOWN: f32 = 96.0;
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
pub fn measurement_rows(app: &HomeControlApp) -> Vec<MeasurementRow> {
    let results = app
        .rigol_snapshot
        .as_ref()
        .filter(|_| app.rigol_connection.is_connected())
        .map_or(&[][..], |snapshot| snapshot.measurements.as_slice());
    app.settings
        .rigol_measurement_slots
        .iter()
        .enumerate()
        .map(|(index, slot)| {
            let reported = results.get(index);
            let value = reported
                .and_then(|reported| reported.result.value.as_ref())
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

pub fn cursors(app: &HomeControlApp) -> CursorModel {
    let [t1, t2] = app.rigol_waveform_time_cursors;
    let [v1, v2] = app.rigol_waveform_voltage_cursors;
    let dt = t1.zip(t2).map(|(a, b)| (b - a).abs());
    let dv = v1.zip(v2).map(|(a, b)| (b - a).abs());
    let text = |value: Option<f64>, unit: &str| value.map_or("--".to_string(), |v| si(v, unit));
    CursorModel {
        enabled: app.primary_rigol_waveform().is_some(),
        values: [
            t1.map(|t| si(t, "s")),
            t2.map(|t| si(t, "s")),
            v1.map(|v| si(v, "V")),
            v2.map(|v| si(v, "V")),
        ],
        armed: app
            .rigol_waveform_cursor_target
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

pub fn acquire(app: &HomeControlApp) -> AcquireModel {
    let snapshot = app
        .rigol_snapshot
        .as_ref()
        .filter(|_| app.rigol_connection.is_connected());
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

/// The read error of `field` if it has no value.
fn read_error<T>(field: &Field<T>) -> Option<String> {
    field.value.is_none().then(|| field.error.clone()).flatten()
}

/// The sections from the top, each with a 1 px line under it. The region
/// below them stays for the tab group.
pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    let area = ui.max_rect();
    let acquire = acquire(app);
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
    measurements(app, ui, inner);
    let inner = section(ui, CURSORS_HEIGHT);
    cursor_section(app, ui, inner);
    let inner = section(ui, acquire_height);
    acquire_section(app, ui, inner, &acquire);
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

fn measurements(app: &mut HomeControlApp, ui: &mut Ui, inner: Rect) {
    let p = palette();
    header(ui, inner, "measurements", "Measurements");
    let kinds: Vec<String> = MeasurementKind::ALL
        .iter()
        .map(|kind| kind.label().to_string())
        .collect();
    let channels: Vec<String> = (1..=4).map(|channel| format!("CH{channel}")).collect();
    for (index, row) in measurement_rows(app).into_iter().enumerate() {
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
                app.update_rigol_measurement_slot(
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
                app.update_rigol_measurement_slot(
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

fn cursor_section(app: &mut HomeControlApp, ui: &mut Ui, inner: Rect) {
    let p = palette();
    let model = cursors(app);
    let off = (!model.enabled).then_some("No waveform to place cursors on");
    let head = header(ui, inner, "cursors", "Cursors");
    let reset = centred(head, head.right() - 48.0, 48.0, 22.0);
    slot(ui, reset, "reset", model.enabled, |ui| {
        if controls::small_button(ui, "scope.cursor.reset", "Reset", 48.0).clicked() {
            app.reset_rigol_waveform_cursors();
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
                app.set_rigol_waveform_cursor_target(Some(target));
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
        .interact(rect, controls::id(name), Sense::click())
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

fn acquire_section(app: &mut HomeControlApp, ui: &mut Ui, inner: Rect, model: &AcquireModel) {
    let p = palette();
    let connected = app.rigol_connection.is_connected();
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
            app.set_rigol_acquire_type(ACQUIRE_TYPES[index].clone());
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
            app.set_rigol_memory_depth(DEPTHS[index]);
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
                app.set_rigol_averages(2 << index);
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
    use crate::app::{HomeControlApp, WaveformCursorTarget};
    use crate::core::types::ConnectionState;
    use crate::devices::rigol::model::{
        AcquireType, Field, MeasurementKind, MeasurementResult, MemoryDepth,
    };
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::ui::console::testing::{Bench, Driver, assert_laid_out};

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

    fn demo(states: &[DemoState]) -> HomeControlApp {
        Bench::scope([1440.0, 900.0], states).app
    }

    #[test]
    fn measurements_show_four_slots_with_four_digits() {
        let mut app = demo(&[]);
        let rows = measurement_rows(&app);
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
        let snapshot = app.rigol_snapshot.as_mut().unwrap();
        snapshot.measurements[1].result = Field::err("timeout");
        snapshot.measurements[0].result = Field::ok(MeasurementResult {
            kind: MeasurementKind::Frequency,
            channel: 1,
            value: 9.9e37,
        });
        let rows = measurement_rows(&app);
        assert_eq!(
            (rows[1].value.as_str(), rows[1].hover.as_deref()),
            ("--", Some("timeout"))
        );
        assert_eq!(rows[0].value, "--");
        // Without a snapshot the four slots are still there.
        app.rigol_snapshot = None;
        let rows = measurement_rows(&app);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.value == "--"));
    }

    #[test]
    fn cursor_values_and_differences() {
        let model = cursors(&demo(&[])); // T1 at -500 us, T2 at 500 us, no voltage cursors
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

        let armed = cursors(&demo(&[DemoState::Armed]));
        assert_eq!(armed.armed, Some(1));
        assert!(armed.values.iter().all(Option::is_some));
        assert_eq!(armed.dv, "1.017 V"); // 30 % of CH1's 3.39 V span
        assert!(!cursors(&demo(&[DemoState::NoWaveform])).enabled);
    }

    #[test]
    fn acquire_shows_rate_type_depth_and_averages() {
        let model = acquire(&demo(&[]));
        assert_eq!(
            (
                model.rate.as_str(),
                model.kind,
                model.depth,
                model.averages.as_deref()
            ),
            ("5 MSa/s", Some(0), Some(2), None)
        );
        let wide = acquire(&demo(&[DemoState::Wide]));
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
        let mut app = demo(&[]);
        app.rigol_snapshot.as_mut().unwrap().acquire_type = Field::ok(AcquireType::HighResolution);
        let model = acquire(&app);
        assert_eq!(
            (model.kind, model.kind_hover.as_deref()),
            (None, Some("The scope reports: High Resolution"))
        );
        assert_eq!(acquire(&demo(&[DemoState::ScopeOff])).rate, "--");
    }

    #[test]
    fn inspector_sections_fit_at_every_size_with_short_and_long_values() {
        for size in SIZES {
            for states in [&[][..], &[DemoState::Wide, DemoState::Armed][..]] {
                let averaging = !states.is_empty();
                let mut bench = Bench::scope(size, states);
                let region = bench.rect("scope.region.inspector");
                let mut names = CONTROLS.to_vec();
                if averaging {
                    names.push("scope.acquire.averages");
                }
                assert_laid_out(&bench, region, &names);
                assert_eq!(bench.shown("scope.acquire.averages"), averaging);
                assert_eq!(bench.clipped(), Vec::<String>::new(), "{size:?} {states:?}");
            }
        }
    }

    #[test]
    fn failed_reads_of_the_acquire_settings_show_on_hover() {
        let mut app = demo(&[DemoState::Wide]); // averaging
        let snapshot = app.rigol_snapshot.as_mut().unwrap();
        snapshot.memory_depth = Field::err("depth timeout");
        snapshot.averages = Field::err("averages timeout");
        let model = acquire(&app);
        assert_eq!(
            (model.depth, model.depth_hover.as_deref()),
            (None, Some("depth timeout"))
        );
        assert_eq!(
            (model.averages.as_deref(), model.averages_hover.as_deref()),
            (Some("--"), Some("averages timeout"))
        );
        // A value that was read has no hover text.
        let model = acquire(&demo(&[DemoState::Wide]));
        assert_eq!((model.depth_hover, model.averages_hover), (None, None));
    }

    #[test]
    fn a_disconnected_scope_shows_no_measurement_and_takes_no_acquire_setting() {
        let mut bench = Bench::scope([1440.0, 900.0], &[DemoState::Wide]);
        // The last snapshot is still there.
        bench.app.rigol_connection = ConnectionState::Disconnected;
        bench.frame();
        assert!(bench.app.rigol_snapshot.is_some());
        let rows = measurement_rows(&bench.app);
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
        let slots = bench.app.settings.rigol_measurement_slots.clone();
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
            bench.app.rigol_waveform_cursor_target,
            Some(WaveformCursorTarget::TimeA)
        );
        bench.click("scope.cursor.v2");
        assert_eq!(
            bench.app.rigol_waveform_cursor_target,
            Some(WaveformCursorTarget::VoltageB)
        );
        bench.click("scope.cursor.v2");
        assert_eq!(bench.app.rigol_waveform_cursor_target, None);
        bench.click("scope.cursor.reset");
        assert!(
            bench
                .app
                .rigol_waveform_voltage_cursors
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
        assert_eq!(empty.app.rigol_waveform_cursor_target, None);

        // In the smallest window the list of averages opens upwards and stays inside it.
        let mut small = Bench::scope([1200.0, 740.0], &[DemoState::Wide]);
        small.click("scope.acquire.averages");
        small.frames(2);
        let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 740.0));
        assert!(window.contains_rect(small.item("scope.acquire.averages", 0)));
        small.click_item("scope.acquire.averages", 0);
        assert_eq!(small.sent(), vec![RigolCommand::SetAverages(2)]);
    }
}
