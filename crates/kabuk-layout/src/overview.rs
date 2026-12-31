//! The overview (DECISIONS D34, D123): on the monitor the user looks at, a column per
//! monitor with the windows of its workspace on screen laid out as Windows' Task View lays
//! them, and a strip of the workspaces along the bottom, each a small picture of the whole
//! desk. A window dragged onto another monitor's column or onto a workspace goes there.
//! Pure.

use crate::desk::Toward;
use crate::Rect;

/// `area` cut into a column per monitor, `gap` apart, each as wide as its share of
/// `widths` (the monitors' widths), so a wide monitor gets a wide column. The last one
/// takes what rounding leaves.
pub fn columns(widths: &[i32], area: Rect, gap: i32) -> Vec<Rect> {
    let n = widths.len();
    if n == 0 {
        return Vec::new();
    }
    let free = (area.w - gap * (n as i32 - 1)).max(0);
    let total: i64 = widths.iter().map(|w| i64::from((*w).max(1))).sum();
    let mut x = area.x;
    let mut out = Vec::with_capacity(n);
    for (i, w) in widths.iter().enumerate() {
        let wide = if i + 1 == n {
            (area.right() - x).max(0)
        } else {
            (i64::from(free) * i64::from((*w).max(1)) / total) as i32
        };
        out.push(Rect {
            x,
            y: area.y,
            w: wide,
            h: area.h,
        });
        x += wide + gap;
    }
    out
}

/// The windows' places in a column (`area`), as Task View lays them: in rows, in their
/// order, every window scaled by the same amount so their sizes stay as they are to each
/// other, each with `title` pixels above it for its icon and title. The number of rows is
/// the one that shows them largest; they are never drawn larger than `most` times their
/// size. Rows and the whole are centred.
pub fn arrange(sizes: &[(i32, i32)], area: Rect, gap: i32, title: i32, most: f64) -> Vec<Rect> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let sizes: Vec<(f64, f64)> = sizes
        .iter()
        .map(|&(w, h)| (f64::from(w.max(1)), f64::from(h.max(1))))
        .collect();
    let rows_of = |r: usize| -> Vec<std::ops::Range<usize>> {
        let per = n.div_ceil(r);
        (0..r)
            .map(|k| (k * per).min(n)..((k + 1) * per).min(n))
            .filter(|x| !x.is_empty())
            .collect()
    };
    let scale_of = |rows: &[std::ops::Range<usize>]| -> f64 {
        let across = rows
            .iter()
            .map(|row| {
                let free = f64::from(area.w - gap * (row.len() as i32 + 1));
                free / sizes[row.clone()].iter().map(|s| s.0).sum::<f64>()
            })
            .fold(f64::INFINITY, f64::min);
        let r = rows.len() as i32;
        let free = f64::from(area.h - gap * (r + 1) - title * r);
        let tall: f64 = rows
            .iter()
            .map(|row| sizes[row.clone()].iter().map(|s| s.1).fold(0.0, f64::max))
            .sum();
        across.min(free / tall).min(most).max(0.0)
    };
    // The fewest rows among those that show the windows largest.
    let (rows, scale) = (1..=n)
        .map(|r| {
            let rows = rows_of(r);
            let s = scale_of(&rows);
            (rows, s)
        })
        .fold(
            (Vec::new(), -1.0),
            |best, next| if next.1 > best.1 + 1e-9 { next } else { best },
        );
    let heights: Vec<f64> = rows
        .iter()
        .map(|row| sizes[row.clone()].iter().map(|s| s.1).fold(0.0, f64::max) * scale)
        .collect();
    let total =
        heights.iter().sum::<f64>() + f64::from(title) * rows.len() as f64 + f64::from(gap) * (rows.len() as f64 - 1.0);
    let mut y = f64::from(area.y) + (f64::from(area.h) - total) / 2.0;
    let mut out = vec![Rect::default(); n];
    for (row, height) in rows.iter().zip(&heights) {
        let wide =
            sizes[row.clone()].iter().map(|s| s.0 * scale).sum::<f64>() + f64::from(gap) * (row.len() as f64 - 1.0);
        let mut x = f64::from(area.x) + (f64::from(area.w) - wide) / 2.0;
        let top = y + f64::from(title);
        for i in row.clone() {
            let (w, h) = (sizes[i].0 * scale, sizes[i].1 * scale);
            out[i] = Rect {
                x: x.round() as i32,
                y: (top + (height - h) / 2.0).round() as i32,
                w: w.floor() as i32,
                h: h.floor() as i32,
            };
            x += w + f64::from(gap);
        }
        y = top + height + f64::from(gap);
    }
    out
}

/// The workspaces' cells along the strip (`area`), `gap` apart and centred, each `height`
/// tall and of the desk's `shape` (its width and height); narrower and lower when that
/// many do not fit across.
pub fn strip(n: usize, shape: (i32, i32), area: Rect, height: i32, gap: i32) -> Vec<Rect> {
    if n == 0 {
        return Vec::new();
    }
    let ratio = f64::from(shape.0.max(1)) / f64::from(shape.1.max(1));
    let mut h = f64::from(height.min(area.h).max(0));
    let mut w = h * ratio;
    let free = f64::from(area.w - gap * (n as i32 + 1)).max(0.0);
    if w * n as f64 > free {
        w = free / n as f64;
        h = w / ratio;
    }
    let (w, h) = (w.floor() as i32, h.floor() as i32);
    let wide = w * n as i32 + gap * (n as i32 - 1);
    let x0 = area.x + (area.w - wide) / 2;
    let y = area.y + (area.h - h) / 2;
    (0..n as i32)
        .map(|i| Rect {
            x: x0 + i * (w + gap),
            y,
            w,
            h,
        })
        .collect()
}

/// `window` (in `area`) scaled into `cell`, which has the area's shape; a window reaching
/// past the area (a maximised one's frame) is cut to the cell, so it never covers what is
/// around the cell.
pub fn place_in(window: Rect, area: Rect, cell: Rect) -> Rect {
    let sx = f64::from(cell.w) / f64::from(area.w.max(1));
    let sy = f64::from(cell.h) / f64::from(area.h.max(1));
    let x = cell.x + (f64::from(window.x - area.x) * sx).round() as i32;
    let y = cell.y + (f64::from(window.y - area.y) * sy).round() as i32;
    let right = x + (f64::from(window.w) * sx).round() as i32;
    let bottom = y + (f64::from(window.h) * sy).round() as i32;
    let (x, y) = (x.max(cell.x), y.max(cell.y));
    Rect {
        x,
        y,
        w: (right.min(cell.right()) - x).max(0),
        h: (bottom.min(cell.bottom()) - y).max(0),
    }
}

/// The smallest rectangle round all of `rects` (the desk round its monitors).
pub fn bounds(rects: &[Rect]) -> Rect {
    let Some(first) = rects.first() else {
        return Rect::default();
    };
    let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.right(), first.bottom());
    for x in &rects[1..] {
        l = l.min(x.x);
        t = t.min(x.y);
        r = r.max(x.right());
        b = b.max(x.bottom());
    }
    Rect {
        x: l,
        y: t,
        w: r - l,
        h: b - t,
    }
}

/// The rectangle under a point, if any.
pub fn cell_at(cells: &[Rect], x: i32, y: i32) -> Option<usize> {
    cells
        .iter()
        .position(|c| x >= c.x && x < c.right() && y >= c.y && y < c.bottom())
}

/// What is under a point of the overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// A window's place (by its index).
    Window(usize),
    /// A monitor's column (by its index), off its windows.
    Monitor(usize),
    /// A workspace's cell, and the monitor of it under the point, if one is.
    Workspace { cell: usize, monitor: Option<usize> },
}

/// Where everything of an overview is, to find what a point is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// The windows' places, with their titles above them.
    pub windows: Vec<Rect>,
    /// The column each window is in.
    pub window_columns: Vec<usize>,
    pub columns: Vec<Rect>,
    pub cells: Vec<Rect>,
    /// The monitors in each cell, in the columns' order.
    pub cell_monitors: Vec<Vec<Rect>>,
}

impl Map {
    /// What is at a point: a window first, then a workspace's cell, then a column.
    pub fn at(&self, x: i32, y: i32) -> Option<Spot> {
        if let Some(i) = cell_at(&self.windows, x, y) {
            return Some(Spot::Window(i));
        }
        if let Some(cell) = cell_at(&self.cells, x, y) {
            let monitor = self.cell_monitors.get(cell).and_then(|ms| cell_at(ms, x, y));
            return Some(Spot::Workspace { cell, monitor });
        }
        cell_at(&self.columns, x, y).map(Spot::Monitor)
    }

    /// What a dragged window would be dropped on at a point: a window stands for its
    /// monitor.
    pub fn drop_at(&self, x: i32, y: i32) -> Option<Spot> {
        match self.at(x, y)? {
            Spot::Window(i) => self.window_columns.get(i).map(|c| Spot::Monitor(*c)),
            other => Some(other),
        }
    }
}

/// Where a window of monitor `from` (its column) on workspace `on` goes when dropped on
/// `spot`: a monitor (a column) and a workspace's number. A monitor's column takes it to
/// the workspace on screen there (`active`, by column); a workspace's cell to that
/// workspace (`numbers`, by cell), on the monitor of the cell it was dropped on, else on
/// its own. None where it already is or on a window.
pub fn destination(spot: Spot, from: usize, on: u32, active: &[u32], numbers: &[u32]) -> Option<(usize, u32)> {
    let to = match spot {
        Spot::Window(_) => return None,
        Spot::Monitor(m) => (m, *active.get(m)?),
        Spot::Workspace { cell, monitor } => (monitor.unwrap_or(from), *numbers.get(cell)?),
    };
    (to != (from, on)).then_some(to)
}

/// The rectangle an arrow key goes to from `from`: the nearest one whose middle lies that
/// way, a step across counting twice a step along. None past the edge.
pub fn nearest(rects: &[Rect], from: usize, toward: Toward) -> Option<usize> {
    let mid = |r: &Rect| (2 * r.x + r.w, 2 * r.y + r.h);
    let (fx, fy) = mid(rects.get(from)?);
    rects
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != from)
        .filter_map(|(i, r)| {
            let (x, y) = mid(r);
            let (dx, dy) = (x - fx, y - fy);
            let (along, across) = match toward {
                Toward::Left => (-dx, dy),
                Toward::Right => (dx, dy),
                Toward::Up => (-dy, dx),
                Toward::Down => (dy, dx),
            };
            (along > 0).then_some((i, i64::from(along) + 2 * i64::from(across.abs())))
        })
        .min_by_key(|(_, d)| *d)
        .map(|(i, _)| i)
}

/// The cell an arrow key selects from cell `from` among `n` cells laid `cols` to a row
/// (a grid of the popups' entries): Left and Right go in reading order (onto the row
/// before or after), Up and Down a row, Down onto a shorter last row its last cell. `None`
/// past the ends.
pub fn step(n: usize, cols: usize, from: usize, toward: Toward) -> Option<usize> {
    if n == 0 || cols == 0 || from >= n {
        return None;
    }
    let last_row = (n - 1) / cols;
    match toward {
        Toward::Left => from.checked_sub(1),
        Toward::Right => (from + 1 < n).then_some(from + 1),
        Toward::Up => from.checked_sub(cols),
        Toward::Down => (from / cols < last_row).then(|| (from + cols).min(n - 1)),
    }
}

/// Where a window flying from `from` to `to` is when `u` (0-1, eased by the caller) of
/// the way is done.
pub fn flying(from: Rect, to: Rect, u: f32) -> Rect {
    let u = f64::from(u.clamp(0.0, 1.0));
    let at = |a: i32, b: i32| a + (f64::from(b - a) * u).round() as i32;
    Rect {
        x: at(from.x, to.x),
        y: at(from.y, to.y),
        w: at(from.w, to.w),
        h: at(from.h, to.h),
    }
}

/// `r` made to fit inside `most` × `most` keeping its shape (never larger), its middle
/// where `r`'s was: a window lifted to be dragged.
pub fn lifted(r: Rect, most: i32) -> Rect {
    let side = f64::from(r.w.max(r.h).max(1));
    let s = (f64::from(most.max(1)) / side).min(1.0);
    let (w, h) = ((f64::from(r.w) * s).round() as i32, (f64::from(r.h) * s).round() as i32);
    Rect {
        x: r.x + (r.w - w) / 2,
        y: r.y + (r.h - h) / 2,
        w,
        h,
    }
}

/// `r` shrunk to `share` of its size round its middle (a window going into a cell).
pub fn shrunk(r: Rect, share: f64) -> Rect {
    let s = share.clamp(0.0, 1.0);
    let (w, h) = ((f64::from(r.w) * s).round() as i32, (f64::from(r.h) * s).round() as i32);
    Rect {
        x: r.x + (r.w - w) / 2,
        y: r.y + (r.h - h) / 2,
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: no monitors, one, unequal ones; no windows, one, many, a tall and a
    //! wide one, one smaller than its place; a strip that fits and one that does not; a
    //! point on a window, on a cell's monitor, between monitors in a cell, on a column's
    //! empty part, on nothing; drops where the window is, onto each monitor and each
    //! workspace; arrow keys every way and past the edges; flights past either end.
    use super::*;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        w: 2000,
        h: 1000,
    };

    fn inside_apart(rs: &[Rect], area: Rect) {
        for (i, a) in rs.iter().enumerate() {
            assert!(area.contains(a), "{a:?} outside {area:?}");
            for b in &rs[i + 1..] {
                assert!(!a.intersects(b), "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn columns_share_the_width_as_the_monitors_do() {
        assert!(columns(&[], AREA, 20).is_empty());
        assert_eq!(columns(&[1920], AREA, 20), vec![AREA]);
        let cs = columns(&[2560, 1280], AREA, 20);
        assert_eq!(cs.len(), 2);
        inside_apart(&cs, AREA);
        // Two thirds and a third of what the gap leaves; the last one reaches the edge.
        assert_eq!(
            cs[0],
            Rect {
                x: 0,
                y: 0,
                w: 1320,
                h: 1000
            }
        );
        assert_eq!(
            cs[1],
            Rect {
                x: 1340,
                y: 0,
                w: 660,
                h: 1000
            }
        );
        // A monitor that says it is 0 wide still gets a column.
        let odd = columns(&[0, 1000], AREA, 20);
        assert!(odd[0].w > 0 && odd[1].right() == AREA.right(), "{odd:?}");
    }

    #[test]
    fn windows_are_arranged_large_in_their_order_and_never_overlap() {
        assert!(arrange(&[], AREA, 20, 30, 1.0).is_empty());
        // One window, larger than the column: as large as fits, with its title above it.
        let one = arrange(&[(4000, 2000)], AREA, 20, 30, 1.0);
        assert_eq!(one.len(), 1);
        assert!(one[0].y >= 20 + 30, "{one:?}");
        assert!(AREA.contains(&one[0]));
        assert!((f64::from(one[0].w) / f64::from(one[0].h) - 2.0).abs() < 0.02);
        // One smaller than its place is never blown up past `most`.
        let small = arrange(&[(400, 300)], AREA, 20, 30, 1.0);
        assert_eq!((small[0].w, small[0].h), (400, 300));
        // Centred.
        assert_eq!(small[0].x, 800);
        for n in 2..=12 {
            let sizes: Vec<(i32, i32)> = (0..n).map(|i| (800 + 100 * (i % 3), 600)).collect();
            let rs = arrange(&sizes, AREA, 20, 30, 1.0);
            assert_eq!(rs.len(), n as usize);
            // Room for each one's title between it and the one above.
            let titled: Vec<Rect> = rs
                .iter()
                .map(|r| Rect {
                    y: r.y - 30,
                    h: r.h + 30,
                    ..*r
                })
                .collect();
            inside_apart(&titled, AREA);
            // Read in order: row by row, left to right.
            for w in rs.windows(2) {
                assert!(w[1].y > w[0].y || (w[1].y == w[0].y && w[1].x > w[0].x), "{rs:?}");
            }
        }
    }

    #[test]
    fn the_rows_are_the_ones_that_show_the_windows_largest() {
        // Four wide windows in a wide column: two rows of two beat one row of four.
        let rs = arrange(&[(1600, 900); 4], AREA, 20, 30, 1.0);
        let rows: std::collections::BTreeSet<i32> = rs.iter().map(|r| r.y).collect();
        assert_eq!(rows.len(), 2, "{rs:?}");
        // Two tall ones side by side, not one over the other.
        let tall = arrange(&[(500, 1400); 2], AREA, 20, 30, 1.0);
        assert_eq!(tall[0].y, tall[1].y);
        // Same scale for all: a window twice as wide is drawn twice as wide.
        let mixed = arrange(&[(1000, 500), (500, 500)], AREA, 20, 30, 1.0);
        assert!((mixed[0].w - 2 * mixed[1].w).abs() <= 1, "{mixed:?}");
    }

    #[test]
    fn the_strip_holds_the_workspaces_in_the_desks_shape() {
        let band = Rect {
            x: 0,
            y: 800,
            w: 2000,
            h: 200,
        };
        assert!(strip(0, (3840, 1080), band, 150, 20).is_empty());
        let four = strip(4, (3840, 1080), band, 100, 20);
        assert_eq!(four.len(), 4);
        inside_apart(&four, band);
        assert!(four.iter().all(|c| c.h == 100 && (c.w - 355).abs() <= 1), "{four:?}");
        // Centred across.
        assert_eq!(four[0].x - band.x, band.right() - four[3].right());
        // Too many to fit: narrower and lower, still in the shape.
        let many = strip(9, (3840, 1080), band, 100, 20);
        inside_apart(&many, band);
        assert!(many[0].h < 100);
        assert!((f64::from(many[0].w) / f64::from(many[0].h) - 3840.0 / 1080.0).abs() < 0.05);
    }

    #[test]
    fn the_desk_is_bounded_round_its_monitors() {
        assert_eq!(bounds(&[]), Rect::default());
        let left = Rect {
            x: -1920,
            y: 200,
            w: 1920,
            h: 1080,
        };
        let main = Rect {
            x: 0,
            y: 0,
            w: 2560,
            h: 1440,
        };
        assert_eq!(
            bounds(&[main, left]),
            Rect {
                x: -1920,
                y: 0,
                w: 4480,
                h: 1440
            }
        );
    }

    fn map() -> Map {
        Map {
            windows: vec![
                Rect {
                    x: 100,
                    y: 100,
                    w: 300,
                    h: 200,
                },
                Rect {
                    x: 1100,
                    y: 100,
                    w: 300,
                    h: 200,
                },
            ],
            window_columns: vec![0, 1],
            columns: vec![
                Rect {
                    x: 0,
                    y: 0,
                    w: 990,
                    h: 780,
                },
                Rect {
                    x: 1010,
                    y: 0,
                    w: 990,
                    h: 780,
                },
            ],
            cells: vec![
                Rect {
                    x: 400,
                    y: 820,
                    w: 400,
                    h: 120,
                },
                Rect {
                    x: 820,
                    y: 820,
                    w: 400,
                    h: 120,
                },
            ],
            cell_monitors: vec![
                vec![
                    Rect {
                        x: 400,
                        y: 820,
                        w: 190,
                        h: 120,
                    },
                    Rect {
                        x: 610,
                        y: 820,
                        w: 190,
                        h: 120,
                    },
                ],
                vec![
                    Rect {
                        x: 820,
                        y: 820,
                        w: 190,
                        h: 120,
                    },
                    Rect {
                        x: 1030,
                        y: 820,
                        w: 190,
                        h: 120,
                    },
                ],
            ],
        }
    }

    #[test]
    fn a_point_finds_what_it_is_on() {
        let m = map();
        assert_eq!(m.at(150, 150), Some(Spot::Window(0)));
        assert_eq!(m.at(1200, 150), Some(Spot::Window(1)));
        assert_eq!(m.at(500, 500), Some(Spot::Monitor(0)), "a column off its windows");
        assert_eq!(m.at(1500, 600), Some(Spot::Monitor(1)));
        assert_eq!(
            m.at(450, 850),
            Some(Spot::Workspace {
                cell: 0,
                monitor: Some(0)
            })
        );
        assert_eq!(
            m.at(1100, 850),
            Some(Spot::Workspace {
                cell: 1,
                monitor: Some(1)
            })
        );
        assert_eq!(
            m.at(600, 850),
            Some(Spot::Workspace { cell: 0, monitor: None }),
            "between its monitors"
        );
        assert_eq!(m.at(100, 900), None, "beside the strip");
        assert_eq!(m.at(1000, 300), None, "between the columns");
        // A window dropped on another window lands on that one's monitor.
        assert_eq!(m.drop_at(1200, 150), Some(Spot::Monitor(1)));
        assert_eq!(m.drop_at(450, 850), m.at(450, 850));
    }

    #[test]
    fn a_drop_says_which_monitor_and_workspace() {
        let active = [2, 2];
        let numbers = [1, 2, 3];
        // From monitor 0, workspace 2.
        let to = |s| destination(s, 0, 2, &active, &numbers);
        assert_eq!(to(Spot::Monitor(0)), None, "where it is");
        assert_eq!(to(Spot::Monitor(1)), Some((1, 2)));
        assert_eq!(
            to(Spot::Workspace { cell: 0, monitor: None }),
            Some((0, 1)),
            "its own monitor"
        );
        assert_eq!(
            to(Spot::Workspace {
                cell: 0,
                monitor: Some(1)
            }),
            Some((1, 1))
        );
        assert_eq!(to(Spot::Workspace { cell: 1, monitor: None }), None, "where it is");
        assert_eq!(
            to(Spot::Workspace {
                cell: 1,
                monitor: Some(1)
            }),
            Some((1, 2))
        );
        assert_eq!(to(Spot::Window(1)), None);
        assert_eq!(to(Spot::Monitor(7)), None, "a monitor not there");
        assert_eq!(to(Spot::Workspace { cell: 9, monitor: None }), None, "a cell not there");
    }

    #[test]
    fn arrow_keys_go_to_the_nearest_window_that_way() {
        // 0 1 2 / 3 _ 4, and 5 far right in another column.
        let r = |x, y| Rect { x, y, w: 100, h: 80 };
        let rs = [r(0, 0), r(150, 0), r(300, 0), r(0, 150), r(300, 150), r(900, 70)];
        assert_eq!(nearest(&rs, 0, Toward::Right), Some(1));
        // As near both ways down: the first.
        assert_eq!(nearest(&rs, 1, Toward::Down), Some(3));
        assert_eq!(nearest(&rs, 0, Toward::Down), Some(3));
        assert_eq!(nearest(&rs, 3, Toward::Up), Some(0));
        assert_eq!(nearest(&rs, 2, Toward::Right), Some(5), "into the next column");
        assert_eq!(nearest(&rs, 5, Toward::Left), Some(2), "the one least across");
        assert_eq!(nearest(&rs, 0, Toward::Left), None, "past the edge");
        assert_eq!(nearest(&rs, 0, Toward::Up), None);
        assert_eq!(nearest(&rs, 9, Toward::Up), None, "a window not there");
        assert_eq!(nearest(&[r(0, 0)], 0, Toward::Right), None, "alone");
    }

    #[test]
    fn arrow_keys_step_across_a_grid() {
        // 3 × 3: 0 1 2 / 3 4 5 / 6 7 8.
        let at = |from, t| step(9, 3, from, t);
        assert_eq!(at(4, Toward::Left), Some(3));
        assert_eq!(at(4, Toward::Right), Some(5));
        assert_eq!(at(4, Toward::Up), Some(1));
        assert_eq!(at(4, Toward::Down), Some(7));
        // Left and Right run on in reading order, onto the next row.
        assert_eq!(at(2, Toward::Right), Some(3));
        assert_eq!(at(3, Toward::Left), Some(2));
        assert_eq!(at(0, Toward::Left), None);
        assert_eq!(at(8, Toward::Right), None);
        assert_eq!(at(1, Toward::Up), None);
        assert_eq!(at(7, Toward::Down), None);
        // 5 in 3 × 2: 0 1 2 / 3 4. Down from 2 lands on the short row's last cell.
        assert_eq!(step(5, 3, 2, Toward::Down), Some(4));
        assert_eq!(step(5, 3, 4, Toward::Down), None);
        assert_eq!(step(5, 3, 4, Toward::Up), Some(1));
        assert_eq!(step(0, 0, 0, Toward::Right), None);
        assert_eq!(step(4, 2, 9, Toward::Left), None);
    }

    #[test]
    fn a_window_flies_from_its_place_into_its_slot() {
        let from = Rect {
            x: -100,
            y: 0,
            w: 1000,
            h: 800,
        };
        let to = Rect {
            x: 100,
            y: 50,
            w: 200,
            h: 160,
        };
        assert_eq!(flying(from, to, 0.0), from);
        assert_eq!(flying(from, to, 1.0), to);
        assert_eq!(
            flying(from, to, 0.5),
            Rect {
                x: 0,
                y: 25,
                w: 600,
                h: 480
            }
        );
        assert_eq!(flying(from, to, -1.0), from);
        assert_eq!(flying(from, to, 2.0), to);
    }

    #[test]
    fn a_lifted_window_fits_its_size_and_keeps_its_middle_and_shape() {
        let r = Rect {
            x: 100,
            y: 100,
            w: 800,
            h: 400,
        };
        let l = lifted(r, 200);
        assert_eq!((l.w, l.h), (200, 100));
        assert_eq!((l.x + l.w / 2, l.y + l.h / 2), (500, 300));
        // Never larger.
        assert_eq!(lifted(Rect { w: 100, h: 50, ..r }, 200), Rect { w: 100, h: 50, ..r });
        let s = shrunk(r, 0.5);
        assert_eq!(
            s,
            Rect {
                x: 300,
                y: 200,
                w: 400,
                h: 200
            }
        );
        assert_eq!(shrunk(r, 2.0), r);
    }

    /// Found by the user: a maximised window's frame reaches a few pixels past the work
    /// area, and its picture, scaled with it, covered the frame round its cell.
    #[test]
    fn a_window_past_the_area_stays_inside_its_cell() {
        let wide = Rect {
            x: 0,
            y: 65,
            w: 2560,
            h: 1315,
        };
        let cell = Rect {
            x: 100,
            y: 100,
            w: 1000,
            h: 514,
        };
        let past = Rect {
            x: wide.x - 8,
            y: wide.y - 7,
            w: wide.w + 16,
            h: wide.h + 15,
        };
        let placed = place_in(past, wide, cell);
        assert!(cell.contains(&placed), "{placed:?} outside {cell:?}");
        assert_eq!(place_in(wide, wide, cell), cell);
        let half = Rect { w: wide.w / 2, ..wide };
        assert_eq!(place_in(half, wide, cell), Rect { w: 500, ..cell });
    }
}
