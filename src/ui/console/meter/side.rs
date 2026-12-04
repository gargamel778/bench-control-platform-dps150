//! The right column of the meter page: Session totals with a two-click Reset, the recording and
//! the meter's details with Scan.

use eframe::egui::text::TextFormat;
use eframe::egui::{Color32, FontId, Rect, Sense, Ui, pos2, vec2};

use super::instrument::MeterInstrument;
use super::{reset_click, scan_click};
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::{FoundMeter, RecordingStatus, Totals, USB_PID, USB_VID};
use crate::ui::console::arming;
use crate::ui::console::controls::{self, Look, ascent, tip};
use crate::ui::console::format::{self, reading};
use crate::ui::console::theme::{self, MONO, MONO_SEMIBOLD, UI, palette};
use crate::ui::console::widgets::{
    self, Chip, ChipKind, NOT_CONNECTED, Rows, cut_row, kv_row, paint_from, section_header, slot,
};

/// Space left and right inside the column.
const PAD_X: f32 = 12.0;
/// The header row of a section: section label left, a small button or a chip right.
const HEADER_ROW: f32 = 32.0;
/// Below the last row of a section.
const SECTION_END: f32 = 8.0;
/// A big stat row (Energy, Capacity): the label in the top `STAT_LABEL`, `STAT_GAP`, then the
/// value row.
const STAT_ROW: f32 = 48.0;
const STAT_LABEL: f32 = 14.0;
const STAT_GAP: f32 = 4.0;
const STAT_VALUE: f32 = 30.0;
/// The value is right-aligned in a slot this wide from the left padding.
const STAT_SLOT: f32 = 144.0;
const STAT_SIZE: f32 = 22.0;
const STAT_SPACING: f32 = -0.44;
/// Between the value's slot and the unit, and the unit's slot.
const UNIT_GAP: f32 = 6.0;
const UNIT_SLOT: f32 = 26.0;
const UNIT_SIZE: f32 = 13.0;
/// A row of a label and a value.
const KV_ROW: f32 = 24.0;
const HINT_ROW: f32 = 18.0;
/// The height of `controls::small_button_look`.
const BUTTON_HEIGHT: f32 = 22.0;
const RESET_WIDTH: f32 = 76.0;
const SCAN_WIDTH: f32 = 56.0;

const NO_DATA: &str = "--";
const TOTALS_HINT: &str = "Integrated from every 10 ms sample; restarts on connect.";
const RECORDING_HINT: &str = "Every raw 10 ms sample to CSV; stops on disconnect.";
const NONE_FOUND: &str = "No FNB58 found. Plug it in, then Scan.";
const NEVER_SCANNED: &str = "Scan to read product and serial.";
/// The hint when the last scan found more than one meter.
const MORE_THAN_ONE: &str = "More than one FNB58 found; the first one is used.";

const RESET: &str = "meter.totals.reset";
const ENERGY: &str = "meter.totals.energy";
const CAPACITY: &str = "meter.totals.capacity";
const REC_CHIP: &str = "meter.recording.chip";
const FILE: &str = "meter.recording.file";
const SCAN: &str = "meter.scan";
const PRODUCT: &str = "meter.device.product";
const SERIAL: &str = "meter.device.serial";

#[derive(Debug, Clone, PartialEq)]
pub struct TotalsModel {
    /// mWh and mAh with three decimals ("128.412", "25.301"); "--" without a reading.
    pub energy: String,
    pub capacity: String,
    /// ("Duration", "00:03:36"), ("Peak current", "0.5127 A"), ("Peak power", "2.604 W").
    pub rows: [(&'static str, String); 3],
    pub dim: bool,
    /// "Reset", or "Click again" while armed.
    pub reset_label: &'static str,
    pub reset_look: Look,
    pub reset_enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecordingModel {
    /// "REC" (`Rec`) while the worker reports a recording; "Stopped" (`Neutral`) with only a last one; else none.
    pub chip: Option<Chip>,
    /// ("File", file name), ("Elapsed", "00:03:12"), ("Rows", "19200"); "--" without any recording.
    pub rows: [(&'static str, String); 3],
    /// The full path, the hover text of the file name.
    pub path: Option<String>,
    /// Only a last recording is shown.
    pub dim: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceModel {
    /// ("Product", ..), ("Serial", ..) of the first scanned meter or "--"; ("USB ID", "2E3C:5558 (HID)");
    /// ("Trend points", history length).
    pub rows: [(&'static str, String); 4],
    /// None found: "Scan to read product and serial." while connected (Connect without a scan),
    /// else "No FNB58 found. Plug it in, then Scan."; more than one: "More than one FNB58 found;
    /// the first one is used."
    pub hint: Option<&'static str>,
}

/// The totals of the last reading: mWh and mAh with three decimals, the duration as hh:mm:ss, the
/// peak current with four decimals and the peak power with three; dimmed while the meter is not
/// connected, as the readings are: they are the last session's. Reset is armed while `reset_armed`
/// is not over at `now` and the meter is connected; it is enabled while the meter is connected,
/// since the totals it zeroes live in the worker's session.
pub(crate) fn totals(inst: &MeterInstrument, now: f64) -> TotalsModel {
    let connected = inst.connection == ConnectionState::Connected;
    let totals = inst.reading.map(|shown| shown.totals);
    let text = |pick: fn(&Totals) -> String| totals.as_ref().map_or(NO_DATA.to_string(), pick);
    let armed = connected && arming::still_armed(inst.ui.reset_armed, now).is_some();
    TotalsModel {
        energy: text(|t| reading(t.energy_wh * 1_000.0, 3)),
        capacity: text(|t| reading(t.capacity_ah * 1_000.0, 3)),
        rows: [
            ("Duration", text(|t| format::hms(t.elapsed_s))),
            (
                "Peak current",
                text(|t| format!("{} A", reading(t.peak_current, 4))),
            ),
            (
                "Peak power",
                text(|t| format!("{} W", reading(t.peak_power, 3))),
            ),
        ],
        dim: totals.is_some() && !connected,
        reset_label: if armed { "Click again" } else { "Reset" },
        reset_look: if armed { Look::Armed } else { Look::Plain },
        reset_enabled: connected,
    }
}

/// The running recording; else the last one that ended, so that the page shows that it ended and
/// where its file is; else none.
pub(crate) fn recording(inst: &MeterInstrument) -> RecordingModel {
    let chip = |text: &str, kind| {
        Some(Chip {
            text: text.to_string(),
            kind,
        })
    };
    let (status, chip, dim) = match (&inst.recording, &inst.last_recording) {
        (Some(running), _) => (Some(running), chip("REC", ChipKind::Rec), false),
        (None, Some(last)) => (Some(last), chip("Stopped", ChipKind::Neutral), true),
        (None, None) => (None, None, false),
    };
    let text = |pick: fn(&RecordingStatus) -> String| status.map_or(NO_DATA.to_string(), pick);
    RecordingModel {
        chip,
        rows: [
            ("File", text(file_name)),
            ("Elapsed", text(|s| format::hms(s.elapsed_s()))),
            ("Rows", text(|s| s.rows.to_string())),
        ],
        path: status.map(|s| s.path.display().to_string()),
        dim,
    }
}

/// The file name of a recording's path; the whole path if it has none.
fn file_name(status: &RecordingStatus) -> String {
    let path = &status.path;
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The first meter of the last scan, the USB ID and the trend's length. A product or serial the
/// meter reports empty reads "--".
pub(crate) fn device(inst: &MeterInstrument) -> DeviceModel {
    let first = inst.found.first();
    let text = |pick: fn(&FoundMeter) -> &str| {
        let reported = first.map(pick).filter(|text| !text.is_empty());
        reported.unwrap_or(NO_DATA).to_string()
    };
    DeviceModel {
        rows: [
            ("Product", text(|d| &d.product)),
            ("Serial", text(|d| &d.serial)),
            ("USB ID", format!("{USB_VID:04X}:{USB_PID:04X} (HID)")),
            ("Trend points", inst.history.len().to_string()),
        ],
        hint: match inst.found.len() {
            0 if inst.connection == ConnectionState::Connected => Some(NEVER_SCANNED),
            0 => Some(NONE_FOUND),
            1 => None,
            _ => Some(MORE_THAN_ONE),
        },
    }
}

/// The column in `ui.max_rect()`: Session totals, Recording and Device, one below the other.
pub(crate) fn show(inst: &mut MeterInstrument, ui: &mut Ui) {
    let area = ui.max_rect();
    let mut rows = Rows {
        x: area.left() + PAD_X..=area.right() - PAD_X,
        y: area.top(),
    };
    session_totals(inst, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    recording_section(inst, ui, &mut rows);
    widgets::separator(ui, area.x_range(), rows.y);
    device_section(inst, ui, &mut rows);
}

/// The rect of a small button `width` wide at the right of the header row `header`.
fn header_button(header: Rect, width: f32) -> Rect {
    Rect::from_min_size(
        pos2(
            header.right() - width,
            header.center().y - BUTTON_HEIGHT / 2.0,
        ),
        vec2(width, BUTTON_HEIGHT),
    )
}

/// The hover text of Reset.
fn reset_tip(model: &TotalsModel) -> &'static str {
    if !model.reset_enabled {
        NOT_CONNECTED
    } else if model.reset_look == Look::Armed {
        "Click again within 3 s to reset the totals"
    } else {
        "Reset energy, capacity, duration and peaks (two clicks)"
    }
}

fn session_totals(inst: &mut MeterInstrument, ui: &mut Ui, rows: &mut Rows) {
    let now = ui.input(|input| input.time);
    let model = totals(inst, now);
    let p = palette();
    let header = rows.next(HEADER_ROW);
    section_header(ui, header, "Session totals", None);
    let enabled = model.reset_enabled;
    slot(
        ui,
        header_button(header, RESET_WIDTH),
        "meter.side.reset",
        enabled,
        |ui| {
            let (label, look) = (model.reset_label, model.reset_look);
            let clicked =
                controls::small_button_look(ui, RESET, label, RESET_WIDTH, look).clicked();
            if clicked && enabled {
                reset_click(inst, now);
                // The next frame shows the arming and asks for the repaint at its end.
                ui.ctx().request_repaint();
            }
        },
    );
    tip(ui, &[controls::id(RESET)], Some(reset_tip(&model)));

    let color = if model.dim { p.text3 } else { p.text };
    for (name, label, value, unit) in [
        (ENERGY, "Energy", &model.energy, "mWh"),
        (CAPACITY, "Capacity", &model.capacity, "mAh"),
    ] {
        stat_row(ui, rows.next(STAT_ROW), name, label, value, unit, color);
    }
    for (label, value) in &model.rows {
        kv_row(ui, rows.next(KV_ROW), label, value, mono(), color);
    }
    hint(ui, rows.next(HINT_ROW), TOTALS_HINT);
    rows.next(SECTION_END);
}

/// A big stat in `rect`: `label` as a section label at the top; under it `value` right-aligned
/// in its slot and `unit` after it on the value's baseline, registered together as `name`.
fn stat_row(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    label: &str,
    value: &str,
    unit: &str,
    color: Color32,
) {
    let label_row = Rect::from_min_size(rect.min, vec2(rect.width(), STAT_LABEL));
    slot(ui, label_row, (name, "label"), true, |ui| {
        controls::section_label(ui, label)
    });
    let value_row = Rect::from_min_size(
        pos2(rect.left(), label_row.bottom() + STAT_GAP),
        vec2(STAT_SLOT + UNIT_GAP + UNIT_SLOT, STAT_VALUE),
    );
    ui.interact(value_row, controls::id(name), Sense::hover());

    let p = palette();
    let mut format = TextFormat::simple(theme::font(MONO_SEMIBOLD, STAT_SIZE), color);
    format.extra_letter_spacing = STAT_SPACING;
    let digits = controls::fitted_format(ui, value, format, STAT_SLOT);
    // The value's line centred in the value row; the unit sits on its baseline.
    let top = value_row.center().y - digits.size().y / 2.0;
    let baseline = top + ascent(&digits);
    let x = value_row.left() + STAT_SLOT - digits.size().x;
    ui.painter().galley(pos2(x, top), digits, p.text);
    let unit = controls::fitted(ui, unit, theme::font(MONO, UNIT_SIZE), p.text3, UNIT_SLOT);
    let x = value_row.left() + STAT_SLOT + UNIT_GAP;
    ui.painter()
        .galley(pos2(x, baseline - ascent(&unit)), unit, p.text);
}

fn recording_section(inst: &MeterInstrument, ui: &mut Ui, rows: &mut Rows) {
    let model = recording(inst);
    let p = palette();
    let chip = model.chip.as_ref().map(|chip| (REC_CHIP, chip));
    section_header(ui, rows.next(HEADER_ROW), "Recording", chip);
    let color = if model.dim { p.text3 } else { p.text };
    let [(file_label, file), elapsed, count] = &model.rows;
    let hover = model.path.as_deref();
    cut_row(ui, rows.next(KV_ROW), FILE, file_label, file, hover, color);
    for (label, value) in [elapsed, count] {
        kv_row(ui, rows.next(KV_ROW), label, value, mono(), color);
    }
    hint(ui, rows.next(HINT_ROW), RECORDING_HINT);
    rows.next(SECTION_END);
}

fn device_section(inst: &mut MeterInstrument, ui: &mut Ui, rows: &mut Rows) {
    let model = device(inst);
    let p = palette();
    let header = rows.next(HEADER_ROW);
    section_header(ui, header, "Device", None);
    let button = header_button(header, SCAN_WIDTH);
    slot(ui, button, "meter.side.scan", true, |ui| {
        if controls::small_button(ui, SCAN, "Scan", SCAN_WIDTH).clicked() {
            scan_click(inst);
        }
    });
    tip(
        ui,
        &[controls::id(SCAN)],
        Some("Look for FNB58 meters on USB"),
    );

    let [
        (product_label, product),
        (serial_label, serial),
        usb_id,
        points,
    ] = &model.rows;
    // What the meter reports may be cut and shows in full on hover.
    cut_row(
        ui,
        rows.next(KV_ROW),
        PRODUCT,
        product_label,
        product,
        Some(product),
        p.text,
    );
    cut_row(
        ui,
        rows.next(KV_ROW),
        SERIAL,
        serial_label,
        serial,
        Some(serial),
        p.text,
    );
    for (label, value) in [usb_id, points] {
        kv_row(ui, rows.next(KV_ROW), label, value, mono(), p.text);
    }
    let rect = rows.next(HINT_ROW);
    if let Some(text) = model.hint {
        hint(ui, rect, text);
    }
    rows.next(SECTION_END);
}

/// A hint of the column in `rect`.
fn hint(ui: &Ui, rect: Rect, text: &str) {
    let galley = controls::fitted(
        ui,
        text,
        theme::font(UI, 11.0),
        palette().text3,
        rect.width(),
    );
    paint_from(ui, rect, galley);
}

/// Values of the column: `MONO` 12, the size of the same rows in the supply page's side column.
fn mono() -> FontId {
    theme::font(MONO, 12.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::devices::fnb58;
    use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event};
    use crate::ui::console::meter::{header, readouts};
    use crate::ui::console::testing::{Bench, Driver, SIZES, assert_region_fits, meter_benches};

    /// egui's time in the last frame of `bench`.
    fn now(bench: &Bench) -> f64 {
        bench.ctx().input(|i| i.time)
    }

    fn chip(text: &str, kind: ChipKind) -> Chip {
        Chip {
            text: text.into(),
            kind,
        }
    }

    fn labels<const N: usize>(rows: &[(&'static str, String); N]) -> [&'static str; N] {
        rows.each_ref().map(|(label, _)| *label)
    }

    fn values<'a, const N: usize>(rows: &'a [(&'static str, String); N]) -> [&'a str; N] {
        rows.each_ref().map(|(_, value)| value.as_str())
    }

    fn totals_of(bench: &Bench) -> TotalsModel {
        totals(bench.meter_inst(), now(bench))
    }

    #[test]
    fn the_totals_show_the_last_reading_in_their_formats() {
        let demo = totals_of(&Bench::meter([1440.0, 900.0], &[]));
        assert_eq!(
            (demo.energy.as_str(), demo.capacity.as_str()),
            ("128.412", "25.301")
        );
        assert_eq!(
            labels(&demo.rows),
            ["Duration", "Peak current", "Peak power"]
        );
        assert_eq!(values(&demo.rows), ["00:03:36", "0.5127 A", "2.604 W"]);
        assert!(!demo.dim);
        assert_eq!((demo.reset_label, demo.reset_look), ("Reset", Look::Plain));
        assert!(demo.reset_enabled);

        let wide = totals_of(&Bench::meter([1440.0, 900.0], &[DemoState::MeterWide]));
        assert_eq!(
            (wide.energy.as_str(), wide.capacity.as_str()),
            ("1234567.890", "123456.780")
        );
        assert_eq!(values(&wide.rows), ["123:45:59", "10.0000 A", "480.000 W"]);

        let mixed = totals_of(&Bench::meter_mixed([1440.0, 900.0]));
        assert_eq!(
            (mixed.energy.as_str(), mixed.capacity.as_str()),
            ("--", "--")
        );
        assert_eq!(values(&mixed.rows), ["--", "--", "--"]);
        assert!(!mixed.reset_enabled);

        let off = totals_of(&Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]));
        assert_eq!(
            (off.energy.as_str(), off.capacity.as_str()),
            ("128.412", "25.301")
        );
        assert_eq!(off.rows, demo.rows);
        assert!(off.dim);
        assert!(!off.reset_enabled);
    }

    #[test]
    fn reset_needs_two_separate_clicks() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.click("meter.totals.reset");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        let armed = totals(bench.meter_inst(), now(&bench));
        assert_eq!(
            (armed.reset_label, armed.reset_look),
            ("Click again", Look::Armed)
        );
        bench.wait(1.0);
        bench.click("meter.totals.reset");
        assert_eq!(bench.meter_sent(), [Fnb58Command::ResetTotals]);
        assert_eq!(totals(bench.meter_inst(), now(&bench)).reset_label, "Reset");
        // Armed and left for more than 3 s: the next click arms again.
        bench.click("meter.totals.reset");
        bench.wait(3.1);
        bench.click("meter.totals.reset");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(
            totals(bench.meter_inst(), now(&bench)).reset_label,
            "Click again"
        );
    }

    #[test]
    fn a_burst_of_clicks_on_reset_never_resets() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        for _ in 0..4 {
            bench.click("meter.totals.reset"); // 0.05 s apart
        }
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        bench.wait(0.5);
        bench.click("meter.totals.reset"); // 0.5 s after the last click of the burst
        assert_eq!(bench.meter_sent(), [Fnb58Command::ResetTotals]);
    }

    #[test]
    fn reset_is_off_and_disarmed_while_not_connected() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.click("meter.totals.reset");
        let off = ConnectionState::Disconnected;
        bench
            .meter_events
            .send(Fnb58Event::ConnectionStateChanged(off))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().ui.reset_armed, None);
        bench.wait(1.0);
        bench.click("meter.totals.reset");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        // Connected again: the first click only arms.
        bench
            .meter_events
            .send(Fnb58Event::ConnectionStateChanged(
                ConnectionState::Connected,
            ))
            .unwrap();
        bench.frame();
        bench.click("meter.totals.reset");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    /// Another page of the new interface for one frame, then the meter page again.
    fn leave_for_the_logs(bench: &mut Bench) {
        bench.app.selected = AppTab::Logs;
        bench.frame();
        bench.app.selected = AppTab::Device(fnb58::ENTRY.id);
        bench.frame();
    }

    #[test]
    fn leaving_the_page_disarms_reset() {
        type WayToLeave = (&'static str, fn(&mut Bench));
        let ways: [WayToLeave; 1] = [("Logs", leave_for_the_logs)];
        for (what, leave) in ways {
            let mut bench = Bench::meter([1440.0, 900.0], &[]);
            bench.click("meter.totals.reset");
            leave(&mut bench);
            bench.wait(1.0);
            bench.click("meter.totals.reset");
            assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new(), "{what}");
            let armed = totals(bench.meter_inst(), now(&bench));
            assert_eq!(
                (armed.reset_label, armed.reset_look),
                ("Click again", Look::Armed),
                "{what}"
            );
        }
    }

    #[test]
    fn the_recording_section_follows_the_worker() {
        let demo = recording(Bench::meter([1440.0, 900.0], &[]).meter_inst());
        assert_eq!(demo.chip, Some(chip("REC", ChipKind::Rec)));
        assert_eq!(labels(&demo.rows), ["File", "Elapsed", "Rows"]);
        assert_eq!(
            values(&demo.rows),
            ["fnb58-20261111-193855.csv", "00:03:12", "19200"]
        );
        assert_eq!(demo.path.as_deref(), Some("fnb58-20261111-193855.csv"));
        assert!(!demo.dim);

        let idle = recording(Bench::meter([1440.0, 900.0], &[DemoState::MeterIdle]).meter_inst());
        assert_eq!(idle.chip, None);
        assert_eq!(values(&idle.rows), ["--", "--", "--"]);
        assert_eq!(idle.path, None);

        let off = recording(Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]).meter_inst());
        assert_eq!(off.chip, Some(chip("Stopped", ChipKind::Neutral)));
        assert_eq!(off.rows, demo.rows);
        assert!(off.dim);

        let wide = recording(Bench::meter([1440.0, 900.0], &[DemoState::MeterWide]).meter_inst());
        assert_eq!(
            wide.rows[0].1,
            "fnb58-long-bench-run-with-a-long-name-0001.csv"
        );
        assert_eq!(
            wide.path.as_deref(),
            Some("/Users/bench/measurements/fnb58-long-bench-run-with-a-long-name-0001.csv")
        );
    }

    #[test]
    fn a_lost_connection_during_a_recording_shows_it_stopped() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]); // records
        let error = ConnectionState::Error(
            "no data from the FNB58 for 2s; replug it if this persists".into(),
        );
        bench
            .meter_events
            .send(Fnb58Event::ConnectionStateChanged(error))
            .unwrap();
        bench.frame();
        // The worker's end of the recording comes after the state change, here a frame later.
        assert_eq!(
            header::model(bench.meter_inst()).record_label,
            "Stop recording"
        );
        // Stop recording works in this frame too, as whenever the worker reports a recording:
        // stopping is the safe direction. The click changes nothing the assertions below read.
        assert!(header::model(bench.meter_inst()).record_enabled);
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), [Fnb58Command::StopRecording]);
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench
            .meter_events
            .send(Fnb58Event::Notice(
                "Recorded 19200 samples to fnb58-20261111-193855.csv".into(),
            ))
            .unwrap();
        bench.frame();
        let head = header::model(bench.meter_inst());
        assert_eq!(
            (head.rec, head.record_label, head.record_enabled),
            (None, "Record", false)
        );
        let rec = recording(bench.meter_inst());
        assert_eq!(
            rec.chip,
            Some(Chip {
                text: "Stopped".into(),
                kind: ChipKind::Neutral
            })
        );
        assert_eq!(rec.rows[0].1, "fnb58-20261111-193855.csv");
        assert_eq!(
            (rec.rows[1].1.as_str(), rec.rows[2].1.as_str(), rec.dim),
            ("00:03:12", "19200", true)
        );
        assert!(
            readouts::model(bench.meter_inst()).dim && totals(bench.meter_inst(), now(&bench)).dim
        );
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    #[test]
    fn the_device_section_lists_the_meter_and_scan_always_works() {
        let demo = Bench::meter([1440.0, 900.0], &[]);
        let model = device(demo.meter_inst());
        assert_eq!(
            labels(&model.rows),
            ["Product", "Serial", "USB ID", "Trend points"]
        );
        assert_eq!(
            values(&model.rows),
            ["FNB58", "FN58A2301147", "2E3C:5558 (HID)", "600"]
        );
        assert_eq!(model.hint, None);

        let wide = Bench::meter([1440.0, 900.0], &[DemoState::MeterWide]);
        assert_eq!(
            device(wide.meter_inst()).hint,
            Some("More than one FNB58 found; the first one is used.")
        );

        let mixed = Bench::meter_mixed([1440.0, 900.0]);
        let model = device(mixed.meter_inst());
        assert_eq!(values(&model.rows)[..2], ["--", "--"]);
        assert_eq!(model.hint, Some("No FNB58 found. Plug it in, then Scan."));

        let off = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        for (what, mut bench) in [
            ("demo", demo),
            ("MeterWide", wide),
            ("mixed", mixed),
            ("MeterOff", off),
        ] {
            bench.click("meter.scan");
            assert_eq!(bench.meter_sent(), [Fnb58Command::RefreshDevices], "{what}");
        }
    }

    #[test]
    fn the_device_hint_follows_the_connection() {
        // Connected without a scan (Connect in the header with an empty scan list).
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.meter_inst_mut().found.clear();
        bench.frame();
        assert_eq!(
            device(bench.meter_inst()).hint,
            Some("Scan to read product and serial.")
        );
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        for state in [
            ConnectionState::Disconnected,
            ConnectionState::Connecting,
            ConnectionState::Error("x".into()),
        ] {
            let what = format!("{state:?}");
            bench.meter_inst_mut().connection = state;
            bench.frame();
            assert_eq!(
                device(bench.meter_inst()).hint,
                Some("No FNB58 found. Plug it in, then Scan."),
                "{what}"
            );
            assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new(), "{what}");
        }

        let mut mixed = Bench::meter_mixed([1200.0, 740.0]);
        assert_eq!(
            device(mixed.meter_inst()).hint,
            Some("No FNB58 found. Plug it in, then Scan.")
        );
        assert_eq!(mixed.meter_sent(), Vec::<Fnb58Command>::new());

        let mut wide = Bench::meter([1440.0, 900.0], &[DemoState::MeterWide]);
        assert_eq!(wide.meter_inst().connection, ConnectionState::Connected);
        assert_eq!(
            device(wide.meter_inst()).hint,
            Some("More than one FNB58 found; the first one is used.")
        );
        assert_eq!(wide.meter_sent(), Vec::<Fnb58Command>::new());
    }

    #[test]
    fn the_scan_hint_fits_at_the_smallest_size() {
        let mut bench = Bench::meter_at([1200.0, 740.0], &[], 2.0);
        bench.meter_inst_mut().found.clear();
        bench.frame();
        assert_column_fits(&mut bench, "connected, never scanned, 1200x740 at scale 2");
        assert!(
            bench
                .painted_texts()
                .iter()
                .any(|text| text == "Scan to read product and serial."),
            "{:?}",
            bench.painted_texts()
        );
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    /// The fit check of the column: its controls, and the Recording chip where the model has one.
    fn assert_column_fits(bench: &mut Bench, what: &str) {
        let mut names = vec![
            "meter.totals.reset",
            "meter.totals.energy",
            "meter.totals.capacity",
            "meter.recording.file",
            "meter.scan",
            "meter.device.product",
            "meter.device.serial",
        ];
        if recording(bench.meter_inst()).chip.is_some() {
            names.push("meter.recording.chip");
        }
        assert_region_fits(bench, "meter.region.side", &names, what);
    }

    #[test]
    fn the_meter_column_fits_at_every_size_and_scale() {
        for states in [
            &[][..],
            &[DemoState::MeterWide][..],
            &[DemoState::MeterOff][..],
            &[DemoState::MeterIdle][..],
        ] {
            for (label, mut bench) in meter_benches(states) {
                assert_column_fits(&mut bench, &format!("{label} {states:?}"));
            }
        }
        for size in SIZES {
            let mut bench = Bench::meter_mixed(size);
            assert_column_fits(
                &mut bench,
                &format!("FNB58 mixed at {}x{}", size[0], size[1]),
            );
        }
        for (label, mut bench) in meter_benches(&[DemoState::MeterArmed]) {
            let what = format!("{label} [MeterArmed]");
            assert_column_fits(&mut bench, &what);
            // `assert_region_fits` found no cut text in a frame that drew the armed Reset.
            assert_eq!(totals_of(&bench).reset_label, "Click again", "{what}");
            assert!(
                bench
                    .painted_texts()
                    .iter()
                    .any(|text| text == "Click again"),
                "{what}"
            );
        }
    }

    #[test]
    fn the_armed_demo_state_arms_reset() {
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterArmed]);
        assert_eq!(bench.meter_inst().ui.reset_armed, Some(0.0));
        let armed = totals_of(&bench);
        assert_eq!(
            (armed.reset_label, armed.reset_look),
            ("Click again", Look::Armed)
        );
        bench.click("meter.totals.reset");
        assert!(
            now(&bench) < 0.5,
            "the click came {} s after the arming",
            now(&bench)
        );
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        let at = bench.meter_inst().ui.reset_armed;
        assert!(
            at.is_some_and(|at| at > 0.0),
            "armed anew at the click: {at:?}"
        );
    }
}
