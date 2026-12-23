//! The program's own controls, built of nodes: bars of buttons, swatches and rows of
//! words. Each clickable thing carries its action; a click finds it again by its number.

use kabuk_ui::geom::{Insets, Point, Rect, Scale};
use kabuk_ui::node::{Align, FontRole, Layout, Node, Paint, Role, Span, TextSpec};
use kabuk_ui::render::{Gpu, Item, Palette};
use kabuk_win::msgloop::PxRect;
use kabuk_win::uia;

/// The name all of a bar's clickable regions share.
const HIT: &str = "capture";

/// Sizes in DIPs.
const BUTTON: f32 = 34.0;
const BUTTON_PAD: f32 = 10.0;
const RADIUS: f32 = 8.0;
const ICON: f32 = 18.0;
const GAP: f32 = 2.0;
const PANEL_PAD: f32 = 6.0;
const PANEL_RADIUS: f32 = 13.0;
const TEXT: f32 = 13.0;
const LINE: (f32, f32) = (1.0, 20.0);
const LINE_PAD: f32 = 5.0;
const SWATCH: f32 = 18.0;
const SWATCH_BOX: f32 = 26.0;
/// How finely a swatch's round edge is drawn, in pixels across.
const SWATCH_PX: u32 = 72;

/// What is built, and the action behind each number.
pub struct Controls<A> {
    actions: Vec<(A, String)>,
    hover: Option<u32>,
    text_scale: f32,
}

/// A button's looks.
#[derive(Default)]
pub struct Look<'a> {
    pub icon: Option<&'static str>,
    pub text: Option<&'a str>,
    /// What it does, for the tip and for screen readers.
    pub tip: String,
    pub on: bool,
    pub off: bool,
    /// The one to press: filled with the accent.
    pub main: bool,
}

impl<A: Clone + PartialEq> Controls<A> {
    pub fn new(hover: Option<u32>, text_scale: f32) -> Controls<A> {
        Controls {
            actions: Vec::new(),
            hover,
            text_scale,
        }
    }

    fn number(&mut self, action: A, tip: String) -> u32 {
        self.actions.push((action, tip));
        self.actions.len() as u32 - 1
    }

    pub fn button(&mut self, action: A, look: Look) -> Node {
        let hovered = !look.off && self.hover == Some(self.actions.len() as u32);
        let (fill, ink) = match (look.main, look.on) {
            (true, _) => (Role::AccentFill, Role::OnAccent),
            (_, true) => (Role::SurfaceSel, Role::Accent),
            _ if hovered => (Role::Surface, Role::Fg),
            _ => (Role::Clear, if look.off { Role::Faint } else { Role::Fg }),
        };
        let mut inside = Vec::new();
        inside.extend(look.icon.map(|i| Node::icon(i, ICON, ink)));
        inside.extend(look.text.map(|t| self.words(t, ink, 500)));
        let plain = look.text.is_none();
        let node = Node::row(inside)
            .gap(7.0)
            .padding(Insets::symmetric(
                if plain { (BUTTON - ICON) / 2.0 } else { BUTTON_PAD },
                0.0,
            ))
            .size(None, Some(BUTTON))
            .paint(Paint {
                fill,
                border: (hovered && look.main).then_some((Role::Fg, 1.0)),
                radius: RADIUS,
            });
        if look.off {
            return node;
        }
        let tip = if look.tip.is_empty() {
            look.text.unwrap_or_default().to_string()
        } else {
            look.tip
        };
        let n = self.number(action, tip);
        node.hit(HIT, n)
    }

    /// A round colour.
    pub fn swatch(&mut self, action: A, key: u64, on: bool, tip: String) -> Node {
        let hovered = self.hover == Some(self.actions.len() as u32);
        let n = self.number(action, tip);
        Node::layer(vec![Node::picture(key, SWATCH, SWATCH)])
            .size(Some(SWATCH_BOX), Some(SWATCH_BOX))
            .paint(Paint {
                fill: if hovered { Role::Surface } else { Role::Clear },
                border: on.then_some((Role::Accent, 2.0)),
                radius: SWATCH_BOX,
            })
            .hit(HIT, n)
    }

    /// Any node made clickable.
    pub fn area(&mut self, action: A, node: Node, tip: String) -> Node {
        let n = self.number(action, tip);
        node.hit(HIT, n)
    }

    pub fn is_hovered_next(&self) -> bool {
        self.hover == Some(self.actions.len() as u32)
    }

    pub fn words(&self, text: &str, color: Role, weight: u16) -> Node {
        words(text, color, TEXT * self.text_scale, weight)
    }

    pub fn action(&self, n: u32) -> Option<&A> {
        self.actions.get(n as usize).map(|(a, _)| a)
    }

    /// How many can be pressed.
    pub fn len(&self) -> u32 {
        self.actions.len() as u32
    }

    pub fn tip(&self, n: u32) -> Option<&str> {
        self.actions.get(n as usize).map(|(_, t)| t.as_str())
    }

    /// The parts of `layout` for screen readers, drawn at `at` in its window's pixels.
    pub fn parts(&self, layout: &Layout, at: (f32, f32), scale: Scale) -> Vec<uia::Part> {
        kabuk_ui::access::parts(layout)
            .into_iter()
            .filter_map(|p| {
                let px = |v: f32, by: f32| (v * scale.0 + by).round() as i32;
                Some(uia::Part {
                    id: uia::part_id(HIT, p.hit.value),
                    name: self.tip(p.hit.value).filter(|t| !t.is_empty())?.to_string(),
                    click: (px(p.reach.x, at.0), px(p.reach.y, at.1)),
                    role: uia::Role::Button,
                    rect: PxRect {
                        x: px(p.rect.x, at.0),
                        y: px(p.rect.y, at.1),
                        w: px(p.rect.w, 0.0),
                        h: px(p.rect.h, 0.0),
                    },
                    focused: false,
                    range: None,
                })
            })
            .collect()
    }
}

pub fn words(text: &str, color: Role, size: f32, weight: u16) -> Node {
    Node::text(TextSpec {
        spans: vec![Span {
            text: text.to_string(),
            color,
            weight,
            after: 0.0,
            underline: false,
            italic: false,
            spacing: 0.0,
        }],
        font: FontRole::Ui,
        size,
        max_width: None,
    })
}

/// Controls beside each other.
pub fn group(children: Vec<Node>) -> Node {
    Node::row(children).gap(GAP)
}

/// `children` beside each other in as many rows as `width` (DIPs) asks for; no row begins
/// or ends with a divider.
pub fn wrapped(gpu: &Gpu, children: Vec<Node>, width: f32) -> Node {
    let line = divider();
    let mut rows: Vec<(Vec<Node>, f32)> = Vec::new();
    for child in children {
        let w = kabuk_ui::node::layout(&child, Point::default(), &gpu.text).size.w;
        match rows.last_mut() {
            Some((row, used)) if *used + GAP + w <= width => {
                row.push(child);
                *used += GAP + w;
            }
            _ if child == line => {}
            _ => rows.push((vec![child], w)),
        }
    }
    let rows = rows.into_iter().map(|(mut row, _)| {
        while row.last() == Some(&line) {
            row.pop();
        }
        group(row)
    });
    Node::column(rows.collect()).gap(GAP).align(Align::Center)
}

pub fn divider() -> Node {
    Node::row(vec![Node::spacer(LINE.0, LINE.1).paint(Paint {
        fill: Role::Line,
        border: None,
        radius: 0.0,
    })])
    .padding(Insets::symmetric(LINE_PAD, 0.0))
}

/// A floating bar around `child`.
pub fn panel(child: Node) -> Node {
    Node::column(vec![child])
        .align(Align::Center)
        .padding(Insets::all(PANEL_PAD))
        .paint(Paint {
            fill: Role::Desk,
            border: Some((Role::GlassLine, 1.0)),
            radius: PANEL_RADIUS,
        })
}

/// Something laid out, and where it is drawn (pixels of its window).
pub struct Placed<A> {
    pub controls: Controls<A>,
    pub layout: Layout,
    pub at: (f32, f32),
    pub scale: Scale,
}

impl<A: Clone + PartialEq> Placed<A> {
    /// Lays `node` out; `place` puts its size (pixels) somewhere.
    pub fn new(
        gpu: &Gpu,
        controls: Controls<A>,
        node: &Node,
        scale: Scale,
        place: impl FnOnce((f32, f32)) -> (f32, f32),
    ) -> Placed<A> {
        let layout = kabuk_ui::node::layout(node, Point::default(), &gpu.text);
        let at = place((layout.size.w * scale.0, layout.size.h * scale.0));
        Placed {
            controls,
            layout,
            at: (at.0.round(), at.1.round()),
            scale,
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(
            self.at.0,
            self.at.1,
            self.layout.size.w * self.scale.0,
            self.layout.size.h * self.scale.0,
        )
    }

    pub fn holds(&self, p: (i32, i32)) -> bool {
        self.rect().contains(Point {
            x: p.0 as f32,
            y: p.1 as f32,
        })
    }

    /// The number of the control at `p`.
    pub fn hit(&self, p: (i32, i32)) -> Option<u32> {
        let p = Point {
            x: (p.0 as f32 - self.at.0) / self.scale.0,
            y: (p.1 as f32 - self.at.1) / self.scale.0,
        };
        self.layout.hit_test(p).map(|h| h.value)
    }

    pub fn item<'a>(&'a self, palette: &'a Palette) -> Item<'a> {
        Item::Nodes {
            layout: &self.layout,
            palette,
            scale: self.scale,
            at: self.at,
        }
    }

    pub fn parts(&self) -> Vec<uia::Part> {
        self.controls.parts(&self.layout, self.at, self.scale)
    }
}

/// A filled circle, for a colour's swatch; `None` is the crossed-out circle of "none".
pub fn swatch_picture(color: Option<kabuk_snip::marks::Color>) -> (u32, Vec<u8>) {
    let side = SWATCH_PX as f32;
    let mid = side / 2.0;
    let mut px = Vec::with_capacity((SWATCH_PX * SWATCH_PX * 4) as usize);
    for y in 0..SWATCH_PX {
        for x in 0..SWATCH_PX {
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let far = dx.hypot(dy);
            let inside = (mid - far).clamp(0.0, 1.0);
            // A thin grey rim keeps a colour near the panel's own in sight.
            let rim = (far - (mid - side / 18.0)).clamp(0.0, 1.0);
            let slash = 1.0 - ((dx + dy).abs() / std::f32::consts::SQRT_2 - side / 30.0).clamp(0.0, 1.0);
            let (c, a) = match color {
                Some(c) => (
                    [c.b, c.g, c.r].map(|v| f32::from(v) * (1.0 - rim * 0.5) + 128.0 * rim * 0.5),
                    inside,
                ),
                None => ([128.0; 3], inside * rim.max(slash)),
            };
            px.extend(c.map(|v| (v * a) as u8));
            px.push((a * 255.0) as u8);
        }
    }
    (SWATCH_PX, px)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a control that is off has no number, a scale other than 1, a place
    //! between controls.
    use super::*;

    #[test]
    fn a_bar_too_wide_for_its_place_gets_another_row() {
        let gpu = Gpu::new().unwrap();
        let one = || Node::spacer(30.0, 10.0);
        let row = || vec![one(), divider(), one(), divider(), one()];
        let size = |width| {
            let n = wrapped(&gpu, row(), width);
            kabuk_ui::node::layout(&n, Point::default(), &gpu.text).size
        };
        let whole = kabuk_ui::node::layout(&group(row()), Point::default(), &gpu.text).size;
        assert_eq!(size(whole.w + 1.0), whole);
        let two = size(whole.w - 1.0);
        assert!(two.w < whole.w && two.h > whole.h, "{two:?}");
        // Narrower than anything in it: one below the other, the dividers gone.
        let line = kabuk_ui::node::layout(&divider(), Point::default(), &gpu.text).size.w;
        assert_eq!(size(1.0).w, 30.0);
        assert_eq!(size(30.0 + GAP + line).w, 30.0);
    }

    #[test]
    fn a_click_finds_its_action() {
        let gpu = Gpu::new().unwrap();
        let mut c = Controls::new(None, 1.0);
        let look = |off| Look {
            icon: Some("pen"),
            tip: "Pen".into(),
            off,
            ..Look::default()
        };
        let node = group(vec![
            c.button("a", look(false)),
            c.button("b", look(true)),
            c.button("c", look(false)),
        ]);
        let placed = Placed::new(&gpu, c, &node, Scale(2.0), |_| (100.0, 50.0));
        let action = |x| placed.hit((x, 60)).and_then(|n| placed.controls.action(n).copied());
        assert_eq!(action(102), Some("a"));
        assert_eq!(action(100 + 80), None, "off");
        assert_eq!(action(100 + 150), Some("c"));
        assert_eq!(placed.hit((99, 60)), None);
        assert_eq!(placed.rect().h, 68.0);
        let parts = placed.parts();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (parts[0].name.as_str(), parts[0].rect.x, parts[0].rect.w),
            ("Pen", 100, 68)
        );
    }

    #[test]
    fn swatches_are_round() {
        let (side, px) = swatch_picture(Some(kabuk_snip::hand::COLORS[5]));
        assert_eq!(px.len(), (side * side * 4) as usize);
        assert_eq!(px[3], 0);
        let mid = ((side / 2 * side + side / 2) * 4) as usize;
        assert_eq!(px[mid..mid + 4], [35, 17, 232, 255]);
    }
}
