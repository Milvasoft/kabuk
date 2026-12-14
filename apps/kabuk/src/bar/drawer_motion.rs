//! How files move in and out of the drawer (DECISIONS D112, asked for by the user): a
//! dropped file hops from the mouse into its row and settles with a small bounce, the
//! drawer's icon on the bar bouncing with it; a file taken out hangs under the mouse as a
//! card until it is dropped. Pure.

use std::f32::consts::{PI, TAU};

use kabuk_ui::geom::{Insets, Point, Scale};
use kabuk_ui::node::{Align, Node, Paint, Role};

use super::drawer_panel::{words, DrawerStyle, Item};
use super::tooltip::TipStyle;

/// Sizes in DIPs, times in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightStyle {
    /// From the mouse to the row, and the bounce there.
    pub fly: f32,
    pub settle: f32,
    /// How long after the one before it each file of a drop leaves.
    pub apart: f32,
    /// A picture's size under the mouse, and how far it hops off its line.
    pub carried: f32,
    pub hop: f32,
    /// How much a landed picture and the icon on the bar grow at most (of their size), and
    /// how far a picture sways on its way (degrees).
    pub bounce: f32,
    pub icon_bounce: f32,
    pub sway: f32,
    /// How much the icon on the bar grows while a drag it would take is over it.
    pub lifted: f32,
    /// The most files of one drop that fly; the others are there at once.
    pub most: usize,
}

pub const FLIGHT: FlightStyle = FlightStyle {
    fly: 0.42,
    settle: 0.32,
    apart: 0.07,
    carried: 48.0,
    hop: 44.0,
    bounce: 0.3,
    icon_bounce: 0.35,
    sway: 14.0,
    lifted: 0.25,
    most: 5,
};

/// Where a flying picture is: its centre, size and turn (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Point,
    pub size: f32,
    pub turn: f32,
}

/// A dropped file's way into its row, between the centres of its picture (DIPs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub from: Point,
    pub to: Point,
    /// How far off the straight line it is half way.
    pub bow: Point,
    pub delay: f32,
}

/// How long a row takes to come forward under the mouse or to go back (seconds).
pub const LIFT: f32 = 0.14;

/// A row coming forward under the mouse (`up`) or going back, since `from` (0-1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    pub row: u32,
    pub up: bool,
    pub from: f32,
}

impl Lift {
    /// How far forward it is `t` seconds after it started.
    pub fn at(&self, t: f32) -> f32 {
        let to = if self.up { 1.0 } else { 0.0 };
        let left = 1.0 - (t / LIFT).clamp(0.0, 1.0);
        to + (self.from - to) * left * left * left
    }
}

/// A bounce that dies out: 0 at both ends of `u` (0-1), first up to about 1.
fn bounce(u: f32) -> f32 {
    if (0.0..1.0).contains(&u) {
        (u * TAU).sin() * (1.0 - u) * 1.3
    } else {
        0.0
    }
}

impl Flight {
    /// The way of file number `order` of a drop. It hops up, or to the side where there
    /// is no room above (a bar at the top, the screen's edge at `top`).
    pub fn new(from: Point, to: Point, top: f32, order: usize, f: &FlightStyle) -> Flight {
        let room = from.y.min(to.y) - f.carried / 2.0 - top;
        let bow = if room >= f.hop / 2.0 {
            Point {
                x: 0.0,
                y: -f.hop.min(room),
            }
        } else {
            Point {
                x: if to.x > from.x { -f.hop } else { f.hop },
                y: 0.0,
            }
        };
        Flight {
            from,
            to,
            bow,
            delay: order as f32 * f.apart,
        }
    }

    /// When it has landed, and when it rests (seconds after the drop).
    pub fn lands(&self, f: &FlightStyle) -> f32 {
        self.delay + f.fly
    }

    pub fn rests(&self, f: &FlightStyle) -> f32 {
        self.lands(f) + f.settle
    }

    /// Where its picture is `t` seconds after the drop, `landed` big in its row; `None`
    /// once it rests there and the row draws it.
    pub fn spot(&self, t: f32, landed: f32, f: &FlightStyle) -> Option<Spot> {
        if t >= self.rests(f) {
            return None;
        }
        let u = ((t - self.delay) / f.fly).clamp(0.0, 1.0);
        let eased = u * u * (3.0 - 2.0 * u);
        let off = (PI * u).sin();
        let after = bounce((t - self.lands(f)) / f.settle);
        Some(Spot {
            at: Point {
                x: self.from.x + (self.to.x - self.from.x) * eased + self.bow.x * off,
                y: self.from.y + (self.to.y - self.from.y) * eased + self.bow.y * off,
            },
            size: (f.carried + (landed - f.carried) * eased) * (1.0 + f.bounce * after),
            turn: f.sway * (TAU * u).sin() * (1.0 - u),
        })
    }
}

/// The size of the drawer's icon on the bar (1 at rest) `since` seconds after a file
/// landed, or while a drag is `over` it.
pub fn icon_size(over: bool, since: Option<f32>, f: &FlightStyle) -> f32 {
    match since {
        Some(t) if t >= 0.0 => 1.0 + f.icon_bounce * bounce(t / f.settle),
        _ if over => 1.0 + f.lifted,
        _ => 1.0,
    }
}

/// The picture of a file, or its place while it is loading.
pub fn picture(item: &Item, size: f32) -> Node {
    match item.picture {
        Some(key) => Node::image(key, size),
        None => Node::icon("file", size, Role::Dim),
    }
}

/// The card under the mouse while `item` (the first of `count` files) is dragged.
pub fn held(item: &Item, count: usize, text_scale: f32, s: &TipStyle, d: &DrawerStyle) -> Node {
    let size = s.text * text_scale;
    let mut parts = vec![
        picture(item, d.picture),
        words(item.name.clone(), Role::Fg, size, d.width / 2.0),
    ];
    if count > 1 {
        parts.push(
            Node::row(vec![words(format!("+{}", count - 1), Role::OnAccent, size, d.width)])
                .padding(Insets::symmetric(d.pad, 1.0))
                .paint(Paint {
                    fill: Role::AccentFill,
                    border: None,
                    radius: s.radius,
                }),
        );
    }
    Node::row(parts)
        .gap(d.gap)
        .align(Align::Center)
        .padding(Insets::all(d.pad))
        .paint(Paint {
            fill: Role::Surface,
            border: Some((Role::Accent, s.border)),
            radius: s.radius,
        })
}

/// Where the held card's top left corner is for a mouse at (x, y): beside the pointer's
/// tip, so neither hides the other.
pub fn held_at((x, y): (i32, i32), scale: Scale) -> (i32, i32) {
    const BESIDE: (f32, f32) = (14.0, 12.0);
    (x + scale.px(BESIDE.0), y + scale.px(BESIDE.1))
}

#[cfg(test)]
mod tests {
    //! Edge cases: before its turn, at the start, landing, after it rests; a bar at the
    //! top (no room above); no bounce before the landing.
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn a_file_hops_from_the_mouse_into_its_row() {
        let f = &FLIGHT;
        let way = Flight::new(p(300.0, 500.0), p(200.0, 400.0), 0.0, 0, f);
        let start = way.spot(0.0, 32.0, f).unwrap();
        assert_eq!((start.at, start.size), (p(300.0, 500.0), f.carried));
        let half = way.spot(f.fly / 2.0, 32.0, f).unwrap();
        assert!((half.at.x - 250.0).abs() < 0.1 && (half.at.y - (450.0 - f.hop)).abs() < 0.1);
        let landed = way.spot(f.fly, 32.0, f).unwrap();
        assert!((landed.at.x - 200.0).abs() < 0.1 && (landed.at.y - 400.0).abs() < 0.1);
        assert!((landed.size - 32.0).abs() < 0.1 && landed.turn.abs() < 0.1);
        let bounced = way.spot(f.fly + f.settle / 4.0, 32.0, f).unwrap();
        assert!(bounced.size > 36.0 && bounced.size < 42.0, "{bounced:?}");
        assert_eq!(way.spot(f.fly + f.settle, 32.0, f), None);
    }

    #[test]
    fn the_files_of_a_drop_leave_one_after_another() {
        let f = &FLIGHT;
        let third = Flight::new(p(0.0, 200.0), p(9.0, 300.0), 0.0, 2, f);
        assert_eq!(third.spot(f.apart, 32.0, f).unwrap().at, p(0.0, 200.0));
        assert!((third.lands(f) - 2.0 * f.apart - f.fly).abs() < 1e-5);
    }

    #[test]
    fn under_a_bar_at_the_top_it_swings_to_the_side() {
        let f = &FLIGHT;
        let way = Flight::new(p(300.0, 20.0), p(200.0, 80.0), 0.0, 0, f);
        assert_eq!(way.bow, p(f.hop, 0.0));
        for i in 0..20 {
            let s = way.spot(f.fly * i as f32 / 20.0, 32.0, f).unwrap();
            assert!(s.at.y >= 20.0, "over the screen's edge: {s:?}");
        }
    }

    #[test]
    fn a_row_comes_forward_and_goes_back_from_where_it_is() {
        let up = Lift {
            row: 0,
            up: true,
            from: 0.0,
        };
        assert_eq!((up.at(0.0), up.at(LIFT), up.at(9.0)), (0.0, 1.0, 1.0));
        let half = up.at(LIFT / 3.0);
        assert!(half > 0.5 && half < 1.0);
        let back = Lift {
            up: false,
            from: half,
            ..up
        };
        assert_eq!((back.at(0.0), back.at(LIFT)), (half, 0.0));
    }

    #[test]
    fn the_icon_bounces_once_a_file_landed() {
        let f = &FLIGHT;
        assert_eq!(icon_size(false, None, f), 1.0);
        assert_eq!(icon_size(true, None, f), 1.0 + f.lifted);
        assert_eq!(icon_size(false, Some(-0.1), f), 1.0);
        assert!(icon_size(false, Some(f.settle / 4.0), f) > 1.25);
        assert!(icon_size(false, Some(f.settle * 0.75), f) < 1.0);
        assert_eq!(icon_size(false, Some(f.settle), f), 1.0);
    }
}
