//! Regions and breakpoints of the supply pages (pure).

use eframe::egui::{Pos2, Rect};

pub const HEADER: f32 = 44.0;
pub const SIDE_WIDE: f32 = 380.0;
pub const SIDE_NARROW: f32 = 320.0;
/// From this page width on the side column is wide.
pub const SIDE_WIDE_FROM: f32 = 1360.0;
pub const READOUTS_LARGE: f32 = 198.0;
pub const READOUTS_SMALL: f32 = 178.0;
/// From this page width on the page has the size step `Large`.
pub const LARGE_FROM: f32 = 1440.0;
pub const MEMORY: f32 = 68.0;
pub const OUTPUT_WIDTH: f32 = 140.0;
pub const POWER_LARGE: f32 = 280.0;
pub const POWER_SMALL: f32 = 228.0;
/// The height of the sequence drawer under the trend.
pub const SEQUENCE: f32 = 190.0;
/// The trend keeps at least this above the open drawer; with less room the drawer stays closed.
pub const MIN_TREND: f32 = 160.0;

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
    pub memory: Rect,
    pub trend: Rect,
    pub side: Rect,
    /// The sequence drawer under the trend, left of the side column; none while it is closed or
    /// the trend would keep less than `MIN_TREND`.
    pub sequence: Option<Rect>,
}

/// The regions of `page`. The header spans the top, the side column the right below it; left of
/// the side column, from the top, the readouts, the memory strip and the trend.
/// In a page too small for all of it each size is cut to what is left; nothing is negative. With
/// `sequence_open` the sequence drawer takes the bottom `SEQUENCE` of the trend if the trend keeps
/// `MIN_TREND`.
pub fn regions(page: Rect, sequence_open: bool) -> Regions {
    let height = page.height().max(0.0);
    let width = page.width().max(0.0);
    let right = page.left() + width;
    let bottom = page.top() + height;

    let body_top = page.top() + HEADER.min(height);
    let header = Rect::from_min_max(page.min, Pos2::new(right, body_top));

    let side_width = if width >= SIDE_WIDE_FROM {
        SIDE_WIDE
    } else {
        SIDE_NARROW
    }
    .min(width);
    let column_right = right - side_width;
    let side = Rect::from_min_max(Pos2::new(column_right, body_top), Pos2::new(right, bottom));

    let readouts_height = match size(width) {
        Size::Large => READOUTS_LARGE,
        Size::Small => READOUTS_SMALL,
    };
    let readouts_bottom = body_top + readouts_height.min(bottom - body_top);
    let memory_bottom = readouts_bottom + MEMORY.min(bottom - readouts_bottom);
    let band = |top: f32, bottom: f32| {
        Rect::from_min_max(Pos2::new(page.left(), top), Pos2::new(column_right, bottom))
    };
    let sequence_top = bottom - SEQUENCE;
    let sequence = (sequence_open && sequence_top - memory_bottom >= MIN_TREND)
        .then(|| band(sequence_top, bottom));
    let trend_bottom = sequence.map_or(bottom, |sequence| sequence.top());

    Regions {
        header,
        readouts: band(body_top, readouts_bottom),
        memory: band(readouts_bottom, memory_bottom),
        trend: band(memory_bottom, trend_bottom),
        side,
        sequence,
    }
}

/// Where the columns of the readouts sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub voltage: Rect,
    pub current: Rect,
    pub power: Rect,
    pub output: Rect,
}

/// The columns of `readouts`: Output at the right, Power left of it, Voltage and Current share the
/// rest equally. Each width is cut to what is left.
pub fn columns(readouts: Rect, size: Size) -> Columns {
    let width = readouts.width().max(0.0);
    let left = readouts.left();
    let right = left + width;

    let output_left = right - OUTPUT_WIDTH.min(width);
    let power_width = match size {
        Size::Large => POWER_LARGE,
        Size::Small => POWER_SMALL,
    };
    let power_left = output_left - power_width.min(output_left - left);
    let current_left = left + (power_left - left) / 2.0;
    let column = |from: f32, to: f32| {
        Rect::from_min_max(
            Pos2::new(from, readouts.top()),
            Pos2::new(to, readouts.bottom()),
        )
    };

    Columns {
        voltage: column(left, current_left),
        current: column(current_left, power_left),
        power: column(power_left, output_left),
        output: column(output_left, right),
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
    fn regions_at_the_reference_size_and_at_the_smallest() {
        let r = regions(page(1440.0, 900.0), false);
        assert_eq!(r.header, rect(0.0, 52.0, 1440.0, 96.0));
        assert_eq!(r.side, rect(1060.0, 96.0, 1440.0, 876.0));
        assert_eq!(r.readouts, rect(0.0, 96.0, 1060.0, 294.0));
        assert_eq!(r.memory, rect(0.0, 294.0, 1060.0, 362.0));
        assert_eq!(r.trend, rect(0.0, 362.0, 1060.0, 876.0));
        assert_eq!(r.sequence, None);
        assert_eq!(size(1440.0), Size::Large);
        let c = columns(r.readouts, Size::Large);
        assert_eq!(c.voltage, rect(0.0, 96.0, 320.0, 294.0));
        assert_eq!(c.current, rect(320.0, 96.0, 640.0, 294.0));
        assert_eq!(c.power, rect(640.0, 96.0, 920.0, 294.0));
        assert_eq!(c.output, rect(920.0, 96.0, 1060.0, 294.0));
        // The sequence drawer open: the bottom of the trend.
        let open = regions(page(1440.0, 900.0), true);
        assert_eq!(open.sequence, Some(rect(0.0, 686.0, 1060.0, 876.0)));
        assert_eq!(open.trend, rect(0.0, 362.0, 1060.0, 686.0));
        assert_eq!(
            (open.header, open.readouts, open.memory, open.side),
            (r.header, r.readouts, r.memory, r.side)
        );

        let r = regions(page(1200.0, 740.0), false);
        assert_eq!(size(1200.0), Size::Small);
        assert_eq!(r.side, rect(880.0, 96.0, 1200.0, 716.0));
        assert_eq!(r.readouts, rect(0.0, 96.0, 880.0, 274.0));
        assert_eq!(r.memory, rect(0.0, 274.0, 880.0, 342.0));
        assert_eq!(r.trend, rect(0.0, 342.0, 880.0, 716.0));
        let c = columns(r.readouts, Size::Small);
        assert_eq!(c.voltage, rect(0.0, 96.0, 256.0, 274.0));
        assert_eq!(c.current, rect(256.0, 96.0, 512.0, 274.0));
        assert_eq!(c.power, rect(512.0, 96.0, 740.0, 274.0));
        assert_eq!(c.output, rect(740.0, 96.0, 880.0, 274.0));
        let open = regions(page(1200.0, 740.0), true);
        assert_eq!(open.sequence, Some(rect(0.0, 526.0, 880.0, 716.0)));
        assert_eq!(open.trend, rect(0.0, 342.0, 880.0, 526.0));
        // Too low a window: the drawer stays closed and the trend keeps its room.
        let low = regions(page(1200.0, 600.0), true);
        assert_eq!(low.sequence, None);
        assert_eq!(low.trend, regions(page(1200.0, 600.0), false).trend);

        assert_eq!(size(1439.0), Size::Small);
        assert_eq!(regions(page(1360.0, 900.0), false).side.width(), 380.0);
        assert_eq!(regions(page(1359.0, 900.0), false).side.width(), 320.0);
    }

    #[test]
    fn regions_never_overlap_or_leave_the_page() {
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
            let r = regions(page, false);
            let c = columns(r.readouts, size(width));
            let all = [r.header, r.readouts, r.memory, r.trend, r.side];
            let open = regions(page, true);
            let mut with_drawer = vec![open.header, open.readouts, open.memory, open.trend];
            with_drawer.extend([open.side].into_iter().chain(open.sequence));
            if let Some(sequence) = open.sequence {
                assert!(open.trend.height() >= MIN_TREND, "{width}x{height}");
                assert_eq!(sequence.height(), SEQUENCE, "{width}x{height}");
            }
            let cols = [c.voltage, c.current, c.power, c.output];
            for set in [&all[..], &with_drawer[..], &cols[..]] {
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
