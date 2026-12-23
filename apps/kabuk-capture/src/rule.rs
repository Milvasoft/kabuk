//! The ruler's looks: a see-through strip with marks along both edges.

use kabuk_snip::hand::Ruler;
use kabuk_snip::marks::Pt;
use kabuk_theme::Color;
use kabuk_ui::render::Item;

/// Its breadth and length in DIPs, how far its marks are apart, and how long they are.
const BROAD: f32 = 56.0;
const LONG: f32 = 900.0;
const STEP: f32 = 10.0;
const MARK: f32 = 7.0;
const LONG_MARK: f32 = 13.0;
/// Every how many marks one is long.
const LONG_EVERY: i32 = 5;
const PLATE: Color = Color {
    r: 236,
    g: 236,
    b: 240,
    a: 0.72,
};
const INK: Color = Color {
    r: 40,
    g: 40,
    b: 48,
    a: 0.9,
};

/// A ruler at `at`, level; `k` picture pixels make a DIP.
pub fn new(at: Pt, k: f32) -> Ruler {
    Ruler {
        at,
        turn: 0.0,
        broad: BROAD * k,
    }
}

/// `shown` puts a place of the picture on the screen.
pub fn items(r: Ruler, shown: &impl Fn(Pt) -> Pt) -> Vec<Item<'static>> {
    let k = r.broad / BROAD;
    let (s, c) = r.turn.to_radians().sin_cos();
    let at = |x: f32, y: f32| shown((r.at.0 + x * c - y * s, r.at.1 + x * s + y * c));
    let (x, y) = (LONG * k / 2.0, r.broad / 2.0);
    let mut items = vec![Item::Patch {
        points: vec![at(-x, -y), at(x, -y), at(x, y), at(-x, y)].into(),
        color: PLATE,
    }];
    let half = (LONG / STEP / 2.0) as i32;
    for i in -half..=half {
        let long = if i % LONG_EVERY == 0 { LONG_MARK } else { MARK } * k;
        let x = i as f32 * STEP * k;
        for side in [-1.0, 1.0] {
            items.push(Item::Path {
                points: vec![at(x, side * y), at(x, side * (y - long))].into(),
                color: INK,
                width: 1.0,
            });
        }
    }
    items
}
