//! The multimeter's page: the band with the reading across the top, the row of statistics, the
//! trend with the console's drawer under it and the side column, drawn from its instrument
//! (`instrument.rs`).

pub mod band;
pub mod console;
pub mod drawer;
pub mod instrument;
pub mod layout;
pub mod side;
pub mod stats;
pub mod trend;
pub mod values;

use eframe::egui::{self, Context, Frame};

use crate::app::instrument::{Instrument, Shell};
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::devices::rigol_dm858::model::Reading;
use crate::ui::console::arming;
use crate::ui::console::tab_bar::{self, NOT_CONNECTED, TabSummary, chip};
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{self, ChipKind, Edges, region};
use instrument::MultimeterInstrument;
use values::Shown;

/// Session state of the multimeter page. Not saved.
#[derive(Debug, Default)]
pub struct MultimeterUi {
    /// The pass in which the page was drawn last (`Context::cumulative_pass_nr`).
    pub shown_in: Option<u64>,
    /// egui time of the last click on Connect / Disconnect, also of one that did nothing.
    pub connect_clicked: Option<f64>,
    /// egui time of the last click on Remote, also of one that did nothing.
    pub remote_clicked: Option<f64>,
    /// egui time of the click that armed Reset.
    pub reset_armed: Option<f64>,
    /// egui time of the click that armed Unlock.
    pub unlock_armed: Option<f64>,
    /// The chip whose list the next frame opens, once: a demo state.
    pub open_list: Option<&'static str>,
    /// The console's drawer is open: under the trend while the trend keeps `layout::MIN_TREND`.
    pub console_open: bool,
    /// The drawer was drawn in the frame before: its first frame gives the field the keyboard.
    pub console_was_open: bool,
}

impl MultimeterUi {
    /// The page was not shown: disarm Reset and Unlock. The click time stays: it is no pending
    /// input.
    pub fn leave(&mut self) {
        self.reset_armed = None;
        self.unlock_armed = None;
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

/// The multimeter page: fixed regions, each in its own child `Ui`.
pub(crate) fn show(inst: &mut MultimeterInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    inst.ui.begin_show(ctx.cumulative_pass_nr());
    let now = ctx.input(|input| input.time);
    let connected = inst.connection == ConnectionState::Connected;
    let page = &mut inst.ui;
    // Reset stays armed only while the multimeter is connected, for at most `ARM_SECS`: an arming
    // from earlier must not turn a later single click into a restart.
    if !connected {
        page.reset_armed = None;
    }
    page.reset_armed = arming::still_armed(page.reset_armed, now);
    if let Some(at) = page.reset_armed {
        ctx.request_repaint_after(arming::repaint_after_end(at, now));
    }
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect(), inst.ui.console_open);
            // The size step `regions` used for the band's height, for its digits too.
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
            region(ui, r.band, "multimeter.region.band", p.bg1, bottom, |ui| {
                band::show(inst, ui, size)
            });
            region(
                ui,
                r.stats,
                "multimeter.region.stats",
                p.bg1,
                bottom,
                |ui| stats::show(inst, ui),
            );
            region(ui, r.trend, "multimeter.region.trend", p.bg1, none, |ui| {
                trend::show(inst, ui)
            });
            if let Some(console) = r.console {
                let top = Edges {
                    top: true,
                    ..Edges::default()
                };
                region(ui, console, "multimeter.region.console", p.bg1, top, |ui| {
                    drawer::show(inst, ui)
                });
            }
            inst.ui.console_was_open = r.console.is_some();
            region(ui, r.side, "multimeter.region.side", p.bg1, left, |ui| {
                side::show(inst, shell, ui)
            });
        });
}

/// The tab of the multimeter `entry`: a chip with the reading's function, or its token as sent,
/// and what the band shows of it (`shown`). Without a connection Connect.
pub fn summary(
    entry: &'static DeviceEntry,
    connection: &ConnectionState,
    reading: Option<&Reading>,
    shown: &Shown,
) -> TabSummary {
    let data = reading.map(|reading| {
        let short = match reading.function() {
            Some(function) => function.short(),
            None => reading.token.as_str(),
        };
        let value = match shown {
            Shown::Value { digits, unit } => format!("{digits} {unit}"),
            Shown::Raw { number, token } => format!("{number} {token}"),
            Shown::Word(word) => word.to_string(),
            Shown::Dashes => "--".to_string(),
        };
        (vec![chip(short, ChipKind::Neutral)], vec![value])
    });
    tab_bar::summary(entry, connection, NOT_CONNECTED, data)
}

/// A click on Connect / Disconnect at `now`: nothing if `arming::too_soon(connect_clicked, now)`;
/// else `disconnect()` while connected, nothing while connecting, else `connect(shell)`.
/// `connect_clicked = Some(now)` in every case.
pub(crate) fn connect_click(inst: &mut MultimeterInstrument, shell: &mut Shell<'_>, now: f64) {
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

/// A click on Remote at `now`: nothing if `arming::too_soon(remote_clicked, now)`; else
/// `remote()`. `remote_clicked = Some(now)` in every case.
pub(crate) fn remote_click(inst: &mut MultimeterInstrument, now: f64) {
    let last = inst.ui.remote_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    inst.remote();
}

/// A click on Reset at `now`: nothing unless connected; else `arming::arm_click` on `reset_armed`
/// (two clicks, since nothing brings the statistics of a long run back), and on act `reset()`.
pub(crate) fn reset_click(inst: &mut MultimeterInstrument, now: f64) {
    if inst.connection != ConnectionState::Connected {
        return;
    }
    let (armed, act) = arming::arm_click(inst.ui.reset_armed, now);
    inst.ui.reset_armed = armed;
    if act {
        inst.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::devices::fnb58::runtime::Fnb58Command;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::devices::rigol_dm858;
    use crate::devices::rigol_dm858::model::{Function, Write};
    use crate::devices::rigol_dm858::runtime::{Command, Event};
    use crate::devices::{fnb58, fnirsi, rigol};
    use crate::ui::console::controls;
    use crate::ui::console::tab_bar::{TabAction, TabLine};
    use crate::ui::console::testing::{Bench, Driver, HM, SIZES, multimeter_benches, supply_ids};
    use eframe::egui::{Key, Modifiers, Pos2, Rect, vec2};

    /// The regions the page always has, in the order of `expected_regions`.
    const REGIONS: [&str; 4] = [
        "multimeter.region.band",
        "multimeter.region.stats",
        "multimeter.region.trend",
        "multimeter.region.side",
    ];
    /// The region of the console's drawer, after them while it is open.
    const CONSOLE: &str = "multimeter.region.console";

    fn near(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    }

    /// The regions as `layout::regions` puts them on the page the tab bar and the status bar
    /// leave, in the order of `REGIONS`, then the console's while it is open.
    fn expected_regions(bench: &Bench) -> Vec<(&'static str, Rect)> {
        let screen = bench.ctx().screen_rect();
        let page = Rect::from_min_max(
            Pos2::new(0.0, 52.0),
            Pos2::new(screen.width(), screen.height() - 24.0),
        );
        let r = layout::regions(page, bench.multimeter_inst().ui.console_open);
        let mut regions: Vec<(&'static str, Rect)> = REGIONS
            .into_iter()
            .zip([r.band, r.stats, r.trend, r.side])
            .collect();
        regions.extend(r.console.map(|console| (CONSOLE, console)));
        regions
    }

    /// A reading as the multimeter sent `number` and `token`, without a range.
    fn sent(number: &str, token: &str) -> Reading {
        Reading {
            t: 0.0,
            value: number.parse().unwrap(),
            number: number.to_string(),
            token: token.to_string(),
            range: None,
        }
    }

    #[test]
    fn the_tab_shows_the_function_and_the_reading() {
        const ON: ConnectionState = ConnectionState::Connected;
        let entry = &rigol_dm858::ENTRY;
        let off = ConnectionState::Disconnected;
        assert_eq!(
            summary(entry, &off, None, &Shown::Dashes).line,
            TabLine::Action {
                note: "Not connected".into(),
                action: TabAction::Connect
            }
        );

        let s = Bench::multimeter([1440.0, 900.0], &[])
            .multimeter_inst()
            .summary();
        assert_eq!(
            (s.tab, s.name, s.role, s.units),
            (AppTab::Device("rigol-dm858"), "DM858", "Multimeter", true)
        );
        assert_eq!(s.chips, vec![chip("DCV", ChipKind::Neutral)]);
        assert_eq!(s.line, TabLine::Values(vec!["9.99960 V".to_string()]));

        // Shown as sent: a frequency, a capacitance on a range not known, a token not seen at
        // the instrument.
        for (number, token, short) in [
            ("9.99990526E+01", "FREQ", "FREQ"),
            ("1.60763339E-01", "CAP", "CAP"),
            ("1.0", "FRES", "FRES"),
        ] {
            let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
            let reading = Event::Reading(sent(number, token));
            bench.multimeter_events.send(reading).unwrap();
            bench.frame();
            let s = bench.multimeter_inst().summary();
            assert_eq!(s.chips, vec![chip(short, ChipKind::Neutral)], "{token}");
            let value = format!("{number} {token}");
            assert_eq!(s.line, TabLine::Values(vec![value]), "{token}");
        }

        assert_eq!(
            summary(entry, &ON, None, &Shown::Dashes).line,
            TabLine::Note("Waiting for data...".into())
        );

        // Out of range the display's word; while it waits for the first value dashes.
        for (states, short, value) in [
            (&[DemoState::MultimeterOverload], "DCV", "OVERLOAD"),
            (&[DemoState::MultimeterWaiting], "FREQ", "--"),
        ] {
            let bench = Bench::multimeter([1440.0, 900.0], states);
            let s = bench.multimeter_inst().summary();
            assert_eq!(s.chips, vec![chip(short, ChipKind::Neutral)], "{states:?}");
            let values = vec![value.to_string()];
            assert_eq!(s.line, TabLine::Values(values), "{states:?}");
        }
    }

    const RESET: &str = "multimeter.stats.reset";
    const WINDOW: &str = "multimeter.trend.window";

    /// The named controls of the page by region, as `assert_page_fits` checks them: the chips the
    /// band has, the error's line while the connection failed.
    fn page_controls(bench: &Bench) -> Vec<(&'static str, Vec<&'static str>)> {
        let inst = bench.multimeter_inst();
        let mut band_names = vec!["multimeter.band.reading"];
        band_names.extend(band::chips(inst).into_iter().map(|chip| chip.name));
        if inst.notice.is_some() {
            band_names.push("multimeter.band.notice");
        }
        let mut side_names = vec![
            "multimeter.connection.chip",
            "multimeter.connection.host",
            "multimeter.connect",
            "multimeter.remote",
            "multimeter.device.model",
            "multimeter.device.serial",
            "multimeter.device.firmware",
            "multimeter.note",
        ];
        if inst.control != instrument::Control::Free {
            side_names.push("multimeter.unlock");
        }
        if matches!(inst.connection, ConnectionState::Error(_)) {
            side_names.push("multimeter.connection.error");
        }
        let stats_names = vec![
            "multimeter.stats.minimum",
            "multimeter.stats.maximum",
            "multimeter.stats.average",
            "multimeter.stats.samples",
            RESET,
        ];
        let trend_names = vec![WINDOW, "multimeter.trend.plot", "multimeter.trend.console"];
        let names = [band_names, stats_names, trend_names, side_names];
        let mut regions: Vec<(&'static str, Vec<&'static str>)> =
            REGIONS.into_iter().zip(names).collect();
        if bench.shown(CONSOLE) {
            let mut drawer = vec!["multimeter.console.clear", "multimeter.console.close"];
            if bench.shown("multimeter.console.input") {
                drawer.push("multimeter.console.input");
            }
            drawer.extend(["multimeter.console.query", "multimeter.console.send"]);
            regions.push((CONSOLE, drawer));
        }
        regions
    }

    /// The regions are where the layout puts them, every named control lies inside its own region
    /// and reaches into no other, no two controls of a region overlap, no text is cut and every
    /// hover text found its control.
    fn assert_page_fits(bench: &mut Bench, what: &str) {
        let regions = expected_regions(bench);
        assert_eq!(
            bench.shown(CONSOLE),
            regions.len() == 5,
            "{what}: the console"
        );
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
    fn the_whole_multimeter_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 16] = [
            &[],
            &[MultimeterOff],
            &[MultimeterOverload],
            &[MultimeterAc],
            &[MultimeterOhm],
            &[MultimeterRaw],
            &[MultimeterWaiting],
            &[MultimeterWide],
            &[MultimeterWide, MultimeterOff],
            &[MultimeterArmed],
            &[MultimeterWide, MultimeterArmed],
            &[MultimeterList],
            &[MultimeterWide, MultimeterList],
            &[MultimeterConsole],
            &[MultimeterWide, MultimeterConsole],
            &[MultimeterOff, MultimeterConsole],
        ];
        // Each free, as the DM858 starts, and locked, as an experimental multimeter starts.
        for states in state_sets {
            for lock in [&[][..], &[MultimeterLocked][..]] {
                let states = [states, lock].concat();
                for (label, mut bench) in multimeter_benches(&states) {
                    let what = format!("{label} {states:?}");
                    assert_page_fits(&mut bench, &what);
                    if states.contains(&MultimeterList) && lock.is_empty() {
                        // The open list: every row inside the screen.
                        let screen = bench.ctx().screen_rect();
                        for index in 0..8 {
                            let row = bench.item("multimeter.band.function", index);
                            assert!(screen.contains_rect(row), "{what}: row {index} at {row:?}");
                        }
                    }
                    if states.contains(&MultimeterArmed) {
                        // The frame `clipped` ran drew the armed Reset.
                        let painted = bench.painted_texts();
                        assert!(painted.iter().any(|text| text == "Click again"), "{what}");
                    }
                }
            }
        }
        for size in SIZES {
            let mut bench = Bench::multimeter_mixed(size);
            let what = format!("DM858 mixed at {}x{}", size[0], size[1]);
            assert_page_fits(&mut bench, &what);
        }
    }

    #[test]
    fn the_armed_unlock_fits() {
        for (label, mut bench) in multimeter_benches(&[DemoState::MultimeterLocked]) {
            bench.multimeter_inst_mut().ui.unlock_armed = Some(0.0);
            assert_page_fits(&mut bench, &label);
            // The frame `clipped` ran drew the armed Unlock.
            let painted = bench.painted_texts();
            assert!(painted.iter().any(|text| text == "Click again"), "{label}");
        }
    }

    #[test]
    fn connect_and_disconnect_hold_a_double_click() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.click("multimeter.connect");
        assert_eq!(bench.multimeter_sent(), [Command::Disconnect]);
        // The probe has no worker: the multimeter stays connected, and a click 0.2 s later would
        // disconnect again if it counted.
        bench.wait(0.15);
        bench.click("multimeter.connect");
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());

        let mut bench = Bench::multimeter([1440.0, 900.0], &[DemoState::MultimeterOff]);
        bench.click("multimeter.connect");
        let sent = bench.multimeter_sent();
        assert!(matches!(&sent[..], [Command::Connect(_)]), "{sent:?}");
    }

    #[test]
    fn remote_holds_a_double_click() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.click("multimeter.remote");
        bench.wait(0.15);
        bench.click("multimeter.remote");
        assert_eq!(bench.multimeter_sent(), [Command::Reconnect]);
        bench.wait(1.0);
        bench.click("multimeter.remote");
        assert_eq!(bench.multimeter_sent(), [Command::Reconnect]);

        // The rule itself, beside Connect's.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.with_multimeter(|multimeter, _| {
            remote_click(multimeter, 10.0);
            remote_click(multimeter, 10.15);
            remote_click(multimeter, 10.7);
        });
        assert_eq!(
            bench.multimeter_sent(),
            [Command::Reconnect, Command::Reconnect]
        );
        assert_eq!(bench.multimeter_inst().ui.remote_clicked, Some(10.7));
    }

    /// Where a test clicks: the centre of every region and of every named control of
    /// `page_controls`, for the window each of its segments (`Some(index)`).
    fn targets(bench: &Bench) -> Vec<(&'static str, Option<usize>)> {
        let mut targets: Vec<(&'static str, Option<usize>)> = Vec::new();
        for (region, names) in page_controls(bench) {
            targets.push((region, None));
            for name in names {
                if name == WINDOW {
                    targets.extend((0..trend::WINDOWS.len()).map(|index| (name, Some(index))));
                } else {
                    targets.push((name, None));
                }
            }
        }
        targets
    }

    /// Panics if anything went to the scope, the meter or a supply since the last call.
    fn assert_others_got_nothing(bench: &mut Bench, what: &str) {
        assert_eq!(bench.sent(), Vec::<RigolCommand>::new(), "{what}: scope");
        let meter = bench.meter_sent();
        assert_eq!(meter, Vec::<Fnb58Command>::new(), "{what}: meter");
        for id in supply_ids() {
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}: {id}");
        }
    }

    /// Every event the multimeter's worker sends, every connection state among them.
    fn every_event() -> Vec<Event> {
        let reading = crate::devices::rigol_dm858::demo::readings().remove(0);
        let setup = crate::devices::rigol_dm858::demo::setup();
        let mut events = vec![
            Event::Setup(Some(setup)),
            Event::Setup(None),
            Event::Reading(reading),
            Event::NotTaken(Write::Function(Function::DcCurrent)),
            Event::Reconnected,
            Event::Console {
                line: "*IDN?".to_string(),
                reply: Some("x".to_string()),
                late: vec!["y".to_string()],
                error: Some("z".to_string()),
            },
            Event::PollFailed("x".to_string()),
        ];
        let states = [
            ConnectionState::Disconnected,
            ConnectionState::Connecting,
            ConnectionState::Error("x".to_string()),
            ConnectionState::Connected,
        ];
        events.extend(states.map(Event::ConnectionStateChanged));
        events
    }

    #[test]
    fn a_locked_multimeter_sends_no_write_and_no_console_line() {
        let size = [1440.0, 900.0];
        let only_connect = |bench: &mut Bench, what: &str| {
            for command in bench.multimeter_sent() {
                assert!(
                    matches!(
                        command,
                        Command::Connect(_) | Command::Disconnect | Command::Reconnect
                    ),
                    "{what}: {command:?}"
                );
            }
            assert_others_got_nothing(bench, what);
        };
        // The page with the console's drawer open or not.
        let page = |states: &[DemoState], open: bool| {
            let mut bench = Bench::multimeter(size, states);
            bench.multimeter_inst_mut().ui.console_open = open;
            bench.frames(2);
            assert_eq!(bench.shown(CONSOLE), open);
            bench
        };
        // Locked by its state: the DM858 is verified, so its page starts free.
        let locked = [DemoState::MultimeterLocked];
        let off = [DemoState::MultimeterOff, DemoState::MultimeterLocked];
        for (states, open) in [
            (&locked[..], false),
            (&locked[..], true),
            (&off[..], false),
            (&off[..], true),
        ] {
            // A click on every target of the page, the chips, the console's toggle and the
            // drawer's buttons among them, then Enter and Space.
            for (target, segment) in targets(&page(states, open)) {
                let what = format!("{states:?} {open} {target} {segment:?}");
                let mut bench = page(states, open);
                match segment {
                    Some(index) => bench.click_item(target, index),
                    None => bench.click(target),
                }
                bench.frames(2);
                bench.key(Key::Enter);
                bench.key(Key::Space);
                bench.frames(2);
                assert_eq!(bench.multimeter_inst().control, instrument::Control::Locked);
                only_connect(&mut bench, &what);
            }

            // Every write called directly, then every event delivered and every write again.
            let mut bench = Bench::multimeter(size, states);
            let set_all = |bench: &mut Bench| {
                for write in Write::all() {
                    bench.with_multimeter(|multimeter, _| multimeter.set(write));
                }
            };
            set_all(&mut bench);
            only_connect(&mut bench, &format!("{states:?} set"));
            for event in every_event() {
                let what = format!("{states:?} {event:?}");
                bench.multimeter_events.send(event).unwrap();
                bench.frames(2);
                set_all(&mut bench);
                only_connect(&mut bench, &what);
            }

            if !open {
                continue;
            }
            // A line typed into the open drawer, then Query, Send and Enter; then the two
            // methods called directly with the field set, a query, a command and a refused line.
            let what = format!("{states:?} console");
            let mut bench = page(states, open);
            bench.click("multimeter.console.input");
            bench.step(vec![egui::Event::Text("*IDN?".to_string())], 1.0 / 60.0);
            bench.click("multimeter.console.query");
            bench.click("multimeter.console.send");
            bench.click("multimeter.console.input");
            bench.key(Key::Enter);
            bench.frames(2);
            for line in [
                "*IDN?",
                "VOLTage:DC:NPLC 0.4",
                "SYSTem:REMote",
                "*IDN?\nCONF?",
            ] {
                bench.with_multimeter(|multimeter, _| {
                    multimeter.console.input = line.to_string();
                    multimeter.console_send();
                    multimeter.console.input = line.to_string();
                    multimeter.console_query();
                });
            }
            only_connect(&mut bench, &what);
            assert!(bench.multimeter_inst().console.entries.is_empty(), "{what}");
        }

        // A lock that blocks everything fails too: unlocked or free, a write and a console line
        // leave.
        let mut unlocked = Bench::multimeter(size, &locked);
        unlocked.with_multimeter(|multimeter, shell| multimeter.unlock(shell));
        let free = Bench::multimeter(size, &[]);
        for (what, mut bench) in [("unlocked", unlocked), ("free", free)] {
            let write = Write::Function(Function::DcCurrent);
            bench.with_multimeter(|multimeter, _| multimeter.set(write));
            assert_eq!(bench.multimeter_sent(), [Command::Write(write)], "{what}");
            bench.with_multimeter(|multimeter, _| {
                multimeter.console.input = "*IDN?".to_string();
                multimeter.console_query();
            });
            assert_eq!(
                bench.multimeter_sent(),
                [Command::Query("*IDN?".to_string())],
                "{what}"
            );
        }
    }

    #[test]
    fn no_key_sends_a_write() {
        // Each key, a letter with the text it types.
        let keys = [
            (Key::Enter, None),
            (Key::Space, None),
            (Key::Tab, None),
            (Key::ArrowUp, None),
            (Key::ArrowDown, None),
            (Key::ArrowLeft, None),
            (Key::ArrowRight, None),
            (Key::R, Some("r")),
            (Key::A, Some("a")),
            (Key::F, Some("f")),
        ];
        for (key, text) in keys {
            let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
            assert!(bench.multimeter_inst().writable());
            assert_eq!(bench.ctx().memory(|memory| memory.focused()), None);
            bench.key(key);
            if let Some(text) = text {
                bench.step(vec![egui::Event::Text(text.to_string())], 1.0 / 60.0);
            }
            bench.frames(2);
            let what = format!("{key:?}");
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{what}");
            assert_others_got_nothing(&mut bench, &what);
        }
        // All of them one after the other on one page, twice.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        for (key, text) in keys.into_iter().chain(keys) {
            bench.key(key);
            if let Some(text) = text {
                bench.step(vec![egui::Event::Text(text.to_string())], 1.0 / 60.0);
            }
            bench.frames(2);
            let what = format!("in a row: {key:?}");
            assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{what}");
            assert_others_got_nothing(&mut bench, &what);
        }
    }

    #[test]
    fn the_wheel_over_the_page_changes_nothing() {
        for states in [&[DemoState::MultimeterLocked][..], &[][..]] {
            let mut bench = Bench::multimeter([1440.0, 900.0], states);
            let inst = bench.multimeter_inst();
            let window = inst.trend_window_s;
            let (stats, history) = (inst.stats, inst.history.len());
            let settings = inst.settings.clone();
            // The centre of each region, of the window, the only control with several values,
            // and of each chip, which has a list while not locked.
            let mut places: Vec<(&str, Pos2)> = REGIONS
                .iter()
                .map(|region| (*region, bench.rect(region).center()))
                .collect();
            places.push((WINDOW, bench.rect(WINDOW).center()));
            for chip in band::chips(bench.multimeter_inst()) {
                places.push((chip.name, bench.rect(chip.name).center()));
            }
            for (place, at) in places {
                for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
                    for delta in [vec2(0.0, 120.0), vec2(0.0, -120.0)] {
                        let what = format!("{states:?} {place} {delta:?} {modifiers:?}");
                        bench.hold_modifiers(modifiers);
                        bench.wheel(at, delta, modifiers);
                        bench.frame();
                        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new(), "{what}");
                        assert_others_got_nothing(&mut bench, &what);
                        let inst = bench.multimeter_inst();
                        assert_eq!(inst.trend_window_s, window, "{what}");
                        assert_eq!(inst.ui.reset_armed, None, "{what}");
                        assert_eq!((inst.stats, inst.history.len()), (stats, history), "{what}");
                        assert_eq!(inst.settings, settings, "{what}");
                    }
                }
            }
            bench.hold_modifiers(Modifiers::NONE);
        }
    }

    #[test]
    fn leaving_the_page_disarms_reset() {
        let mut ui = MultimeterUi {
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
        assert_eq!(ui.connect_clicked, Some(0.0), "no pending input");

        // On the bench: armed, a frame on the Logs page, back: the next click arms again.
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        bench.click(RESET);
        bench.app.selected = AppTab::Logs;
        bench.frame();
        bench.app.selected = AppTab::Device(rigol_dm858::ENTRY.id);
        bench.frame();
        bench.wait(1.0);
        bench.click(RESET);
        let inst = bench.multimeter_inst();
        assert!(inst.ui.reset_armed.is_some());
        assert_eq!(inst.stats.samples, 600, "nothing restarted");
    }

    #[test]
    fn only_its_tab_shows_the_multimeter_page() {
        let mut bench = Bench::multimeter([1440.0, 900.0], &[]);
        let multimeter = AppTab::Device(rigol_dm858::ENTRY.id);
        for tab in [
            multimeter,
            AppTab::Device(rigol::ENTRY.id),
            AppTab::Device(HM),
            AppTab::Device(fnirsi::ENTRY.id),
            AppTab::Device(fnb58::ENTRY.id),
            AppTab::Logs,
        ] {
            bench.app.selected = tab;
            bench.frame();
            let shown = bench.shown("multimeter.region.band");
            assert_eq!(shown, tab == multimeter, "{tab:?}");
        }
    }
}
