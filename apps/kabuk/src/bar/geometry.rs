//! Where a bar goes on its monitor, in physical pixels and DIPs. Pure.

use kabuk_core::config::Edge;
use kabuk_ui::geom::{Point, Rect, Scale, Size};
use kabuk_win::msgloop::PxRect;

/// Sizes of a bar from the look's tokens (DIPs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarSize {
    /// Distance between the bar and the screen edge (`--edge`).
    pub distance: f32,
    /// Bar height on top/bottom (`--bar-h`).
    pub height: f32,
    /// Bar width on left/right (`--rail`).
    pub rail: f32,
}

impl BarSize {
    pub fn thickness(&self, edge: Edge) -> f32 {
        if vertical(edge) {
            self.rail
        } else {
            self.height
        }
    }

    /// Physical pixels reserved from the screen edge: the distance plus the bar.
    pub fn reserved_px(&self, edge: Edge, scale: Scale) -> i32 {
        scale.px(self.distance + self.thickness(edge))
    }
}

pub fn vertical(edge: Edge) -> bool {
    matches!(edge, Edge::Left | Edge::Right)
}

/// The content rectangle (DIPs) inside a bar window of `window` DIPs.
pub fn content(edge: Edge, window: Size, size: &BarSize) -> Rect {
    let d = size.distance;
    let t = size.thickness(edge);
    match edge {
        Edge::Top => Rect::new(d, d, window.w - 2.0 * d, t),
        Edge::Bottom => Rect::new(d, window.h - d - t, window.w - 2.0 * d, t),
        Edge::Left => Rect::new(d, d, t, window.h - 2.0 * d),
        Edge::Right => Rect::new(window.w - d - t, d, t, window.h - 2.0 * d),
    }
}

/// [`content`] centred across the window, for a bar on a background that fills the whole
/// window (DECISIONS D28): half the distance on the screen's side, half on the other.
pub fn centred(edge: Edge, window: Size, size: &BarSize) -> Rect {
    let c = content(edge, window, size);
    let half = size.distance / 2.0;
    match edge {
        Edge::Top => Rect { y: half, ..c },
        Edge::Bottom => Rect {
            y: window.h - half - c.h,
            ..c
        },
        Edge::Left => Rect { x: half, ..c },
        Edge::Right => Rect {
            x: window.w - half - c.w,
            ..c
        },
    }
}

/// [`centred`] with as much room at its ends as on its sides: Cam's pane stands in the
/// middle of the strip its bar reserves (DECISIONS D109; found by the user: it stood off the
/// screen's edge but against the windows).
pub fn pane(edge: Edge, window: Size, size: &BarSize) -> Rect {
    let c = centred(edge, window, size);
    let half = size.distance / 2.0;
    if vertical(edge) {
        Rect {
            y: half,
            h: window.h - size.distance,
            ..c
        }
    } else {
        Rect {
            x: half,
            w: window.w - size.distance,
            ..c
        }
    }
}

/// The OLED shift turned so that, across the bar, it moves toward the screen edge
/// (into the free distance) and never past the reserved strip.
pub fn shift_toward_edge(edge: Edge, (sx, sy): (i32, i32)) -> (i32, i32) {
    match edge {
        Edge::Top => (sx, -sy),
        Edge::Bottom => (sx, sy),
        Edge::Left => (-sx, sy),
        Edge::Right => (sx, sy),
    }
}

/// The window shapes of a layout's glass capsules: each in client pixels with its corner
/// radius (Damla's bar is cut to them, so only they are blurred and take the mouse).
pub fn sliver(edge: Edge, (w, h): (i32, i32), peek: i32) -> PxRect {
    let (x, y, sw, sh) = match edge {
        Edge::Bottom => (0, 0, w, peek),
        Edge::Top => (0, h - peek, w, peek),
        Edge::Right => (0, 0, peek, h),
        Edge::Left => (w - peek, 0, peek, h),
    };
    PxRect { x, y, w: sw, h: sh }
}

pub fn glass_shapes(layout: &kabuk_ui::node::Layout, origin: Point, scale: Scale) -> Vec<(PxRect, i32)> {
    layout
        .draws
        .iter()
        .filter_map(|d| match d {
            kabuk_ui::node::Draw::Panel { rect, paint } if paint.fill == kabuk_ui::node::Role::Glass => {
                let (x, y) = (scale.px(rect.x + origin.x), scale.px(rect.y + origin.y));
                let r = PxRect {
                    x,
                    y,
                    w: scale.px(rect.right() + origin.x) - x,
                    h: scale.px(rect.bottom() + origin.y) - y,
                };
                let radius = scale.px(paint.radius.min(rect.h / 2.0).min(rect.w / 2.0));
                Some((r, radius))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases: each edge, 100 % and 125 % scale, shifts on every edge stay inside
    //! the window.
    use super::*;

    const ADA: BarSize = BarSize {
        distance: 14.0,
        height: 38.0,
        rail: 54.0,
    };

    #[test]
    fn reserved_strip() {
        assert_eq!(ADA.reserved_px(Edge::Top, Scale(1.0)), 52);
        assert_eq!(ADA.reserved_px(Edge::Top, Scale(1.25)), 65);
        assert_eq!(ADA.reserved_px(Edge::Left, Scale(1.25)), 85);
    }

    #[test]
    fn content_per_edge() {
        let h = Size { w: 2048.0, h: 52.0 };
        assert_eq!(content(Edge::Top, h, &ADA), Rect::new(14.0, 14.0, 2020.0, 38.0));
        assert_eq!(content(Edge::Bottom, h, &ADA), Rect::new(14.0, 0.0, 2020.0, 38.0));
        let v = Size { w: 68.0, h: 1152.0 };
        assert_eq!(content(Edge::Left, v, &ADA), Rect::new(14.0, 14.0, 54.0, 1124.0));
        assert_eq!(content(Edge::Right, v, &ADA), Rect::new(0.0, 14.0, 54.0, 1124.0));
    }

    /// Reported by the user: on the strip the capsules sat against its inner side.
    #[test]
    fn content_on_a_background_is_centred_across() {
        let h = Size { w: 2048.0, h: 52.0 };
        assert_eq!(centred(Edge::Top, h, &ADA), Rect::new(14.0, 7.0, 2020.0, 38.0));
        assert_eq!(centred(Edge::Bottom, h, &ADA), Rect::new(14.0, 7.0, 2020.0, 38.0));
        let v = Size { w: 68.0, h: 1152.0 };
        assert_eq!(centred(Edge::Left, v, &ADA), Rect::new(7.0, 14.0, 54.0, 1124.0));
        assert_eq!(centred(Edge::Right, v, &ADA), Rect::new(7.0, 14.0, 54.0, 1124.0));
        // A look on the screen's edge has nothing to centre.
        let flush = BarSize { distance: 0.0, ..ADA };
        let h = Size { w: 2048.0, h: 38.0 };
        assert_eq!(centred(Edge::Top, h, &flush), content(Edge::Top, h, &flush));
    }

    #[test]
    fn shifts_stay_inside_the_window() {
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let window = if vertical(edge) {
                Size { w: 68.0, h: 1152.0 }
            } else {
                Size { w: 2048.0, h: 52.0 }
            };
            for c in [content(edge, window, &ADA), centred(edge, window, &ADA)] {
                for step in 0..8 {
                    let (dx, dy) = shift_toward_edge(edge, kabuk_core::oled::shift_at(step));
                    let moved = c.offset(dx as f32, dy as f32);
                    assert!(moved.x >= 0.0 && moved.y >= 0.0, "{edge:?} {step}");
                    assert!(
                        moved.right() <= window.w && moved.bottom() <= window.h,
                        "{edge:?} {step}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_sliver_is_the_side_left_on_the_screen() {
        let size = (1000, 60);
        let at = |edge| {
            let r = sliver(edge, size, 3);
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(at(Edge::Bottom), (0, 0, 1000, 3));
        assert_eq!(at(Edge::Top), (0, 57, 1000, 3));
        assert_eq!(at(Edge::Right), (0, 0, 3, 60));
        assert_eq!(at(Edge::Left), (997, 0, 3, 60));
    }

    /// Found by looking at Cam's pane at 125 %: the glass ended a pixel past its panel, a
    /// dark line under it. A shape ends where the panel's edge is, not its rounded size on.
    #[test]
    fn the_glass_ends_where_its_panel_does() {
        use kabuk_ui::node::{Draw, Layout, Paint, Role};
        let l = Layout {
            draws: vec![Draw::Panel {
                rect: Rect::new(6.0, 6.0, 34.0, 34.0),
                paint: Paint {
                    fill: Role::Glass,
                    border: None,
                    radius: 16.0,
                },
            }],
            ..Layout::default()
        };
        let (r, _) = glass_shapes(&l, Point::default(), Scale(1.25))[0];
        assert_eq!((r.y + r.h, r.x + r.w), (50, 50));
    }

    /// Found by the user: Cam's pane did not stand in the middle of its room.
    #[test]
    fn a_pane_has_the_same_room_on_every_side() {
        let s = BarSize {
            distance: 12.0,
            height: 42.0,
            rail: 58.0,
        };
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let window = if vertical(edge) {
                Size { w: 70.0, h: 1000.0 }
            } else {
                Size { w: 1000.0, h: 54.0 }
            };
            let r = pane(edge, window, &s);
            assert_eq!(
                (r.x, r.y, window.w - r.right(), window.h - r.bottom()),
                (6.0, 6.0, 6.0, 6.0),
                "{edge:?}"
            );
        }
    }

    #[test]
    fn only_the_glass_capsules_cut_the_window() {
        use kabuk_ui::node::{Draw, Layout, Paint, Role};
        let panel = |x: f32, fill: Role| Draw::Panel {
            rect: kabuk_ui::geom::Rect::new(x, 4.0, 100.0, 40.0),
            paint: Paint {
                fill,
                border: None,
                radius: 999.0,
            },
        };
        let l = Layout {
            draws: vec![
                panel(10.0, Role::Glass),
                panel(200.0, Role::Accent),
                panel(300.0, Role::Glass),
            ],
            ..Layout::default()
        };
        let shapes = glass_shapes(&l, Point { x: 2.0, y: 1.0 }, Scale(2.0));
        assert_eq!(
            shapes,
            vec![
                (
                    PxRect {
                        x: 24,
                        y: 10,
                        w: 200,
                        h: 80
                    },
                    40
                ),
                (
                    PxRect {
                        x: 604,
                        y: 10,
                        w: 200,
                        h: 80
                    },
                    40
                ),
            ]
        );
    }
}
