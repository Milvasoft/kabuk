//! Scrolling screenshots: pictures of the same area taken while its content scrolls are
//! joined into one long picture. A header and a footer that stay in place are kept once.

use crate::picture::{Picture, BPP};

/// Pictures are compared by this many columns' worth of samples.
const SAMPLES: usize = 192;
/// How far a sample may be off and still count as the same (a moving cursor's glow, video
/// compression in remote desktops).
const NEAR: i32 = 10;
/// A picture is looked at in tiles of this many samples by this many rows: something that
/// moves by itself (a video) spoils its own tiles only.
const TILE: (usize, usize) = (16, 32);
/// How many samples of a tile found again make up for one that is not.
const WEIGHT: usize = 10;
/// How many samples found again make up for one in a tile that does not fit: a list's words
/// may fit where its numbers do not.
const MISFIT: isize = 20;
/// One in this many of the samples that changed must be found again for a shift to count:
/// a few rows that happen to fit are no proof.
const SHARE: usize = 5;
/// One in this many tiles may change while the picture counts as resting.
const RESTLESS: usize = 4;
/// The fewest samples that prove a shift.
const PROOF: usize = 16;
/// The share of a row or a tile that may change, in percent, while it counts as resting.
const RESTS: usize = 5;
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

    /// Whether `next` shows another part of the content than the picture added last.
    pub fn has_moved(&self, next: &Picture) -> bool {
        !is_resting(&self.last, next)
    }

    pub fn add(&mut self, next: Picture) -> Step {
        if (next.w, next.h) != (self.w, self.h) {
            return Step::Lost;
        }
        let (a, b) = (Rows::of(&self.last), Rows::of(&next));
        let h = self.h as usize;
        let footer = footer(&a, &b);
        let Some(moved) = shift(&a, &b, h - footer) else {
            return if rests(&a, &b) { Step::Still } else { Step::Lost };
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

/// Whether the content stands still from `a` to `b`, whatever plays or blinks in it.
pub fn is_resting(a: &Picture, b: &Picture) -> bool {
    (a.w, a.h) == (b.w, b.h) && (a == b || rests(&Rows::of(a), &Rows::of(b)))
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

    fn count(&self) -> usize {
        self.samples.len() / self.per_row
    }

    fn same(&self, i: usize, other: &Rows, oi: usize) -> bool {
        let (a, b) = (self.samples[i], other.samples[oi]);
        (0..3).all(|c| (i32::from(a[c]) - i32::from(b[c])).abs() <= NEAR)
    }

    /// Whether sample `i` tells its place: it is unlike the one above or beside it. What
    /// is one colour fits anywhere and proves nothing.
    fn tells(&self, i: usize) -> bool {
        let above = i.checked_sub(self.per_row);
        let beside = (i % self.per_row > 0).then(|| i - 1);
        [above, beside].into_iter().flatten().any(|o| !self.same(i, self, o))
    }

    /// The samples of the first `end` rows that are `wanted`, by the tile they are in, in
    /// order; tiles without any are left out.
    fn tiles(&self, end: usize, wanted: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
        let across = self.per_row.div_ceil(TILE.0);
        let mut tiles = vec![Vec::new(); across * end.div_ceil(TILE.1)];
        for i in (0..end * self.per_row).filter(|&i| wanted(i)) {
            let (y, x) = (i / self.per_row, i % self.per_row);
            tiles[y / TILE.1 * across + x / TILE.0].push(i);
        }
        tiles.retain(|t| !t.is_empty());
        tiles
    }

    /// The telling samples of row `y`, and those of them that are not as in `before`.
    fn news(&self, before: &Rows, y: usize) -> (usize, usize) {
        (y * self.per_row..(y + 1) * self.per_row)
            .filter(|&i| self.tells(i) || before.tells(i))
            .fold((0, 0), |(all, new), i| {
                (all + 1, new + usize::from(!self.same(i, before, i)))
            })
    }
}

/// How many rows at the bottom stay in place while the rest scrolls. Empty rows above them
/// belong to the content.
fn footer(a: &Rows, b: &Rows) -> usize {
    let mut footer = 0;
    for (n, y) in (0..b.count()).rev().enumerate() {
        let (all, new) = b.news(a, y);
        // One sample is a caret that blinks.
        if new > 1.max(all * RESTS / 100) {
            break;
        }
        if all > 0 {
            footer = n + 1;
        }
    }
    footer
}

/// Whether no more than a few tiles changed from `a` to `b`.
fn rests(a: &Rows, b: &Rows) -> bool {
    let telling = b.tiles(b.count(), |i| b.tells(i) || a.tells(i));
    let changed = telling
        .iter()
        .filter(|t| t.iter().filter(|&&i| !b.same(i, a, i)).count() * 100 > t.len() * RESTS)
        .count();
    changed * RESTLESS <= telling.len()
}

/// How many rows the content above `end` went up from `a` to `b`: the shift by which the
/// most is found again, the smallest when several are as good. Only what changed is looked
/// for, so a header or a side bar that stays says nothing.
fn shift(a: &Rows, b: &Rows, end: usize) -> Option<usize> {
    let changed = b.tiles(end, |i| !b.same(i, a, i) && b.tells(i));
    let all: usize = changed.iter().map(Vec::len).sum();
    let mut best: Option<(isize, usize)> = None;
    for s in 1..=end.checked_sub(OVERLAP)? {
        let (mut found, mut worth) = (0, 0isize);
        for tile in &changed {
            let seen = &tile[..tile.partition_point(|&i| i < (end - s) * b.per_row)];
            let may_miss = seen.len() / (WEIGHT + 1);
            let missed = seen
                .iter()
                .filter(|&&i| !b.same(i, a, i + s * b.per_row))
                .take(may_miss + 1)
                .count();
            if missed <= may_miss {
                found += seen.len() - missed;
                worth += seen.len() as isize - (missed * (WEIGHT + 1)) as isize;
            } else {
                worth -= seen.len() as isize * MISFIT;
            }
        }
        if found >= PROOF && found * SHARE >= all && best.is_none_or(|(most, _)| worth > most) {
            best = Some((worth, s));
        }
    }
    best.map(|(_, s)| s)
}

#[cfg(test)]
mod tests {
    //! Edge cases: the end of the page, a jump past the overlap, a header and a footer
    //! that stay, a last step shorter than the others, blank stretches, a side bar that
    //! stays, a part that moves by itself.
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

    /// `p` with `w` columns from `x` on, rows `ys`, drawn over by `with`.
    fn over(mut p: Picture, (x, w): (u32, u32), ys: std::ops::Range<u32>, with: impl Fn(u32, u32) -> u8) -> Picture {
        for y in ys {
            for x in x..x + w {
                let at = ((y * p.w + x) as usize) * BPP;
                p.px[at..at + 3].fill(with(x, y));
            }
        }
        p
    }

    /// The part of `p` right of column `x`.
    fn right_of(p: &Picture, x: u32) -> Picture {
        p.cut(crate::select::Area::new(x as i32, 0, (p.w - x) as i32, p.h as i32))
            .unwrap()
    }

    #[test]
    fn a_side_bar_that_stays_does_not_stop_it() {
        let side = |x: u32, y: u32| (x * 31 + y * 57) as u8;
        let at = |at| over(view(at, 100, 0, 0), (0, 30), 0..100, side);
        let mut s = Stitch::new(at(0));
        assert_eq!(s.add(at(40)), Step::Added(40));
        assert_eq!(s.add(at(75)), Step::Added(35));
        assert_eq!(s.add(at(75)), Step::Still);
        assert_eq!(right_of(&s.finish(), 30), right_of(&view(0, 175, 0, 0), 30));
    }

    #[test]
    fn a_film_that_plays_does_not_stop_it() {
        // Little beside it: most of what changes is the film.
        let at = |at, frame: u32| {
            let page = over(view(at, 100, 0, 0), (20, W - 20), 0..100, |_, _| 20);
            over(page, (48, 32), 32..64, |x, y| (x * 91 + y * y * 53 * frame) as u8)
        };
        let mut s = Stitch::new(at(0, 1));
        assert_eq!(s.add(at(40, 7)), Step::Added(40));
        // At the end only that moves.
        assert!(!s.has_moved(&at(40, 13)) && s.has_moved(&at(60, 13)));
        assert_eq!(s.add(at(40, 13)), Step::Still);
        assert_eq!(s.finish().h, 140);
    }

    #[test]
    fn a_page_with_little_on_it_is_joined_where_it_belongs() {
        // A short word every 30 rows, each its own; the rest is empty.
        let at = |at: u32| {
            over(view(0, 300, 0, 0), (0, W), 0..300, |x, y| {
                let (line, row) = ((at + y) / 30, (at + y) % 30);
                // Mixed well, so that no two words are alike.
                let mut ink = line * 10_000 + row * 100 + x;
                for _ in 0..3 {
                    ink = (ink ^ (ink >> 15)).wrapping_mul(2_654_435_761);
                }
                let ink = row < 9 && (4..12).contains(&x) && (ink >> 16) % 3 == 0;
                if ink {
                    230
                } else {
                    20
                }
            })
        };
        let mut s = Stitch::new(at(0));
        assert_eq!(s.add(at(130)), Step::Added(130));
        assert_eq!(s.add(at(171)), Step::Added(41));
        assert_eq!(s.finish().h, 471);
    }

    #[test]
    fn lines_that_are_much_alike_are_not_taken_for_each_other() {
        // A list: the same words on every line, and a number of its own.
        let at = |at: u32| {
            over(view(0, 300, 0, 0), (0, W), 0..300, |x, y| {
                let (line, row) = ((at + y) / 30, (at + y) % 30);
                let number = (8..16).contains(&x) && (line * 37 + x * 11 + row * 5) % 7 < 3;
                let word = x >= 16 && (x * 13 + row * 29) % 5 < 2;
                if row < 12 && (number || word) {
                    230
                } else {
                    20
                }
            })
        };
        let mut s = Stitch::new(at(0));
        assert_eq!(s.add(at(150)), Step::Added(150));
        assert_eq!(s.finish().h, 450);
    }

    #[test]
    fn a_list_whose_words_come_back_is_joined_by_its_numbers() {
        // The words are the same every seventh line, the numbers never.
        let at = |at: u32| {
            over(view(0, 300, 0, 0), (0, W), 0..300, |x, y| {
                let (line, row) = ((at + y) / 15, (at + y) % 15);
                let number = x < 16 && (line * 3 + x * 7 + row * 5) % 31 < 13;
                let word = x >= 16 && (x * 13 + row * 29 + line % 7 * x) % 5 < 2;
                if row < 10 && (number || word) {
                    230
                } else {
                    20
                }
            })
        };
        let mut s = Stitch::new(at(0));
        assert_eq!(s.add(at(120)), Step::Added(120));
        assert_eq!(s.finish().h, 420);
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
