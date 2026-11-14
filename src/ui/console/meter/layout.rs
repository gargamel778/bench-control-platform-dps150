//! Regions, readout columns and the size step of the meter page (pure).

use eframe::egui::{Pos2, Rect};

pub const HEADER: f32 = 44.0;
pub const SIDE: f32 = 340.0;
pub const READOUTS_LARGE: f32 = 110.0;
pub const READOUTS_SMALL: f32 = 98.0;
/// From this page width on the page has the size step `Large`.
pub const LARGE_FROM: f32 = 1360.0;
pub const EXTRA_WIDTH: f32 = 186.0;

/// The size step of the readouts: digit sizes and the heights that follow from them.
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
    pub header: Rect,
    pub readouts: Rect,
    pub trend: Rect,
    pub side: Rect,
}

/// The regions of `page`. The header spans the top, the side column the right below it; left of
/// the side column, from the top, the readouts and the trend.
/// In a page too small for all of it each size is cut to what is left; nothing is negative.
pub fn regions(page: Rect) -> Regions {
    let height = page.height().max(0.0);
    let width = page.width().max(0.0);
    let right = page.left() + width;
    let bottom = page.top() + height;

    let body_top = page.top() + HEADER.min(height);
    let header = Rect::from_min_max(page.min, Pos2::new(right, body_top));

    let column_right = right - SIDE.min(width);
    let side = Rect::from_min_max(Pos2::new(column_right, body_top), Pos2::new(right, bottom));

    let readouts_height = match size(width) {
        Size::Large => READOUTS_LARGE,
        Size::Small => READOUTS_SMALL,
    };
    let readouts_bottom = body_top + readouts_height.min(bottom - body_top);
    let band = |top: f32, bottom: f32| {
        Rect::from_min_max(Pos2::new(page.left(), top), Pos2::new(column_right, bottom))
    };

    Regions {
        header,
        readouts: band(body_top, readouts_bottom),
        trend: band(readouts_bottom, bottom),
        side,
    }
}

/// Where the columns of the readouts sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub voltage: Rect,
    pub current: Rect,
    pub power: Rect,
    /// D+, D- and the temperature.
    pub extra: Rect,
}

/// The columns of `readouts`: Extra at the right; Voltage, Current and Power share the rest
/// equally. Each width is cut to what is left.
pub fn columns(readouts: Rect) -> Columns {
    let width = readouts.width().max(0.0);
    let left = readouts.left();
    let right = left + width;

    let extra_left = right - EXTRA_WIDTH.min(width);
    let third = (extra_left - left) / 3.0;
    let current_left = left + third;
    let power_left = left + 2.0 * third;
    let column = |from: f32, to: f32| {
        Rect::from_min_max(
            Pos2::new(from, readouts.top()),
            Pos2::new(to, readouts.bottom()),
        )
    };

    Columns {
        voltage: column(left, current_left),
        current: column(current_left, power_left),
        power: column(power_left, extra_left),
        extra: column(extra_left, right),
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
    /// Each side of `a` within 1e-3 of that of `b`.
    fn near_rect(a: Rect, b: Rect) -> bool {
        let near = |x: f32, y: f32| (x - y).abs() <= 1e-3;
        near(a.left(), b.left())
            && near(a.top(), b.top())
            && near(a.right(), b.right())
            && near(a.bottom(), b.bottom())
    }

    #[test]
    fn regions_and_columns_at_1360_and_at_the_smallest() {
        let r = regions(page(1360.0, 800.0));
        assert_eq!(size(1360.0), Size::Large);
        assert_eq!(r.header, rect(0.0, 52.0, 1360.0, 96.0));
        assert_eq!(r.side, rect(1020.0, 96.0, 1360.0, 776.0));
        assert_eq!(r.readouts, rect(0.0, 96.0, 1020.0, 206.0));
        assert_eq!(r.trend, rect(0.0, 206.0, 1020.0, 776.0));
        let c = columns(r.readouts);
        assert_eq!(c.voltage, rect(0.0, 96.0, 278.0, 206.0));
        assert_eq!(c.current, rect(278.0, 96.0, 556.0, 206.0));
        assert_eq!(c.power, rect(556.0, 96.0, 834.0, 206.0));
        assert_eq!(c.extra, rect(834.0, 96.0, 1020.0, 206.0));

        let r = regions(page(1200.0, 740.0));
        assert_eq!(size(1200.0), Size::Small);
        assert_eq!(size(1359.0), Size::Small);
        assert_eq!(r.side, rect(860.0, 96.0, 1200.0, 716.0));
        assert_eq!(r.readouts, rect(0.0, 96.0, 860.0, 194.0));
        assert_eq!(r.trend, rect(0.0, 194.0, 860.0, 716.0));
        let c = columns(r.readouts);
        assert!(near_rect(c.voltage, rect(0.0, 96.0, 224.6667, 194.0)));
        assert!(near_rect(c.power, rect(449.3333, 96.0, 674.0, 194.0)));
        assert_eq!(c.extra, rect(674.0, 96.0, 860.0, 194.0));
    }

    #[test]
    fn meter_regions_never_overlap_or_leave_the_page() {
        for (width, height) in [
            (1200.0, 740.0),
            (1280.0, 800.0),
            (1440.0, 900.0),
            (1920.0, 1080.0),
            (900.0, 500.0),
            (308.0, 200.0),
            (120.0, 90.0),
        ] {
            let page = page(width, height);
            let r = regions(page);
            let c = columns(r.readouts);
            let all = [r.header, r.readouts, r.trend, r.side];
            let cols = [c.voltage, c.current, c.power, c.extra];
            for set in [&all[..], &cols[..]] {
                for (index, a) in set.iter().enumerate() {
                    assert!(
                        a.width() >= 0.0 && a.height() >= 0.0,
                        "{width}x{height}: {a:?}"
                    );
                    assert!(
                        page.expand(0.01).contains_rect(*a),
                        "{width}x{height}: {a:?} leaves the page"
                    );
                    for b in &set[index + 1..] {
                        let overlap = a.intersect(*b);
                        assert!(
                            overlap.width() <= 0.01 || overlap.height() <= 0.01,
                            "{width}x{height}: {a:?} overlaps {b:?}"
                        );
                    }
                }
            }
            assert!(
                cols.iter()
                    .all(|col| r.readouts.expand(0.01).contains_rect(*col)),
                "{width}x{height}"
            );
        }
    }
}
