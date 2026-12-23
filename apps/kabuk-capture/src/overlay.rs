//! Choosing what to capture on the frozen screen (PLAN M24): the mode, the shape, and
//! what the mouse and the keys do. Pure; places are pixels of the whole desktop.

use kabuk_snip::select::{Area, Grip, Selection};

/// How near an edge the mouse takes hold of it, in DIPs.
const REACH: f32 = 6.0;
/// What an arrow key moves with Shift, in pixels.
const LEAP: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Picture,
    Video,
    Text,
    Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Rectangle,
    Window,
    /// One monitor.
    Screen,
    /// Every monitor in one picture.
    All,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub area: Area,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Win {
    pub id: u64,
    pub area: Area,
}

/// What was chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// An area of the monitor with this index; `tight` fits it to what it holds.
    Area {
        screen: usize,
        area: Area,
        tight: bool,
    },
    Window(Win),
    Screen(usize),
    All,
    Free {
        screen: usize,
        points: Vec<(i32, i32)>,
    },
    /// The colour of this pixel.
    Color((i32, i32)),
}

/// What a click or a key led to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Redraw,
    /// An area is chosen and waits to be used: it can still be changed.
    Settled,
    Take(Taken),
    Cancel,
}

/// A key as the overlay knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    /// Enter, or Space.
    Enter,
    Arrow(i32, i32),
    /// Alt+M: the next shape.
    NextShape,
}

#[derive(Clone, Debug)]
pub struct Overlay {
    what: What,
    shape: Shape,
    pub screens: Vec<Screen>,
    /// The windows that can be captured, front to back.
    pub windows: Vec<Win>,
    /// Where the mouse is.
    pub at: (i32, i32),
    /// Quick markup: the area stays, to be drawn on.
    marking: bool,
    selection: Option<(usize, Selection)>,
    settled: bool,
    free: Option<(usize, Vec<(i32, i32)>)>,
    /// The window or monitor clicked for a recording or a markup.
    pub chosen: Option<Taken>,
}

impl Overlay {
    pub fn new(what: What, shape: Shape, screens: Vec<Screen>, windows: Vec<Win>, at: (i32, i32)) -> Overlay {
        let mut o = Overlay {
            what,
            shape,
            screens,
            windows,
            at,
            marking: false,
            selection: None,
            settled: false,
            free: None,
            chosen: None,
        };
        o.set_shape(shape);
        o
    }

    pub fn what(&self) -> What {
        self.what
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn is_marking(&self) -> bool {
        self.marking && self.what == What::Picture
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// Being dragged now.
    pub fn is_held(&self) -> bool {
        self.free.is_some() || self.selection.as_ref().is_some_and(|(_, s)| s.is_held())
    }

    /// The shapes a mode has: only pictures can be free, only they can span monitors.
    pub fn shapes(&self) -> Vec<Shape> {
        let all = self.screens.len() > 1;
        let mut shapes = match self.what {
            What::Picture => vec![Shape::Rectangle, Shape::Window, Shape::Screen],
            What::Video => vec![Shape::Rectangle, Shape::Window, Shape::Screen],
            What::Text => vec![Shape::Rectangle, Shape::Window, Shape::Screen],
            What::Color => vec![],
        };
        if self.what == What::Picture {
            if all {
                shapes.push(Shape::All);
            }
            shapes.push(Shape::Free);
        }
        shapes
    }

    pub fn set_what(&mut self, what: What) {
        self.what = what;
        self.set_shape(self.shape);
    }

    pub fn set_shape(&mut self, shape: Shape) {
        let has = self.shapes();
        self.shape = if has.contains(&shape) { shape } else { Shape::Rectangle };
        self.start_over();
    }

    pub fn set_marking(&mut self, on: bool) {
        self.marking = on;
        self.start_over();
    }

    /// Chooses `area` of a monitor, to be used or changed.
    pub fn settle(&mut self, screen: usize, area: Area) {
        let bounds = self.screens[screen].area;
        let Some(area) = area.within(bounds) else { return };
        self.selection = Some((screen, Selection::with(bounds, area)));
        self.settled = true;
        self.chosen = None;
    }

    /// Forgets what was chosen.
    pub fn start_over(&mut self) {
        self.selection = None;
        self.free = None;
        self.chosen = None;
        self.settled = false;
    }

    /// The monitor the mouse is on; the nearest one off all of them.
    pub fn screen_at(&self, p: (i32, i32)) -> usize {
        let off = |a: Area| {
            let d = |v: i32, lo: i32, hi: i32| (lo - v).max(v - (hi - 1)).max(0);
            d(p.0, a.x, a.right()) + d(p.1, a.y, a.bottom())
        };
        (0..self.screens.len())
            .min_by_key(|i| off(self.screens[*i].area))
            .unwrap_or(0)
    }

    pub fn window_at(&self, p: (i32, i32)) -> Option<Win> {
        self.windows.iter().find(|w| w.area.holds(p)).copied()
    }

    /// The area chosen or being chosen, and its monitor.
    pub fn area(&self) -> Option<(usize, Area)> {
        let (i, s) = self.selection.as_ref()?;
        Some((*i, s.area()?))
    }

    pub fn free_line(&self) -> Option<&[(i32, i32)]> {
        self.free.as_ref().map(|(_, p)| &p[..])
    }

    /// What is bright: what would be captured now. Nothing before a rectangle is drawn.
    pub fn lit(&self) -> Vec<Area> {
        if let Some((_, a)) = self.area() {
            return vec![a];
        }
        match (&self.chosen, self.shape) {
            (Some(Taken::Window(w)), _) => vec![w.area],
            (_, Shape::Window) => self.window_at(self.at).map(|w| w.area).into_iter().collect(),
            (_, Shape::Screen) => vec![self.screens[self.screen_at(self.at)].area],
            (_, Shape::All) => self.screens.iter().map(|s| s.area).collect(),
            _ => Vec::new(),
        }
    }

    fn reach(&self, screen: usize) -> i32 {
        (REACH * self.screens[screen].scale).round() as i32
    }

    /// What of the settled area a press at `p` would hold.
    pub fn grip(&self, p: (i32, i32)) -> Option<Grip> {
        let (i, a) = self.area().filter(|_| self.settled)?;
        Grip::under(a, p, self.reach(i))
    }

    /// Whether a chosen area waits to be used instead of being taken at once.
    fn waits(&self) -> bool {
        self.is_marking() || self.what != What::Picture
    }

    pub fn press(&mut self, p: (i32, i32)) -> Step {
        self.at = p;
        let screen = self.screen_at(p);
        if self.what == What::Color {
            return Step::Nothing;
        }
        match self.shape {
            Shape::Rectangle => {
                let reach = self.reach(screen);
                match &mut self.selection {
                    Some((i, s)) if *i == screen && self.settled => s.press(p, reach),
                    _ => {
                        let mut s = Selection::on(self.screens[screen].area);
                        s.press(p, reach);
                        self.selection = Some((screen, s));
                    }
                }
                self.settled = false;
                Step::Redraw
            }
            Shape::Free => {
                self.free = Some((screen, vec![p]));
                Step::Redraw
            }
            // On an area made of a window or a monitor.
            _ if self.settled => {
                let reach = self.reach(screen);
                if let Some((i, s)) = &mut self.selection {
                    if *i == screen && s.area().is_some_and(|a| Grip::under(a, p, reach).is_some()) {
                        s.press(p, reach);
                        self.chosen = None;
                        self.settled = false;
                        return Step::Redraw;
                    }
                }
                self.start_over();
                Step::Redraw
            }
            _ => Step::Nothing,
        }
    }

    pub fn moved(&mut self, p: (i32, i32)) -> Step {
        let before = (self.lit(), self.at);
        self.at = p;
        if let Some((screen, points)) = &mut self.free {
            let b = self.screens[*screen].area;
            let p = (p.0.clamp(b.x, b.right() - 1), p.1.clamp(b.y, b.bottom() - 1));
            if points.last() != Some(&p) {
                points.push(p);
            }
            return Step::Redraw;
        }
        if let Some((_, s)) = self.selection.as_mut().filter(|(_, s)| s.is_held()) {
            s.drag(p);
            return Step::Redraw;
        }
        let seen = self.what == What::Color && before.1 != p;
        if seen || (!self.settled && before.0 != self.lit()) {
            Step::Redraw
        } else {
            Step::Nothing
        }
    }

    /// The button comes up; `tight` (Ctrl) fits the area to what it holds.
    pub fn release(&mut self, p: (i32, i32), tight: bool) -> Step {
        self.at = p;
        if self.what == What::Color {
            return Step::Take(Taken::Color(p));
        }
        if let Some((screen, points)) = self.free.take() {
            let area = Area::around(&points).filter(|a| a.w > 1 && a.h > 1);
            return match area {
                Some(_) => Step::Take(Taken::Free { screen, points }),
                None => Step::Redraw,
            };
        }
        if let Some((screen, s)) = self.selection.as_mut().filter(|(_, s)| s.is_held()) {
            let Some(area) = s.release() else {
                self.selection = None;
                return Step::Redraw;
            };
            let screen = *screen;
            return self.choose(Taken::Area { screen, area, tight });
        }
        if self.settled {
            return Step::Nothing;
        }
        match self.shape {
            Shape::Window => match self.window_at(p) {
                Some(w) => self.choose(Taken::Window(w)),
                None => Step::Nothing,
            },
            Shape::Screen => self.choose(Taken::Screen(self.screen_at(p))),
            Shape::All => Step::Take(Taken::All),
            _ => Step::Nothing,
        }
    }

    fn choose(&mut self, taken: Taken) -> Step {
        if !self.waits() {
            return Step::Take(taken);
        }
        let found = match &taken {
            Taken::Area { screen, area, .. } => Some((*screen, *area)),
            Taken::Window(w) => {
                let mid = (w.area.x + w.area.w / 2, w.area.y + w.area.h / 2);
                Some((self.screen_at(mid), w.area))
            }
            Taken::Screen(i) => Some((*i, self.screens[*i].area)),
            _ => None,
        };
        let Some((screen, area)) = found else {
            return Step::Take(taken);
        };
        self.selection = Some((screen, Selection::with(self.screens[screen].area, area)));
        self.chosen = Some(taken);
        self.settled = true;
        Step::Settled
    }

    /// What the settled area is, to be used: the window itself while it was not resized.
    pub fn taken(&self) -> Option<Taken> {
        let (screen, area) = self.area().filter(|_| self.settled)?;
        Some(match &self.chosen {
            Some(t @ (Taken::Window(_) | Taken::Screen(_))) => t.clone(),
            Some(Taken::Area { tight, .. }) => Taken::Area {
                screen,
                area,
                tight: *tight,
            },
            _ => Taken::Area {
                screen,
                area,
                tight: false,
            },
        })
    }

    /// A key. The arrows change a settled area, and else move the mouse ([`Self::at`]
    /// is where it is to go); Enter is its button then, down and up in turn.
    pub fn key(&mut self, key: Key, shift: bool, ctrl: bool) -> Step {
        match key {
            Key::Escape if self.settled || self.is_held() => {
                self.start_over();
                Step::Redraw
            }
            Key::Escape => Step::Cancel,
            Key::NextShape => {
                let has = self.shapes();
                if let Some(i) = has.iter().position(|s| *s == self.shape) {
                    self.set_shape(has[(i + 1) % has.len()]);
                }
                Step::Redraw
            }
            Key::Arrow(x, y) => {
                let by = if shift && !self.settled { LEAP } else { 1 };
                if let (true, Some((_, s))) = (self.settled, self.selection.as_mut()) {
                    s.nudge((x, y), shift);
                    if self.chosen.as_ref().is_some_and(|c| !matches!(c, Taken::Area { .. })) {
                        self.chosen = None;
                    }
                    return Step::Redraw;
                }
                let to = (self.at.0 + x * by, self.at.1 + y * by);
                let b = self.screens[self.screen_at(to)].area;
                self.at = (to.0.clamp(b.x, b.right() - 1), to.1.clamp(b.y, b.bottom() - 1));
                self.moved(self.at);
                Step::Redraw
            }
            Key::Enter => {
                if self.settled {
                    return self.taken().map_or(Step::Nothing, Step::Take);
                }
                let drawn = matches!(self.shape, Shape::Rectangle | Shape::Free) && self.what != What::Color;
                if drawn && !self.is_held() {
                    self.press(self.at)
                } else {
                    self.release(self.at, ctrl)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a click without a drag, a free line of one point, a shape the mode
    //! does not have, a drag off its monitor, a window resized after it was chosen, Esc
    //! with and without a selection, the desktop between windows, one monitor only.
    use super::*;

    fn overlay(what: What, shape: Shape) -> Overlay {
        let s = |x, w| Screen {
            area: Area::new(x, 0, w, 1000),
            scale: 1.0,
        };
        let w = |id, x, y| Win {
            id,
            area: Area::new(x, y, 400, 300),
        };
        Overlay::new(
            what,
            shape,
            vec![s(0, 1000), s(-800, 800)],
            vec![w(1, 100, 100), w(2, 300, 200)],
            (0, 0),
        )
    }

    fn drag(o: &mut Overlay, a: (i32, i32), b: (i32, i32)) -> Step {
        o.press(a);
        o.moved(b);
        o.release(b, false)
    }

    #[test]
    fn a_rectangle_is_taken_as_it_is_let_go() {
        let mut o = overlay(What::Picture, Shape::Rectangle);
        assert!(o.lit().is_empty());
        o.press((10, 10));
        assert_eq!(o.moved((110, 60)), Step::Redraw);
        assert_eq!(o.lit(), [Area::new(10, 10, 100, 50)]);
        let taken = Taken::Area {
            screen: 0,
            area: Area::new(10, 10, 100, 50),
            tight: true,
        };
        assert_eq!(o.release((110, 60), true), Step::Take(taken));
        assert_eq!(drag(&mut o, (5, 5), (5, 5)), Step::Redraw, "a click takes nothing");
        assert!(o.area().is_none());
        let Step::Take(Taken::Area { screen, area, .. }) = drag(&mut o, (-100, 10), (300, 60)) else {
            panic!()
        };
        assert_eq!(
            (screen, area),
            (1, Area::new(-100, 10, 100, 50)),
            "stays on its monitor"
        );
    }

    #[test]
    fn a_marked_area_waits_and_can_be_changed() {
        let mut o = overlay(What::Picture, Shape::Rectangle);
        o.set_marking(true);
        assert_eq!(drag(&mut o, (100, 100), (200, 200)), Step::Settled);
        assert_eq!(o.grip((200, 150)), Some(Grip { x: 1, y: 0 }));
        assert_eq!(drag(&mut o, (200, 150), (250, 150)), Step::Settled);
        assert_eq!(o.area(), Some((0, Area::new(100, 100, 150, 100))));
        o.key(Key::Arrow(1, 0), true, false);
        o.key(Key::Arrow(0, -1), false, false);
        assert_eq!(o.area(), Some((0, Area::new(100, 99, 151, 100))));
        assert!(matches!(
            o.key(Key::Enter, false, false),
            Step::Take(Taken::Area { .. })
        ));
        assert_eq!(o.key(Key::Escape, false, false), Step::Redraw);
        assert!(o.area().is_none());
        assert_eq!(o.key(Key::Escape, false, false), Step::Cancel);
    }

    #[test]
    fn windows_and_monitors_light_up_under_the_mouse() {
        let mut o = overlay(What::Picture, Shape::Window);
        assert_eq!(o.moved((350, 250)), Step::Redraw);
        assert_eq!(o.lit(), [Area::new(100, 100, 400, 300)], "the front one");
        assert_eq!(o.moved((351, 250)), Step::Nothing);
        o.press((350, 250));
        assert!(matches!(
            o.release((350, 250), false),
            Step::Take(Taken::Window(Win { id: 1, .. }))
        ));
        assert_eq!(o.release((900, 900), false), Step::Nothing, "no window there");
        o.set_shape(Shape::Screen);
        o.moved((-10, 10));
        assert_eq!(o.release((-10, 10), false), Step::Take(Taken::Screen(1)));
        o.set_shape(Shape::All);
        assert_eq!(o.lit().len(), 2);
        assert_eq!(o.release((-10, 10), false), Step::Take(Taken::All));
    }

    #[test]
    fn a_window_to_record_is_itself_until_it_is_resized() {
        let mut o = overlay(What::Video, Shape::Window);
        o.press((350, 250));
        assert_eq!(o.release((350, 250), false), Step::Settled);
        assert!(matches!(o.taken(), Some(Taken::Window(_))));
        drag(&mut o, (100, 250), (120, 250));
        let Some(Taken::Area { area, .. }) = o.taken() else {
            panic!()
        };
        assert_eq!(area, Area::new(120, 100, 380, 300));
        o.press((900, 900));
        assert!(o.taken().is_none(), "a press elsewhere starts over");
    }

    #[test]
    fn a_free_line_and_a_colour() {
        let mut o = overlay(What::Picture, Shape::Free);
        assert_eq!(drag(&mut o, (10, 10), (10, 10)), Step::Redraw);
        o.press((10, 10));
        o.moved((60, 10));
        o.moved((60, 70));
        assert_eq!(o.free_line().unwrap().len(), 3);
        assert!(matches!(
            o.release((60, 70), false),
            Step::Take(Taken::Free { screen: 0, .. })
        ));
        o.set_what(What::Color);
        assert!(o.shapes().is_empty());
        assert_eq!(o.moved((5, 6)), Step::Redraw);
        o.press((5, 6));
        assert_eq!(o.release((5, 6), false), Step::Take(Taken::Color((5, 6))));
    }

    #[test]
    fn the_keyboard_can_do_it_alone() {
        let mut o = overlay(What::Picture, Shape::Rectangle);
        o.at = (100, 100);
        o.key(Key::Enter, false, false);
        o.key(Key::Arrow(1, 0), true, false);
        o.key(Key::Arrow(0, 1), true, false);
        let taken = Taken::Area {
            screen: 0,
            area: Area::new(100, 100, 10, 10),
            tight: false,
        };
        assert_eq!(o.key(Key::Enter, false, false), Step::Take(taken));
        o.key(Key::NextShape, false, false);
        assert_eq!(o.shape(), Shape::Window);
        o.set_shape(Shape::Free);
        o.set_what(What::Video);
        assert_eq!(o.shape(), Shape::Rectangle, "a recording has no free shape");
    }
}
