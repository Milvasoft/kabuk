//! The drawing tools: what the mouse does to a [`Drawing`] with each of them. Places are
//! on the picture as it was taken; the marks a tool is still making or moving are shown
//! by [`Hand::shown`] before they become a step.

use std::sync::Arc;

use crate::marks::{Across, Color, Down, Drawing, Frame, Hold, Kind, Lettering, Mark, MarkId, Pt, Shape};
use crate::neat::neat;

/// The least a shape is dragged; less is a click, and draws one of [`CLICKED`].
const DRAG: f32 = 4.0;
/// The size of what a click puts down, as a part of the picture's shorter side.
const CLICKED: f32 = 0.18;
/// Points nearer than this to the last one add nothing to a line.
const NEAR: f32 = 0.75;
/// Steps of a line drawn with Shift, in degrees.
const STEP: f32 = 45.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Picks marks, and moves, resizes and turns them.
    Pick,
    Pen,
    Highlighter,
    Eraser,
    Shape(Shape),
    Emoji,
    Text,
    Blur,
    Redact,
}

impl Tool {
    fn is_ink(self) -> bool {
        matches!(self, Tool::Pen | Tool::Highlighter)
    }
}

/// What each tool draws with.
#[derive(Clone, Debug, PartialEq)]
pub struct Pens {
    pub pen: (Color, f32),
    pub highlighter: (Color, f32),
    pub line: Option<Color>,
    pub line_width: f32,
    pub fill: Option<Color>,
    pub emoji: String,
    pub lettering: Lettering,
    /// The squares of a blurred area, in pixels.
    pub block: u32,
}

/// The highlighter's own see-through: what is under it stays readable.
pub const HIGHLIGHT_ALPHA: u8 = 110;

const fn opaque(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 255 }
}

/// The colours offered.
pub const COLORS: [Color; 18] = [
    opaque(0, 0, 0),
    opaque(90, 90, 90),
    opaque(160, 160, 160),
    opaque(255, 255, 255),
    opaque(136, 0, 21),
    opaque(232, 17, 35),
    opaque(255, 111, 0),
    opaque(255, 185, 0),
    opaque(255, 241, 0),
    opaque(107, 203, 60),
    opaque(16, 137, 62),
    opaque(0, 178, 148),
    opaque(0, 188, 242),
    opaque(0, 120, 215),
    opaque(0, 58, 160),
    opaque(136, 80, 200),
    opaque(227, 0, 140),
    opaque(142, 86, 46),
];

/// The highlighter's colours.
pub const HIGHLIGHTS: [Color; 6] = [
    opaque(255, 241, 0),
    opaque(107, 220, 60),
    opaque(0, 220, 230),
    opaque(255, 120, 200),
    opaque(255, 150, 40),
    opaque(180, 140, 255),
];

/// The emoji offered.
pub const EMOJI: [&str; 24] = [
    "👍", "👎", "❤️", "🔥", "⭐", "👀", "👏", "🙌", "💯", "✅", "❌", "❓", "❗", "😀", "😂", "😍", "😎", "🤔", "😮",
    "😢", "😡", "🎉", "👉", "👈",
];

impl Default for Pens {
    fn default() -> Pens {
        Pens {
            pen: (COLORS[5], 4.0),
            highlighter: (HIGHLIGHTS[0], 20.0),
            line: Some(COLORS[5]),
            line_width: 4.0,
            fill: None,
            emoji: EMOJI[0].into(),
            lettering: Lettering {
                font: "Segoe UI".into(),
                size: 24.0,
                color: COLORS[5],
                highlight: None,
                bold: false,
                italic: false,
                underline: false,
                across: Across::Left,
                down: Down::Top,
            },
            block: 12,
        }
    }
}

/// A straight edge laid on the picture: ink begun along it stays along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    /// Its middle, how it is turned (degrees), and how broad it is.
    pub at: Pt,
    pub turn: f32,
    pub broad: f32,
}

impl Ruler {
    /// How far `p` is along it and across it from its middle.
    fn local(&self, p: Pt) -> Pt {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (x, y) = (p.0 - self.at.0, p.1 - self.at.1);
        (x * c + y * s, y * c - x * s)
    }

    /// Whether `p` is on it.
    pub fn holds(&self, p: Pt) -> bool {
        self.local(p).1.abs() <= self.broad / 2.0
    }

    /// The edge (−1 or 1) `p` is next to, outside it or just inside.
    fn edge(&self, p: Pt, reach: f32) -> Option<f32> {
        let y = self.local(p).1;
        ((y.abs() - self.broad / 2.0).abs() <= reach).then(|| y.signum())
    }

    /// `p` moved onto that edge, half of a line's `width` outside it.
    fn along(&self, p: Pt, edge: f32, width: f32) -> Pt {
        let (x, y) = (self.local(p).0, edge * (self.broad + width) / 2.0);
        let (s, c) = self.turn.to_radians().sin_cos();
        (self.at.0 + x * c - y * s, self.at.1 + x * s + y * c)
    }
}

/// How the mouse is held while a tool works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// How near counts as on a mark, in the picture's pixels (more when zoomed out).
    pub reach: f32,
    /// How far above a mark its turning handle stands.
    pub above: f32,
    /// Shift: straight lines, even sides.
    pub even: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Ink(Vec<Pt>, bool),
    /// Drawing and holding still made this of the line.
    Neat(Shape, Frame),
    Place(Pt, Pt),
    Pull {
        was: Mark,
        now: Mark,
        hold: Hold,
        from: Pt,
    },
    Erase(Pt),
    /// The ruler is moved: where it was, and where it was taken hold of.
    Ruler(Pt, Pt),
}

/// What letting go did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Nothing,
    Drawn,
    /// A text was put down or clicked: it is to be typed into.
    Type(MarkId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    tool: Tool,
    pub pens: Pens,
    picked: Option<MarkId>,
    act: Option<Act>,
    pub ruler: Option<Ruler>,
    /// The ruler's edge the line being drawn follows.
    edge: Option<f32>,
}

impl Hand {
    pub fn new(tool: Tool, pens: Pens) -> Hand {
        Hand {
            tool,
            pens,
            picked: None,
            act: None,
            ruler: None,
            edge: None,
        }
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn take(&mut self, tool: Tool) {
        self.tool = tool;
        self.picked = None;
        self.act = None;
    }

    pub fn picked(&self) -> Option<MarkId> {
        self.picked
    }

    pub fn pick(&mut self, id: Option<MarkId>) {
        self.picked = id;
    }

    pub fn is_busy(&self) -> bool {
        self.act.is_some()
    }

    /// Whether holding still now would make a line neat.
    pub fn is_drawing(&self) -> bool {
        matches!(self.act, Some(Act::Ink(..)))
    }

    /// The handle or the mark at `p`; what a press there would hold.
    pub fn under(&self, d: &Drawing, p: Pt, t: Touch) -> Option<(MarkId, Hold)> {
        if self.tool.is_ink() || self.tool == Tool::Eraser {
            return None;
        }
        if let Some(m) = self.picked.and_then(|id| d.mark(id)) {
            let near = m
                .handles(t.above)
                .into_iter()
                .find(|(_, at)| (at.0 - p.0).hypot(at.1 - p.1) <= t.reach);
            if let Some((hold, _)) = near {
                return Some((m.id, hold));
            }
            if m.holds(p, t.reach) {
                return Some((m.id, Hold::Whole));
            }
        }
        d.under(p, t.reach).map(|m| (m.id, Hold::Whole))
    }

    pub fn press(&mut self, d: &mut Drawing, p: Pt, t: Touch) {
        self.edge = self
            .ruler
            .filter(|_| self.tool.is_ink())
            .and_then(|r| r.edge(p, 2.0 * t.reach));
        if let Some(r) = self.ruler.filter(|r| self.edge.is_none() && r.holds(p)) {
            self.act = Some(Act::Ruler(r.at, p));
            return;
        }
        self.act = match self.tool {
            Tool::Pen | Tool::Highlighter => Some(Act::Ink(vec![self.ruled(p)], t.even)),
            Tool::Eraser => {
                d.erase(p, p, t.reach);
                Some(Act::Erase(p))
            }
            _ => match self
                .under(d, p, t)
                .and_then(|(id, hold)| Some((d.mark(id)?.clone(), hold)))
            {
                Some((was, hold)) => {
                    self.picked = Some(was.id);
                    Some(Act::Pull {
                        now: was.clone(),
                        was,
                        hold,
                        from: p,
                    })
                }
                None => {
                    self.picked = None;
                    (self.tool != Tool::Pick).then_some(Act::Place(p, p))
                }
            },
        };
    }

    /// `p`, on the ruler's edge when the line follows it.
    fn ruled(&self, p: Pt) -> Pt {
        let width = if self.tool == Tool::Highlighter {
            self.pens.highlighter.1
        } else {
            self.pens.pen.1
        };
        match (self.ruler, self.edge) {
            (Some(r), Some(edge)) => r.along(p, edge, width),
            _ => p,
        }
    }

    pub fn drag(&mut self, d: &mut Drawing, p: Pt, t: Touch) {
        let ruled = self.ruled(p);
        match &mut self.act {
            Some(Act::Ink(points, straight)) => {
                let p = ruled;
                *straight = t.even;
                let far = points.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) >= NEAR);
                if t.even {
                    let from = points[0];
                    *points = vec![from, stepped(from, p)];
                } else if far {
                    points.push(p);
                }
            }
            Some(Act::Place(from, to)) => {
                *to = match self.tool {
                    Tool::Shape(s) if t.even && s.has_ends() => stepped(*from, p),
                    Tool::Shape(_) if t.even => {
                        let side = (p.0 - from.0).abs().max((p.1 - from.1).abs());
                        (
                            from.0 + side.copysign(p.0 - from.0),
                            from.1 + side.copysign(p.1 - from.1),
                        )
                    }
                    _ => p,
                };
            }
            Some(Act::Pull { was, now, hold, from }) => *now = was.pulled(*hold, *from, p, t.even),
            Some(Act::Erase(last)) => {
                d.erase(*last, p, t.reach);
                *last = p;
            }
            Some(Act::Ruler(was, from)) => {
                if let Some(r) = &mut self.ruler {
                    r.at = (was.0 + p.0 - from.0, was.1 + p.1 - from.1);
                }
            }
            Some(Act::Neat(..)) | None => {}
        }
    }

    /// The mouse was held still while drawing: a line that means a shape becomes it.
    pub fn hold_still(&mut self) -> bool {
        let Some(Act::Ink(points, false)) = &self.act else {
            return false;
        };
        let Some((shape, frame)) = neat(points) else {
            return false;
        };
        self.act = Some(Act::Neat(shape, frame));
        true
    }

    pub fn release(&mut self, d: &mut Drawing) -> Done {
        let Some(act) = self.act.take() else {
            return Done::Nothing;
        };
        match act {
            Act::Erase(_) => Done::Drawn,
            Act::Ruler(..) => Done::Nothing,
            Act::Pull { was, now, hold, .. } => {
                if d.replace(now) {
                    Done::Drawn
                } else if hold == Hold::Whole && matches!(was.kind, Kind::Text { .. }) {
                    Done::Type(was.id)
                } else {
                    Done::Nothing
                }
            }
            act => {
                let Some(kind) = self.kind(&act, d) else {
                    return Done::Nothing;
                };
                let id = d.add(kind);
                if !self.tool.is_ink() {
                    self.picked = Some(id);
                }
                if self.tool == Tool::Text {
                    Done::Type(id)
                } else {
                    Done::Drawn
                }
            }
        }
    }

    /// Lets go without having done anything.
    pub fn let_go(&mut self) {
        self.act = None;
    }

    /// The marks as they look now: the one being moved where it is, the new one last.
    pub fn shown(&self, d: &Drawing) -> Vec<Mark> {
        let mut marks = d.sheet().marks.clone();
        match &self.act {
            Some(Act::Pull { now, .. }) => {
                if let Some(m) = marks.iter_mut().find(|m| m.id == now.id) {
                    *m = now.clone();
                }
            }
            Some(act @ (Act::Ink(..) | Act::Neat(..))) => {
                marks.extend(self.kind(act, d).map(|kind| Mark { id: 0, kind }));
            }
            Some(act @ Act::Place(from, to)) if far(*from, *to) => {
                marks.extend(self.kind(act, d).map(|kind| Mark { id: 0, kind }));
            }
            _ => {}
        }
        marks
    }

    /// The mark `act` makes.
    fn kind(&self, act: &Act, d: &Drawing) -> Option<Kind> {
        let p = &self.pens;
        let (ink, highlighter) = match self.tool {
            Tool::Highlighter => (p.highlighter, true),
            _ => (p.pen, false),
        };
        match act {
            Act::Ink(points, _) => Some(Kind::Ink {
                points: Arc::from(&points[..]),
                color: Color {
                    a: if highlighter { HIGHLIGHT_ALPHA } else { ink.0.a },
                    ..ink.0
                },
                width: ink.1,
                highlighter,
            }),
            Act::Neat(shape, frame) => Some(Kind::Shape {
                shape: *shape,
                frame: *frame,
                fill: None,
                line: Some((
                    Color {
                        a: if highlighter { HIGHLIGHT_ALPHA } else { ink.0.a },
                        ..ink.0
                    },
                    ink.1,
                )),
            }),
            Act::Place(from, to) => {
                let ends = matches!(self.tool, Tool::Shape(s) if s.has_ends());
                let sheet = d.sheet();
                let mut frame = if far(*from, *to) {
                    if ends {
                        Frame::from_to(*from, *to)
                    } else {
                        // Upright as shown: a turned picture's marks are turned back.
                        let (a, b) = (sheet.to_shown(*from), sheet.to_shown(*to));
                        let (w, h) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
                        let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
                        Frame::new(mid.0 - w / 2.0, mid.1 - h / 2.0, w, h)
                    }
                } else {
                    let side = sheet.crop.w.min(sheet.crop.h) as f32 * CLICKED;
                    match self.tool {
                        Tool::Shape(s) if s.has_ends() => return None,
                        Tool::Text => {
                            let (w, h) = (side.max(p.lettering.size * 8.0), p.lettering.size * 1.5);
                            Frame::new(from.0, from.1, w, h)
                        }
                        Tool::Blur | Tool::Redact => return None,
                        _ => Frame::new(from.0 - side / 2.0, from.1 - side / 2.0, side, side),
                    }
                };
                if !ends {
                    frame.turn = sheet.upright();
                }
                Some(match self.tool {
                    Tool::Shape(shape) => Kind::Shape {
                        shape,
                        frame,
                        fill: p.fill.filter(|_| !shape.has_ends()),
                        line: p.line.map(|c| (c, p.line_width)).or_else(|| {
                            // A line of no colour would be nothing at all.
                            (shape.has_ends() || p.fill.is_none()).then_some((COLORS[5], p.line_width))
                        }),
                    },
                    Tool::Emoji => {
                        let side = frame.w.min(frame.h);
                        let c = frame.center();
                        Kind::Emoji {
                            text: p.emoji.clone(),
                            frame: Frame {
                                x: c.0 - side / 2.0,
                                y: c.1 - side / 2.0,
                                w: side,
                                h: side,
                                turn: frame.turn,
                            },
                        }
                    }
                    Tool::Text => Kind::Text {
                        text: String::new(),
                        frame,
                        lettering: p.lettering.clone(),
                    },
                    Tool::Blur => Kind::Blur { frame, block: p.block },
                    Tool::Redact => Kind::Redact { frame, quick: false },
                    _ => return None,
                })
            }
            Act::Pull { .. } | Act::Erase(_) | Act::Ruler(..) => None,
        }
    }
}

fn far(a: Pt, b: Pt) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) >= DRAG
}

/// `to` moved so that the line from `from` runs in a step of [`STEP`].
fn stepped(from: Pt, to: Pt) -> Pt {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let angle = ((dy.atan2(dx).to_degrees() / STEP).round() * STEP).to_radians();
    let long = dx.hypot(dy);
    (from.0 + long * angle.cos(), from.1 + long * angle.sin())
}

#[cfg(test)]
mod tests {
    //! Edge cases: a click with each tool, Shift while drawing, a shape on a turned
    //! picture, a text clicked again, a line that is no shape held still, an eraser over
    //! a shape, a drag let go of at its start.
    use super::*;

    const T: Touch = Touch {
        reach: 4.0,
        above: 20.0,
        even: false,
    };
    const EVEN: Touch = Touch { even: true, ..T };

    fn hand(tool: Tool) -> (Hand, Drawing) {
        (Hand::new(tool, Pens::default()), Drawing::on(200, 100))
    }

    fn stroke(h: &mut Hand, d: &mut Drawing, way: &[Pt], t: Touch) -> Done {
        h.press(d, way[0], t);
        way[1..].iter().for_each(|p| h.drag(d, *p, t));
        h.release(d)
    }

    #[test]
    fn ink_follows_the_mouse_and_shift_keeps_it_straight() {
        let (mut h, mut d) = hand(Tool::Highlighter);
        h.press(&mut d, (10.0, 10.0), T);
        h.drag(&mut d, (10.2, 10.0), T);
        h.drag(&mut d, (30.0, 12.0), T);
        assert_eq!(h.shown(&d).len(), 1, "seen while drawn");
        assert!(d.sheet().marks.is_empty(), "no step yet");
        assert_eq!(h.release(&mut d), Done::Drawn);
        let Kind::Ink {
            points,
            color,
            highlighter,
            ..
        } = &d.sheet().marks[0].kind
        else {
            panic!()
        };
        assert_eq!((points.len(), color.a, *highlighter), (2, HIGHLIGHT_ALPHA, true));
        h.take(Tool::Pen);
        stroke(&mut h, &mut d, &[(10.0, 50.0), (20.0, 70.0), (60.0, 52.0)], EVEN);
        let Kind::Ink { points, color, .. } = &d.sheet().marks[1].kind else {
            panic!()
        };
        assert_eq!((points.len(), points[1].1.round(), color.a), (2, 50.0, 255));
        assert_eq!(stroke(&mut h, &mut d, &[(5.0, 5.0)], T), Done::Drawn, "a dot");
    }

    #[test]
    fn a_line_held_still_becomes_the_shape_it_means() {
        let (mut h, mut d) = hand(Tool::Pen);
        h.press(&mut d, (10.0, 10.0), T);
        assert!(!h.hold_still());
        (1..20).for_each(|i| h.drag(&mut d, (10.0 + 5.0 * i as f32, 10.0 + (i % 2) as f32), T));
        assert!(h.hold_still());
        h.drag(&mut d, (0.0, 90.0), T);
        h.release(&mut d);
        assert!(matches!(
            d.sheet().marks[0].kind,
            Kind::Shape { shape: Shape::Line, .. }
        ));
    }

    #[test]
    fn shapes_are_dragged_or_clicked_down_and_then_picked() {
        let (mut h, mut d) = hand(Tool::Shape(Shape::Square));
        stroke(&mut h, &mut d, &[(50.0, 40.0), (20.0, 10.0)], T);
        let m = &d.sheet().marks[0];
        assert_eq!(m.frame(), Some(Frame::new(20.0, 10.0, 30.0, 30.0)));
        assert_eq!(h.picked(), Some(m.id));
        stroke(&mut h, &mut d, &[(100.0, 10.0), (140.0, 20.0)], EVEN);
        assert_eq!(d.sheet().marks[1].frame(), Some(Frame::new(100.0, 10.0, 40.0, 40.0)));
        stroke(&mut h, &mut d, &[(80.0, 80.0)], T);
        assert_eq!(d.sheet().marks[2].frame().unwrap().center(), (80.0, 80.0));
        h.take(Tool::Shape(Shape::Arrow));
        assert_eq!(
            stroke(&mut h, &mut d, &[(180.0, 80.0)], T),
            Done::Nothing,
            "a line needs two ends"
        );
        stroke(&mut h, &mut d, &[(180.0, 90.0), (160.0, 80.0)], T);
        assert_eq!(d.sheet().marks[3].frame(), Some(Frame::new(180.0, 90.0, -20.0, -10.0)));
        h.take(Tool::Blur);
        assert_eq!(stroke(&mut h, &mut d, &[(190.0, 5.0)], T), Done::Nothing);
    }

    #[test]
    fn a_picked_mark_is_pulled_in_one_step() {
        let (mut h, mut d) = hand(Tool::Shape(Shape::Oval));
        stroke(&mut h, &mut d, &[(20.0, 20.0), (60.0, 60.0)], T);
        h.take(Tool::Pick);
        stroke(&mut h, &mut d, &[(40.0, 40.0), (45.0, 40.0), (50.0, 45.0)], T);
        assert_eq!(d.sheet().marks[0].frame(), Some(Frame::new(30.0, 25.0, 40.0, 40.0)));
        assert!(matches!(h.under(&d, (70.0, 65.0), T), Some((_, Hold::Side(_)))));
        stroke(&mut h, &mut d, &[(70.0, 65.0), (90.0, 85.0)], T);
        assert_eq!(d.sheet().marks[0].frame(), Some(Frame::new(30.0, 25.0, 60.0, 60.0)));
        d.undo();
        d.undo();
        assert_eq!(d.sheet().marks[0].frame(), Some(Frame::new(20.0, 20.0, 40.0, 40.0)));
        assert_eq!(
            stroke(&mut h, &mut d, &[(150.0, 90.0), (160.0, 95.0)], T),
            Done::Nothing
        );
        assert_eq!(h.picked(), None);
    }

    #[test]
    fn text_is_typed_into_when_put_down_and_when_clicked() {
        let (mut h, mut d) = hand(Tool::Text);
        let Done::Type(id) = stroke(&mut h, &mut d, &[(10.0, 10.0)], T) else {
            panic!()
        };
        assert_eq!(stroke(&mut h, &mut d, &[(14.0, 14.0)], T), Done::Type(id));
        assert_eq!(
            stroke(&mut h, &mut d, &[(14.0, 14.0), (24.0, 14.0)], T),
            Done::Drawn,
            "moved"
        );
    }

    #[test]
    fn marks_stand_upright_on_a_turned_picture() {
        let (mut h, mut d) = hand(Tool::Shape(Shape::Square));
        d.turn(1);
        // 40 wide and 10 high as shown.
        let (a, b) = (d.sheet().to_picture((10.0, 10.0)), d.sheet().to_picture((50.0, 20.0)));
        stroke(&mut h, &mut d, &[a, b], T);
        let f = d.sheet().marks[0].frame().unwrap();
        assert_eq!((f.w.round(), f.h.round(), f.turn), (40.0, 10.0, 270.0));
    }

    #[test]
    fn ink_follows_the_ruler_and_the_ruler_moves() {
        let (mut h, mut d) = hand(Tool::Pen);
        h.ruler = Some(Ruler {
            at: (100.0, 50.0),
            turn: 0.0,
            broad: 20.0,
        });
        stroke(&mut h, &mut d, &[(20.0, 62.0), (60.0, 75.0), (90.0, 55.0)], T);
        let Kind::Ink { points, .. } = &d.sheet().marks[0].kind else {
            panic!()
        };
        assert!(points.iter().all(|p| (p.1 - 62.0).abs() < 0.01), "{points:?}");
        assert_eq!(stroke(&mut h, &mut d, &[(50.0, 50.0), (55.0, 40.0)], T), Done::Nothing);
        assert_eq!(h.ruler.unwrap().at, (105.0, 40.0));
        stroke(&mut h, &mut d, &[(20.0, 90.0), (60.0, 95.0)], T);
        let Kind::Ink { points, .. } = &d.sheet().marks[1].kind else {
            panic!()
        };
        assert_eq!(points[1], (60.0, 95.0), "away from it, free");
    }

    #[test]
    fn the_eraser_takes_ink_only() {
        let (mut h, mut d) = hand(Tool::Pen);
        stroke(&mut h, &mut d, &[(10.0, 10.0), (10.0, 60.0)], T);
        h.take(Tool::Shape(Shape::Line));
        stroke(&mut h, &mut d, &[(30.0, 10.0), (30.0, 60.0)], T);
        h.take(Tool::Eraser);
        stroke(&mut h, &mut d, &[(0.0, 30.0), (60.0, 30.0)], T);
        assert_eq!(d.sheet().marks.len(), 1);
        h.press(&mut d, (5.0, 5.0), T);
        h.let_go();
        assert_eq!(h.release(&mut d), Done::Nothing);
    }
}
