//! A popup's rows coming in one after another (DECISIONS D116): its layout taken apart into
//! the panel behind and what is on it, and that into bands from top to bottom, which the
//! compositor moves on their own. Pure; [`crate::render::WindowSurface::cascade`] plays it.

use crate::node::{Draw, Layout};

/// How far below its place a row starts (DIPs), and how long it takes to get there (seconds).
pub const RISE: f32 = 16.0;
pub const ROW_SECONDS: f32 = 0.34;
/// How much later than the one above it each row starts, and the first after the panel.
pub const STEP: f32 = 0.032;
pub const FIRST: f32 = 0.03;
/// From this row on they come together, so a long list is not waited for.
pub const MOST_STEPS: usize = 8;

/// When row `i` starts, in seconds.
pub fn delay(i: usize) -> f32 {
    FIRST + STEP * i.min(MOST_STEPS) as f32
}

/// The panel behind and what is on it, when `layout` begins with a panel as large as itself.
pub fn split(layout: &Layout) -> Option<(Layout, Layout)> {
    /// Rounding of the layout.
    const SLACK: f32 = 0.5;
    let (first, rest) = layout.draws.split_first()?;
    let r = first.rect();
    let covers =
        r.x <= SLACK && r.y <= SLACK && r.right() >= layout.size.w - SLACK && r.bottom() >= layout.size.h - SLACK;
    if !matches!(first, Draw::Panel { .. }) || !covers || rest.is_empty() {
        return None;
    }
    let of = |draws: Vec<Draw>| Layout {
        size: layout.size,
        draws,
        hits: Vec::new(),
    };
    Some((of(vec![first.clone()]), of(rest.to_vec())))
}

/// The rows of `content` as bands (top, bottom; DIPs) that together cover its whole height:
/// what overlaps from top to bottom stays in one band, and bands meet halfway between rows.
pub fn bands(content: &Layout) -> Vec<(f32, f32)> {
    let mut spans: Vec<(f32, f32)> = content
        .draws
        .iter()
        .map(|d| (d.rect().y, d.rect().bottom()))
        .filter(|(top, bottom)| bottom > top)
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rows: Vec<(f32, f32)> = Vec::new();
    for (top, bottom) in spans {
        match rows.last_mut() {
            Some(last) if top < last.1 => last.1 = last.1.max(bottom),
            _ => rows.push((top, bottom)),
        }
    }
    let count = rows.len();
    (0..count)
        .map(|i| {
            let top = if i == 0 { 0.0 } else { (rows[i - 1].1 + rows[i].0) / 2.0 };
            let bottom = if i + 1 == count {
                content.size.h
            } else {
                (rows[i].1 + rows[i + 1].0) / 2.0
            };
            (top, bottom)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases: a layout without a panel behind it, an empty panel, rows side by side,
    //! rows that touch, a line of no height, and a list longer than the steps.
    use super::*;
    use crate::geom::{Rect, Size};
    use crate::node::{Paint, Role};

    fn panel(x: f32, y: f32, w: f32, h: f32) -> Draw {
        Draw::Panel {
            rect: Rect::new(x, y, w, h),
            paint: Paint {
                fill: Role::Surface,
                border: None,
                radius: 0.0,
            },
        }
    }

    fn layout(draws: Vec<Draw>) -> Layout {
        Layout {
            size: Size { w: 100.0, h: 90.0 },
            draws,
            hits: Vec::new(),
        }
    }

    #[test]
    fn the_panel_behind_is_told_from_what_is_on_it() {
        let whole = panel(0.0, 0.0, 100.0, 90.0);
        let row = panel(10.0, 10.0, 80.0, 20.0);
        let (back, content) = split(&layout(vec![whole.clone(), row.clone()])).unwrap();
        assert_eq!((back.draws, content.draws), (vec![whole.clone()], vec![row.clone()]));
        assert_eq!(content.size, Size { w: 100.0, h: 90.0 });
        assert!(split(&layout(vec![row.clone(), whole.clone()])).is_none());
        assert!(split(&layout(vec![whole])).is_none());
        assert!(split(&Layout::default()).is_none());
    }

    #[test]
    fn the_bands_cover_everything_and_keep_what_is_side_by_side_together() {
        let content = layout(vec![
            // Out of order, two side by side of unequal height, one of no height.
            panel(0.0, 60.0, 100.0, 20.0),
            panel(0.0, 10.0, 40.0, 20.0),
            panel(50.0, 15.0, 40.0, 25.0),
            panel(0.0, 50.0, 100.0, 0.0),
        ]);
        assert_eq!(bands(&content), vec![(0.0, 50.0), (50.0, 90.0)]);
        // Rows that touch are still two.
        let touching = layout(vec![panel(0.0, 0.0, 9.0, 30.0), panel(0.0, 30.0, 9.0, 30.0)]);
        assert_eq!(bands(&touching), vec![(0.0, 30.0), (30.0, 90.0)]);
        assert!(bands(&Layout::default()).is_empty());
    }

    #[test]
    fn a_long_list_is_all_there_within_the_time_of_its_first_rows() {
        assert_eq!(delay(0), FIRST);
        assert!(delay(1) > delay(0));
        assert_eq!(delay(MOST_STEPS), delay(100));
        const { assert!(FIRST + STEP * MOST_STEPS as f32 + ROW_SECONDS < 0.7) };
    }
}
