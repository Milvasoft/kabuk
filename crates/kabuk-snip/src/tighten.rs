//! Precise selection: a roughly drawn area tightens to what is in it. The area's edge
//! says what the background is; rows and columns holding nothing but it are left out.

use crate::picture::Picture;
use crate::select::{Area, LEAST};

/// How far a channel may be from the background's and still count as it.
const NEAR: i32 = 12;

/// The part of `area` that holds something, with `margin` pixels of background around it
/// (never past the area); the area itself when its edge is no plain background or there
/// is nothing in it.
pub fn tighten(p: &Picture, area: Area, margin: i32) -> Area {
    let Some(a) = area.within(p.area()) else { return area };
    let Some(ground) = background(p, a) else { return a };
    let mut found: Option<(i32, i32, i32, i32)> = None;
    for y in a.y..a.bottom() {
        for x in a.x..a.right() {
            if !near(p.at(x as u32, y as u32), ground) {
                found = Some(match found {
                    None => (x, y, x, y),
                    Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
                });
            }
        }
    }
    let Some((l, t, r, b)) = found else { return a };
    let tight = Area::new(l - margin, t - margin, r - l + 1 + 2 * margin, b - t + 1 + 2 * margin);
    tight.within(a).filter(|t| t.w >= LEAST && t.h >= LEAST).unwrap_or(a)
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..3).all(|c| (i32::from(a[c]) - i32::from(b[c])).abs() <= NEAR)
}

/// The colour of most of the area's outermost pixels: more than half of them, or there is
/// no plain background.
fn background(p: &Picture, a: Area) -> Option<[u8; 4]> {
    let across = (a.x..a.right()).flat_map(|x| [(x, a.y), (x, a.bottom() - 1)]);
    let down = (a.y..a.bottom()).flat_map(|y| [(a.x, y), (a.right() - 1, y)]);
    let edge: Vec<[u8; 4]> = across.chain(down).map(|(x, y)| p.at(x as u32, y as u32)).collect();
    // A colour held by more than half survives this pairing off; it is then counted.
    let (mut best, mut lead) = (edge[0], 0usize);
    for &c in &edge {
        match (near(c, best), lead) {
            (true, _) => lead += 1,
            (false, 0) => (best, lead) = (c, 1),
            (false, _) => lead -= 1,
        }
    }
    (edge.iter().filter(|c| near(**c, best)).count() * 2 > edge.len()).then_some(best)
}

#[cfg(test)]
mod tests {
    //! Edge cases: an empty area, a busy edge, something touching the edge, an area partly
    //! off the picture, faint noise in the background.
    use super::*;

    fn with_box(b: Area) -> Picture {
        let px = (0..100i32 * 100)
            .flat_map(|i| {
                let noise = (i % 5) as u8;
                if b.holds((i % 100, i / 100)) {
                    [0, 0, 0, 255]
                } else {
                    [240 + noise, 240, 240, 255]
                }
            })
            .collect();
        Picture::new(100, 100, px).unwrap()
    }

    #[test]
    fn an_area_tightens_to_what_is_in_it() {
        let b = Area::new(40, 30, 20, 10);
        assert_eq!(tighten(&with_box(b), Area::new(10, 10, 80, 80), 0), b);
        assert_eq!(
            tighten(&with_box(b), Area::new(10, 10, 80, 80), 5),
            Area::new(35, 25, 30, 20)
        );
    }

    #[test]
    fn something_cut_by_the_edge_keeps_that_edge() {
        let p = with_box(Area::new(0, 30, 60, 10));
        assert_eq!(tighten(&p, Area::new(20, 10, 70, 80), 0), Area::new(20, 30, 40, 10));
    }

    #[test]
    fn an_area_with_nothing_to_tighten_to_stays() {
        let p = with_box(Area::new(40, 30, 20, 10));
        let empty = Area::new(0, 60, 50, 30);
        assert_eq!(tighten(&p, empty, 0), empty);
        assert_eq!(tighten(&p, Area::new(90, 90, 50, 50), 0), Area::new(90, 90, 10, 10));
        let busy = Picture::new(
            8,
            8,
            (0..64u32)
                .flat_map(|i| [(i * 37) as u8, (i * 91) as u8, (i * 53) as u8, 255])
                .collect(),
        )
        .unwrap();
        assert_eq!(tighten(&busy, busy.area(), 0), busy.area());
    }
}
