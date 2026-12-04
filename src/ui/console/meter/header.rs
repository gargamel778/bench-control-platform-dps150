//! The header of the meter page: name, maker, connection, the note on the sample rate, the REC
//! chip, Record / Stop recording and Connect / Disconnect.

use eframe::egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::instrument::MeterInstrument;
use super::{connect_click, record_click};
use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::fnb58::model::{USB_PID, USB_VID};
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::format;
use crate::ui::console::theme::{self, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{
    self, Chip, ChipKind, Dot, NOT_CONNECTED, error_cause, paint_from, slot,
};

/// Space at both ends of the header.
const PADDING: f32 = 16.0;
/// Space between neighbours on the left.
const GAP: f32 = 10.0;
const NAME_SLOT: f32 = 52.0;
const SUB_SLOT: f32 = 148.0;
const BOX_WIDTH: f32 = 270.0;
const BOX_HEIGHT: f32 = 26.0;
const NOTE_SLOT: f32 = 252.0;
const CONNECT_WIDTH: f32 = 92.0;
const RECORD_WIDTH: f32 = 112.0;
/// Space between the buttons and the REC chip's slot on the right.
const BUTTON_GAP: f32 = 8.0;
/// The REC chip sits right-aligned in this slot.
const REC_SLOT: f32 = 96.0;

const NAME: &str = "FNB58";
const SUB: &str = "FNIRSI USB power meter";
const NOTE: &str = "100 samples/s, shown as 100 ms averages";

const BOX: &str = "meter.header.box";
const REC: &str = "meter.header.rec";
const CONNECT: &str = "meter.connect";
const RECORD: &str = "meter.record";

/// Everything the header shows.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderModel {
    pub dot: Dot,
    /// "Connected", "Connecting...", "Not connected", "Error".
    pub state: &'static str,
    /// Connected: "2E3C:5558, FN58A2301147" (the first scanned meter's serial; "2E3C:5558" without one);
    /// failed: the cause of the error (`error_cause`); else empty.
    pub detail: String,
    /// The connection box's hover text: the detail, or the whole error text after a failure.
    pub hover: String,
    /// "REC 00:03:12" (`ChipKind::Rec`, hours from `format::hms`) while the worker reports a recording.
    pub rec: Option<Chip>,
    /// "Stop recording" with `Look::Danger` while the worker reports a recording, else "Record" with `Look::Plain`.
    pub record_label: &'static str,
    pub record_look: Look,
    /// Stop recording: always. Record: connected.
    pub record_enabled: bool,
    /// "Disconnect" while connected, else "Connect".
    pub connect_label: &'static str,
    /// Off while connecting.
    pub connect_enabled: bool,
}

pub(crate) fn model(inst: &MeterInstrument) -> HeaderModel {
    let connection = &inst.connection;
    let connected = *connection == ConnectionState::Connected;
    let (dot, state, detail) = match connection {
        ConnectionState::Connected => (Dot::Ok, "Connected", usb_id_and_serial(inst)),
        ConnectionState::Connecting => (Dot::Busy, "Connecting...", String::new()),
        ConnectionState::Disconnected => (Dot::Off, "Not connected", String::new()),
        ConnectionState::Error(error) => (Dot::Error, "Error", error_cause(error).to_string()),
    };
    let hover = match connection {
        ConnectionState::Error(error) => error.clone(),
        _ => detail.clone(),
    };
    let recording = inst.recording.as_ref();
    let rec = recording.map(|status| Chip {
        text: format!("REC {}", format::hms(status.elapsed_s())),
        kind: ChipKind::Rec,
    });
    let (record_label, record_look, record_enabled) = if recording.is_some() {
        ("Stop recording", Look::Danger, true)
    } else {
        ("Record", Look::Plain, connected)
    };
    HeaderModel {
        dot,
        state,
        detail,
        hover,
        rec,
        record_label,
        record_look,
        record_enabled,
        connect_label: if connected { "Disconnect" } else { "Connect" },
        connect_enabled: *connection != ConnectionState::Connecting,
    }
}

/// "2E3C:5558, <serial>" with the serial of the first meter the last scan found, the one the
/// Device section says is used (with two meters the worker may have opened the other one); the
/// USB ID alone if the scan found none or the meter reports no serial (the scan gives "").
fn usb_id_and_serial(inst: &MeterInstrument) -> String {
    let usb_id = format!("{USB_VID:04X}:{USB_PID:04X}");
    match inst.found.first() {
        Some(device) if !device.serial.is_empty() => format!("{usb_id}, {}", device.serial),
        _ => usb_id,
    }
}

/// The hover text of Record / Stop recording.
fn record_tip(model: &HeaderModel) -> &'static str {
    if model.rec.is_some() {
        "Stop the recording and close the file"
    } else if model.record_enabled {
        "Record every 10 ms sample to a CSV file"
    } else {
        NOT_CONNECTED
    }
}

/// The header in `ui.max_rect()`: from the left name, maker, the connection box and the note; at
/// the right the REC chip, Record / Stop recording and Connect / Disconnect.
pub(crate) fn show(inst: &mut MeterInstrument, shell: &mut Shell<'_>, ui: &mut Ui) {
    let model = model(inst);
    let p = palette();
    let area = ui.max_rect();
    let column =
        |x: f32, width: f32| Rect::from_min_size(pos2(x, area.top()), vec2(width, area.height()));

    let name = column(area.left() + PADDING, NAME_SLOT);
    let font = theme::font(UI_SEMIBOLD, 15.0);
    paint_from(
        ui,
        name,
        controls::fitted(ui, NAME, font, p.text, NAME_SLOT),
    );
    let sub = column(name.right() + GAP, SUB_SLOT);
    let font = theme::font(UI, 12.0);
    paint_from(ui, sub, controls::fitted(ui, SUB, font, p.text3, SUB_SLOT));
    let boxed = Rect::from_min_size(
        pos2(sub.right() + GAP, area.center().y - BOX_HEIGHT / 2.0),
        vec2(BOX_WIDTH, BOX_HEIGHT),
    );
    let (dot, state, detail) = (model.dot, model.state, &model.detail);
    widgets::connection_box(ui, boxed, BOX, dot, state, detail, &model.hover);
    let note = column(boxed.right() + GAP, NOTE_SLOT);
    let font = theme::font(UI, 12.0);
    paint_from(
        ui,
        note,
        controls::fitted(ui, NOTE, font, p.text3, NOTE_SLOT),
    );

    let connect = column(area.right() - PADDING - CONNECT_WIDTH, CONNECT_WIDTH);
    let record = column(connect.left() - BUTTON_GAP - RECORD_WIDTH, RECORD_WIDTH);
    let rec = column(record.left() - BUTTON_GAP - REC_SLOT, REC_SLOT);

    if let Some(chip) = &model.rec {
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(REC)
                .max_rect(rec)
                .layout(Layout::right_to_left(Align::Center)),
        );
        widgets::chip(&mut child, chip);
        ui.interact(child.min_rect(), controls::id(REC), Sense::hover());
    }

    let now = ui.input(|input| input.time);
    slot(
        ui,
        record,
        "meter.header.record",
        model.record_enabled,
        |ui| {
            let (label, look) = (model.record_label, model.record_look);
            let clicked = controls::button(ui, RECORD, label, RECORD_WIDTH, look).clicked();
            if clicked && model.record_enabled {
                record_click(inst, shell, now);
            }
        },
    );
    tip(ui, &[controls::id(RECORD)], Some(record_tip(&model)));

    slot(
        ui,
        connect,
        "meter.header.connect",
        model.connect_enabled,
        |ui| {
            let label = model.connect_label;
            let clicked =
                controls::button(ui, CONNECT, label, CONNECT_WIDTH, Look::Plain).clicked();
            if clicked && model.connect_enabled {
                connect_click(inst, shell, now);
            }
        },
    );
    let connecting = (!model.connect_enabled).then_some("Connecting...");
    tip(ui, &[controls::id(CONNECT)], connecting);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event};
    use crate::ui::console::testing::{Bench, Driver, TempDir, assert_region_fits, meter_benches};

    /// What the worker reports when it cannot open the meter.
    const OPEN_FAILED: &str =
        "cannot open USB HID device 2E3C:5558: hidapi error: failed to open device";

    fn model_of(states: &[DemoState]) -> HeaderModel {
        model(Bench::meter([1440.0, 900.0], states).meter_inst())
    }

    fn chip(text: &str, kind: ChipKind) -> Chip {
        Chip {
            text: text.into(),
            kind,
        }
    }

    #[test]
    fn the_meter_header_says_how_it_is_connected() {
        let demo = model_of(&[]);
        assert_eq!(demo.dot, Dot::Ok);
        assert_eq!(demo.state, "Connected");
        assert_eq!(demo.detail, "2E3C:5558, FN58A2301147");
        assert_eq!(demo.rec, Some(chip("REC 00:03:12", ChipKind::Rec)));
        assert_eq!(demo.record_label, "Stop recording");
        assert_eq!(demo.record_look, Look::Danger);
        assert!(demo.record_enabled);
        assert_eq!(demo.connect_label, "Disconnect");
        assert!(demo.connect_enabled);

        let idle = model_of(&[DemoState::MeterIdle]);
        assert_eq!(idle.rec, None);
        assert_eq!(idle.record_label, "Record");
        assert_eq!(idle.record_look, Look::Plain);
        assert!(idle.record_enabled);

        let off = model_of(&[DemoState::MeterOff]);
        let mixed = model(Bench::meter_mixed([1440.0, 900.0]).meter_inst());
        for (what, head) in [("MeterOff", off), ("mixed", mixed)] {
            assert_eq!(head.state, "Not connected", "{what}");
            assert_eq!(head.dot, Dot::Off, "{what}");
            assert_eq!(head.detail, "", "{what}");
            assert_eq!(head.rec, None, "{what}");
            assert!(!head.record_enabled, "{what}");
            assert_eq!(head.connect_label, "Connect", "{what}");
            assert!(head.connect_enabled, "{what}");
        }

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.meter_inst_mut().connection = ConnectionState::Error(OPEN_FAILED.into());
        let failed = model(bench.meter_inst());
        assert_eq!(failed.state, "Error");
        assert_eq!(failed.dot, Dot::Error);
        // The cause first, the whole text on hover.
        assert_eq!(failed.detail, "failed to open device");
        assert_eq!(failed.hover, OPEN_FAILED);
        assert_eq!(failed.connect_label, "Connect");

        bench.meter_inst_mut().connection = ConnectionState::Connecting;
        let connecting = model(bench.meter_inst());
        assert_eq!(connecting.state, "Connecting...");
        assert!(!connecting.connect_enabled);

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.meter_inst_mut().found[0].serial = String::new(); // the meter reports no serial
        assert_eq!(model(bench.meter_inst()).detail, "2E3C:5558");
        bench.meter_inst_mut().found.clear();
        assert_eq!(model(bench.meter_inst()).detail, "2E3C:5558");

        let wide = model_of(&[DemoState::MeterWide]);
        assert_eq!(
            wide.rec.map(|chip| chip.text).as_deref(),
            Some("REC 123:45:59")
        );
    }

    #[test]
    fn connect_and_record_send_what_the_table_says() {
        let none = Vec::<Fnb58Command>::new();

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), [Fnb58Command::Disconnect]);

        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect]);

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.meter_inst_mut().connection = ConnectionState::Connecting;
        bench.frame();
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), none);

        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), [Fnb58Command::StopRecording]);

        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        let logged = bench.app.logs.entries().len();
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), none);
        assert_eq!(bench.app.logs.entries().len(), logged, "no new log line");

        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterIdle]);
        bench.app.save_file_answer = Some(None);
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), none);
        assert_eq!(bench.app.save_file_answer, None, "the answer was taken");
    }

    #[test]
    fn a_double_click_on_disconnect_does_not_connect_again() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        bench.click("meter.connect"); // reads "Disconnect"
        assert_eq!(bench.meter_sent(), [Fnb58Command::Disconnect]);
        // The worker answers within one batch, before the second click of a double click.
        let off = ConnectionState::Disconnected;
        bench
            .meter_events
            .send(Fnb58Event::ConnectionStateChanged(off))
            .unwrap();
        bench.frame();
        assert_eq!(model(bench.meter_inst()).connect_label, "Connect");
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        // That click counts as the previous one; a click 0.5 s after it connects.
        bench.wait(0.5);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect]);
    }

    #[test]
    fn a_double_click_on_connect_sends_one_connect() {
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        bench.click("meter.connect");
        bench.click("meter.connect"); // no answer from the worker yet
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect]);
        // The worker reports Connecting: the button is off, a click does nothing however late.
        bench
            .meter_events
            .send(Fnb58Event::ConnectionStateChanged(
                ConnectionState::Connecting,
            ))
            .unwrap();
        bench.wait(1.0);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    #[test]
    fn a_double_click_on_stop_recording_opens_no_dialog() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]); // the demo records
        let logged = bench.app.logs.entries().len();
        bench.click("meter.record"); // reads "Stop recording"
        assert_eq!(bench.meter_sent(), [Fnb58Command::StopRecording]);
        bench
            .meter_events
            .send(Fnb58Event::Recording(None))
            .unwrap();
        bench.frame();
        assert_eq!(model(bench.meter_inst()).record_label, "Record");
        bench.app.save_file_answer = Some(None); // a dialog would be answered with Cancel
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(
            bench.app.save_file_answer,
            Some(None),
            "no dialog was asked for"
        );
        assert_eq!(
            bench.app.logs.entries().len(),
            logged,
            "not even the demo line"
        );
    }

    #[test]
    fn record_sends_the_chosen_path_once_and_cancel_sends_nothing() {
        let dir = TempDir::new("m4-record");
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterIdle]);
        bench.app.save_file_answer = Some(None); // Cancel
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        assert_eq!(
            bench.app.save_file_answer, None,
            "the dialog was asked once"
        );
        bench.wait(0.5);
        let path = dir.path().join("bench.csv");
        bench.app.save_file_answer = Some(Some(path.clone()));
        bench.click("meter.record");
        assert_eq!(bench.meter_sent(), [Fnb58Command::StartRecording { path }]);
        let logged = bench.app.logs.entries().len();
        bench.click("meter.record"); // a second click before the worker reports: too soon
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        // Demo mode would answer a dialog with nothing, but log that it saves nothing.
        assert_eq!(
            bench.app.logs.entries().len(),
            logged,
            "no dialog was asked for"
        );
        assert!(
            dir.is_empty(),
            "nothing wrote a file: the probe has no worker"
        );
    }

    #[test]
    fn a_failed_start_leaves_record_offered() {
        // The worker could not create the file: a notice, and no `Recording(Some(..))`.
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterIdle]);
        let notice = "Recording to /read-only/bench.csv failed: Permission denied (os error 13)";
        bench
            .meter_events
            .send(Fnb58Event::Notice(notice.into()))
            .unwrap();
        bench.frame();
        let head = model(bench.meter_inst());
        assert_eq!(
            (head.rec, head.record_label, head.record_enabled),
            (None, "Record", true)
        );
        assert_eq!(bench.app.logs.entries().back().unwrap().message, notice);
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
    }

    /// The fit check of the header region. With `chip` the REC chip is drawn too and ends left of
    /// Record; without, it is not drawn.
    fn assert_header_fits(bench: &mut Bench, chip: bool, what: &str) {
        let mut names = vec!["meter.header.box", "meter.connect", "meter.record"];
        if chip {
            names.push("meter.header.rec");
        }
        assert_region_fits(bench, "meter.region.header", &names, what);
        if chip {
            let right = bench.rect("meter.header.rec").right();
            let record = bench.rect("meter.record").left();
            assert!(
                right < record,
                "{what}: the chip reaches {right}, Record starts at {record}"
            );
        } else {
            assert!(!bench.shown("meter.header.rec"), "{what}: a REC chip");
        }
    }

    #[test]
    fn the_meter_header_fits_at_every_size_and_scale() {
        for (states, chip) in [
            (&[][..], true),
            (&[DemoState::MeterWide][..], true),
            (&[DemoState::MeterOff][..], false),
            (&[DemoState::MeterIdle][..], false),
        ] {
            for (label, mut bench) in meter_benches(states) {
                assert_header_fits(&mut bench, chip, &format!("{label} {states:?}"));
            }
        }
        let mut bench = Bench::meter_mixed([1200.0, 740.0]);
        assert_header_fits(&mut bench, false, "FNB58 mixed at 1200x740");

        // The demo still records: the chip and "Stop recording" next to an error.
        let mut bench = Bench::meter([1200.0, 740.0], &[]);
        bench.meter_inst_mut().connection = ConnectionState::Error(OPEN_FAILED.into());
        bench.frame();
        assert_eq!(
            model(bench.meter_inst()).hover,
            OPEN_FAILED,
            "the box has a hover text"
        );
        assert_header_fits(&mut bench, true, "FNB58 failed at 1200x740");
    }
}
