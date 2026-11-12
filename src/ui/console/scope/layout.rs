//! Regions and breakpoints of the oscilloscope page (pure).

use eframe::egui::{Pos2, Rect};

pub const TOOLBAR_ROW: f32 = 44.0;
pub const STRIP_HEIGHT: f32 = 96.0;
pub const DRAWER_HEIGHT: f32 = 190.0;
pub const INSPECTOR_WIDE: f32 = 320.0;
pub const INSPECTOR_NARROW: f32 = 280.0;
/// From this page width on the inspector is wide and the channel tiles show "/div".
pub const WIDE_FROM: f32 = 1360.0;
/// From this page width on the toolbar fits into one row (Task 6 has the sum).
pub const TOOLBAR_ONE_ROW_FROM: f32 = 1409.0;
/// The drawer only opens if this much height stays for the plot.
pub const MIN_PLOT_HEIGHT: f32 = 160.0;

/// Where the regions of the page sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regions {
    pub toolbar: Rect,
    pub plot: Rect,
    pub drawer: Option<Rect>,
    pub strip: Rect,
    pub inspector: Rect,
}

/// Number of toolbar rows on a page that is `page_width` wide: 1 or 2.
pub fn toolbar_rows(page_width: f32) -> usize {
    if page_width >= TOOLBAR_ONE_ROW_FROM {
        1
    } else {
        2
    }
}

/// The regions of `page`. The toolbar spans the top, the inspector the
/// right below it; left of the inspector, from the bottom, the channel strip,
/// the drawer (if open and the plot keeps `MIN_PLOT_HEIGHT`) and the plot.
/// In a page too small for all of it each size is cut to what is left.
pub fn regions(page: Rect, drawer_open: bool) -> Regions {
    let height = page.height().max(0.0);
    let width = page.width().max(0.0);

    let toolbar_height = (TOOLBAR_ROW * toolbar_rows(width) as f32).min(height);
    let body_top = page.top() + toolbar_height;
    let bottom = body_top + (height - toolbar_height);
    let right = page.left() + width;
    let toolbar = Rect::from_min_max(page.min, Pos2::new(right, body_top));

    let inspector_width = if width >= WIDE_FROM {
        INSPECTOR_WIDE
    } else {
        INSPECTOR_NARROW
    }
    .min(width);
    let column_right = right - inspector_width;
    let inspector = Rect::from_min_max(Pos2::new(column_right, body_top), Pos2::new(right, bottom));

    let body_height = bottom - body_top;
    let strip_top = bottom - STRIP_HEIGHT.min(body_height);
    let strip = Rect::from_min_max(
        Pos2::new(page.left(), strip_top),
        Pos2::new(column_right, bottom),
    );

    let above_strip = strip_top - body_top;
    let drawer = (drawer_open && above_strip - DRAWER_HEIGHT >= MIN_PLOT_HEIGHT).then(|| {
        Rect::from_min_max(
            Pos2::new(page.left(), strip_top - DRAWER_HEIGHT),
            Pos2::new(column_right, strip_top),
        )
    });
    let plot_bottom = drawer.map_or(strip_top, |drawer| drawer.top());
    let plot = Rect::from_min_max(
        Pos2::new(page.left(), body_top),
        Pos2::new(column_right, plot_bottom),
    );

    Regions {
        toolbar,
        plot,
        drawer,
        strip,
        inspector,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect, Vec2};

    use super::*;

    /// The page of a window: what the tab bar (52 px) and the status bar (24 px) leave.
    fn page(width: f32, height: f32) -> Rect {
        Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(width, height - 24.0))
    }
    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom))
    }

    #[test]
    fn regions_at_the_reference_size() {
        let r = regions(page(1440.0, 900.0), false);
        assert_eq!(r.toolbar, rect(0.0, 52.0, 1440.0, 96.0));
        assert_eq!(r.inspector, rect(1120.0, 96.0, 1440.0, 876.0));
        assert_eq!(r.strip, rect(0.0, 780.0, 1120.0, 876.0));
        assert_eq!(r.plot, rect(0.0, 96.0, 1120.0, 780.0));
        assert_eq!(r.drawer, None);

        let r = regions(page(1440.0, 900.0), true);
        assert_eq!(r.drawer, Some(rect(0.0, 590.0, 1120.0, 780.0)));
        assert_eq!(r.plot, rect(0.0, 96.0, 1120.0, 590.0));
    }

    #[test]
    fn narrow_windows_get_a_narrow_inspector_and_two_toolbar_rows() {
        assert_eq!(toolbar_rows(1440.0), 1);
        assert_eq!(toolbar_rows(1409.0), 1);
        assert_eq!(toolbar_rows(1408.0), 2);
        assert_eq!(toolbar_rows(1200.0), 2);

        let r = regions(page(1360.0, 900.0), false);
        assert_eq!((r.toolbar.height(), r.inspector.width()), (88.0, 320.0));
        let r = regions(page(1359.0, 900.0), false);
        assert_eq!((r.toolbar.height(), r.inspector.width()), (88.0, 280.0));

        // The smallest window with the drawer open still has a plot.
        let r = regions(page(1200.0, 740.0), true);
        assert_eq!(r.inspector.width(), 280.0);
        assert_eq!(r.plot.size(), Vec2::new(920.0, 290.0));
        assert_eq!(r.drawer.unwrap().height(), 190.0);
        assert_eq!(r.strip.height(), 96.0);
    }

    #[test]
    fn regions_never_overlap_or_leave_the_page() {
        let sizes = [
            (1200.0, 740.0),
            (1280.0, 800.0),
            (1440.0, 900.0),
            (1920.0, 1080.0),
            (900.0, 500.0),
            (300.0, 120.0),
        ];
        for (width, height) in sizes {
            for drawer_open in [false, true] {
                let page = page(width, height);
                let r = regions(page, drawer_open);
                let mut all = vec![r.toolbar, r.plot, r.strip, r.inspector];
                all.extend(r.drawer);
                for (index, a) in all.iter().enumerate() {
                    assert!(
                        a.width() >= 0.0 && a.height() >= 0.0,
                        "{width}x{height}: {a:?}"
                    );
                    assert!(
                        page.expand(0.01).contains_rect(*a),
                        "{width}x{height}: {a:?} leaves the page"
                    );
                    for b in &all[index + 1..] {
                        let overlap = a.intersect(*b);
                        assert!(
                            overlap.width() <= 0.01 || overlap.height() <= 0.01,
                            "{width}x{height}: {a:?} overlaps {b:?}"
                        );
                    }
                }
            }
        }
        // Too small for the drawer: the plot keeps the space.
        assert_eq!(regions(page(900.0, 500.0), true).drawer, None);
    }
}
