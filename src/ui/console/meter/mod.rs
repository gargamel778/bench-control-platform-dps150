//! The FNB58 page of the new interface: the USB meter's console.

pub mod header;
pub mod layout;
pub mod readouts;
pub mod side;
pub mod trend;

use eframe::egui::{self, Context, Frame};

use crate::app::HomeControlApp;
use crate::core::types::ConnectionState;
use crate::ui::console::arming;
use crate::ui::console::theme::palette;
use crate::ui::console::widgets::{Edges, region};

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
        let shown_before = self
            .shown_in
            .is_none_or(|last| last.checked_add(1) == Some(pass));
        if !shown_before {
            self.leave();
        }
        self.shown_in = Some(pass);
    }
}

/// The FNB58 page: fixed regions, each in its own child `Ui`. Later tasks fill them.
pub fn show(app: &mut HomeControlApp, ctx: &Context) {
    app.console.meter.begin_show(ctx.cumulative_pass_nr());
    let now = ctx.input(|input| input.time);
    let connected = app.fnb58_connection == ConnectionState::Connected;
    let meter = &mut app.console.meter;
    // Reset stays armed only while the meter is connected (deviation 5), for at most `ARM_SECS`.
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
                header::show(app, ui)
            });
            region(
                ui,
                r.readouts,
                "meter.region.readouts",
                p.bg1,
                bottom,
                |ui| readouts::show(app, ui, size),
            );
            region(ui, r.trend, "meter.region.trend", p.bg1, none, |ui| {
                trend::show(app, ui)
            });
            region(ui, r.side, "meter.region.side", p.bg1, left, |ui| {
                side::show(app, ui)
            });
        });
}

/// A click on Connect / Disconnect at `now`: nothing if `arming::too_soon(connect_clicked, now)`;
/// else `disconnect_fnb58()` while connected, nothing while connecting, else `connect_fnb58()`.
/// `connect_clicked = Some(now)` in every case.
pub(crate) fn connect_click(app: &mut HomeControlApp, now: f64) {
    let last = app.console.meter.connect_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    match app.fnb58_connection {
        ConnectionState::Connected => app.disconnect_fnb58(),
        ConnectionState::Connecting => {}
        ConnectionState::Disconnected | ConnectionState::Error(_) => app.connect_fnb58(),
    }
}

/// A click on Record / Stop recording at `now`: nothing if too soon; else `stop_fnb58_recording()`
/// while the worker reports a recording, `start_fnb58_recording()` while connected, else nothing.
/// `record_clicked = Some(now)` in every case.
pub(crate) fn record_click(app: &mut HomeControlApp, now: f64) {
    let last = app.console.meter.record_clicked.replace(now);
    if arming::too_soon(last, now) {
        return;
    }
    if app.fnb58_recording.is_some() {
        app.stop_fnb58_recording();
    } else if app.fnb58_connection == ConnectionState::Connected {
        app.start_fnb58_recording();
    }
}

/// A click on Reset at `now`: nothing unless connected; else `arming::arm_click` on `reset_armed`
/// (deviation 3), and on act `reset_fnb58_totals()`.
pub(crate) fn reset_click(app: &mut HomeControlApp, now: f64) {
    if app.fnb58_connection != ConnectionState::Connected {
        return;
    }
    let (armed, act) = arming::arm_click(app.console.meter.reset_armed, now);
    app.console.meter.reset_armed = armed;
    if act {
        app.reset_fnb58_totals();
    }
}

/// A click on Scan: `refresh_fnb58_devices()`, whatever the connection (deviation 8).
pub(crate) fn scan_click(app: &mut HomeControlApp) {
    app.refresh_fnb58_devices();
}

/// A click on Clear: `fnb58_history.clear()`, one click (ruling P1). Sends nothing.
pub(crate) fn clear_click(app: &mut HomeControlApp) {
    app.fnb58_history.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, UiMode};
    use crate::ui::console::testing::{Bench, Driver, meter_benches};
    use eframe::egui::{Pos2, Rect};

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
        for (tab, shown) in [
            (AppTab::Fnb58, true),
            (AppTab::Rigol, false),
            (AppTab::Hanmatek, false),
            (AppTab::Fnirsi, false),
            (AppTab::Logs, false),
        ] {
            bench.app.settings.selected_tab = tab;
            bench.frame();
            assert_eq!(bench.shown("meter.region.header"), shown, "{tab:?}");
        }
        bench.app.settings.selected_tab = AppTab::Fnb58;
        bench.app.set_ui_mode(UiMode::Classic);
        bench.frame();
        assert!(!bench.shown("meter.region.header"), "Classic");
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
}
