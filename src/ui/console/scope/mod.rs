//! The oscilloscope page of the new interface.

pub mod layout;
pub mod toolbar;

use eframe::egui::{self, Color32, Context, Frame, Rect, Sense, Stroke, Ui, UiBuilder};

use super::controls::{self, Edit};
use super::format::si_short;
use super::theme::palette;
use crate::app::{HomeControlApp, SteppedSetting};

/// The tabs of the inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Screen,
    Export,
    Device,
}

/// Session state of the oscilloscope page. Not saved. Later tasks add fields.
#[derive(Debug, Default)]
pub struct ScopeUi {
    #[allow(dead_code)] // until Task 11
    pub tab: InspectorTab,
    pub drawer_open: bool,
    /// The value being typed, if any.
    pub edit: Option<Edit>,
}

/// A scope setting as the page shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    /// Reported by the scope, or the step or typed value it has not confirmed.
    pub value: Option<f64>,
    /// `si_short` of the value, with "/div" if asked for; "--" without a value.
    pub text: String,
    pub pending: bool,
    /// The read error if there is no value.
    pub error: Option<String>,
}

/// `which` as the page shows it, in `unit`. Without a connection nothing is known.
pub(super) fn setting(
    app: &HomeControlApp,
    which: SteppedSetting,
    unit: &str,
    per_div: bool,
) -> Setting {
    let value = if app.rigol_connection.is_connected() {
        app.rigol_stepped_value(which)
    } else {
        None
    };
    let text = match value {
        Some(value) if per_div => format!("{}/div", si_short(value, unit)),
        Some(value) => si_short(value, unit),
        None => "--".to_string(),
    };
    Setting {
        value,
        text,
        pending: value.is_some() && app.rigol_value_pending(which),
        error: value
            .is_none()
            .then(|| app.rigol_value_error(which))
            .flatten(),
    }
}

/// Which edges of a region carry a 1 px separator line.
#[derive(Clone, Copy, Default)]
struct Edges {
    top: bool,
    bottom: bool,
    left: bool,
}

/// The oscilloscope page: fixed regions, each in its own child `Ui`.
pub fn show(app: &mut HomeControlApp, ctx: &Context) {
    app.follow_rigol_focus();
    let p = palette();
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg1))
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            let r = layout::regions(ui.max_rect(), app.console.scope.drawer_open);
            let bottom = Edges {
                bottom: true,
                ..Edges::default()
            };
            let top = Edges {
                top: true,
                ..Edges::default()
            };
            let left = Edges {
                left: true,
                ..Edges::default()
            };
            region(ui, r.toolbar, "toolbar", p.bg1, bottom, |ui| {
                toolbar::show(app, ui)
            });
            region(ui, r.plot, "plot", p.plot_bg, Edges::default(), |_| {});
            if let Some(drawer) = r.drawer {
                region(ui, drawer, "drawer", p.bg1, top, |_| {});
            }
            region(ui, r.strip, "strip", p.bg1, top, |_| {});
            region(ui, r.inspector, "inspector", p.bg1, left, |_| {});
        });
}

/// One region: its background and separator lines, registered as
/// `scope.region.<name>`, and `add_contents` in a child `Ui` whose max rect
/// and clip rect are `rect`.
fn region(
    ui: &mut Ui,
    rect: Rect,
    name: &str,
    fill: Color32,
    edges: Edges,
    add_contents: impl FnOnce(&mut Ui),
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.interact(
        rect,
        controls::id(&format!("scope.region.{name}")),
        Sense::hover(),
    );

    let painter = child.painter();
    painter.rect_filled(rect, 0.0, fill);
    let stroke = Stroke::new(1.0, palette().line);
    if edges.top {
        painter.hline(rect.x_range(), rect.top() + 0.5, stroke);
    }
    if edges.bottom {
        painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
    }
    if edges.left {
        painter.vline(rect.left() + 0.5, rect.y_range(), stroke);
    }

    add_contents(&mut child);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect};

    use super::layout;
    use crate::app::capture::DemoState;
    use crate::core::types::AppTab;
    use crate::ui::console::testing::{Bench, Driver};

    fn near(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
    }

    #[test]
    fn the_page_draws_its_regions_where_the_layout_puts_them() {
        for (size, drawer) in [([1440.0, 900.0], false), ([1200.0, 740.0], true)] {
            let states: &[DemoState] = if drawer { &[DemoState::Drawer] } else { &[] };
            let bench = Bench::scope(size, states);
            let page = Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(size[0], size[1] - 24.0));
            let expected = layout::regions(page, drawer);
            assert!(
                near(bench.rect("scope.region.toolbar"), expected.toolbar),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.plot"), expected.plot),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.strip"), expected.strip),
                "{size:?}"
            );
            assert!(
                near(bench.rect("scope.region.inspector"), expected.inspector),
                "{size:?}"
            );
            assert_eq!(bench.shown("scope.region.drawer"), drawer);
        }
    }

    #[test]
    fn supply_meter_and_log_pages_are_untouched() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        for tab in [
            AppTab::Hanmatek,
            AppTab::Fnirsi,
            AppTab::Fnb58,
            AppTab::Logs,
        ] {
            bench.app.settings.selected_tab = tab;
            bench.frame();
            assert!(!bench.shown("scope.region.plot"), "{tab:?}");
        }
    }
}
