//! A picture in memory, and what is done to it as a whole: cut, turned, masked by a
//! freeform outline, blurred, bordered.

use crate::select::Area;

/// Bytes of a pixel: blue, green, red, alpha.
pub const BPP: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Picture {
    /// `None` when the pixels are not exactly `w` × `h` of them, or there are none.
    pub fn new(w: u32, h: u32, px: Vec<u8>) -> Option<Picture> {
        let bytes = (w as usize).checked_mul(h as usize)?.checked_mul(BPP)?;
        (bytes > 0 && px.len() == bytes).then_some(Picture { w, h, px })
    }

    pub fn area(&self) -> Area {
        Area::new(0, 0, self.w as i32, self.h as i32)
    }

    pub fn at(&self, x: u32, y: u32) -> [u8; BPP] {
        let i = self.index(x, y);
        [self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3]]
    }

    fn index(&self, x: u32, y: u32) -> usize {
        (y as usize * self.w as usize + x as usize) * BPP
    }

    pub fn row(&self, y: u32) -> &[u8] {
        let from = self.index(0, y);
        &self.px[from..from + self.w as usize * BPP]
    }

    /// The smallest part of `next`, a picture as large as this one, that holds every pixel
    /// further than `near` from this one's in some channel.
    pub fn changed(&self, next: &Picture, near: u8) -> Option<Area> {
        let row_len = self.w as usize * BPP;
        let far = |a: &[u8], b: &[u8]| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > near);
        let (mut left, mut right, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
        let rows = self.px.chunks_exact(row_len).zip(next.px.chunks_exact(row_len));
        for (y, (a, b)) in (0u32..).zip(rows).filter(|(_, (a, b))| a != b) {
            let mut at = (0u32..)
                .zip(a.chunks_exact(BPP).zip(b.chunks_exact(BPP)))
                .filter(|(_, (a, b))| far(a, b))
                .map(|(x, _)| x);
            let Some(first) = at.next() else { continue };
            left = left.min(first);
            right = right.max(at.last().unwrap_or(first));
            top = top.min(y);
            bottom = y;
        }
        (top <= bottom && left <= right).then(|| {
            Area::new(
                left as i32,
                top as i32,
                (right - left + 1) as i32,
                (bottom - top + 1) as i32,
            )
        })
    }

    /// The part inside `area`, as far as the picture goes; `None` when they do not meet.
    pub fn cut(&self, area: Area) -> Option<Picture> {
        let a = area.within(self.area())?;
        let mut px = Vec::with_capacity(a.w as usize * a.h as usize * BPP);
        for y in a.y..a.bottom() {
            let from = self.index(a.x as u32, y as u32);
            px.extend_from_slice(&self.px[from..from + a.w as usize * BPP]);
        }
        Picture::new(a.w as u32, a.h as u32, px)
    }

    /// Puts `part` over what is at `(x, y)`; it must fit there.
    pub fn put(&mut self, part: &Picture, (x, y): (i32, i32)) {
        for row in 0..part.h {
            let at = self.index(x as u32, y as u32 + row);
            self.px[at..at + part.w as usize * BPP].copy_from_slice(part.row(row));
        }
    }

    /// Turned clockwise by `quarters` × 90°.
    pub fn turned(&self, quarters: u32) -> Picture {
        let quarters = quarters % 4;
        let (w, h) = if quarters % 2 == 0 {
            (self.w, self.h)
        } else {
            (self.h, self.w)
        };
        let mut px = Vec::with_capacity(self.px.len());
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = match quarters {
                    0 => (x, y),
                    1 => (y, self.h - 1 - x),
                    2 => (self.w - 1 - x, self.h - 1 - y),
                    _ => (self.w - 1 - y, x),
                };
                px.extend_from_slice(&self.at(sx, sy));
            }
        }
        Picture { w, h, px }
    }

    /// Everything outside the closed `outline` (points on the picture) made transparent.
    pub fn masked(mut self, outline: &[(i32, i32)]) -> Picture {
        for y in 0..self.h {
            let inside = crossings(outline, y as f32 + 0.5);
            let mut inside = inside.chunks_exact(2).peekable();
            for x in 0..self.w {
                let at = x as f32 + 0.5;
                while inside.peek().is_some_and(|p| p[1] <= at) {
                    inside.next();
                }
                if !inside.peek().is_some_and(|p| p[0] <= at) {
                    let i = self.index(x, y);
                    self.px[i..i + BPP].fill(0);
                }
            }
        }
        self
    }

    /// The part inside `area` made unreadable: each `block` × `block` square becomes its
    /// average colour, then the squares are smoothed. The squares go first because a
    /// smoothed text alone can be recovered.
    pub fn blur(&mut self, area: Area, block: u32) {
        let Some(a) = area.within(self.area()) else { return };
        let block = block.max(2) as usize;
        let (w, h) = (a.w as usize, a.h as usize);
        let (cols, rows) = (w.div_ceil(block), h.div_ceil(block));
        let mut mean = vec![[0f32; 3]; cols * rows];
        for by in 0..rows {
            for bx in 0..cols {
                let mut sum = [0u64; 3];
                let (xs, ys) = (
                    bx * block..((bx + 1) * block).min(w),
                    by * block..((by + 1) * block).min(h),
                );
                let n = (xs.len() * ys.len()) as f32;
                for y in ys {
                    for x in xs.clone() {
                        let p = self.at(a.x as u32 + x as u32, a.y as u32 + y as u32);
                        (0..3).for_each(|c| sum[c] += u64::from(p[c]));
                    }
                }
                mean[by * cols + bx] = sum.map(|s| s as f32 / n);
            }
        }
        let near = |at: usize, count: usize| {
            let f = ((at as f32 + 0.5) / block as f32 - 0.5).clamp(0.0, (count - 1) as f32);
            let first = f as usize;
            (first, (first + 1).min(count - 1), f - first as f32)
        };
        for y in 0..h {
            let (y0, y1, fy) = near(y, rows);
            for x in 0..w {
                let (x0, x1, fx) = near(x, cols);
                let i = self.index(a.x as u32 + x as u32, a.y as u32 + y as u32);
                for c in 0..3 {
                    let top = mean[y0 * cols + x0][c] * (1.0 - fx) + mean[y0 * cols + x1][c] * fx;
                    let low = mean[y1 * cols + x0][c] * (1.0 - fx) + mean[y1 * cols + x1][c] * fx;
                    self.px[i + c] = (top * (1.0 - fy) + low * fy).round() as u8;
                }
            }
        }
    }

    /// With an outline of `width` pixels drawn over its edge.
    pub fn bordered(mut self, width: u32, bgr: [u8; 3]) -> Picture {
        for y in 0..self.h {
            for x in 0..self.w {
                let edge = x.min(y).min(self.w - 1 - x).min(self.h - 1 - y);
                if edge < width {
                    let i = self.index(x, y);
                    self.px[i..i + 3].copy_from_slice(&bgr);
                    self.px[i + 3] = u8::MAX;
                }
            }
        }
        self
    }
}

/// Where the closed outline crosses the line at height `y`, left to right.
fn crossings(outline: &[(i32, i32)], y: f32) -> Vec<f32> {
    let mut found: Vec<f32> = (0..outline.len())
        .filter_map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            let (ay, by) = (a.1 as f32, b.1 as f32);
            ((ay <= y) != (by <= y)).then_some(a.0 as f32 + (y - ay) / (by - ay) * (b.0 - a.0) as f32)
        })
        .collect();
    found.sort_by(f32::total_cmp);
    found
}

#[cfg(test)]
mod tests {
    //! Edge cases: pixels that do not fit the size, a cut past the edge and one outside,
    //! an odd picture turned, an outline of too few points, a blur wider than its area.
    use super::*;

    fn numbered(w: u32, h: u32) -> Picture {
        Picture::new(w, h, (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect()).unwrap()
    }

    fn blues(p: &Picture) -> Vec<u8> {
        p.px.chunks(BPP).map(|c| c[0]).collect()
    }

    #[test]
    fn a_picture_has_the_pixels_its_size_says() {
        assert!(Picture::new(2, 2, vec![0; 15]).is_none());
        assert!(Picture::new(0, 2, vec![]).is_none());
    }

    #[test]
    fn a_cut_stays_on_the_picture() {
        let p = numbered(3, 3);
        assert_eq!(blues(&p.cut(Area::new(1, 1, 9, 9)).unwrap()), [4, 5, 7, 8]);
        assert!(p.cut(Area::new(3, 0, 2, 2)).is_none());
    }

    #[test]
    fn a_picture_is_turned_clockwise() {
        let p = numbered(3, 2);
        let t = p.turned(1);
        assert_eq!((t.w, t.h), (2, 3));
        assert_eq!(blues(&t), [3, 0, 4, 1, 5, 2]);
        assert_eq!(blues(&p.turned(2)), [5, 4, 3, 2, 1, 0]);
        assert_eq!(p.turned(1).turned(3), p);
        assert_eq!(p.turned(4), p);
    }

    #[test]
    fn a_freeform_cut_keeps_only_what_is_inside() {
        let p = numbered(4, 4).masked(&[(1, 1), (3, 1), (3, 3), (1, 3)]);
        let kept: Vec<bool> = p.px.chunks(BPP).map(|c| c[3] != 0).collect();
        let want: Vec<bool> = (0..16)
            .map(|i| (1..3).contains(&(i % 4)) && (1..3).contains(&(i / 4)))
            .collect();
        assert_eq!(kept, want);
        assert!(numbered(2, 2).masked(&[(0, 0)]).px.iter().all(|&b| b == 0));
    }

    #[test]
    fn a_blur_leaves_no_detail_and_nothing_outside_it_changes() {
        let mut p = Picture::new(
            16,
            16,
            (0..256u32)
                .flat_map(|i| [((i + i / 16) % 2 * 255) as u8, 0, 0, 255])
                .collect(),
        )
        .unwrap();
        let before = p.clone();
        p.blur(Area::new(0, 0, 8, 16), 8);
        for y in 0..16 {
            for x in 0..16 {
                if x < 8 {
                    assert!((120..=135).contains(&p.at(x, y)[0]), "{x},{y}: {}", p.at(x, y)[0]);
                } else {
                    assert_eq!(p.at(x, y), before.at(x, y));
                }
            }
        }
        p.blur(Area::new(0, 0, 2, 2), 99);
    }

    #[test]
    fn an_outline_is_as_thick_as_asked() {
        let p = numbered(5, 5).bordered(1, [9, 9, 9]);
        assert_eq!(p.at(0, 2), [9, 9, 9, 255]);
        assert_eq!(p.at(1, 1)[0], 6);
        assert_eq!(p.at(4, 4), [9, 9, 9, 255]);
    }

    #[test]
    fn what_changed_is_the_smallest_part_that_holds_it() {
        let a = Picture::new(6, 4, vec![100; 6 * 4 * BPP]).unwrap();
        assert_eq!(a.changed(&a, 0), None);
        let mut b = a.clone();
        for (x, y) in [(1, 1), (4, 2)] {
            let at = b.index(x, y);
            b.px[at] = 110;
        }
        assert_eq!(a.changed(&b, 0), Some(Area::new(1, 1, 4, 2)));
        assert_eq!(a.changed(&b, 9), Some(Area::new(1, 1, 4, 2)));
        assert_eq!(a.changed(&b, 10), None, "near enough");
        let mut last = a.clone();
        *last.px.last_mut().unwrap() = 0;
        assert_eq!(a.changed(&last, 10), Some(Area::new(5, 3, 1, 1)));
        let part = b.cut(Area::new(1, 1, 4, 2)).unwrap();
        let mut c = a.clone();
        c.put(&part, (1, 1));
        assert_eq!(c, b);
    }
}
