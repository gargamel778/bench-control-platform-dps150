//! The multimeter's page: the band with the reading across the top, the row of statistics, the
//! trend and the side column, drawn from its instrument (`instrument.rs`).

pub mod band;
pub mod instrument;
pub mod layout;
pub mod side;
pub mod values;

use eframe::egui::{self, Context, Frame};

use crate::app::instrument::{Instrument, Shell};
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::devices::rigol_dm858::model::Reading;
use crate::ui::console::arming;
use crate::ui::console::tab_bar::{self, NOT_CONNECTED, TabSummary, chip};
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{ChipKind, Edges, region};
use instrument::MultimeterInstrument;
use values::Shown;

/// Session state of the multimeter page. Not saved.
#[derive(Debug, Default)]
pub struct MultimeterUi {
    /// egui time of the last click on Connect / Disconnect, also of one that did nothing.
    pub connect_clicked: Option<f64>,
}

/// The multimeter page: fixed regions, each in its own child `Ui`; the statistics and the trend
/// are empty for now.
pub(crate) fn show(inst: &mut MultimeterInstrument, shell: &mut Shell<'_>, ctx: &Context) {
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect());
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
                |_| {},
            );
            region(ui, r.trend, "multimeter.region.trend", p.bg1, none, |_| {});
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::devices::fnb58::runtime::Fnb58Command;
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::devices::rigol_dm858::runtime::Command;
    use crate::devices::rigol_dm858::{self, demo};
    use crate::devices::{fnb58, fnirsi, rigol};
    use crate::ui::console::controls;
    use crate::ui::console::tab_bar::{TabAction, TabLine};
    use crate::ui::console::testing::{Bench, Driver, HM, SIZES, multimeter_benches, supply_ids};
    use eframe::egui::{Pos2, Rect};

    /// The regions of the page, in the order of `expected_regions`.
    const REGIONS: [&str; 4] = [
        "multimeter.region.band",
        "multimeter.region.stats",
        "multimeter.region.trend",
        "multimeter.region.side",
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
        [r.band, r.stats, r.trend, r.side]
    }

    /// A reading as the multimeter sent `number` and `token`.
    fn sent(number: &str, token: &str) -> Reading {
        Reading {
            t: 0.0,
            value: number.parse().unwrap(),
            number: number.to_string(),
            token: token.to_string(),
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

        let readings = demo::readings();
        let shown = Shown::Value {
            digits: "9.99960".into(),
            unit: "V",
        };
        let s = summary(entry, &ON, readings.last(), &shown);
        assert_eq!(
            (s.tab, s.name, s.role, s.units),
            (AppTab::Device("rigol-dm858"), "DM858", "Multimeter", true)
        );
        assert_eq!(s.chips, vec![chip("DCV", ChipKind::Neutral)]);
        assert_eq!(s.line, TabLine::Values(vec!["9.99960 V".to_string()]));

        // Shown as sent: a function whose scale is not confirmed, a token not seen at the
        // instrument.
        for (number, token, short) in [("1.60763339E-01", "CAP", "CAP"), ("1.0", "FRES", "FRES")] {
            let shown = Shown::Raw {
                number: number.into(),
                token: token.into(),
            };
            let s = summary(entry, &ON, Some(&sent(number, token)), &shown);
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

    /// The named controls of the page by region, as `assert_page_fits` checks them: the chips the
    /// band has, the error's line while the connection failed.
    fn page_controls(bench: &Bench) -> Vec<(&'static str, Vec<&'static str>)> {
        let inst = bench.multimeter_inst();
        let mut band_names = vec!["multimeter.band.reading"];
        band_names.extend(band::chips(inst).into_iter().map(|(name, _)| name));
        let mut side_names = vec![
            "multimeter.connection.chip",
            "multimeter.connection.host",
            "multimeter.connect",
            "multimeter.device.model",
            "multimeter.device.serial",
            "multimeter.device.firmware",
            "multimeter.note",
        ];
        if matches!(inst.connection, ConnectionState::Error(_)) {
            side_names.push("multimeter.connection.error");
        }
        let names = [band_names, Vec::new(), Vec::new(), side_names];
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
    fn the_whole_multimeter_page_fits_in_every_state_at_every_size() {
        use DemoState::*;
        let state_sets: [&[DemoState]; 9] = [
            &[],
            &[MultimeterOff],
            &[MultimeterOverload],
            &[MultimeterAc],
            &[MultimeterOhm],
            &[MultimeterRaw],
            &[MultimeterWaiting],
            &[MultimeterWide],
            &[MultimeterWide, MultimeterOff],
        ];
        for states in state_sets {
            for (label, mut bench) in multimeter_benches(states) {
                assert_page_fits(&mut bench, &format!("{label} {states:?}"));
            }
        }
        for size in SIZES {
            let mut bench = Bench::multimeter_mixed(size);
            let what = format!("DM858 mixed at {}x{}", size[0], size[1]);
            assert_page_fits(&mut bench, &what);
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

    /// The centre of every region and of every named control of `page_controls`.
    fn targets(bench: &Bench) -> Vec<&'static str> {
        let mut targets: Vec<&'static str> = REGIONS.into();
        for (_, names) in page_controls(bench) {
            targets.extend(names);
        }
        targets
    }

    #[test]
    fn no_control_of_the_page_sends_anything_but_connect_and_disconnect() {
        let size = [1440.0, 900.0];
        for states in [&[][..], &[DemoState::MultimeterOff][..]] {
            for target in targets(&Bench::multimeter(size, states)) {
                let what = format!("{states:?} {target}");
                let mut bench = Bench::multimeter(size, states);
                bench.click(target);
                bench.frames(2);
                for command in bench.multimeter_sent() {
                    assert!(
                        matches!(command, Command::Connect(_) | Command::Disconnect),
                        "{what}: {command:?}"
                    );
                }
                assert_eq!(bench.sent(), Vec::<RigolCommand>::new(), "{what}: scope");
                let meter = bench.meter_sent();
                assert_eq!(meter, Vec::<Fnb58Command>::new(), "{what}: meter");
                for id in supply_ids() {
                    assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{what}: {id}");
                }
            }
        }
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
