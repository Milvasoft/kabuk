//! The drawing tools' bar, the same in the editor and on the screen before a capture:
//! the tools, what the tool in hand draws with, and what a press on each does.

use kabuk_snip::hand::{Hand, Pens, Tool, COLORS, EMOJI, HIGHLIGHTS};
use kabuk_snip::marks::{Across, Color, Down, Drawing, Hold, Kind, Lettering, Mark, Shape};
use kabuk_snip::select::Grip;
use kabuk_ui::geom::Insets;
use kabuk_ui::node::{Node, Role};
use kabuk_win::msgloop::vk;

use crate::env::Env;
use crate::paint::new_key;
use crate::ui::{divider, group, swatch_picture, words, wrapped, Controls, Look};

/// The widths a line has, in pixels, one step after the other.
const WIDTHS: [f32; 13] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 10.0, 14.0, 20.0, 28.0, 36.0, 48.0, 64.0];
const SIZES: [f32; 14] = [
    10.0, 12.0, 14.0, 16.0, 20.0, 24.0, 28.0, 36.0, 48.0, 60.0, 72.0, 96.0, 144.0, 200.0,
];
const BLOCKS: [u32; 6] = [6, 9, 12, 18, 26, 40];
/// How see-through a colour can be, of 255.
const ALPHAS: [u8; 5] = [26, 64, 128, 191, 255];
/// How many steps a key takes with Shift.
const LEAP: f32 = 10.0;
const EMOJI_SIZE: f32 = 18.0;
const EMOJI_PAD: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Tool(Tool),
    /// A colour of the tool's palette, for what [`Bar::second`] says.
    Color(usize),
    /// No outline, no fill, no highlight.
    Without,
    /// Choosing the fill (a text's highlight) instead of the line (its letters).
    Second(bool),
    Width(i32),
    Alpha(i32),
    Block(i32),
    Emoji(usize),
    Size(i32),
    Bold,
    Italic,
    Underline,
    Across(Across),
    Down(Down),
    /// Opens the list of fonts.
    Fonts,
    Ruler,
    EraseAll,
    Delete,
    Undo,
    Redo,
}

/// The graphics card's pictures of the colours.
pub struct Swatches {
    colors: Vec<u64>,
    highlights: Vec<u64>,
    none: u64,
}

impl Swatches {
    pub fn new(env: &Env) -> Swatches {
        let make = |c: Option<Color>| {
            let (side, px) = swatch_picture(c);
            let key = new_key();
            env.gpu.images.set(key, side, px);
            key
        };
        Swatches {
            colors: COLORS.map(|c| make(Some(c))).into(),
            highlights: HIGHLIGHTS.map(|c| make(Some(c))).into(),
            none: make(None),
        }
    }
}

/// What the bar itself remembers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub second: bool,
}

fn tool_look(t: Tool) -> (&'static str, &'static str) {
    match t {
        Tool::Pick => ("pointer", "cap-tool-pick"),
        Tool::Pen => ("pen", "cap-tool-pen"),
        Tool::Highlighter => ("marker", "cap-tool-highlighter"),
        Tool::Eraser => ("eraser", "cap-tool-eraser"),
        Tool::Shape(_) => ("shapes", "cap-tool-shapes"),
        Tool::Emoji => ("emoji", "cap-tool-emoji"),
        Tool::Text => ("letters", "cap-tool-text"),
        Tool::Blur => ("blur", "cap-tool-blur"),
        Tool::Redact => ("hide", "cap-tool-redact"),
    }
}

fn shape_look(s: Shape) -> (&'static str, &'static str) {
    match s {
        Shape::Square => ("square", "cap-shape-square"),
        Shape::Oval => ("oval", "cap-shape-oval"),
        Shape::Line => ("line", "cap-shape-line"),
        Shape::Arrow => ("arrow", "cap-shape-arrow"),
    }
}

/// The tools themselves; `act` makes the caller's action of each. None is lit while
/// something else than drawing goes on (`draws` is false).
pub fn tools<A: Clone + PartialEq>(
    c: &mut Controls<A>,
    env: &Env,
    act: impl Fn(Act) -> A,
    (hand, d): (&Hand, &Drawing),
    draws: bool,
) -> Node {
    let now = hand.tool();
    let shape = match now {
        Tool::Shape(s) => s,
        _ => Shape::Square,
    };
    let all = [
        Tool::Pick,
        Tool::Pen,
        Tool::Highlighter,
        Tool::Eraser,
        Tool::Shape(shape),
        Tool::Emoji,
        Tool::Text,
        Tool::Blur,
        Tool::Redact,
    ];
    let mut row: Vec<Node> = all
        .into_iter()
        .map(|t| {
            let (icon, tip) = tool_look(t);
            let look = Look {
                icon: Some(icon),
                tip: env.tr(tip),
                on: draws && t == now,
                ..Look::default()
            };
            c.button(act(Act::Tool(t)), look)
        })
        .collect();
    row.push(divider());
    for (a, icon, tip, can) in [
        (Act::Undo, "undo", "cap-undo", d.can_undo()),
        (Act::Redo, "redo", "cap-redo", d.can_redo()),
    ] {
        let look = Look {
            icon: Some(icon),
            tip: env.tr(tip),
            off: !can,
            ..Look::default()
        };
        row.push(c.button(act(a), look));
    }
    group(row)
}

/// The name of the tool in hand, where it has nothing to choose.
pub fn name(env: &Env, hand: &Hand) -> String {
    env.tr(tool_look(hand.tool()).1)
}

/// What the tool in hand, or the mark picked, draws with; `None` when there is nothing
/// to choose. It is no wider than `width` DIPs.
pub fn options<A: Clone + PartialEq>(
    c: &mut Controls<A>,
    env: &Env,
    act: impl Fn(Act) -> A,
    (hand, d, bar, swatches): (&Hand, &Drawing, Bar, &Swatches),
    width: f32,
) -> Option<Node> {
    let picked = hand.picked().and_then(|id| d.mark(id)).map(|m| &m.kind);
    let p = &hand.pens;
    let mut row: Vec<Node> = Vec::new();
    let steps = |c: &mut Controls<A>, make: fn(i32) -> Act, tip: &str, value: String| {
        let one = |c: &mut Controls<A>, by: i32, icon: &'static str, word: &str| {
            let look = Look {
                icon: Some(icon),
                tip: env.tr_args(word, &[("what", env.tr(tip).into())]),
                ..Look::default()
            };
            c.button(act(make(by)), look)
        };
        let less = one(c, -1, "minus", "cap-less");
        let shown = c.words(&value, Role::Dim, 500);
        let more = one(c, 1, "plus", "cap-more-of");
        group(vec![less, shown, more])
    };
    let colors = |c: &mut Controls<A>, keys: &[u64], palette: &[Color], now: Option<Color>, none: bool| {
        let same = |a: Color, b: Option<Color>| b.is_some_and(|b| (a.r, a.g, a.b) == (b.r, b.g, b.b));
        let mut row = Vec::new();
        if none {
            row.push(c.swatch(
                act(Act::Without),
                swatches.none,
                now.is_none(),
                env.tr("cap-color-none"),
            ));
        }
        for (i, key) in keys.iter().enumerate() {
            let tip = kabuk_snip::color::text(
                (palette[i].r, palette[i].g, palette[i].b),
                kabuk_snip::color::Format::Hex,
            );
            row.push(c.swatch(act(Act::Color(i)), *key, same(palette[i], now), tip));
        }
        group(row)
    };
    let two = |c: &mut Controls<A>, first: &str, second: &str| {
        let one = |c: &mut Controls<A>, on: bool, word: &str| {
            let text = env.tr(word);
            let look = Look {
                text: Some(&text),
                on: bar.second == on,
                ..Look::default()
            };
            c.button(act(Act::Second(on)), look)
        };
        group(vec![one(c, false, first), one(c, true, second)])
    };
    let whole = |v: f32| format!("{v:.0}");
    match shown_as(hand.tool(), picked) {
        Tool::Pick => {}
        Tool::Pen => {
            row.push(colors(c, &swatches.colors, &COLORS, Some(p.pen.0), false));
            row.push(divider());
            row.push(steps(c, Act::Width, "cap-width", whole(p.pen.1)));
        }
        Tool::Highlighter => {
            row.push(colors(
                c,
                &swatches.highlights,
                &HIGHLIGHTS,
                Some(p.highlighter.0),
                false,
            ));
            row.push(divider());
            row.push(steps(c, Act::Width, "cap-width", whole(p.highlighter.1)));
        }
        Tool::Eraser => {
            let text = env.tr("cap-erase-all");
            row.push(c.button(
                act(Act::EraseAll),
                Look {
                    icon: Some("trash"),
                    text: Some(&text),
                    ..Look::default()
                },
            ));
        }
        Tool::Shape(now) => {
            if picked.is_none() {
                for s in [Shape::Square, Shape::Oval, Shape::Line, Shape::Arrow] {
                    let (icon, tip) = shape_look(s);
                    row.push(c.button(
                        act(Act::Tool(Tool::Shape(s))),
                        Look {
                            icon: Some(icon),
                            tip: env.tr(tip),
                            on: s == now,
                            ..Look::default()
                        },
                    ));
                }
                row.push(divider());
            }
            let ends = now.has_ends();
            if !ends {
                row.push(two(c, "cap-outline", "cap-fill"));
            }
            let color = if bar.second && !ends { p.fill } else { p.line };
            row.push(colors(c, &swatches.colors, &COLORS, color, !ends));
            row.push(divider());
            row.push(steps(c, Act::Width, "cap-width", whole(p.line_width)));
            let alpha = color.map_or(255, |c| c.a);
            row.push(steps(
                c,
                Act::Alpha,
                "cap-opacity",
                format!("{:.0} %", f32::from(alpha) / 2.55),
            ));
        }
        Tool::Emoji => {
            for (i, e) in EMOJI.iter().enumerate() {
                let node = Node::row(vec![words(e, Role::Fg, EMOJI_SIZE, 400)])
                    .padding(Insets::all(EMOJI_PAD))
                    .paint(kabuk_ui::node::Paint {
                        fill: match (*e == p.emoji, c.is_hovered_next()) {
                            (true, _) => Role::SurfaceSel,
                            (_, true) => Role::Surface,
                            _ => Role::Clear,
                        },
                        border: None,
                        radius: 8.0,
                    });
                row.push(c.area(act(Act::Emoji(i)), node, (*e).to_string()));
            }
        }
        Tool::Text => {
            let l = &p.lettering;
            row.push(c.button(
                act(Act::Fonts),
                Look {
                    text: Some(&l.font),
                    tip: env.tr("cap-font"),
                    ..Look::default()
                },
            ));
            row.push(steps(c, Act::Size, "cap-size", whole(l.size)));
            for (a, text, tip, on) in [
                (Act::Bold, "B", "cap-bold", l.bold),
                (Act::Italic, "I", "cap-italic", l.italic),
                (Act::Underline, "U", "cap-underline", l.underline),
            ] {
                row.push(c.button(
                    act(a),
                    Look {
                        text: Some(text),
                        tip: env.tr(tip),
                        on,
                        ..Look::default()
                    },
                ));
            }
            row.push(divider());
            for (a, icon, tip, on) in [
                (
                    Act::Across(Across::Left),
                    "align-left",
                    "cap-left",
                    l.across == Across::Left,
                ),
                (
                    Act::Across(Across::Center),
                    "align-center",
                    "cap-center",
                    l.across == Across::Center,
                ),
                (
                    Act::Across(Across::Right),
                    "align-right",
                    "cap-right",
                    l.across == Across::Right,
                ),
                (Act::Down(Down::Top), "align-top", "cap-top", l.down == Down::Top),
                (
                    Act::Down(Down::Middle),
                    "align-middle",
                    "cap-middle",
                    l.down == Down::Middle,
                ),
                (
                    Act::Down(Down::Bottom),
                    "align-bottom",
                    "cap-bottom",
                    l.down == Down::Bottom,
                ),
            ] {
                row.push(c.button(
                    act(a),
                    Look {
                        icon: Some(icon),
                        tip: env.tr(tip),
                        on,
                        ..Look::default()
                    },
                ));
            }
            row.push(divider());
            row.push(two(c, "cap-letters", "cap-highlight"));
            let color = if bar.second { l.highlight } else { Some(l.color) };
            row.push(colors(c, &swatches.colors, &COLORS, color, bar.second));
        }
        Tool::Blur => row.push(steps(c, Act::Block, "cap-strength", p.block.to_string())),
        Tool::Redact => {}
    }
    if matches!(hand.tool(), Tool::Pen | Tool::Highlighter) {
        row.push(divider());
        row.push(c.button(
            act(Act::Ruler),
            Look {
                icon: Some("ruler"),
                tip: env.tr("cap-ruler"),
                on: hand.ruler.is_some(),
                ..Look::default()
            },
        ));
    }
    if picked.is_some() {
        row.push(c.button(
            act(Act::Delete),
            Look {
                icon: Some("trash"),
                tip: env.tr("cap-delete"),
                ..Look::default()
            },
        ));
    }
    (!row.is_empty()).then(|| wrapped(&env.gpu, row, width))
}

/// The tool whose options are shown: the picked mark's own.
fn shown_as(tool: Tool, picked: Option<&Kind>) -> Tool {
    match picked {
        Some(Kind::Shape { shape, .. }) => Tool::Shape(*shape),
        Some(Kind::Emoji { .. }) => Tool::Emoji,
        Some(Kind::Text { .. }) => Tool::Text,
        Some(Kind::Blur { .. }) => Tool::Blur,
        Some(Kind::Redact { .. }) => Tool::Redact,
        Some(Kind::Ink { .. }) | None => tool,
    }
}

/// The value `by` steps from `now` in `steps`.
fn step<T: Copy + PartialOrd>(steps: &[T], now: T, by: i32) -> T {
    let i = steps.iter().position(|s| *s >= now).unwrap_or(steps.len() - 1) as i32;
    steps[(i + by).clamp(0, steps.len() as i32 - 1) as usize]
}

/// The pens as the picked mark was drawn, so its options show its own values.
pub fn match_pens(pens: &mut Pens, mark: &Mark) {
    match &mark.kind {
        Kind::Shape { fill, line, .. } => {
            pens.fill = *fill;
            pens.line = line.map(|l| l.0);
            if let Some((_, w)) = line {
                pens.line_width = *w;
            }
        }
        Kind::Text { lettering, .. } => pens.lettering = lettering.clone(),
        Kind::Blur { block, .. } => pens.block = *block,
        Kind::Emoji { text, .. } => pens.emoji.clone_from(text),
        Kind::Ink { .. } | Kind::Redact { .. } => {}
    }
}

/// `mark` drawn with `pens`.
fn with_pens(mark: &Mark, pens: &Pens) -> Mark {
    let mut m = mark.clone();
    match &mut m.kind {
        Kind::Shape { shape, fill, line, .. } => {
            *fill = pens.fill.filter(|_| !shape.has_ends());
            let some = pens.line.or(shape.has_ends().then_some(COLORS[5]));
            *line = some.map(|c| (c, pens.line_width));
        }
        Kind::Text { lettering, .. } => *lettering = pens.lettering.clone(),
        Kind::Blur { block, .. } => *block = pens.block,
        Kind::Emoji { text, .. } => text.clone_from(&pens.emoji),
        Kind::Ink { .. } | Kind::Redact { .. } => {}
    }
    m
}

/// Does what a press asked for; what is picked changes with the pens.
pub fn apply(act: Act, hand: &mut Hand, d: &mut Drawing, bar: &mut Bar) {
    let picked = hand.picked().and_then(|id| d.mark(id)).cloned();
    let kind = shown_as(hand.tool(), picked.as_ref().map(|m| &m.kind));
    let palette = if kind == Tool::Highlighter {
        &HIGHLIGHTS[..]
    } else {
        &COLORS[..]
    };
    let p = &mut hand.pens;
    match act {
        Act::Tool(t) => {
            hand.take(t);
            bar.second = false;
            return;
        }
        Act::Color(i) => {
            let Some(c) = palette.get(i).copied() else { return };
            let kept = |old: Option<Color>| Color {
                a: old.map_or(255, |o| o.a),
                ..c
            };
            match kind {
                Tool::Pen => p.pen.0 = c,
                Tool::Highlighter => p.highlighter.0 = c,
                Tool::Text if bar.second => p.lettering.highlight = Some(c),
                Tool::Text => p.lettering.color = c,
                Tool::Shape(s) if bar.second && !s.has_ends() => p.fill = Some(kept(p.fill)),
                Tool::Shape(_) => p.line = Some(kept(p.line)),
                _ => {}
            }
        }
        Act::Without => match kind {
            Tool::Text => p.lettering.highlight = None,
            _ if bar.second => p.fill = None,
            // Something of a shape has to be seen.
            _ if p.fill.is_some() => p.line = None,
            _ => {}
        },
        Act::Second(on) => {
            bar.second = on;
            return;
        }
        Act::Width(by) => {
            let w = match kind {
                Tool::Pen => &mut p.pen.1,
                Tool::Highlighter => &mut p.highlighter.1,
                _ => &mut p.line_width,
            };
            *w = step(&WIDTHS, *w, by);
        }
        Act::Alpha(by) => {
            let c = if bar.second { &mut p.fill } else { &mut p.line };
            if let Some(c) = c {
                c.a = step(&ALPHAS, c.a, by);
            }
        }
        Act::Block(by) => p.block = step(&BLOCKS, p.block, by),
        Act::Emoji(i) => {
            if let Some(e) = EMOJI.get(i) {
                p.emoji = (*e).to_string();
            }
        }
        Act::Size(by) => p.lettering.size = step(&SIZES, p.lettering.size, by),
        Act::Bold => p.lettering.bold ^= true,
        Act::Italic => p.lettering.italic ^= true,
        Act::Underline => p.lettering.underline ^= true,
        Act::Across(a) => p.lettering.across = a,
        Act::Down(a) => p.lettering.down = a,
        Act::Fonts | Act::Ruler => return,
        Act::EraseAll => {
            d.remove_where(|m| matches!(m.kind, Kind::Ink { .. }));
            return;
        }
        Act::Delete => {
            if let Some(m) = picked {
                d.remove(m.id);
                hand.pick(None);
            }
            return;
        }
        Act::Undo | Act::Redo => {
            if act == Act::Undo {
                d.undo();
            } else {
                d.redo();
            }
            if hand.picked().is_some_and(|id| d.mark(id).is_none()) {
                hand.pick(None);
            }
            return;
        }
    }
    if let Some(m) = picked {
        d.replace(with_pens(&m, &hand.pens));
    }
}

/// The keys that change the picked mark: the arrows move it, with Ctrl they make it
/// larger or smaller, with Alt they turn it; Shift takes longer steps. Tab with Ctrl
/// picks the next one, Delete removes it. `step` is the least visible move.
pub fn key(key: usize, (shift, ctrl, alt): (bool, bool, bool), step: f32, hand: &mut Hand, d: &mut Drawing) -> bool {
    if key == vk::TAB && ctrl {
        let marks = &d.sheet().marks;
        let at = marks.iter().position(|m| Some(m.id) == hand.picked());
        let n = marks.len();
        let next = match at {
            _ if n == 0 => return false,
            Some(i) if shift => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None => 0,
        };
        let m = marks[next].clone();
        hand.take(Tool::Pick);
        match_pens(&mut hand.pens, &m);
        hand.pick(Some(m.id));
        return true;
    }
    let Some(m) = hand.picked().and_then(|id| d.mark(id)).cloned() else {
        return false;
    };
    let (x, y) = match key {
        vk::LEFT => (-1.0, 0.0),
        vk::RIGHT => (1.0, 0.0),
        vk::UP => (0.0, -1.0),
        vk::DOWN => (0.0, 1.0),
        vk::DELETE | vk::BACK => {
            d.remove(m.id);
            hand.pick(None);
            return true;
        }
        _ => return false,
    };
    let by = step * if shift { LEAP } else { 1.0 };
    let from = m.frame().map(|f| f.at(Grip { x: 1, y: 1 })).unwrap_or_default();
    let to = (from.0 + x * by, from.1 + y * by);
    d.replace(if alt {
        m.turned(x * if shift { LEAP } else { 1.0 })
    } else if ctrl {
        let end = match m.handles(0.0).len() {
            0 => Hold::Whole,
            2 => Hold::End,
            _ => Hold::Side(Grip { x: 1, y: 1 }),
        };
        m.pulled(end, from, to, false)
    } else {
        m.pulled(Hold::Whole, from, to, false)
    });
    true
}

/// Another font for the text in hand.
pub fn set_font(font: &str, hand: &mut Hand, d: &mut Drawing) {
    hand.pens.lettering = Lettering {
        font: font.to_string(),
        ..hand.pens.lettering.clone()
    };
    if let Some(m) = hand.picked().and_then(|id| d.mark(id)).cloned() {
        d.replace(with_pens(&m, &hand.pens));
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a line without a colour, a shape without outline and fill, steps past
    //! both ends, a size between steps, an undo that takes the picked mark away.
    use super::*;
    use kabuk_snip::hand::Touch;

    const T: Touch = Touch {
        reach: 4.0,
        above: 20.0,
        even: false,
    };

    fn drawn(tool: Tool) -> (Hand, Drawing, Bar) {
        let (mut h, mut d) = (Hand::new(tool, Pens::default()), Drawing::on(200, 200));
        h.press(&mut d, (20.0, 20.0), T);
        h.drag(&mut d, (80.0, 80.0), T);
        h.release(&mut d);
        (h, d, Bar::default())
    }

    fn shape(d: &Drawing) -> (Option<Color>, Option<(Color, f32)>) {
        let Kind::Shape { fill, line, .. } = &d.sheet().marks[0].kind else {
            panic!()
        };
        (*fill, *line)
    }

    #[test]
    fn the_picked_shape_changes_with_its_colours() {
        let (mut h, mut d, mut b) = drawn(Tool::Shape(Shape::Square));
        let mut act = |a| apply(a, &mut h, &mut d, &mut b);
        act(Act::Without);
        act(Act::Color(0));
        act(Act::Second(true));
        act(Act::Color(3));
        act(Act::Alpha(-2));
        act(Act::Width(1));
        assert_eq!(shape(&d), (Some(Color { a: 128, ..COLORS[3] }), Some((COLORS[0], 6.0))));
        let mut act = |a| apply(a, &mut h, &mut d, &mut b);
        act(Act::Second(false));
        act(Act::Without);
        act(Act::Second(true));
        act(Act::Undo);
        assert_eq!(shape(&d).1, Some((COLORS[0], 6.0)));
        (0..20).for_each(|_| apply(Act::Undo, &mut h, &mut d, &mut b));
        assert_eq!((d.sheet().marks.len(), h.picked()), (0, None));
    }

    #[test]
    fn the_keyboard_moves_sizes_turns_and_deletes() {
        let (mut h, mut d, _) = drawn(Tool::Shape(Shape::Square));
        h.pick(None);
        let frame = |d: &Drawing| d.sheet().marks[0].frame().unwrap();
        let mut press = |k, held| key(k, held, 1.0, &mut h, &mut d);
        assert!(!press(vk::LEFT, (false, false, false)), "nothing is picked");
        assert!(press(vk::TAB, (false, true, false)));
        assert!(press(vk::RIGHT, (true, false, false)));
        assert!(press(vk::DOWN, (false, true, false)));
        assert_eq!((frame(&d).x, frame(&d).w, frame(&d).h), (30.0, 60.0, 61.0));
        assert!(key(vk::LEFT, (true, false, true), 1.0, &mut h, &mut d));
        assert_eq!(frame(&d).turn, -10.0);
        assert!(key(vk::DELETE, (false, false, false), 1.0, &mut h, &mut d));
        assert!(d.sheet().marks.is_empty() && !key(vk::TAB, (false, true, false), 1.0, &mut h, &mut d));
    }

    #[test]
    fn a_line_always_has_a_colour() {
        let (mut h, mut d, mut b) = drawn(Tool::Shape(Shape::Arrow));
        h.pens.fill = Some(COLORS[1]);
        apply(Act::Without, &mut h, &mut d, &mut b);
        assert!(shape(&d).1.is_some());
        assert_eq!(shape(&d).0, None);
    }

    #[test]
    fn text_is_restyled_and_deleted() {
        let (mut h, mut d, mut b) = drawn(Tool::Text);
        for a in [
            Act::Bold,
            Act::Size(1),
            Act::Across(Across::Right),
            Act::Second(true),
            Act::Color(9),
        ] {
            apply(a, &mut h, &mut d, &mut b);
        }
        set_font("Consolas", &mut h, &mut d);
        let Kind::Text { lettering: l, .. } = &d.sheet().marks[0].kind else {
            panic!()
        };
        assert_eq!(
            (l.bold, l.size, l.across, l.highlight, l.font.as_str()),
            (true, 28.0, Across::Right, Some(COLORS[9]), "Consolas")
        );
        apply(Act::Delete, &mut h, &mut d, &mut b);
        assert!(d.sheet().marks.is_empty());
    }

    #[test]
    fn ink_takes_its_own_palette() {
        let (mut h, mut d, mut b) = drawn(Tool::Highlighter);
        apply(Act::Color(2), &mut h, &mut d, &mut b);
        apply(Act::Color(17), &mut h, &mut d, &mut b);
        assert_eq!(h.pens.highlighter.0, HIGHLIGHTS[2]);
        apply(Act::EraseAll, &mut h, &mut d, &mut b);
        assert!(d.sheet().marks.is_empty());
    }

    #[test]
    fn steps_stop_at_their_ends() {
        assert_eq!(step(&WIDTHS, 1.0, -1), 1.0);
        assert_eq!(step(&WIDTHS, 64.0, 1), 64.0);
        assert_eq!(step(&WIDTHS, 5.0, 1), 8.0);
        assert_eq!(step(&WIDTHS, 500.0, -1), 48.0);
    }
}
