//! Regions and the size step of the multimeter page (pure).

use eframe::egui::{Pos2, Rect};

/// The height of the band with the reading in the size step `Large`.
pub const BAND_LARGE: f32 = 204.0;
/// The height of the band with the reading in the size step `Small`.
pub const BAND_SMALL: f32 = 172.0;
/// The height of the row of statistics.
pub const STATS: f32 = 84.0;
/// The width of the side column.
pub const SIDE: f32 = 272.0;
/// The height of the console's drawer under the trend.
pub const CONSOLE: f32 = 190.0;
/// The trend keeps at least this above the open drawer; with less room the drawer stays closed.
pub const MIN_TREND: f32 = 200.0;
/// From this page width on the page has the size step `Large`.
pub const LARGE_FROM: f32 = 1360.0;

/// The size step of the page: the height of the band and the size of its digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Large,
    Small,
}

/// The size step of a page that is `page_width` wide.
pub fn size(page_width: f32) -> Size {
    if page_width >= LARGE_FROM {
        Size::Large
    } else {
        Size::Small
    }
}

/// Where the regions of the page sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regions {
    /// The reading, across the top.
    pub band: Rect,
    pub stats: Rect,
    pub trend: Rect,
    pub side: Rect,
    /// The console's drawer under the trend, left of the side column; none while it is closed or
    /// the trend would keep less than `MIN_TREND`.
    pub console: Option<Rect>,
}

/// The regions of `page`. The band spans the top in the height of the size step, the side column
/// the right below it; left of the side column, from the top, the statistics and the trend.
/// In a page too small for all of it each size is cut to what is left; nothing is negative. With
/// `console_open` the console takes the bottom `CONSOLE` of the trend if the trend keeps
/// `MIN_TREND`.
pub fn regions(page: Rect, console_open: bool) -> Regions {
    let height = page.height().max(0.0);
    let width = page.width().max(0.0);
    let right = page.left() + width;
    let bottom = page.top() + height;

    let band_height = match size(width) {
        Size::Large => BAND_LARGE,
        Size::Small => BAND_SMALL,
    };
    let body_top = page.top() + band_height.min(height);
    let band = Rect::from_min_max(page.min, Pos2::new(right, body_top));

    let column_right = right - SIDE.min(width);
    let side = Rect::from_min_max(Pos2::new(column_right, body_top), Pos2::new(right, bottom));

    let stats_bottom = body_top + STATS.min(bottom - body_top);
    let column = |top: f32, bottom: f32| {
        Rect::from_min_max(Pos2::new(page.left(), top), Pos2::new(column_right, bottom))
    };

    let console_top = bottom - CONSOLE;
    let console = (console_open && console_top - stats_bottom >= MIN_TREND)
        .then(|| column(console_top, bottom));
    let trend_bottom = console.map_or(bottom, |console| console.top());

    Regions {
        band,
        stats: column(body_top, stats_bottom),
        trend: column(stats_bottom, trend_bottom),
        side,
        console,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect};

    use super::*;

    /// The page of a window: what the tab bar (52 px) and the status bar (24 px) leave.
    fn page(width: f32, height: f32) -> Rect {
        Rect::from_min_max(Pos2::new(0.0, 52.0), Pos2::new(width, height - 24.0))
    }
    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom))
    }

    #[test]
    fn regions_at_1440_and_at_the_smallest() {
        let r = regions(page(1440.0, 900.0), false);
        assert_eq!(size(1440.0), Size::Large);
        assert_eq!(r.band, rect(0.0, 52.0, 1440.0, 256.0));
        assert_eq!(r.side, rect(1168.0, 256.0, 1440.0, 876.0));
        assert_eq!(r.stats, rect(0.0, 256.0, 1168.0, 340.0));
        assert_eq!(r.trend, rect(0.0, 340.0, 1168.0, 876.0));
        assert_eq!(r.console, None);
        // The console open: the bottom of the trend.
        let open = regions(page(1440.0, 900.0), true);
        assert_eq!(open.console, Some(rect(0.0, 686.0, 1168.0, 876.0)));
        assert_eq!(open.trend, rect(0.0, 340.0, 1168.0, 686.0));
        assert_eq!(
            (open.band, open.stats, open.side),
            (r.band, r.stats, r.side)
        );
        let r = regions(page(1200.0, 740.0), false);
        assert_eq!(
            (size(1200.0), size(1359.0), size(1360.0)),
            (Size::Small, Size::Small, Size::Large)
        );
        assert_eq!(r.band, rect(0.0, 52.0, 1200.0, 224.0));
        assert_eq!(r.side, rect(928.0, 224.0, 1200.0, 716.0));
        assert_eq!(r.stats, rect(0.0, 224.0, 928.0, 308.0));
        assert_eq!(r.trend, rect(0.0, 308.0, 928.0, 716.0));
        assert_eq!(r.console, None);
        let open = regions(page(1200.0, 740.0), true);
        assert_eq!(open.console, Some(rect(0.0, 526.0, 928.0, 716.0)));
        assert_eq!(open.trend, rect(0.0, 308.0, 928.0, 526.0));
        assert_eq!(
            (open.band, open.stats, open.side),
            (r.band, r.stats, r.side)
        );
    }

    #[test]
    fn multimeter_regions_never_overlap_or_leave_the_page() {
        for (width, height) in [
            (1200.0, 740.0),
            (1280.0, 800.0),
            (1440.0, 900.0),
            (1920.0, 1080.0),
            (900.0, 500.0),
            (308.0, 200.0),
            (120.0, 90.0),
        ] {
            for open in [false, true] {
                let page = page(width, height);
                let r = regions(page, open);
                // At 900x500 and below the trend has no room for the console.
                let room = width > 900.0;
                assert_eq!(r.console.is_some(), open && room, "{width}x{height} {open}");
                if let Some(console) = r.console {
                    assert_eq!(console.height(), CONSOLE);
                    assert!(r.trend.height() >= MIN_TREND, "{width}x{height}");
                }
                let mut all = vec![r.band, r.stats, r.trend, r.side];
                all.extend(r.console);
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
    }
}
