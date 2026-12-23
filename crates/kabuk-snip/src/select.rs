//! The area being selected: drawn with the mouse or the keyboard, then moved and resized
//! by its edges and corners, never leaving the monitor it is on.

/// The smallest side an area can have, in pixels.
pub const LEAST: i32 = 4;

/// A rectangle in whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Area {
        Area { x, y, w, h }
    }

    /// The rectangle with these two opposite corners.
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Area {
        Area::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn holds(&self, (x, y): (i32, i32)) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    /// The part of it inside `other`.
    pub fn within(&self, other: Area) -> Option<Area> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (r, b) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        (r > x && b > y).then(|| Area::new(x, y, r - x, b - y))
    }

    /// Grown about its middle to sides of `side` or more, inside `bounds` (as far as they
    /// go).
    pub fn at_least(self, side: i32, bounds: Area) -> Area {
        let (w, h) = (self.w.max(side).min(bounds.w), self.h.max(side).min(bounds.h));
        Area::new(self.x - (w - self.w) / 2, self.y - (h - self.h) / 2, w, h).kept_in(bounds)
    }

    /// Moved so that it lies inside `bounds` (it is no larger than they are).
    pub fn kept_in(self, bounds: Area) -> Area {
        Area {
            x: self.x.min(bounds.right() - self.w).max(bounds.x),
            y: self.y.min(bounds.bottom() - self.h).max(bounds.y),
            ..self
        }
    }

    /// The smallest rectangle around the points.
    pub fn around(points: &[(i32, i32)]) -> Option<Area> {
        let (first, rest) = points.split_first()?;
        let (lo, hi) = rest.iter().fold((*first, *first), |(lo, hi), p| {
            ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1)))
        });
        Some(Area::between(lo, hi))
    }
}

/// What of an area is held: which edges move (−1 left or top, 1 right or bottom, 0
/// neither); both 0 moves the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

impl Grip {
    pub const WHOLE: Grip = Grip { x: 0, y: 0 };
    /// Corners before edges, so a small area's corners win.
    pub const EDGES: [Grip; 8] = [
        Grip { x: -1, y: -1 },
        Grip { x: 1, y: -1 },
        Grip { x: 1, y: 1 },
        Grip { x: -1, y: 1 },
        Grip { x: 0, y: -1 },
        Grip { x: 1, y: 0 },
        Grip { x: 0, y: 1 },
        Grip { x: -1, y: 0 },
    ];

    /// Where the grip sits on `a`.
    pub fn at(self, a: Area) -> (i32, i32) {
        let along = |from: i32, len: i32, side: i8| from + len * (i32::from(side) + 1) / 2;
        (along(a.x, a.w, self.x), along(a.y, a.h, self.y))
    }

    /// What of `a` a press at `p` takes hold of; an edge anywhere along it, within `reach`.
    pub fn under(a: Area, p: (i32, i32), reach: i32) -> Option<Grip> {
        let side = |at: i32, lo: i32, hi: i32| {
            // The nearer edge where both are in reach.
            let (l, h) = ((at - lo).abs(), (at - hi).abs());
            match (l <= reach, h <= reach) {
                (true, true) if h < l => Some(1),
                (true, _) => Some(-1),
                (_, true) => Some(1),
                _ => (lo..hi).contains(&at).then_some(0),
            }
        };
        Some(Grip {
            x: side(p.0, a.x, a.right())?,
            y: side(p.1, a.y, a.bottom())?,
        })
    }

    /// `a` with this grip moved by `d`, inside `bounds` and no smaller than [`LEAST`]
    /// (an edge pulled past its opposite stops there).
    pub fn moved(self, a: Area, d: (i32, i32), bounds: Area) -> Area {
        if self == Grip::WHOLE {
            return Area {
                x: a.x + d.0,
                y: a.y + d.1,
                ..a
            }
            .kept_in(bounds);
        }
        let one = |lo: i32, hi: i32, by: i32, side: i8, min: i32, max: i32| match side {
            -1 => ((lo + by).min(hi - LEAST).max(min), hi),
            1 => (lo, (hi + by).max(lo + LEAST).min(max)),
            _ => (lo, hi),
        };
        let (x, r) = one(a.x, a.right(), d.0, self.x, bounds.x, bounds.right());
        let (y, b) = one(a.y, a.bottom(), d.1, self.y, bounds.y, bounds.bottom());
        Area::new(x, y, r - x, b - y)
    }
}

/// The selection on one monitor as it is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    bounds: Area,
    area: Option<Area>,
    held: Option<Held>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// A new area from this corner.
    New((i32, i32)),
    /// A grip of an area, as both were when it was taken hold of.
    Grip { grip: Grip, from: (i32, i32), was: Area },
}

impl Selection {
    pub fn on(bounds: Area) -> Selection {
        Selection {
            bounds,
            area: None,
            held: None,
        }
    }

    pub fn with(bounds: Area, area: Area) -> Selection {
        Selection {
            bounds,
            area: area.within(bounds),
            held: None,
        }
    }

    pub fn area(&self) -> Option<Area> {
        self.area
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    fn inside(&self, p: (i32, i32)) -> (i32, i32) {
        (
            p.0.clamp(self.bounds.x, self.bounds.right()),
            p.1.clamp(self.bounds.y, self.bounds.bottom()),
        )
    }

    /// The button goes down: on the area it takes hold of it, elsewhere a new one begins.
    pub fn press(&mut self, p: (i32, i32), reach: i32) {
        let p = self.inside(p);
        self.held = Some(match self.area.and_then(|a| Some((a, Grip::under(a, p, reach)?))) {
            Some((was, grip)) => Held::Grip { grip, from: p, was },
            None => {
                self.area = None;
                Held::New(p)
            }
        });
    }

    pub fn drag(&mut self, p: (i32, i32)) {
        let p = self.inside(p);
        match self.held {
            Some(Held::New(from)) => self.area = Some(Area::between(from, p)),
            Some(Held::Grip { grip, from, was }) => {
                self.area = Some(grip.moved(was, (p.0 - from.0, p.1 - from.1), self.bounds));
            }
            None => {}
        }
    }

    /// The button comes up; a mere click selects nothing.
    pub fn release(&mut self) -> Option<Area> {
        self.held = None;
        self.area = self.area.filter(|a| a.w >= LEAST && a.h >= LEAST);
        self.area
    }

    /// An arrow key: the whole area moves, or with `resize` its right and bottom edges do.
    pub fn nudge(&mut self, d: (i32, i32), resize: bool) {
        let grip = if resize { Grip { x: 1, y: 1 } } else { Grip::WHOLE };
        if let Some(a) = self.area {
            self.area = Some(grip.moved(a, d, self.bounds));
        }
    }

    pub fn clear(&mut self) {
        (self.area, self.held) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: drawn from any corner, past the monitor's edge, on a monitor left of
    //! the main one, a click without a drag, an edge pulled past its opposite.
    use super::*;
    use proptest::prelude::*;

    const SCREEN: Area = Area::new(-1920, 0, 1920, 1080);

    fn drawn(a: (i32, i32), b: (i32, i32)) -> Selection {
        let mut s = Selection::on(SCREEN);
        s.press(a, 6);
        s.drag(b);
        s.release();
        s
    }

    #[test]
    fn a_small_area_grows_about_its_middle() {
        let desk = Area::new(-100, 0, 200, 100);
        assert_eq!(Area::new(0, 40, 10, 90).at_least(48, desk), Area::new(-19, 10, 48, 90));
        assert_eq!(Area::new(99, 0, 1, 1).at_least(48, desk), Area::new(52, 0, 48, 48));
        assert_eq!(Area::new(0, 0, 60, 50).at_least(48, desk), Area::new(0, 0, 60, 50));
        assert_eq!(Area::new(0, 0, 1, 1).at_least(400, desk), desk);
    }

    #[test]
    fn an_area_is_drawn_from_any_corner() {
        let want = Some(Area::new(-100, 50, 40, 30));
        assert_eq!(drawn((-100, 50), (-60, 80)).area(), want);
        assert_eq!(drawn((-60, 80), (-100, 50)).area(), want);
    }

    #[test]
    fn an_area_ends_at_the_monitors_edge() {
        assert_eq!(
            drawn((-10, 1070), (500, 5000)).area(),
            Some(Area::new(-10, 1070, 10, 10))
        );
    }

    #[test]
    fn a_click_selects_nothing() {
        assert_eq!(drawn((-100, 50), (-99, 50)).area(), None);
    }

    #[test]
    fn a_press_inside_moves_the_area_and_one_outside_starts_anew() {
        let mut s = drawn((-500, 100), (-300, 200));
        s.press((-400, 150), 6);
        s.drag((-380, 160));
        assert_eq!(s.release(), Some(Area::new(-480, 110, 200, 100)));
        s.press((-100, 900), 6);
        s.drag((-50, 950));
        assert_eq!(s.release(), Some(Area::new(-100, 900, 50, 50)));
    }

    #[test]
    fn an_edge_or_corner_resizes_and_stops_at_its_opposite() {
        let a = Area::new(-500, 100, 200, 100);
        assert_eq!(Grip::under(a, (-498, 101), 6), Some(Grip { x: -1, y: -1 }));
        assert_eq!(Grip::under(a, (-301, 150), 6), Some(Grip { x: 1, y: 0 }));
        assert_eq!(Grip::under(a, (-400, 150), 6), Some(Grip::WHOLE));
        assert_eq!(Grip::under(a, (-200, 150), 6), None);
        assert_eq!(
            Grip { x: -1, y: 0 }.moved(a, (900, 0), SCREEN),
            Area::new(-304, 100, LEAST, 100)
        );
    }

    #[test]
    fn arrows_move_and_resize() {
        let mut s = drawn((-500, 100), (-300, 200));
        s.nudge((-1, 0), false);
        s.nudge((0, 10), true);
        assert_eq!(s.area(), Some(Area::new(-501, 100, 200, 110)));
    }

    #[test]
    fn grips_sit_on_the_corners_and_mid_edges() {
        let a = Area::new(0, 0, 10, 20);
        assert_eq!(Grip { x: 1, y: 1 }.at(a), (10, 20));
        assert_eq!(Grip { x: 0, y: -1 }.at(a), (5, 0));
    }

    proptest! {
        #[test]
        fn an_area_never_leaves_its_monitor_whatever_is_done(
            steps in proptest::collection::vec((0u8..5, -3000i32..1000, -500i32..2000), 1..40)
        ) {
            let mut s = Selection::on(SCREEN);
            for (what, x, y) in steps {
                match what {
                    0 => s.press((x, y), 6),
                    1 | 2 => s.drag((x, y)),
                    3 => { s.release(); }
                    _ => s.nudge((x, y), x % 2 == 0),
                }
                if let Some(a) = s.area() {
                    prop_assert!(a.x >= SCREEN.x && a.y >= SCREEN.y && a.right() <= SCREEN.right() && a.bottom() <= SCREEN.bottom(), "{a:?}");
                }
            }
            if let Some(a) = s.release() {
                prop_assert!(a.w >= LEAST && a.h >= LEAST);
            }
        }
    }
}
