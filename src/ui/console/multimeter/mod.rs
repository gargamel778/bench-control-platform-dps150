//! The multimeter's page: the band with the reading across the top, the row of statistics, the
//! trend and the side column, drawn from its instrument (`instrument.rs`).

pub mod instrument;
pub mod layout;
pub mod values;

use eframe::egui::{self, Context, Frame};

use crate::app::instrument::Shell;
use crate::core::types::ConnectionState;
use crate::devices::DeviceEntry;
use crate::devices::rigol_dm858::model::Reading;
use crate::ui::console::tab_bar::{self, NOT_CONNECTED, TabSummary, chip};
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{ChipKind, Edges, region};
use instrument::MultimeterInstrument;

/// The multimeter page: fixed regions, each in its own child `Ui`, empty for now.
pub(crate) fn show(_inst: &mut MultimeterInstrument, _shell: &mut Shell<'_>, ctx: &Context) {
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect());
            let bottom = Edges {
                bottom: true,
                ..Edges::default()
            };
            let left = Edges {
                left: true,
                ..Edges::default()
            };
            let none = Edges::default();
            region(ui, r.band, "multimeter.region.band", p.bg1, bottom, |_| {});
            region(
                ui,
                r.stats,
                "multimeter.region.stats",
                p.bg1,
                bottom,
                |_| {},
            );
            region(ui, r.trend, "multimeter.region.trend", p.bg1, none, |_| {});
            region(ui, r.side, "multimeter.region.side", p.bg1, left, |_| {});
        });
}

/// The tab of the multimeter `entry`: a chip with the reading's function and the reading, in
/// six digits and its unit; as sent for a function shown as sent, a token not seen at the
/// instrument and a reading without a value. Without a connection Connect.
pub fn summary(
    entry: &'static DeviceEntry,
    connection: &ConnectionState,
    reading: Option<&Reading>,
) -> TabSummary {
    let data = reading.map(|reading| {
        let function = reading.function();
        let short = match function {
            Some(function) => function.short(),
            None => reading.token.as_str(),
        };
        let value = match function {
            Some(function) if !function.as_sent() && !reading.is_no_value() => {
                let (digits, unit) = values::digits(reading.value, function);
                format!("{digits} {unit}")
            }
            _ => format!("{} {}", reading.number, reading.token),
        };
        (vec![chip(short, ChipKind::Neutral)], vec![value])
    });
    tab_bar::summary(entry, connection, NOT_CONNECTED, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::AppTab;
    use crate::devices::rigol_dm858::{self, demo};
    use crate::devices::{fnb58, fnirsi, rigol};
    use crate::ui::console::controls;
    use crate::ui::console::tab_bar::{TabAction, TabLine};
    use crate::ui::console::testing::{Bench, Driver, HM, SIZES, multimeter_benches};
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
            summary(entry, &off, None).line,
            TabLine::Action {
                note: "Not connected".into(),
                action: TabAction::Connect
            }
        );

        let readings = demo::readings();
        let s = summary(entry, &ON, readings.last());
        assert_eq!(
            (s.tab, s.name, s.role, s.units),
            (AppTab::Device("rigol-dm858"), "DM858", "Multimeter", true)
        );
        assert_eq!(s.chips, vec![chip("DCV", ChipKind::Neutral)]);
        assert_eq!(s.line, TabLine::Values(vec!["9.99960 V".to_string()]));

        // Shown as sent: a function whose scale is not confirmed, a token not seen at the
        // instrument, a reading without a value.
        for (number, token, short) in [
            ("1.60763339E-01", "CAP", "CAP"),
            ("1.0", "FRES", "FRES"),
            ("9.90000000E+37", "VDC", "DCV"),
        ] {
            let s = summary(entry, &ON, Some(&sent(number, token)));
            assert_eq!(s.chips, vec![chip(short, ChipKind::Neutral)], "{token}");
            let value = format!("{number} {token}");
            assert_eq!(s.line, TabLine::Values(vec![value]), "{token}");
        }

        assert_eq!(
            summary(entry, &ON, None).line,
            TabLine::Note("Waiting for data...".into())
        );
    }

    /// The named controls of the page by region, as `assert_page_fits` checks them: none yet, the
    /// regions are empty.
    fn page_controls(_bench: &Bench) -> Vec<(&'static str, Vec<&'static str>)> {
        REGIONS
            .into_iter()
            .map(|region| (region, Vec::new()))
            .collect()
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
        for (label, mut bench) in multimeter_benches(&[]) {
            assert_page_fits(&mut bench, &label);
        }
        for size in SIZES {
            let mut bench = Bench::multimeter_mixed(size);
            let what = format!("DM858 mixed at {}x{}", size[0], size[1]);
            assert_page_fits(&mut bench, &what);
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
