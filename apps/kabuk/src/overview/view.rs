//! What the overview draws (DECISIONS D123). On the monitor the user looks at: the desk
//! colour over the work area, a column per monitor (named when there are several) with a
//! place per window of its workspace on screen, its icon and title above it (the live
//! thumbnails go on top, from DWM, not from here), and the strip of workspaces along the
//! bottom, each a small picture of the whole desk with its monitors and a box per window,
//! numbered under it as Windows' Task View names its desktops, the one on screen framed
//! with the accent. The window under the mouse is lifted onto a card, the one the
//! keyboard selected ringed; while a window is dragged, what it would be dropped on is
//! tinted with the accent. The other monitors get a quiet sheet with their name. The
//! design page has no overview: sizes follow the tray tooltip (D21). Pure.

use kabuk_layout::overview::Spot;
use kabuk_ui::geom::{Insets, Rect, Size};
use kabuk_ui::node::{Align, FontRole, Node, Paint, Role, Span, TextSpec};

use crate::bar::tooltip::TIP;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverviewStyle {
    /// Between columns, windows and cells, and from the work area's edge (DIPs).
    pub gap: f32,
    pub radius: f32,
    pub border: f32,
    /// The shown workspace's frame, and a drop target's.
    pub active_border: f32,
    /// The ring round the window the keyboard selected, and its distance from it.
    pub focus: f32,
    pub focus_gap: f32,
    pub icon: f32,
    pub text: f32,
    pub pad: f32,
    /// The row above each window for its icon and title.
    pub title: f32,
    /// A workspace cell's height in the strip.
    pub cell: f32,
    /// How much a window's picture may grow over its real size (a ratio, not DIPs).
    pub most: f64,
    /// A dragged window's picture fits in a square this wide.
    pub lift: f32,
    /// How far the mouse goes with its button held before a window is dragged.
    pub drag: f32,
    /// How much of the accent tints a drop target (percent).
    pub tint: u8,
    /// How much of the desk colour lies over the frosted desktop (0-255).
    pub veil: u8,
}

/// Columns and cells a few tooltip gaps apart; window titles with a tooltip's padding
/// and text and an icon of the bar's app size.
pub const STYLE: OverviewStyle = OverviewStyle {
    gap: TIP.gap * 4.0,
    radius: TIP.radius,
    border: TIP.border,
    active_border: TIP.border * 2.0,
    focus: TIP.border * 2.0,
    focus_gap: TIP.gap / 2.0,
    icon: 16.0,
    text: TIP.text,
    pad: TIP.pad_v,
    title: 16.0 + TIP.pad_v * 2.0,
    cell: 96.0,
    most: 1.0,
    lift: 260.0,
    drag: 6.0,
    tint: 22,
    veil: 150,
};

/// A window of the workspace on screen: its picture's place (DIPs), its icon and title.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub rect: Rect,
    pub image: Option<u64>,
    pub title: String,
}

/// A monitor's column, named when there are several monitors.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub rect: Rect,
    pub label: Option<String>,
}

/// A window in a workspace's cell: its place and its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowBox {
    pub rect: Rect,
    pub image: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub rect: Rect,
    /// The workspace's number, written under the cell.
    pub number: u32,
    /// The user's name for it, written after the number (PLAN M19 U20).
    pub name: Option<String>,
    pub shown: bool,
    /// The monitors in it, in the columns' order.
    pub monitors: Vec<Rect>,
    pub boxes: Vec<WindowBox>,
}

/// Everything the main sheet shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub columns: Vec<Column>,
    pub slots: Vec<Slot>,
    pub cells: Vec<Cell>,
    /// Windows frosts what is behind the sheet: it lets that show through instead of
    /// covering it with the desk colour (asked for by the user: not pitch black).
    pub frosted: bool,
}

/// What the mouse and the keyboard are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The window under the mouse.
    pub hover: Option<usize>,
    /// The window the arrow keys selected.
    pub selected: Option<usize>,
    /// What a dragged window would be dropped on.
    pub target: Option<Spot>,
}

/// Between a cell's number and its name, as the bar's groups are set apart.
const NAME_GLYPH: &str = "\u{00b7}";

fn span(text: String, color: Role, weight: u16) -> Span {
    Span {
        text,
        color,
        weight,
        after: 0.0,
        underline: false,
        italic: false,
        spacing: 0.0,
    }
}

fn words(text: String, color: Role, weight: u16, size: f32, max: f32) -> Node {
    Node::text(TextSpec {
        spans: vec![span(text, color, weight)],
        font: FontRole::Ui,
        size,
        max_width: Some(max.max(0.0)),
    })
}

/// `node` given the size of `r` and moved to `r` inside a layer of `parent` size (a
/// layer centres its children across and puts them at its top, then moves them).
fn at(node: Node, r: Rect, parent: Size) -> Node {
    node.size(Some(r.w), Some(r.h))
        .align(Align::Start)
        .offset(r.x - (parent.w - r.w) / 2.0, r.y)
}

fn panel(fill: Role, border: Option<(Role, f32)>, radius: f32) -> Node {
    Node::spacer(0.0, 0.0).paint(Paint { fill, border, radius })
}

fn grown(r: Rect, by: f32) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

/// A window's place with its title row above it.
fn titled(r: Rect, s: &OverviewStyle) -> Rect {
    Rect::new(r.x, r.y - s.title, r.w, r.h + s.title)
}

/// The icon and title above a window's place, cut to its width.
fn title_row(slot: &Slot, s: &OverviewStyle, text_scale: f32) -> Node {
    let mut row = Vec::new();
    if let Some(key) = slot.image {
        row.push(Node::image(key, s.icon));
    }
    let room = slot.rect.w - s.icon - s.pad;
    if room > s.text * 2.0 {
        row.push(words(slot.title.clone(), Role::Fg, 400, s.text * text_scale, room));
    }
    Node::row(row).gap(s.pad).align(Align::Center)
}

fn window_box(b: &WindowBox, s: &OverviewStyle) -> Node {
    let mut row = Vec::new();
    // A box too small for the icon shows only its colour.
    if b.rect.w >= s.icon + 2.0 * s.pad && b.rect.h >= s.icon + 2.0 * s.pad {
        if let Some(key) = b.image {
            row.push(Node::image(key, s.icon));
        }
    }
    Node::row(row)
        .align(Align::Center)
        .padding(Insets::all(s.pad))
        .paint(Paint {
            fill: Role::SurfaceAlt,
            border: Some((Role::SurfaceLine, s.border)),
            radius: s.radius / 2.0,
        })
}

/// The number under a cell, and its name: centred in the gap below it, in the accent
/// when shown, cut to the cell's width.
fn label(c: &Cell, s: &OverviewStyle, text_scale: f32) -> Node {
    let text = match &c.name {
        Some(name) => format!("{} {NAME_GLYPH} {name}", c.number),
        None => c.number.to_string(),
    };
    let (color, weight) = if c.shown { (Role::Accent, 600) } else { (Role::Dim, 400) };
    words(text, color, weight, s.text * text_scale, c.rect.w)
}

/// The main sheet, of `size` DIPs.
pub fn scene(size: Size, sc: &Scene, marks: &Marks, s: &OverviewStyle, text_scale: f32) -> Node {
    let mut layers = Vec::new();
    let tint = Role::AccentTint(s.tint);
    for (i, c) in sc.columns.iter().enumerate() {
        if marks.target == Some(Spot::Monitor(i)) {
            layers.push(at(
                panel(tint, Some((Role::Accent, s.active_border)), s.radius),
                c.rect,
                size,
            ));
        }
        if let Some(name) = &c.label {
            let row = Rect::new(c.rect.x, c.rect.y, c.rect.w, s.title);
            let text = words(name.clone(), Role::Dim, 600, s.text * text_scale, c.rect.w);
            layers.push(at(Node::layer(vec![text]), row, size));
        }
    }
    for (i, slot) in sc.slots.iter().enumerate() {
        let card = grown(titled(slot.rect, s), s.pad);
        if marks.hover == Some(i) || marks.selected == Some(i) {
            layers.push(at(panel(Role::SurfaceSel, None, s.radius), card, size));
        }
        if marks.selected == Some(i) {
            let out = s.focus_gap + s.focus;
            let ring = Paint {
                fill: Role::Clear,
                border: Some((Role::Fg, s.focus)),
                radius: s.radius + out,
            };
            layers.push(at(Node::spacer(0.0, 0.0).paint(ring), grown(card, out), size));
        }
        // Where its picture goes, and stays while it is dragged away.
        layers.push(at(
            panel(Role::SurfaceAlt, Some((Role::SurfaceLine, s.border)), s.radius / 2.0),
            slot.rect,
            size,
        ));
        let row = Rect::new(slot.rect.x, slot.rect.y - s.title, slot.rect.w, s.title);
        layers.push(at(title_row(slot, s, text_scale), row, size));
    }
    for (i, c) in sc.cells.iter().enumerate() {
        let targeted = matches!(marks.target, Some(Spot::Workspace { cell, .. }) if cell == i);
        let (fill, frame) = match (targeted, c.shown) {
            (true, _) => (tint, (Role::Accent, s.active_border)),
            (false, true) => (Role::Surface, (Role::Accent, s.active_border)),
            (false, false) => (Role::Surface, (Role::SurfaceLine, s.border)),
        };
        layers.push(at(panel(fill, None, s.radius), c.rect, size));
        if c.monitors.len() > 1 {
            for (m, r) in c.monitors.iter().enumerate() {
                let on =
                    matches!(marks.target, Some(Spot::Workspace { cell, monitor: Some(x) }) if cell == i && x == m);
                let line = if on {
                    (Role::Accent, s.active_border)
                } else {
                    (Role::SurfaceLine, s.border)
                };
                layers.push(at(panel(Role::Clear, Some(line), s.radius / 2.0), *r, size));
            }
        }
        for b in &c.boxes {
            layers.push(at(window_box(b, s), b.rect, size));
        }
        // The frame over its monitors' lines, which met it at its edges and hid the
        // accent there (found trying it on three monitors).
        layers.push(at(panel(Role::Clear, Some(frame), s.radius), c.rect, size));
        let under = Rect::new(c.rect.x, c.rect.y + c.rect.h, c.rect.w, s.gap);
        layers.push(at(Node::layer(vec![label(c, s, text_scale)]), under, size));
    }
    Node::layer(layers).size(Some(size.w), Some(size.h)).paint(Paint {
        fill: ground(sc.frosted),
        border: None,
        radius: 0.0,
    })
}

/// What a sheet is drawn on: nothing over a frosted desktop, else the desk colour.
fn ground(frosted: bool) -> Role {
    if frosted {
        Role::Clear
    } else {
        Role::Desk
    }
}

/// The sheet over another monitor: the desk colour and the monitor's name in its middle,
/// tinted with the accent while a window dragged there would be dropped on it.
pub fn quiet(
    size: Size,
    name: Option<&str>,
    (targeted, frosted): (bool, bool),
    s: &OverviewStyle,
    text_scale: f32,
) -> Node {
    let mut layers = Vec::new();
    if targeted {
        let edge = Rect::new(s.gap, s.gap, size.w - 2.0 * s.gap, size.h - 2.0 * s.gap);
        layers.push(at(
            panel(
                Role::AccentTint(s.tint),
                Some((Role::Accent, s.active_border)),
                s.radius,
            ),
            edge,
            size,
        ));
    }
    if let Some(name) = name {
        let row = Rect::new(0.0, (size.h - s.title) / 2.0, size.w, s.title);
        let text = words(name.to_string(), Role::Dim, 600, s.text * text_scale, size.w);
        layers.push(at(Node::layer(vec![text]), row, size));
    }
    Node::layer(layers).size(Some(size.w), Some(size.h)).paint(Paint {
        fill: ground(frosted),
        border: None,
        radius: 0.0,
    })
}

#[cfg(test)]
mod tests {
    //! Edge cases: one column and two (named); a window with and without an icon, one too
    //! narrow for its title; the window under the mouse and the one the keyboard selected;
    //! a drop target on a column, a cell and a monitor in a cell; the shown cell's frame;
    //! numbers and names under the cells; a quiet sheet with and without a target.
    use super::*;
    use kabuk_ui::geom::Point;
    use kabuk_ui::node::{layout, Draw, TextMeasure, TextMetrics};

    struct Fake;
    impl TextMeasure for Fake {
        fn measure(&self, t: &TextSpec) -> TextMetrics {
            let chars: usize = t.spans.iter().map(|s| s.text.chars().count()).sum();
            let w = chars as f32 * 7.0;
            TextMetrics {
                width: t.max_width.map_or(w, |m| w.min(m)),
                height: 16.0,
                baseline: 12.0,
            }
        }
    }

    const SIZE: Size = Size { w: 1000.0, h: 600.0 };

    fn sample() -> Scene {
        Scene {
            columns: vec![
                Column {
                    rect: Rect::new(20.0, 20.0, 470.0, 420.0),
                    label: Some("Monitor 1 (main)".into()),
                },
                Column {
                    rect: Rect::new(510.0, 20.0, 470.0, 420.0),
                    label: Some("Monitor 2".into()),
                },
            ],
            slots: vec![
                Slot {
                    rect: Rect::new(40.0, 80.0, 300.0, 200.0),
                    image: Some(7),
                    title: "Notes".into(),
                },
                Slot {
                    rect: Rect::new(530.0, 80.0, 20.0, 200.0),
                    image: None,
                    title: "Narrow".into(),
                },
            ],
            cells: vec![
                Cell {
                    rect: Rect::new(300.0, 470.0, 180.0, 90.0),
                    number: 1,
                    name: None,
                    shown: true,
                    monitors: vec![Rect::new(300.0, 470.0, 90.0, 90.0), Rect::new(390.0, 470.0, 90.0, 90.0)],
                    boxes: vec![WindowBox {
                        rect: Rect::new(305.0, 475.0, 40.0, 30.0),
                        image: Some(7),
                    }],
                },
                Cell {
                    rect: Rect::new(500.0, 470.0, 180.0, 90.0),
                    number: 3,
                    name: Some("Web".into()),
                    shown: false,
                    monitors: vec![Rect::new(500.0, 470.0, 90.0, 90.0), Rect::new(590.0, 470.0, 90.0, 90.0)],
                    boxes: Vec::new(),
                },
            ],
            frosted: false,
        }
    }

    fn panels(node: &Node) -> Vec<(Rect, Paint)> {
        layout(node, Point::default(), &Fake)
            .draws
            .iter()
            .filter_map(|d| match d {
                Draw::Panel { rect, paint } => Some((*rect, *paint)),
                _ => None,
            })
            .collect()
    }

    fn texts(node: &Node) -> Vec<(String, Role, Rect)> {
        layout(node, Point::default(), &Fake)
            .draws
            .iter()
            .filter_map(|d| match d {
                Draw::Text { spec, rect } => Some((spec.spans[0].text.clone(), spec.spans[0].color, *rect)),
                _ => None,
            })
            .collect()
    }

    fn near(a: Rect, b: Rect) -> bool {
        (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5 && (a.w - b.w).abs() < 0.5 && (a.h - b.h).abs() < 0.5
    }

    #[test]
    fn each_window_has_its_place_and_its_title_above_it() {
        let sc = sample();
        let node = scene(SIZE, &sc, &Marks::default(), &STYLE, 1.0);
        let ps = panels(&node);
        for slot in &sc.slots {
            assert!(
                ps.iter()
                    .any(|(r, p)| near(*r, slot.rect) && p.fill == Role::SurfaceAlt),
                "{slot:?}"
            );
        }
        let ts = texts(&node);
        let notes = ts.iter().find(|t| t.0 == "Notes").expect("the title");
        // Above its place, right of its icon.
        assert!(notes.2.y < 80.0 && notes.2.y >= 80.0 - STYLE.title, "{notes:?}");
        assert!(notes.2.x >= 40.0 + STYLE.icon, "{notes:?}");
        assert!(ts.iter().all(|t| t.0 != "Narrow"), "no room for its title");
        // The monitors are named over their columns.
        assert!(ts
            .iter()
            .any(|t| t.0 == "Monitor 1 (main)" && t.2.y < 80.0 - STYLE.title));
        assert!(ts.iter().any(|t| t.0 == "Monitor 2" && t.2.x > 510.0));
    }

    #[test]
    fn the_hovered_window_is_on_a_card_and_the_selected_one_ringed() {
        let sc = sample();
        let cards = |marks: Marks| -> usize {
            panels(&scene(SIZE, &sc, &marks, &STYLE, 1.0))
                .iter()
                .filter(|(_, p)| p.fill == Role::SurfaceSel)
                .count()
        };
        let rings = |marks: Marks| -> Vec<Rect> {
            panels(&scene(SIZE, &sc, &marks, &STYLE, 1.0))
                .iter()
                .filter(|(_, p)| p.border == Some((Role::Fg, STYLE.focus)))
                .map(|(r, _)| *r)
                .collect()
        };
        assert_eq!(cards(Marks::default()), 0);
        assert_eq!(
            cards(Marks {
                hover: Some(0),
                ..Marks::default()
            }),
            1
        );
        assert!(rings(Marks {
            hover: Some(0),
            ..Marks::default()
        })
        .is_empty());
        let r = rings(Marks {
            selected: Some(1),
            ..Marks::default()
        });
        assert_eq!(r.len(), 1);
        // Round its place and title, outside both.
        let slot = sc.slots[1].rect;
        assert!(r[0].x < slot.x && r[0].y < slot.y - STYLE.title && r[0].right() > slot.right());
        assert!(
            rings(Marks {
                selected: Some(9),
                ..Marks::default()
            })
            .is_empty(),
            "not there"
        );
    }

    #[test]
    fn a_drop_target_is_tinted_with_the_accent() {
        let sc = sample();
        let tinted = |target| -> Vec<Rect> {
            let marks = Marks {
                target: Some(target),
                ..Marks::default()
            };
            panels(&scene(SIZE, &sc, &marks, &STYLE, 1.0))
                .iter()
                .filter(|(_, p)| p.fill == Role::AccentTint(STYLE.tint))
                .map(|(r, _)| *r)
                .collect()
        };
        assert_eq!(tinted(Spot::Monitor(1)), vec![sc.columns[1].rect]);
        assert_eq!(
            tinted(Spot::Workspace { cell: 1, monitor: None }),
            vec![sc.cells[1].rect]
        );
        let marks = Marks {
            target: Some(Spot::Workspace {
                cell: 1,
                monitor: Some(1),
            }),
            ..Marks::default()
        };
        let ps = panels(&scene(SIZE, &sc, &marks, &STYLE, 1.0));
        let framed: Vec<Rect> = ps
            .iter()
            .filter(|(_, p)| p.fill == Role::Clear && p.border == Some((Role::Accent, STYLE.active_border)))
            .map(|(r, _)| *r)
            .collect();
        assert!(framed.iter().any(|r| near(*r, sc.cells[1].monitors[1])), "{framed:?}");
        assert!(tinted(Spot::Window(0)).is_empty(), "a window is no target");
    }

    #[test]
    fn the_shown_cell_is_framed_and_every_cell_numbered_under_itself() {
        let sc = sample();
        let node = scene(SIZE, &sc, &Marks::default(), &STYLE, 1.0);
        let ps = panels(&node);
        let frame = |r: Rect| {
            ps.iter()
                .rposition(|(x, p)| near(*x, r) && p.fill == Role::Clear)
                .map(|i| (i, ps[i].1.border))
        };
        let (at, border) = frame(sc.cells[0].rect).expect("its frame");
        assert_eq!(border, Some((Role::Accent, STYLE.active_border)));
        assert_eq!(
            frame(sc.cells[1].rect).map(|f| f.1),
            Some(Some((Role::SurfaceLine, STYLE.border)))
        );
        // Drawn after its monitors and boxes, so their lines never cover it.
        let last_inside = ps
            .iter()
            .rposition(|(x, _)| sc.cells[0].monitors.iter().any(|m| near(*x, *m)))
            .expect("its monitors");
        assert!(at > last_inside, "the frame under its monitors");
        let ts = texts(&node);
        let one = ts.iter().find(|t| t.0 == "1").expect("1");
        let three = ts.iter().find(|t| t.0 == "3 \u{00b7} Web").expect("3 and its name");
        assert_eq!(one.1, Role::Accent);
        assert_eq!(three.1, Role::Dim);
        assert!(one.2.y >= 560.0 && three.2.y >= 560.0, "under the cells");
    }

    /// Found by the user: the overview was pitch black. Over a frosted desktop the sheets
    /// are drawn on nothing, so the desktop shows through; without frost, on the desk colour.
    #[test]
    fn a_frosted_sheet_lets_the_desktop_show_through() {
        let fill = |n: Node| n.paint.map(|p| p.fill);
        let mut sc = sample();
        assert_eq!(fill(scene(SIZE, &sc, &Marks::default(), &STYLE, 1.0)), Some(Role::Desk));
        sc.frosted = true;
        assert_eq!(
            fill(scene(SIZE, &sc, &Marks::default(), &STYLE, 1.0)),
            Some(Role::Clear)
        );
        assert_eq!(fill(quiet(SIZE, None, (false, true), &STYLE, 1.0)), Some(Role::Clear));
        assert_eq!(fill(quiet(SIZE, None, (false, false), &STYLE, 1.0)), Some(Role::Desk));
    }

    #[test]
    fn a_quiet_sheet_names_its_monitor_and_shows_a_target() {
        let plain = quiet(SIZE, Some("Monitor 2"), (false, false), &STYLE, 1.0);
        assert!(texts(&plain).iter().any(|t| t.0 == "Monitor 2"));
        assert!(panels(&plain)
            .iter()
            .all(|(_, p)| p.fill != Role::AccentTint(STYLE.tint)));
        let on = quiet(SIZE, None, (true, true), &STYLE, 1.0);
        assert!(texts(&on).is_empty());
        assert!(panels(&on).iter().any(|(_, p)| p.fill == Role::AccentTint(STYLE.tint)));
    }
}
