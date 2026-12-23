//! What is drawn on a picture, and every change of it, undoable. Marks are placed on the
//! picture as it was taken; crop and quarter turns only change what of it is shown, so
//! they never touch a mark.

use std::sync::Arc;

use crate::select::{Area, Grip};

pub type Pt = (f32, f32);

/// How many steps back are kept.
const STEPS: usize = 200;
/// The smallest side a mark is resized to, in pixels.
const LEAST: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Square,
    Oval,
    Line,
    Arrow,
}

impl Shape {
    /// Lines have two ends; the others have four sides.
    pub fn has_ends(self) -> bool {
        matches!(self, Shape::Line | Shape::Arrow)
    }
}

/// A box turned clockwise about its centre by `turn` degrees. A line runs from its first
/// corner to its opposite one, so its width and height may be negative.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub turn: f32,
}

impl Frame {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Frame {
        Frame { x, y, w, h, turn: 0.0 }
    }

    pub fn from_to(a: Pt, b: Pt) -> Frame {
        Frame::new(a.0, a.1, b.0 - a.0, b.1 - a.1)
    }

    pub fn of(a: Area) -> Frame {
        Frame::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32)
    }

    pub fn center(&self) -> Pt {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Where the grip sits, the turn included.
    pub fn at(&self, grip: Grip) -> Pt {
        let c = self.center();
        let p = (
            c.0 + self.w / 2.0 * f32::from(grip.x),
            c.1 + self.h / 2.0 * f32::from(grip.y),
        );
        turned(p, c, self.turn)
    }

    /// `p` as if the box were not turned.
    fn local(&self, p: Pt) -> Pt {
        turned(p, self.center(), -self.turn)
    }

    fn holds(&self, p: Pt, reach: f32) -> bool {
        let (x, y) = self.local(p);
        x >= self.x - reach && x <= self.x + self.w + reach && y >= self.y - reach && y <= self.y + self.h + reach
    }

    /// The upright rectangle around it.
    pub fn bounds(&self) -> Frame {
        let c = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(x, y)| self.at(Grip { x, y }));
        let min = |f: fn(&Pt) -> f32| c.iter().map(f).fold(f32::INFINITY, f32::min);
        let max = |f: fn(&Pt) -> f32| c.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
        let (x, y) = (min(|p| p.0), min(|p| p.1));
        Frame::new(x, y, max(|p| p.0) - x, max(|p| p.1) - y)
    }

    /// With `grip` pulled to `to`; the opposite side stays where it is on the picture.
    /// `even` keeps the proportions (at a corner).
    fn pulled(&self, grip: Grip, to: Pt, even: bool) -> Frame {
        let p = self.local(to);
        let c = self.center();
        let side = |from: f32, len: f32, at: f32, g: i8| match g {
            -1 => (from + len - at).max(LEAST),
            1 => (at - from).max(LEAST),
            _ => len,
        };
        let (mut w, mut h) = (side(self.x, self.w, p.0, grip.x), side(self.y, self.h, p.1, grip.y));
        if even && grip.x != 0 && grip.y != 0 {
            let by = (w / self.w.max(LEAST)).max(h / self.h.max(LEAST));
            (w, h) = (self.w.max(LEAST) * by, self.h.max(LEAST) * by);
        }
        let shift = (
            (w - self.w) / 2.0 * f32::from(grip.x),
            (h - self.h) / 2.0 * f32::from(grip.y),
        );
        let mid = turned((c.0 + shift.0, c.1 + shift.1), c, self.turn);
        Frame {
            x: mid.0 - w / 2.0,
            y: mid.1 - h / 2.0,
            w,
            h,
            turn: self.turn,
        }
    }
}

/// `p` turned clockwise about `c` (down is positive y).
fn turned(p: Pt, c: Pt, degrees: f32) -> Pt {
    let (s, k) = degrees.to_radians().sin_cos();
    let (x, y) = (p.0 - c.0, p.1 - c.1);
    (c.0 + x * k - y * s, c.1 + x * s + y * k)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Across {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Down {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lettering {
    pub font: String,
    pub size: f32,
    pub color: Color,
    pub highlight: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub across: Across,
    pub down: Down,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Ink {
        points: Arc<[Pt]>,
        color: Color,
        width: f32,
        highlighter: bool,
    },
    Shape {
        shape: Shape,
        frame: Frame,
        fill: Option<Color>,
        line: Option<(Color, f32)>,
    },
    Emoji {
        text: String,
        frame: Frame,
    },
    Text {
        text: String,
        frame: Frame,
        lettering: Lettering,
    },
    /// The picture under it made unreadable, in squares of `block` pixels.
    Blur {
        frame: Frame,
        block: u32,
    },
    /// Text covered up; `quick` when it was found by itself.
    Redact {
        frame: Frame,
        quick: bool,
    },
}

pub type MarkId = u32;

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: MarkId,
    pub kind: Kind,
}

/// What of a mark is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Whole,
    Side(Grip),
    /// The handle that turns it.
    Turn,
    Start,
    End,
}

impl Mark {
    pub fn frame(&self) -> Option<Frame> {
        match &self.kind {
            Kind::Ink { .. } => None,
            Kind::Shape { frame, .. }
            | Kind::Emoji { frame, .. }
            | Kind::Text { frame, .. }
            | Kind::Blur { frame, .. }
            | Kind::Redact { frame, .. } => Some(*frame),
        }
    }

    fn frame_mut(&mut self) -> Option<&mut Frame> {
        match &mut self.kind {
            Kind::Ink { .. } => None,
            Kind::Shape { frame, .. }
            | Kind::Emoji { frame, .. }
            | Kind::Text { frame, .. }
            | Kind::Blur { frame, .. }
            | Kind::Redact { frame, .. } => Some(frame),
        }
    }

    fn has_ends(&self) -> bool {
        matches!(&self.kind, Kind::Shape { shape, .. } if shape.has_ends())
    }

    pub fn holds(&self, p: Pt, reach: f32) -> bool {
        match &self.kind {
            Kind::Ink { points, width, .. } => {
                let reach = reach + width / 2.0;
                match &points[..] {
                    [one] => (one.0 - p.0).hypot(one.1 - p.1) <= reach,
                    many => many.windows(2).any(|s| from_segment(p, s[0], s[1]) <= reach),
                }
            }
            Kind::Shape { frame, line, .. } if self.has_ends() => {
                let half = line.map_or(0.0, |l| l.1 / 2.0);
                from_segment(p, frame.at(Grip { x: -1, y: -1 }), frame.at(Grip { x: 1, y: 1 })) <= reach + half
            }
            _ => self.frame().is_some_and(|f| f.holds(p, reach)),
        }
    }

    /// The handles it shows when selected, and where; the turning one stands `above` it.
    pub fn handles(&self, above: f32) -> Vec<(Hold, Pt)> {
        let Some(f) = self.frame() else { return Vec::new() };
        if self.has_ends() {
            return vec![
                (Hold::Start, f.at(Grip { x: -1, y: -1 })),
                (Hold::End, f.at(Grip { x: 1, y: 1 })),
            ];
        }
        let top = turned((f.center().0, f.y - above), f.center(), f.turn);
        std::iter::once((Hold::Turn, top))
            .chain(Grip::EDGES.map(|g| (Hold::Side(g), f.at(g))))
            .collect()
    }

    /// Turned clockwise by `degrees`; what has ends or was drawn by hand is not.
    pub fn turned(&self, degrees: f32) -> Mark {
        let mut m = self.clone();
        if !self.has_ends() {
            if let Some(f) = m.frame_mut() {
                f.turn = (f.turn + degrees) % 360.0;
            }
        }
        m
    }

    /// The mark with `hold` pulled from `from` to `to`. `even` keeps proportions, and
    /// turns and lines in steps of 15°.
    pub fn pulled(&self, hold: Hold, from: Pt, to: Pt, even: bool) -> Mark {
        const STEP: f32 = 15.0;
        let mut m = self.clone();
        let snap = |deg: f32| if even { (deg / STEP).round() * STEP } else { deg };
        if hold == Hold::Whole {
            m.shift((to.0 - from.0, to.1 - from.1));
            return m;
        }
        let Some(f) = m.frame_mut() else { return m };
        match hold {
            Hold::Side(g) => *f = f.pulled(g, to, even),
            Hold::Turn => {
                let c = f.center();
                f.turn = snap((to.0 - c.0).atan2(c.1 - to.1).to_degrees()).rem_euclid(360.0);
            }
            Hold::Start | Hold::End => {
                let (a, b) = (f.at(Grip { x: -1, y: -1 }), f.at(Grip { x: 1, y: 1 }));
                let fixed = if hold == Hold::Start { b } else { a };
                let (dx, dy) = (to.0 - fixed.0, to.1 - fixed.1);
                let (s, k) = snap(dy.atan2(dx).to_degrees()).to_radians().sin_cos();
                let long = dx.hypot(dy);
                let free = if even {
                    (fixed.0 + long * k, fixed.1 + long * s)
                } else {
                    to
                };
                *f = if hold == Hold::Start {
                    Frame::from_to(free, b)
                } else {
                    Frame::from_to(a, free)
                };
            }
            Hold::Whole => {}
        }
        m
    }

    fn shift(&mut self, d: Pt) {
        if let Kind::Ink { points, .. } = &mut self.kind {
            *points = points.iter().map(|p| (p.0 + d.0, p.1 + d.1)).collect();
        } else if let Some(f) = self.frame_mut() {
            (f.x, f.y) = (f.x + d.0, f.y + d.1);
        }
    }
}

fn from_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// The picture's marks and what of it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub marks: Vec<Mark>,
    /// The part shown, on the picture as it was taken.
    pub crop: Area,
    /// Quarter turns clockwise.
    pub quarters: u32,
}

impl Sheet {
    /// The size shown, turned.
    pub fn size(&self) -> (i32, i32) {
        if self.quarters % 2 == 0 {
            (self.crop.w, self.crop.h)
        } else {
            (self.crop.h, self.crop.w)
        }
    }

    /// A place on what is shown, as a place on the picture as it was taken.
    pub fn to_picture(&self, (x, y): Pt) -> Pt {
        let (w, h) = (self.crop.w as f32, self.crop.h as f32);
        let (x, y) = match self.quarters % 4 {
            0 => (x, y),
            1 => (y, h - x),
            2 => (w - x, h - y),
            _ => (w - y, x),
        };
        (x + self.crop.x as f32, y + self.crop.y as f32)
    }

    /// The other way round.
    pub fn to_shown(&self, (x, y): Pt) -> Pt {
        let (w, h) = (self.crop.w as f32, self.crop.h as f32);
        let (x, y) = (x - self.crop.x as f32, y - self.crop.y as f32);
        match self.quarters % 4 {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        }
    }

    /// The turn a new mark needs to stand upright as shown.
    pub fn upright(&self) -> f32 {
        (4 - self.quarters % 4) as f32 % 4.0 * 90.0
    }
}

/// A picture being marked up: the sheet, and the sheets before and after it.
#[derive(Clone, Debug)]
pub struct Drawing {
    whole: Area,
    now: Sheet,
    back: Vec<Sheet>,
    forth: Vec<Sheet>,
    next_id: MarkId,
    /// The sheet last saved or copied out, to know whether there is something to lose.
    kept: Sheet,
}

impl Drawing {
    pub fn on(w: u32, h: u32) -> Drawing {
        let whole = Area::new(0, 0, w as i32, h as i32);
        let now = Sheet {
            marks: Vec::new(),
            crop: whole,
            quarters: 0,
        };
        Drawing {
            whole,
            kept: now.clone(),
            now,
            back: Vec::new(),
            forth: Vec::new(),
            next_id: 1,
        }
    }

    pub fn sheet(&self) -> &Sheet {
        &self.now
    }

    pub fn is_changed(&self) -> bool {
        self.now != self.kept
    }

    pub fn keep(&mut self) {
        self.kept = self.now.clone();
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forth.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.back.pop() else { return false };
        self.forth.push(std::mem::replace(&mut self.now, s));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.forth.pop() else { return false };
        self.back.push(std::mem::replace(&mut self.now, s));
        true
    }

    /// One undoable change; one that changes nothing is no step.
    fn change(&mut self, f: impl FnOnce(&mut Sheet)) -> bool {
        let before = self.now.clone();
        f(&mut self.now);
        if self.now == before {
            return false;
        }
        self.back.push(before);
        if self.back.len() > STEPS {
            self.back.remove(0);
        }
        self.forth.clear();
        true
    }

    pub fn add(&mut self, kind: Kind) -> MarkId {
        self.add_all(vec![kind]);
        self.next_id - 1
    }

    /// Several marks in one step (quick redact).
    pub fn add_all(&mut self, kinds: Vec<Kind>) {
        let mut id = self.next_id;
        self.change(|s| {
            for kind in kinds {
                s.marks.push(Mark { id, kind });
                id += 1;
            }
        });
        self.next_id = id;
    }

    pub fn mark(&self, id: MarkId) -> Option<&Mark> {
        self.now.marks.iter().find(|m| m.id == id)
    }

    /// Puts `mark` in the place of the one with its id (after a drag, or a new colour).
    pub fn replace(&mut self, mark: Mark) -> bool {
        self.change(|s| {
            if let Some(m) = s.marks.iter_mut().find(|m| m.id == mark.id) {
                *m = mark;
            }
        })
    }

    pub fn remove(&mut self, id: MarkId) -> bool {
        self.change(|s| s.marks.retain(|m| m.id != id))
    }

    /// The marks on the page taken away: all of them, or those `which` says.
    pub fn remove_where(&mut self, which: impl Fn(&Mark) -> bool) -> bool {
        self.change(|s| s.marks.retain(|m| !which(m)))
    }

    /// The topmost mark at `p`.
    pub fn under(&self, p: Pt, reach: f32) -> Option<&Mark> {
        self.now.marks.iter().rev().find(|m| m.holds(p, reach))
    }

    /// The eraser went from `a` to `b`: the ink it crossed is gone.
    pub fn erase(&mut self, a: Pt, b: Pt, reach: f32) -> bool {
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / reach.max(1.0)).ceil() as usize;
        let on_way = |m: &Mark| {
            (0..=steps).any(|i| {
                let t = i as f32 / steps.max(1) as f32;
                m.holds((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), reach)
            })
        };
        self.remove_where(|m| matches!(m.kind, Kind::Ink { .. }) && on_way(m))
    }

    /// Crops to `shown`, an area of what is shown now.
    pub fn crop(&mut self, shown: Area) -> bool {
        let to = |x: i32, y: i32| {
            let p = self.now.to_picture((x as f32, y as f32));
            (p.0.round() as i32, p.1.round() as i32)
        };
        let area = Area::between(to(shown.x, shown.y), to(shown.right(), shown.bottom()));
        let Some(area) = area.within(self.whole) else {
            return false;
        };
        self.change(|s| s.crop = area)
    }

    pub fn turn(&mut self, quarters: u32) -> bool {
        self.change(|s| s.quarters = (s.quarters + quarters) % 4)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a change that changes nothing, redo after a new change, a turned mark
    //! resized and picked, a line of one point, a crop of a turned picture, the id of a
    //! mark after an undo.
    use super::*;
    use proptest::prelude::*;

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    fn square(x: f32, y: f32, w: f32, h: f32) -> Kind {
        Kind::Shape {
            shape: Shape::Square,
            frame: Frame::new(x, y, w, h),
            fill: None,
            line: Some((RED, 2.0)),
        }
    }

    fn ink(points: &[Pt]) -> Kind {
        Kind::Ink {
            points: points.into(),
            color: RED,
            width: 4.0,
            highlighter: false,
        }
    }

    fn near(a: Pt, b: Pt) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn changes_are_undone_and_redone() {
        let mut d = Drawing::on(100, 100);
        assert!(!d.undo() && !d.is_changed());
        let a = d.add(square(0.0, 0.0, 10.0, 10.0));
        let b = d.add(square(20.0, 0.0, 10.0, 10.0));
        assert_ne!(a, b);
        assert!(d.remove(a) && !d.remove(a));
        assert!(d.undo() && d.mark(a).is_some());
        assert!(d.redo() && d.mark(a).is_none());
        d.undo();
        d.undo();
        let c = d.add(ink(&[(1.0, 1.0)]));
        assert!(c != a && c != b && !d.can_redo());
        d.keep();
        assert!(!d.is_changed());
        d.undo();
        assert!(d.is_changed());
    }

    #[test]
    fn the_topmost_mark_is_picked() {
        let mut d = Drawing::on(100, 100);
        d.add(square(0.0, 0.0, 50.0, 50.0));
        let top = d.add(square(20.0, 20.0, 50.0, 50.0));
        assert_eq!(d.under((30.0, 30.0), 2.0).unwrap().id, top);
        assert!(d.under((90.0, 10.0), 2.0).is_none());
    }

    #[test]
    fn a_line_is_picked_on_it_and_pulled_by_its_ends() {
        let line = Mark {
            id: 1,
            kind: Kind::Shape {
                shape: Shape::Arrow,
                frame: Frame::from_to((50.0, 50.0), (10.0, 20.0)),
                fill: None,
                line: Some((RED, 2.0)),
            },
        };
        assert!(line.holds((30.0, 35.0), 2.0) && !line.holds((12.0, 48.0), 2.0));
        let m = line.pulled(Hold::End, (10.0, 20.0), (100.0, 52.0), true);
        let ends = m.handles(20.0);
        assert!(near(ends[0].1, (50.0, 50.0)) && ends[1].1 .1 == 50.0, "{ends:?}");
    }

    #[test]
    fn a_turned_mark_is_resized_against_its_opposite_corner() {
        let mut m = Mark {
            id: 1,
            kind: square(10.0, 10.0, 40.0, 20.0),
        };
        m = m.pulled(Hold::Turn, (0.0, 0.0), (90.0, 20.0), true);
        assert_eq!(m.frame().unwrap().turn, 90.0);
        let fixed = m.frame().unwrap().at(Grip { x: -1, y: -1 });
        let to = (0.0, 70.0);
        let r = m.pulled(Hold::Side(Grip { x: 1, y: 1 }), (0.0, 0.0), to, false);
        let f = r.frame().unwrap();
        assert!(
            near(f.at(Grip { x: -1, y: -1 }), fixed) && near(f.at(Grip { x: 1, y: 1 }), to),
            "{f:?}"
        );
    }

    #[test]
    fn a_corner_can_keep_the_proportions() {
        let m = Mark {
            id: 1,
            kind: square(0.0, 0.0, 40.0, 20.0),
        };
        let f = m
            .pulled(Hold::Side(Grip { x: 1, y: 1 }), (40.0, 20.0), (80.0, 21.0), true)
            .frame()
            .unwrap();
        assert_eq!((f.x, f.y, f.w, f.h), (0.0, 0.0, 80.0, 40.0));
    }

    #[test]
    fn the_eraser_takes_only_ink_it_crosses() {
        let mut d = Drawing::on(100, 100);
        let keep = d.add(ink(&[(0.0, 90.0), (90.0, 90.0)]));
        let gone = d.add(ink(&[(50.0, 0.0), (50.0, 60.0)]));
        let shape = d.add(square(40.0, 10.0, 20.0, 20.0));
        assert!(d.erase((0.0, 30.0), (99.0, 30.0), 3.0));
        assert!(d.mark(gone).is_none() && d.mark(keep).is_some() && d.mark(shape).is_some());
        assert!(d.remove_where(|_| true) && d.sheet().marks.is_empty());
    }

    #[test]
    fn crop_and_turn_change_only_what_is_shown() {
        let mut d = Drawing::on(100, 60);
        let id = d.add(square(70.0, 5.0, 10.0, 10.0));
        d.turn(1);
        assert_eq!(d.sheet().size(), (60, 100));
        assert!(d.crop(Area::new(30, 60, 30, 40)));
        assert_eq!(d.sheet().crop, Area::new(60, 0, 40, 30));
        assert_eq!(d.sheet().upright(), 270.0);
        assert_eq!(d.mark(id).unwrap().frame().unwrap().x, 70.0);
        assert!(!d.crop(Area::new(500, 500, 5, 5)));
    }

    proptest! {
        #[test]
        fn shown_and_picture_places_are_each_others_reverse(q in 0u32..4, x in 0f32..90.0, y in 0f32..50.0) {
            let s = Sheet { marks: vec![], crop: Area::new(7, 3, 90, 50), quarters: q };
            prop_assert!(near(s.to_picture(s.to_shown((x, y))), (x, y)));
            let (w, h) = s.size();
            let p = s.to_shown((x + 7.0, y + 3.0));
            prop_assert!(p.0 >= -0.01 && p.1 >= -0.01 && p.0 <= w as f32 + 0.01 && p.1 <= h as f32 + 0.01);
        }

        #[test]
        fn undoing_everything_gives_the_first_sheet(steps in proptest::collection::vec((0u8..5, 0f32..90.0, 0f32..90.0), 1..60)) {
            let mut d = Drawing::on(100, 100);
            let first = d.sheet().clone();
            for (what, x, y) in steps {
                match what {
                    0 => { d.add(square(x, y, 9.0, 9.0)); }
                    1 => { d.add(ink(&[(x, y), (y, x)])); }
                    2 => { d.erase((0.0, 0.0), (x, y), 3.0); }
                    3 => { d.turn(1); }
                    _ => { d.crop(Area::new(0, 0, 10 + x as i32, 10 + y as i32)); }
                }
            }
            let last = d.sheet().clone();
            let mut n = 0;
            while d.undo() { n += 1; }
            prop_assert_eq!(d.sheet(), &first);
            for _ in 0..n { d.redo(); }
            prop_assert_eq!(d.sheet(), &last);
        }
    }
}
