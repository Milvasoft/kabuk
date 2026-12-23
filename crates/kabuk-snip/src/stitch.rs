//! Scrolling screenshots: pictures of the same area taken while its content scrolls are
//! joined into one long picture. A header and a footer that stay in place are kept once.

use crate::picture::{Picture, BPP};

/// Rows are compared by this many columns' worth of samples.
const SAMPLES: usize = 64;
/// How far a sample may be off and still count as the same (a moving cursor's glow, video
/// compression in remote desktops).
const NEAR: i32 = 10;
/// The share of a row's samples that must agree, in percent, so a scrollbar's thumb or a
/// blinking caret does not spoil it.
const AGREE: usize = 90;
/// The least overlap two pictures are joined by, in rows.
const OVERLAP: usize = 24;
/// The tallest picture made, in rows.
pub const TALLEST: u32 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// This many new rows were added.
    Added(u32),
    /// Nothing moved: the end of the content.
    Still,
    /// The pictures do not fit together (the content changed or jumped too far).
    Lost,
    /// The picture is as tall as it may be.
    Full,
}

/// The long picture as it grows.
pub struct Stitch {
    w: u32,
    h: u32,
    /// Everything but the footer.
    px: Vec<u8>,
    last: Picture,
    footer: usize,
}

impl Stitch {
    pub fn new(first: Picture) -> Stitch {
        Stitch {
            w: first.w,
            h: first.h,
            px: first.px.clone(),
            last: first,
            footer: 0,
        }
    }

    pub fn rows(&self) -> u32 {
        (self.px.len() / self.stride() + self.footer) as u32
    }

    fn stride(&self) -> usize {
        self.w as usize * BPP
    }

    pub fn add(&mut self, next: Picture) -> Step {
        if (next.w, next.h) != (self.w, self.h) {
            return Step::Lost;
        }
        let (a, b) = (Rows::of(&self.last), Rows::of(&next));
        let h = self.h as usize;
        let header = (0..h).take_while(|&y| a.same(y, &b, y)).count();
        if header == h {
            return Step::Still;
        }
        let footer = (0..h - header)
            .take_while(|&y| a.same(h - 1 - y, &b, h - 1 - y))
            .count();
        let Some(moved) = shift(&a, &b, header, h - footer) else {
            return Step::Lost;
        };
        if self.rows() + moved as u32 > TALLEST {
            return Step::Full;
        }
        let stride = self.stride();
        // What was kept as content before but turns out to be the footer goes; should the
        // footer be shorter than thought, the rows it gives up are added back.
        let whole = self.px.len() + self.footer * stride;
        if footer >= self.footer {
            self.px.truncate(whole - footer * stride);
        } else {
            let (from, to) = (h - self.footer, h - footer);
            self.px.extend_from_slice(&self.last.px[from * stride..to * stride]);
        }
        self.footer = footer;
        let end = h - footer;
        self.px
            .extend_from_slice(&next.px[(end - moved) * stride..end * stride]);
        self.last = next;
        Step::Added(moved as u32)
    }

    pub fn finish(mut self) -> Picture {
        let from = (self.h as usize - self.footer) * self.stride();
        self.px.extend_from_slice(&self.last.px[from..]);
        let h = (self.px.len() / self.stride()) as u32;
        Picture {
            w: self.w,
            h,
            px: self.px,
        }
    }
}

/// A picture's rows, each as a few samples.
struct Rows {
    per_row: usize,
    samples: Vec<[u8; 3]>,
}

impl Rows {
    fn of(p: &Picture) -> Rows {
        let per_row = SAMPLES.min(p.w as usize);
        let samples = (0..p.h)
            .flat_map(|y| {
                let row = p.row(y);
                (0..per_row).map(move |i| {
                    let x = i * p.w as usize / per_row * BPP;
                    [row[x], row[x + 1], row[x + 2]]
                })
            })
            .collect();
        Rows { per_row, samples }
    }

    fn row(&self, y: usize) -> &[[u8; 3]] {
        &self.samples[y * self.per_row..(y + 1) * self.per_row]
    }

    fn same(&self, y: usize, other: &Rows, oy: usize) -> bool {
        let agree = self
            .row(y)
            .iter()
            .zip(other.row(oy))
            .filter(|(a, b)| (0..3).all(|c| (i32::from(a[c]) - i32::from(b[c])).abs() <= NEAR))
            .count();
        agree * 100 >= self.per_row * AGREE
    }

    /// Whether the row is one colour; such rows fit anywhere and prove nothing.
    fn plain(&self, y: usize) -> bool {
        let r = self.row(y);
        r.iter()
            .all(|s| (0..3).all(|c| (i32::from(s[c]) - i32::from(r[0][c])).abs() <= NEAR))
    }
}

/// How many rows the content between `top` and `end` went up from `a` to `b`: the shift
/// whose overlap agrees, the smallest when several do.
fn shift(a: &Rows, b: &Rows, top: usize, end: usize) -> Option<usize> {
    let height = end.checked_sub(top)?;
    (1..=height.checked_sub(OVERLAP)?).find(|&s| {
        let overlap = height - s;
        let telling = (0..overlap).filter(|&y| !b.plain(top + y)).count();
        telling > 0 && (0..overlap).all(|y| a.same(top + y + s, b, top + y))
    })
}

#[cfg(test)]
mod tests {
    //! Edge cases: the end of the page, a jump past the overlap, a header and a footer
    //! that stay, a last step shorter than the others, blank stretches.
    use super::*;

    const W: u32 = 80;

    fn row(seed: u32) -> impl Iterator<Item = u8> {
        (0..W).flat_map(move |x| {
            let v = seed
                .wrapping_mul(2_654_435_761)
                .wrapping_add(x.wrapping_mul(40_503))
                .rotate_left(seed % 13);
            [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
        })
    }

    /// The view of a page of rows `0..` at `at`, under a header and over a footer.
    fn view(at: u32, h: u32, head: u32, foot: u32) -> Picture {
        let px = (0..h)
            .flat_map(|y| {
                row(if y < head {
                    90_000 + y
                } else if y >= h - foot {
                    80_000 + y
                } else {
                    at + y - head
                })
            })
            .collect();
        Picture::new(W, h, px).unwrap()
    }

    fn scrolled(stops: &[u32], head: u32, foot: u32) -> Picture {
        let mut s = Stitch::new(view(stops[0], 100, head, foot));
        for pair in stops.windows(2) {
            assert_eq!(s.add(view(pair[1], 100, head, foot)), Step::Added(pair[1] - pair[0]));
        }
        s.finish()
    }

    #[test]
    fn a_scrolled_page_becomes_one_picture() {
        let p = scrolled(&[0, 40, 90, 95], 0, 0);
        assert_eq!(p.h, 195);
        assert_eq!(p, view(0, 195, 0, 0));
    }

    #[test]
    fn a_header_and_a_footer_appear_once() {
        let p = scrolled(&[0, 30, 60], 10, 8);
        assert_eq!(p.h, 160);
        let stride = (W as usize) * BPP;
        assert_eq!(p.px[..10 * stride], view(0, 100, 10, 8).px[..10 * stride]);
        assert_eq!(p.px[10 * stride..152 * stride], view(0, 142, 0, 0).px[..]);
        assert_eq!(p.px[152 * stride..], view(0, 100, 10, 8).px[92 * stride..]);
    }

    #[test]
    fn the_end_and_a_lost_place_are_told_apart() {
        let mut s = Stitch::new(view(0, 100, 0, 0));
        assert_eq!(s.add(view(0, 100, 0, 0)), Step::Still);
        assert_eq!(s.add(view(500, 100, 0, 0)), Step::Lost);
        assert_eq!(s.add(view(0, 90, 0, 0)), Step::Lost);
        assert_eq!(s.finish(), view(0, 100, 0, 0));
    }

    #[test]
    fn a_picture_stops_growing_at_the_limit() {
        let mut s = Stitch::new(view(0, 100, 0, 0));
        let mut at = 0;
        let last = loop {
            at += 70;
            match s.add(view(at, 100, 0, 0)) {
                Step::Added(_) => {}
                other => break other,
            }
        };
        assert_eq!(last, Step::Full);
        assert!(s.rows() <= TALLEST);
    }
}
