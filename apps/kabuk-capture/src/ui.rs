//! The program's own controls, built of nodes: bars of buttons, swatches and rows of
//! words. Each clickable thing carries its action; a click finds it again by its number.

use std::borrow::Cow;

use kabuk_ui::geom::{Insets, Point, Rect, Scale};
use kabuk_ui::node::{Align, Axis, FontRole, Layout, Node, Paint, Role, Span, TextSpec};
use kabuk_ui::render::{Gpu, Item, Palette};
use kabuk_win::msgloop::PxRect;
use kabuk_win::uia;

/// The name all of a bar's clickable regions share.
const HIT: &str = "capture";

/// Sizes in DIPs.
const BUTTON: f32 = 34.0;
const BUTTON_PAD: f32 = 10.0;
const ICON: f32 = 18.0;
/// The three dots are as wide as its stroke: thicker than the other icons'.
const MORE: &str = "more";
const MORE_STROKE: f32 = 3.0;
const GAP: f32 = 2.0;
const PANEL_PAD: f32 = 6.0;
/// Between the rows of one plate, above and below the line that parts them.
const ROW_GAP: f32 = 6.0;
const HAIR: f32 = 1.0;
/// How much of the accent is behind what is chosen, in percent.
pub const ON_TINT: u8 = 18;
pub const ON: Role = Role::AccentTint(ON_TINT);
const TEXT: f32 = 13.0;
const LINE: (f32, f32) = (1.0, 20.0);
const LINE_PAD: f32 = 5.0;
const SWATCH: f32 = 18.0;
const SWATCH_BOX: f32 = 26.0;
/// How finely a swatch's round edge is drawn, in pixels across.
const SWATCH_PX: u32 = 72;

/// What the look gives every control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub text_scale: f32,
    /// A floating bar's or menu's plate.
    pub plate: Paint,
}

impl Style {
    /// A button's corners, as far inside the plate's as the button is.
    pub fn button_radius(&self) -> f32 {
        (self.plate.radius - PANEL_PAD).clamp(0.0, BUTTON / 2.0)
    }

    fn border(&self) -> f32 {
        self.plate.border.map_or(0.0, |b| b.1)
    }
}

/// One control's action, and what it is called.
struct Control<A> {
    action: A,
    name: String,
    /// The name is not written on it.
    is_silent: bool,
}

/// What is built, and the action behind each number.
pub struct Controls<A> {
    actions: Vec<Control<A>>,
    hover: Option<u32>,
    style: Style,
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
    pub fn new(hover: Option<u32>, style: Style) -> Controls<A> {
        Controls {
            actions: Vec::new(),
            hover,
            style,
        }
    }

    fn number(&mut self, action: A, name: String, is_silent: bool) -> u32 {
        self.actions.push(Control {
            action,
            name,
            is_silent,
        });
        self.actions.len() as u32 - 1
    }

    pub fn button(&mut self, action: A, look: Look) -> Node {
        let hovered = !look.off && self.hover == Some(self.actions.len() as u32);
        let (fill, ink) = match (look.main, look.on) {
            (true, _) => (Role::AccentFill, Role::OnAccent),
            (_, true) => (ON, Role::Accent),
            _ if hovered => (Role::SurfaceSel, Role::Fg),
            _ => (Role::Clear, if look.off { Role::Faint } else { Role::Fg }),
        };
        let mut inside = Vec::new();
        inside.extend(look.icon.map(|i| match i {
            MORE => Node::icon(i, ICON, ink).stroke(MORE_STROKE),
            _ => Node::icon(i, ICON, ink),
        }));
        // Letters need more contrast than an icon: the accent is behind them, not in them.
        let letters = if look.on && !look.main { Role::Fg } else { ink };
        inside.extend(look.text.map(|t| self.words(t, letters, 500)));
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
                radius: self.style.button_radius(),
            });
        if look.off {
            return node;
        }
        let silent = !look.tip.is_empty();
        let name = if silent {
            look.tip
        } else {
            look.text.unwrap_or_default().to_string()
        };
        let n = self.number(action, name, silent);
        node.hit(HIT, n)
    }

    /// A round colour.
    pub fn swatch(&mut self, action: A, key: u64, on: bool, tip: String) -> Node {
        let hovered = self.hover == Some(self.actions.len() as u32);
        let n = self.number(action, tip, true);
        Node::layer(vec![Node::picture(key, SWATCH, SWATCH)])
            .size(Some(SWATCH_BOX), Some(SWATCH_BOX))
            .paint(Paint {
                fill: if hovered { Role::SurfaceSel } else { Role::Clear },
                border: on.then_some((Role::Accent, 2.0)),
                radius: SWATCH_BOX,
            })
            .hit(HIT, n)
    }

    /// Any node made clickable.
    pub fn area(&mut self, action: A, node: Node, tip: String) -> Node {
        let n = self.number(action, tip, true);
        node.hit(HIT, n)
    }

    pub fn is_hovered_next(&self) -> bool {
        self.hover == Some(self.actions.len() as u32)
    }

    pub fn words(&self, text: &str, color: Role, weight: u16) -> Node {
        words(text, color, TEXT * self.style.text_scale, weight)
    }

    pub fn action(&self, n: u32) -> Option<&A> {
        self.actions.get(n as usize).map(|c| &c.action)
    }

    /// How many can be pressed.
    pub fn len(&self) -> u32 {
        self.actions.len() as u32
    }

    fn name(&self, n: u32) -> Option<&str> {
        self.actions.get(n as usize).map(|c| c.name.as_str())
    }

    /// What the control does, when that is not written on it.
    pub fn tip(&self, n: u32) -> Option<&str> {
        let c = self.actions.get(n as usize)?;
        (c.is_silent && !c.name.is_empty()).then_some(c.name.as_str())
    }

    /// The parts of `layout` for screen readers, drawn at `at` in its window's pixels.
    pub fn parts(&self, layout: &Layout, at: (f32, f32), scale: Scale) -> Vec<uia::Part> {
        kabuk_ui::access::parts(layout)
            .into_iter()
            .filter_map(|p| {
                let px = |v: f32, by: f32| (v * scale.0 + by).round() as i32;
                Some(uia::Part {
                    id: uia::part_id(HIT, p.hit.value),
                    name: self.name(p.hit.value).filter(|t| !t.is_empty())?.to_string(),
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
        let w = self::width(gpu, &child);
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

/// `rows` below each other on one plate, a line across it between them.
pub fn stacked(rows: Vec<Node>) -> Node {
    let mut all = Vec::new();
    for row in rows {
        if !all.is_empty() {
            all.push(Node::spacer(HAIR, HAIR).fill(Axis::Row, 0.0).paint(Paint {
                fill: Role::Line,
                border: None,
                radius: 0.0,
            }));
        }
        all.push(row);
    }
    Node::column(all).gap(ROW_GAP)
}

/// How wide (DIPs) `node` is by itself.
pub fn width(gpu: &Gpu, node: &Node) -> f32 {
    kabuk_ui::node::layout(node, Point::default(), &gpu.text).size.w
}

/// A floating bar around `child`: the look's own plate.
pub fn panel(style: &Style, child: Node) -> Node {
    Node::column(vec![child])
        .align(Align::Center)
        .padding(Insets::all(PANEL_PAD + style.border()))
        .paint(style.plate)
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

    /// Where control `n` is, in the window's pixels.
    pub fn control_rect(&self, n: u32) -> Option<Rect> {
        let (r, _) = self.layout.hits.iter().find(|(_, h)| h.value == n)?;
        let k = self.scale.0;
        Some(Rect::new(self.at.0 + r.x * k, self.at.1 + r.y * k, r.w * k, r.h * k))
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
            layout: Cow::Borrowed(&self.layout),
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

    fn style(radius: f32) -> Style {
        Style {
            text_scale: 1.0,
            plate: Paint {
                radius,
                ..kabuk_ui::skin::plate(kabuk_core::config::Look::Ada)
            },
        }
    }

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
        let mut c = Controls::new(None, style(22.0));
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

    /// Found by the user: two black bars, one below the other. What belongs together is on
    /// one plate, a line as wide as its rows between them.
    #[test]
    fn rows_that_belong_together_share_one_plate() {
        let gpu = Gpu::new().unwrap();
        let s = style(22.0);
        let row = |w| Node::spacer(w, 20.0);
        let of = |n: Node| kabuk_ui::node::layout(&n, Point::default(), &gpu.text);
        let l = of(panel(&s, stacked(vec![row(200.0), row(90.0)])));
        let fills = |role| {
            let drawn = l.draws.iter().filter_map(move |d| match d {
                kabuk_ui::node::Draw::Panel { rect, paint } if paint.fill == role => Some(*rect),
                _ => None,
            });
            drawn.collect::<Vec<Rect>>()
        };
        assert_eq!(fills(Role::Surface).len(), 1);
        let line = fills(Role::Line);
        assert_eq!((line.len(), line[0].w, line[0].h), (1, 200.0, HAIR));
        // One row has no line.
        let one = of(panel(&s, stacked(vec![row(200.0)])));
        assert_eq!(one.draws.len(), 1);
    }

    #[test]
    fn buttons_follow_the_plates_corners() {
        assert_eq!(style(0.0).button_radius(), 0.0);
        assert_eq!(style(3.0).button_radius(), 0.0);
        assert_eq!(style(14.0).button_radius(), 14.0 - PANEL_PAD);
        assert_eq!(style(999.0).button_radius(), BUTTON / 2.0);
    }

    /// A tooltip says only what is not written on the control; screen readers get both.
    #[test]
    fn only_a_control_without_words_has_a_tip() {
        let gpu = Gpu::new().unwrap();
        let mut c = Controls::new(None, style(22.0));
        let pen = Look {
            icon: Some("pen"),
            tip: "Pen".into(),
            ..Look::default()
        };
        let save = Look {
            text: Some("Save"),
            ..Look::default()
        };
        let node = group(vec![c.button("a", pen), c.button("b", save)]);
        assert_eq!((c.tip(0), c.tip(1), c.tip(2)), (Some("Pen"), None, None));
        let placed = Placed::new(&gpu, c, &node, Scale(2.0), |_| (10.0, 20.0));
        assert_eq!(placed.parts()[1].name, "Save");
        assert_eq!(
            placed.control_rect(0),
            Some(Rect::new(10.0, 20.0, 2.0 * BUTTON, 2.0 * BUTTON))
        );
        assert_eq!(placed.control_rect(2), None);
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
