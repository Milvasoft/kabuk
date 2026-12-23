//! Draw and hold: a line, an arrow, a circle or a square drawn by hand becomes a neat one.

use crate::marks::{Frame, Pt, Shape};

/// The smallest drawing looked at, in pixels across.
const LEAST: f32 = 16.0;
/// How far a line may bend, as a part of its length.
const BEND: f32 = 0.08;
/// How near its start a round drawing must end, as a part of the way drawn.
const GAP: f32 = 0.15;
/// How far on average the outline may be from the true shape, as a part of its half size.
const OFF: f32 = 0.12;
/// How long an arrow's head may be, as a part of the arrow.
const HEAD: f32 = 0.45;
/// Sides closer in length than this are made equal: a circle, a square.
const EVEN: f32 = 0.15;

/// The neat shape the drawing means, if it means one.
pub fn neat(points: &[Pt]) -> Option<(Shape, Frame)> {
    let (&first, &last) = (points.first()?, points.last()?);
    let (lo, hi) = points.iter().fold((first, first), |(lo, hi), p| {
        ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1)))
    });
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    if w.max(h) < LEAST {
        return None;
    }
    let way = length(points);
    if straight(points) {
        return Some((Shape::Line, Frame::from_to(first, last)));
    }
    if let Some(tip) = arrow(points) {
        return Some((Shape::Arrow, Frame::from_to(first, points[tip])));
    }
    if apart(first, last) > way * GAP || w.min(h) < LEAST {
        return None;
    }
    let (cx, cy, rx, ry) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0, w / 2.0, h / 2.0);
    let mean = |off: &dyn Fn(f32, f32) -> f32| {
        // Weighed by the way drawn, so a slow corner does not count for more.
        let (mut sum, mut total) = (0.0, 0.0);
        for pair in points.windows(2) {
            let step = apart(pair[0], pair[1]);
            sum += step * off(((pair[1].0 - cx) / rx).abs(), ((pair[1].1 - cy) / ry).abs());
            total += step;
        }
        sum / total
    };
    let oval = mean(&|x, y| (x.hypot(y) - 1.0).abs());
    let square = mean(&|x, y| (x.max(y) - 1.0).abs());
    let (shape, off) = if oval < square {
        (Shape::Oval, oval)
    } else {
        (Shape::Square, square)
    };
    if off > OFF {
        return None;
    }
    let side = (w + h) / 2.0;
    let (w, h) = if (w - h).abs() < side * EVEN {
        (side, side)
    } else {
        (w, h)
    };
    Some((shape, Frame::new(cx - w / 2.0, cy - h / 2.0, w, h)))
}

fn apart(a: Pt, b: Pt) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn length(points: &[Pt]) -> f32 {
    points.windows(2).map(|p| apart(p[0], p[1])).sum()
}

/// Whether the points run along one line without turning back.
fn straight(points: &[Pt]) -> bool {
    let (a, b) = (points[0], points[points.len() - 1]);
    let long = apart(a, b);
    if long < LEAST {
        return false;
    }
    let off = |p: &Pt| ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)).abs() / long;
    points.iter().all(|p| off(p) <= long * BEND) && length(points) < long * (1.0 + 2.0 * BEND)
}

/// The arrow's tip: the point furthest from the start, reached in a straight line, with a
/// short head drawn after it that lies on both sides.
fn arrow(points: &[Pt]) -> Option<usize> {
    let start = points[0];
    let far = points.iter().map(|p| apart(start, *p)).fold(0.0, f32::max);
    // The head comes back to the tip, so the tip is where the way out first ends.
    let near = points.iter().position(|p| apart(start, *p) >= far * (1.0 - BEND))?;
    let tip = near
        + points[near..]
            .windows(2)
            .take_while(|p| apart(start, p[1]) > apart(start, p[0]))
            .count();
    let long = apart(start, points[tip]);
    if tip == 0 || !straight(&points[..=tip]) {
        return None;
    }
    let head = &points[tip..];
    if head.iter().any(|p| apart(*p, points[tip]) > long * HEAD) {
        return None;
    }
    let side = |p: &Pt| {
        ((points[tip].0 - start.0) * (p.1 - start.1) - (points[tip].1 - start.1) * (p.0 - start.0)) / (long * long)
    };
    let (lo, hi) = head
        .iter()
        .map(side)
        .fold((0f32, 0f32), |(l, h), s| (l.min(s), h.max(s)));
    (lo < -BEND / 2.0 && hi > BEND / 2.0).then_some(tip)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a dot, a scribble, an open curve, a shaky hand, a circle drawn past
    //! its start.
    use super::*;

    /// The corners joined by points with a shaky hand's error.
    fn drawn(corners: &[Pt], shake: f32) -> Vec<Pt> {
        let mut out = Vec::new();
        for (n, c) in corners.windows(2).enumerate() {
            for i in 0..=30 {
                let t = i as f32 / 30.0;
                let s = shake * ((i * 7 + n * 13) as f32).sin();
                out.push((c[0].0 + (c[1].0 - c[0].0) * t + s, c[0].1 + (c[1].1 - c[0].1) * t + s));
            }
        }
        out
    }

    fn round(rx: f32, ry: f32, turns: f32) -> Vec<Pt> {
        (0..=100)
            .map(|i| {
                let a = i as f32 / 100.0 * std::f32::consts::TAU * turns;
                (200.0 + rx * a.cos(), 200.0 + ry * a.sin() + (i as f32).sin())
            })
            .collect()
    }

    #[test]
    fn each_shape_is_known() {
        let line = neat(&drawn(&[(0.0, 0.0), (200.0, 60.0)], 2.0)).unwrap();
        assert_eq!(line.0, Shape::Line);
        let arrow = neat(&drawn(
            &[(0.0, 0.0), (200.0, 0.0), (170.0, -25.0), (200.0, 0.0), (170.0, 25.0)],
            1.0,
        ))
        .unwrap();
        assert_eq!(arrow.0, Shape::Arrow);
        assert!(
            (arrow.1.w - 200.0).abs() < 4.0 && arrow.1.h.abs() < 4.0,
            "{:?}",
            arrow.1
        );
        let square = drawn(
            &[(10.0, 10.0), (110.0, 12.0), (108.0, 112.0), (9.0, 110.0), (10.0, 10.0)],
            1.5,
        );
        let square = neat(&square).unwrap();
        assert_eq!(square.0, Shape::Square);
        assert_eq!(square.1.w, square.1.h);
        assert_eq!(neat(&round(80.0, 78.0, 1.05)).unwrap().0, Shape::Oval);
        let oval = neat(&round(120.0, 50.0, 1.0)).unwrap();
        assert_eq!(oval.0, Shape::Oval);
        assert!(oval.1.w > oval.1.h * 2.0);
    }

    #[test]
    fn anything_else_stays_as_drawn() {
        assert!(neat(&[]).is_none());
        assert!(neat(&[(5.0, 5.0), (6.0, 6.0)]).is_none());
        assert!(neat(&round(80.0, 80.0, 0.6)).is_none(), "an open curve");
        let scribble = drawn(
            &[
                (0.0, 0.0),
                (90.0, 80.0),
                (10.0, 70.0),
                (95.0, 5.0),
                (40.0, 90.0),
                (0.0, 0.0),
            ],
            1.0,
        );
        assert!(neat(&scribble).is_none());
    }
}
