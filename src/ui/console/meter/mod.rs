//! The FNB58 page of the new interface: the USB meter's console, drawn from its instrument
//! (`instrument.rs`).

pub mod header;
pub mod instrument;
pub mod layout;
pub mod readouts;
pub mod side;
pub mod trend;

use eframe::egui::{self, Context, Frame};

use crate::app::instrument::{Instrument, Shell};
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::devices::fnb58::model::{Fnb58Reading, RecordingStatus};
use crate::ui::console::tab_bar::{self, NOT_CONNECTED, TabAction, TabSummary, chip};
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{self, ChipKind, Edges, region};
use crate::ui::console::{arming, format};
use instrument::MeterInstrument;

/// Session state of the meter page. Not saved.
#[derive(Debug, Default)]
pub struct MeterUi {
    /// The pass in which the page was drawn last (`Context::cumulative_pass_nr`).
    pub shown_in: Option<u64>,
    /// egui time of the last click on Connect / Disconnect, also of one that did nothing.
    pub connect_clicked: Option<f64>,
    /// egui time of the last click on Record / Stop recording, also of one that did nothing.
    pub record_clicked: Option<f64>,
    /// egui time of the click that armed Reset.
    pub reset_armed: Option<f64>,
}

impl MeterUi {
    /// The page was not shown: disarm Reset. The click times stay: they are no pending input.
    pub fn leave(&mut self) {
        self.reset_armed = None;
    }

    /// The page is drawn in the pass `pass`. If it was not drawn in the pass before, it was left:
    /// `leave`. The first show drops nothing: a demo state can arm Reset before any frame runs.
    pub fn begin_show(&mut self, pass: u64) {
        if !widgets::shown_before(self.shown_in, pass) {
            self.leave();
        }
        self.shown_in = Some(pass);
    }
}

/// The FNB58 page: fixed regions, each in its own child `Ui`.
pub(crate) fn show(inst: &mut MeterInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    inst.ui.begin_show(ctx.cumulative_pass_nr());
    let now = ctx.input(|input| input.time);
    let connected = inst.connection == ConnectionState::Connected;
    let meter = &mut inst.ui;
    // Reset stays armed only while the meter is connected, for at most `ARM_SECS`: an arming from
    // earlier must not turn a later single click into a reset.
    if !connected {
        meter.reset_armed = None;
    }
    meter.reset_armed = arming::still_armed(meter.reset_armed, now);
    if let Some(at) = meter.reset_armed {
        ctx.request_repaint_after(arming::repaint_after_end(at, now));
    }
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect());
            // The size step `regions` used for the readouts' height, for their digits too.
            let size = layout::size(ui.max_rect().width());
            let bottom = Edges {
                bottom: true,
                ..Edges::default()
            };
            let left = Edges {
                left: true,
                ..Edges::default()
            };
            let none = Edges::default();
            region(ui, r.header, "meter.region.header", p.bg1, bottom, |ui| {
                header::show(inst, shell, ui)
            });
            region(
                ui,
                r.readouts,
                "meter.region.readouts",
                p.bg1,
                bottom,
                |ui| readouts::show(inst, ui, size),
            );
            region(ui, r.trend, "meter.region.trend", p.bg1, none, |ui| {
                trend::show(inst, ui)
            });
            region(ui, r.side, "meter.region.side", p.bg1, left, |ui| {
                side::show(inst, ui)
            });
        });
}

/// The tab of the meter `entry`: REC with the recording's time while one runs, and the reading's
/// voltage, current and power; without a connection Connect, with "No meter found" while the last
/// scan found none.
pub fn summary(
    entry: &'static DeviceEntry,
    connection: &ConnectionState,
    meter_found: bool,
    reading: Option<&Fnb58Reading>,
    recording: Option<&RecordingStatus>,
) -> TabSummary {
    let data = reading.map(|reading| {
        let chips = recording
            .map(|status| {
                chip(
                    &format!("REC {}", format::hms(status.elapsed_s())),
                    ChipKind::Rec,
                )
            })
            .into_iter()
            .collect();
        (
            chips,
            vec![
                format!("{:.4} V", reading.voltage),
                format!("{:.4} A", reading.current),
                format!("{:.3} W", reading.power),
            ],
        )
    });
    let idle = if meter_found {
        NOT_CONNECTED
    } else {
        ("No meter found", TabAction::Connect)
    };
    tab_bar::summary(entry, connection, idle, data)
}

/// A click on Connect / Disconnect at `now`: nothing if `arming::too_soon(connect_clicked, now)`;
/// else `disconnect()` while connected, nothing while connecting, else `connect(shell)`.
/// `connect_clicked = Some(now)` in every case.
pub(crate) fn connect_click(inst: &mut MeterInstrument, shell: &mut Shell<'_>, now: f64) {
    let last = inst.ui.connect_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    match inst.connection {
        ConnectionState::Connected => inst.disconnect(),
        ConnectionState::Connecting => {}
        ConnectionState::Disconnected | ConnectionState::Error(_) => inst.connect(shell),
    }
}

/// A click on Record / Stop recording at `now`: nothing if too soon; else `stop_recording()`
/// while the worker reports a recording, `start_recording(shell)` while connected, else nothing.
/// `record_clicked = Some(now)` in every case.
pub(crate) fn record_click(inst: &mut MeterInstrument, shell: &mut Shell<'_>, now: f64) {
    let last = inst.ui.record_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    if inst.recording.is_some() {
        inst.stop_recording();
    } else if inst.connection == ConnectionState::Connected {
        inst.start_recording(shell);
    }
}

/// A click on Reset at `now`: nothing unless connected; else `arming::arm_click` on `reset_armed`
/// (two clicks, since nothing brings the totals of a long run back), and on act `reset_totals()`.
pub(crate) fn reset_click(inst: &mut MeterInstrument, now: f64) {
    if inst.connection != ConnectionState::Connected {
        return;
    }
    let (armed, act) = arming::arm_click(inst.ui.reset_armed, now);
    inst.ui.reset_armed = armed;
    if act {
        inst.reset_totals();
    }
}

/// A click on Scan: `scan()`, whatever the connection: a scan opens no device.
pub(crate) fn scan_click(inst: &mut MeterInstrument) {
    inst.scan();
}

/// A click on Clear: `history.clear()`, one click: the trend refills by itself, and clearing it
/// before a measurement is its ordinary use. Sends nothing.
pub(crate) fn clear_click(inst: &mut MeterInstrument) {
    inst.history.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event};
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::devices::{fnb58, fnirsi, rigol};
    use crate::ui::console::controls;
    use crate::ui::console::testing::{
        Bench, Driver, FRAME_DT, HM, SIZES, TempDir, focused, meter_benches, supply_ids, tab,
    };
    use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, vec2};

    /// The regions of the page, in the order of `expected_regions`.
    const REGIONS: [&str; 4] = [
        "meter.region.header",
        "meter.region.readouts",
        "meter.region.trend",
        "meter.region.side",
    ];

    fn near(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    }

    /// The four regions as `layout::regions` puts them on the page the tab bar and the status bar
    /// leave, in the order of `REGIONS`.
    fn expected_regions(bench: &Bench) -> [Rect; 4] {
        let screen = bench.ctx().screen_rect();
        let page = Rect::from_min_max(
            Pos2::new(0.0, 52.0),
            Pos2::new(screen.width(), screen.height() - 24.0),
        );
        let r = layout::regions(page);
        [r.header, r.readouts, r.trend, r.side]
    }

    #[test]
    fn meter_tab_covers_no_meter_recording_and_readings() {
        use crate::ui::console::tab_bar::TabLine;
        const ON: ConnectionState = ConnectionState::Connected;
        let off = ConnectionState::Disconnected;
        assert_eq!(
            summary(&fnb58::ENTRY, &off, false, None, None).line,
            TabLine::Action {
                note: "No meter found".into(),
                action: TabAction::Connect
            }
        );
        assert_eq!(
            summary(&fnb58::ENTRY, &off, true, None, None).line,
            TabLine::Action {
                note: "Not connected".into(),
                action: TabAction::Connect
            }
        );

        let readings = fnb58::demo::readings();
        let recording = fnb58::demo::recording();
        let s = summary(&fnb58::ENTRY, &ON, true, readings.last(), Some(&recording));
        assert_eq!(
            (s.tab, s.name, s.role, s.units),
            (AppTab::Device("fnirsi-fnb58"), "FNB58", "USB meter", true)
        );
        assert_eq!(s.chips, vec![chip("REC 00:03:12", ChipKind::Rec)]);
        let values = ["5.0812 V", "0.4213 A", "2.141 W"].map(String::from);
        assert_eq!(s.line, TabLine::Values(values.to_vec()));
        assert_eq!(
            summary(&fnb58::ENTRY, &ON, true, None, None).line,
            TabLine::Note("Waiting for data...".into())
        );

        // The tab writes the recording's time as the header does, also past 99 minutes.
        use crate::app::instrument::Instrument;
        let bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterWide]);
        let chips = Instrument::summary(bench.meter_inst()).chips;
        assert_eq!(chips, vec![chip("REC 123:45:59", ChipKind::Rec)]);
    }

    #[test]
    fn the_meter_page_draws_its_regions_where_the_layout_puts_them() {
        for (label, bench) in meter_benches(&[]) {
            let expected = expected_regions(&bench);
            for (name, expected) in REGIONS.into_iter().zip(expected) {
                let drawn = bench.rect(name);
                assert!(
                    near(drawn, expected),
                    "{label}: {name} at {drawn:?}, expected {expected:?}"
                );
            }
        }
    }

    #[test]
    fn only_the_fnb58_tab_shows_the_meter_page() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let meter = AppTab::Device(fnb58::ENTRY.id);
        for tab in [
            meter,
            AppTab::Device(rigol::ENTRY.id),
            AppTab::Device(HM),
            AppTab::Device(fnirsi::ENTRY.id),
            AppTab::Logs,
        ] {
            bench.app.selected = tab;
            bench.frame();
            assert_eq!(bench.shown("meter.region.header"), tab == meter, "{tab:?}");
        }
    }

    #[test]
    fn the_first_show_keeps_the_arming_and_a_missed_frame_ends_it() {
        let mut ui = MeterUi {
            reset_armed: Some(0.0),
            connect_clicked: Some(0.0),
            ..Default::default()
        };
        ui.begin_show(7); // the first show: a demo state stays
        assert_eq!((ui.reset_armed, ui.shown_in), (Some(0.0), Some(7)));
        ui.begin_show(8); // drawn in the frame before
        assert!(ui.reset_armed.is_some());
        ui.begin_show(10); // frame 9 showed something else
        assert_eq!(ui.reset_armed, None);
        assert_eq!(
            ui.connect_clicked,
            Some(0.0),
            "click times are no pending input"
        );
        assert_eq!(ui.shown_in, Some(10));
    }

    #[test]
    fn the_meter_page_far_below_the_minimum_panics_nowhere() {
        let mut bench = Bench::meter([308.0, 200.0], &[DemoState::MeterWide]);
        bench.frames(3);
        let mut bench = Bench::meter_mixed([308.0, 200.0]);
        bench.frames(3);
    }

    const WINDOW: &str = "meter.trend.window";
    const CLEAR: &str = "meter.trend.clear";
    const RESET: &str = "meter.totals.reset";

    /// The named controls of the page by region, as `assert_page_fits` checks them: the REC chip
    /// of the header and the chip of the Recording section where their models have one.
    fn page_controls(bench: &Bench) -> Vec<(&'static str, Vec<&'static str>)> {
        let mut header_names = vec!["meter.header.box", "meter.connect", "meter.record"];
        if header::model(bench.meter_inst()).rec.is_some() {
            header_names.push("meter.header.rec");
        }
        let readout_names = vec![
            "meter.readout.voltage",
            "meter.readout.current",
            "meter.readout.power",
            "meter.readout.extra",
        ];
        let trend_names = vec![
            WINDOW,
            CLEAR,
            "meter.trend.voltage",
            "meter.trend.current",
            "meter.trend.power",
        ];
        let mut side_names = vec![
            RESET,
            "meter.totals.energy",
            "meter.totals.capacity",
            "meter.recording.file",
            "meter.scan",
            "meter.device.product",
            "meter.device.serial",
        ];
        if side::recording(bench.meter_inst()).chip.is_some() {
            side_names.push("meter.recording.chip");
        }
        let names = [header_names, readout_names, trend_names, side_names];
        REGIONS.into_iter().zip(names).collect()
    }

    /// The regions are where the layout puts them, every named control lies inside its own region
    /// and reaches into no other, no two controls of a region overlap, no text is cut and every
    /// hover text found its control.
    fn assert_page_fits(bench: &mut Bench, what: &str) {
        let regions: Vec<(&str, Rect)> = REGIONS.into_iter().zip(expected_regions(bench)).collect();
        for (name, expected) in &regions {
            let drawn = bench.rect(name);
            assert!(
                near(drawn, *expected),
                "{what}: {name} at {drawn:?}, expected {expected:?}"
            );
        }
        for (region, names) in page_controls(bench) {
            let own = bench.rect(region);
            let mut rects = Vec::new();
            for name in names {
                assert!(bench.shown(name), "{what}: {name} was not drawn");
                let rect = bench.rect(name);
                assert!(
                    own.contains_rect(rect),
                    "{what}: {name} at {rect:?} leaves {region} at {own:?}"
                );
                for (other, other_rect) in &regions {
                    if *other == region {
                        continue;
                    }
                    let overlap = rect.intersect(*other_rect);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "{what}: {name} at {rect:?} reaches into {other} at {other_rect:?}"
                    );
                }
                rects.push((name, rect));
            }
            for (index, (name, rect)) in rects.iter().enumerate() {
                for (other, other_rect) in &rects[index + 1..] {
                    let overlap = rect.intersect(*other_rect);
                    assert!(
                        overlap.width() <= 0.0 || overlap.height() <= 0.0,
                        "{what}: {name} at {rect:?} overlaps {other} at {other_rect:?}"
                    );
                }
            }
        }
        controls::take_untipped();
        assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}: cut texts");
        assert_eq!(
            controls::take_untipped(),
            Vec::<String>::new(),
            "{what}: hover texts without their control"
        );
    }

    #[test]
    fn the_whole_meter_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 8] = [
            &[],
            &[MeterOff],
            &[MeterIdle],
            &[MeterWide],
            &[MeterCleared],
            &[MeterArmed],
            &[MeterWide, MeterOff],
            &[MeterWide, MeterArmed],
        ];
        for states in state_sets {
            for (label, mut bench) in meter_benches(states) {
                let what = format!("{label} {states:?}");
                assert_page_fits(&mut bench, &what);
                if states.contains(&MeterArmed) {
                    // The frame `clipped` ran drew the armed Reset.
                    let painted = bench.painted_texts();
                    assert!(painted.iter().any(|text| text == "Click again"), "{what}");
                }
            }
        }
        for size in SIZES {
            let mut bench = Bench::meter_mixed(size);
            assert_page_fits(
                &mut bench,
                &format!("FNB58 mixed at {}x{}", size[0], size[1]),
            );
        }
    }

    /// Panics if anything went to the scope or a supply since the last call.
    fn assert_others_got_nothing(bench: &mut Bench, what: &str) {
        assert_eq!(
            bench.sent(),
            Vec::<RigolCommand>::new(),
            "{what}: the scope"
        );
        for id in supply_ids() {
            let sent = bench.sent_to(id);
            assert_eq!(sent, Vec::<String>::new(), "{what}: {id}");
        }
    }

    /// Panics if anything went to the meter, the scope or a supply since the last call.
    fn assert_nothing_sent(bench: &mut Bench, what: &str) {
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new(), "{what}");
        assert_others_got_nothing(bench, what);
    }

    #[test]
    fn tab_reaches_nothing_on_the_meter_page() {
        for size in [[1440.0, 900.0], [1200.0, 740.0]] {
            for states in [&[][..], &[DemoState::MeterArmed][..]] {
                let what = format!("{}x{} {states:?}", size[0], size[1]);
                let mut bench = Bench::meter(size, states);
                let tab_before = bench.app.selected;
                let armed = bench.meter_inst().ui.reset_armed;
                for press in 1..=8 {
                    tab(&mut bench);
                    assert_eq!(focused(&bench), None, "{what}, press {press}");
                }
                assert_nothing_sent(&mut bench, &what);
                assert_eq!(bench.app.selected, tab_before, "{what}");
                assert_eq!(bench.meter_inst().ui.reset_armed, armed, "{what}");
            }
        }
    }

    #[test]
    fn space_and_enter_after_tab_send_nothing() {
        // Connected and recording, connected and idle (Record would ask for a file), Reset armed.
        let state_sets = [
            &[][..],
            &[DemoState::MeterIdle][..],
            &[DemoState::MeterArmed][..],
        ];
        for states in state_sets {
            for key in [Key::Space, Key::Enter] {
                let what = format!("{states:?} {key:?}");
                let mut bench = Bench::meter([1440.0, 900.0], states);
                let history = bench.meter_inst().history.clone();
                let armed = bench.meter_inst().ui.reset_armed;
                let logged = bench.app.logs.entries().len();
                bench.key(Key::Tab);
                bench.frames(2);
                bench.key(key);
                bench.frames(2);
                assert_nothing_sent(&mut bench, &what);
                assert!(
                    bench.meter_inst().history == history,
                    "{what}: the history changed"
                );
                assert_eq!(bench.meter_inst().ui.reset_armed, armed, "{what}");
                assert_eq!(bench.app.logs.entries().len(), logged, "{what}");
            }
        }
    }

    /// Where a test clicks: the centre of a named control or region, or a segment of the window.
    #[derive(Debug, Clone, Copy)]
    enum Target {
        Centre(&'static str),
        Window(usize),
    }

    impl Target {
        fn name(self) -> &'static str {
            match self {
                Target::Centre(name) => name,
                Target::Window(_) => WINDOW,
            }
        }

        fn click(self, bench: &mut Bench) {
            match self {
                Target::Centre(name) => bench.click(name),
                Target::Window(index) => bench.click_item(WINDOW, index),
            }
        }
    }

    /// The centre of every region and of every named control of `page_controls`; for the window
    /// each of its segments.
    fn targets(bench: &Bench) -> Vec<Target> {
        let mut targets: Vec<Target> = REGIONS.map(Target::Centre).into();
        for (_, names) in page_controls(bench) {
            for name in names {
                if name == WINDOW {
                    targets.extend((0..trend::WINDOWS.len()).map(Target::Window));
                } else {
                    targets.push(Target::Centre(name));
                }
            }
        }
        targets
    }

    /// What a click on `name` sends to the meter with the demo data (connected, recording). Reset
    /// arms and sends nothing; Clear and the window send nothing; neither does a name that only
    /// carries a hover text.
    fn table_row(name: &str) -> Vec<Fnb58Command> {
        match name {
            "meter.connect" => vec![Fnb58Command::Disconnect],
            "meter.record" => vec![Fnb58Command::StopRecording],
            "meter.scan" => vec![Fnb58Command::RefreshDevices],
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_click_on_every_meter_control_sends_only_what_its_table_row_says() {
        let size = [1440.0, 900.0];
        let all = targets(&Bench::meter(size, &[]));
        for target in all {
            let what = format!("{target:?}");
            let mut bench = Bench::meter(size, &[]);
            let reading = bench.meter_inst().reading;
            let recording = bench.meter_inst().recording.clone();
            let history = bench.meter_inst().history.len();
            let window = bench.meter_inst().trend_window_s;
            let logged = bench.app.logs.entries().len();
            target.click(&mut bench);
            bench.frames(2);
            assert_eq!(bench.meter_sent(), table_row(target.name()), "{what}");
            assert_others_got_nothing(&mut bench, &what);
            let armed = bench.meter_inst().ui.reset_armed.is_some();
            assert_eq!(armed, target.name() == RESET, "{what}: Reset armed");
            match target {
                Target::Centre(CLEAR) => {
                    assert!(bench.meter_inst().history.is_empty(), "{what}: the history");
                }
                Target::Window(index) => {
                    let (seconds, _) = trend::WINDOWS[index];
                    assert_eq!(bench.meter_inst().trend_window_s, seconds, "{what}");
                    assert_eq!(bench.meter_inst().history.len(), history, "{what}");
                }
                Target::Centre(_) => {
                    assert_eq!(bench.meter_inst().history.len(), history, "{what}");
                    assert_eq!(
                        bench.meter_inst().trend_window_s,
                        window,
                        "{what}: the window"
                    );
                }
            }
            // The totals come with the reading; Clear and every other click leave both alone.
            assert_eq!(bench.meter_inst().reading, reading, "{what}: the totals");
            assert_eq!(
                bench.meter_inst().recording,
                recording,
                "{what}: the recording"
            );
            assert_eq!(bench.app.logs.entries().len(), logged, "{what}: the log");
        }

        // Connected and not recording: Record asks for a file, which demo mode answers with a log
        // line and no dialog.
        let mut bench = Bench::meter(size, &[DemoState::MeterIdle]);
        let logged = bench.app.logs.entries().len();
        bench.click("meter.record");
        bench.frames(2);
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new(), "MeterIdle");
        assert_others_got_nothing(&mut bench, "MeterIdle");
        let entries = bench.app.logs.entries();
        assert_eq!(entries.len(), logged + 1, "MeterIdle: one log line");
        let last = &entries.back().unwrap().message;
        assert!(last.starts_with("Demo mode: fnb58-"), "MeterIdle: {last}");
    }

    #[test]
    fn while_not_connected_only_connect_scan_and_the_trend_controls_work() {
        let size = [1440.0, 900.0];
        for variant in ["MeterOff", "mixed", "connecting"] {
            let mut bench = match variant {
                "mixed" => Bench::meter_mixed(size),
                _ => Bench::meter(size, &[DemoState::MeterOff]),
            };
            if variant == "connecting" {
                // What follows a Connect after the meter was disconnected: the recording has ended.
                let connecting = ConnectionState::Connecting;
                let event = Fnb58Event::ConnectionStateChanged(connecting);
                bench.meter_events.send(event).unwrap();
                bench.frame();
            }
            let connecting = bench.meter_inst().connection == ConnectionState::Connecting;
            assert_eq!(connecting, variant == "connecting", "{variant}");
            assert_ne!(
                bench.meter_inst().connection,
                ConnectionState::Connected,
                "{variant}: the meter must not be connected"
            );
            let logged = bench.app.logs.entries().len();
            for target in targets(&bench) {
                let what = format!("{variant}: {target:?}");
                target.click(&mut bench);
                // Before the next frame, which disarms while not connected, could hide it.
                assert_eq!(bench.meter_inst().ui.reset_armed, None, "{what}: armed");
                bench.wait(0.5);
                let expected = match target.name() {
                    "meter.connect" if !connecting => vec![Fnb58Command::Connect],
                    "meter.scan" => vec![Fnb58Command::RefreshDevices],
                    _ => Vec::new(),
                };
                assert_eq!(bench.meter_sent(), expected, "{what}");
                assert_others_got_nothing(&mut bench, &what);
                // No click asked for a file: demo mode would have logged it.
                assert_eq!(bench.app.logs.entries().len(), logged, "{what}: the log");
                match target {
                    Target::Centre(CLEAR) => {
                        assert!(bench.meter_inst().history.is_empty(), "{what}: the history");
                    }
                    Target::Window(index) => {
                        let (seconds, _) = trend::WINDOWS[index];
                        assert_eq!(bench.meter_inst().trend_window_s, seconds, "{what}");
                    }
                    Target::Centre(_) => {}
                }
            }
        }
    }

    #[test]
    fn the_wheel_over_the_page_changes_nothing() {
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let window = bench.meter_inst().trend_window_s;
        let history = bench.meter_inst().history.len();
        // The centre of each region, and of the window, the only control with several values.
        let mut places: Vec<(&str, Pos2)> = REGIONS
            .iter()
            .map(|region| (*region, bench.rect(region).center()))
            .collect();
        places.push((WINDOW, bench.rect(WINDOW).center()));
        for (place, at) in places {
            for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
                for delta in [vec2(0.0, 120.0), vec2(0.0, -120.0)] {
                    let what = format!("{place} {delta:?} {modifiers:?}");
                    bench.hold_modifiers(modifiers);
                    bench.wheel(at, delta, modifiers);
                    bench.frame();
                    assert_nothing_sent(&mut bench, &what);
                    assert_eq!(bench.meter_inst().trend_window_s, window, "{what}");
                    assert_eq!(bench.meter_inst().ui.reset_armed, None, "{what}");
                    assert_eq!(bench.meter_inst().history.len(), history, "{what}");
                }
            }
        }
        bench.hold_modifiers(Modifiers::NONE);
    }

    #[test]
    fn a_pointer_over_the_strips_shows_no_values() {
        // The strips are a painted scene, not an interactive plot: no time or value under the
        // pointer.
        let mut bench = Bench::meter([1440.0, 900.0], &[]);
        let trend = bench.rect("meter.region.trend");
        let texts = |bench: &Bench| -> Vec<String> {
            let painted = bench.painted_rects().into_iter();
            let in_trend = painted.filter(|(_, rect)| rect.intersects(trend));
            in_trend.map(|(text, _)| text).collect()
        };
        // The pointer has not entered the window yet.
        let without = texts(&bench);
        for strip in [
            "meter.trend.voltage",
            "meter.trend.current",
            "meter.trend.power",
        ] {
            let at = bench.rect(strip).center();
            bench.step(vec![Event::PointerMoved(at)], FRAME_DT);
            // Long enough for a hover text to appear.
            bench.wait(1.0);
            bench.frame();
            assert_eq!(texts(&bench), without, "{strip}");
        }
    }

    #[test]
    fn a_click_that_did_nothing_still_restarts_the_hold() {
        // A click is three frames of 1/60 s, so each `wait(0.3)` and click put the next click
        // 0.35 s after the one before. The third click comes 0.7 s after the first, which acted,
        // and 0.35 s after the second, which did nothing: it does nothing either, since every click
        // counts as the previous one, also one that did nothing.
        let none = Vec::<Fnb58Command>::new();

        // The probe has no worker: the meter stays disconnected and the button reads "Connect".
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterOff]);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect], "first");
        bench.wait(0.3);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), none, "0.35 s after the first");
        bench.wait(0.3);
        bench.click("meter.connect");
        assert_eq!(
            bench.meter_sent(),
            none,
            "0.35 s after the one that did nothing"
        );
        bench.wait(0.5);
        bench.click("meter.connect");
        assert_eq!(bench.meter_sent(), [Fnb58Command::Connect], "0.55 s later");

        // Connected and not recording: every click finds a dialog answer; one that acts takes it.
        let dir = TempDir::new("m4-hold");
        let path = dir.path().join("hold.csv");
        let answer = Some(Some(path.clone()));
        let start = [Fnb58Command::StartRecording { path: path.clone() }];
        let mut bench = Bench::meter([1440.0, 900.0], &[DemoState::MeterIdle]);
        let click_record = |bench: &mut Bench, wait: f64| {
            bench.wait(wait);
            bench.app.save_file_answer = answer.clone();
            bench.click("meter.record");
            bench.meter_sent()
        };
        assert_eq!(click_record(&mut bench, 0.0), start, "first");
        assert_eq!(
            bench.app.save_file_answer, None,
            "first: the answer was taken"
        );
        assert_eq!(
            click_record(&mut bench, 0.3),
            none,
            "0.35 s after the first"
        );
        assert_eq!(bench.app.save_file_answer, answer, "second: no dialog");
        let third = click_record(&mut bench, 0.3);
        assert_eq!(third, none, "0.35 s after the one that did nothing");
        assert_eq!(bench.app.save_file_answer, answer, "third: no dialog");
        assert_eq!(click_record(&mut bench, 0.5), start, "0.55 s later");
        assert_eq!(
            bench.app.save_file_answer, None,
            "fourth: the answer was taken"
        );
        assert!(
            dir.is_empty(),
            "nothing wrote a file: the probe has no worker"
        );
    }
}
