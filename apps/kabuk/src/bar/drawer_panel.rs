//! The drawer's panel (DECISIONS D112): the files waiting in it, one under the other with
//! their pictures, in the tray panel's surface (D21, D26). A row is dragged out or
//! clicked to open its file; its × takes the file out of the drawer (never off the disk).
//! With several files a first line drags all of them and empties the drawer. Empty, it is
//! a place to drop files on. Pure.

use std::path::Path;

use kabuk_i18n::I18n;
use kabuk_ui::geom::{Insets, Point};
use kabuk_ui::node::{Align, FontRole, Layout, Node, Paint, Role, Span, TextSpec};

use super::tooltip::TipStyle;

/// Hit-test id of a file's row; the value is its place in the drawer.
pub const HIT: &str = "drawer-file";
/// Hit-test id of a row's ×; same values.
pub const REMOVE: &str = "drawer-remove";
/// Hit-test ids of the first line: every file at once, and emptying the drawer.
pub const ALL: &str = "drawer-all";
pub const CLEAR: &str = "drawer-clear";

/// Sizes in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerStyle {
    /// A row's width and height, its picture and its ×, and the space between them.
    pub width: f32,
    pub row: f32,
    pub picture: f32,
    pub remove: f32,
    pub gap: f32,
    pub pad: f32,
    /// The height of the first line and of the one saying how many more there are.
    pub line: f32,
    /// The most rows shown at once; the wheel brings the others.
    pub rows: usize,
    /// How much a row's picture grows (of its size) and its name moves aside once it has
    /// come forward under the mouse.
    pub lift_picture: f32,
    pub lift_name: f32,
    /// The place to drop files on in an empty drawer: its height and its icon.
    pub empty: f32,
    pub empty_icon: f32,
}

pub const DRAWER: DrawerStyle = DrawerStyle {
    width: 264.0,
    row: 42.0,
    picture: 32.0,
    remove: 22.0,
    gap: 8.0,
    pad: 6.0,
    line: 28.0,
    rows: 8,
    lift_picture: 0.2,
    lift_name: 4.0,
    empty: 116.0,
    empty_icon: 34.0,
};

/// How much of the first line dragging every file takes; emptying the drawer, the rest.
const ALL_SHARE: f32 = 0.65;

/// A file as its row needs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    /// The renderer's key of its picture, once loaded.
    pub picture: Option<u64>,
    /// It is still flying here: its picture's place is left clear.
    pub arriving: bool,
    /// The mouse is on its row, or just was: the row is lit, and this far forward (0-1).
    pub lit: bool,
    pub lift: f32,
}

/// A file's name as the drawer writes it; a drive's whole path, which has none.
pub fn name_of(file: &Path) -> String {
    file.file_name()
        .map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The first row shown of `count`, `by` rows from `first` (kept so the last page is full).
pub fn scrolled(first: usize, by: isize, count: usize, rows: usize) -> usize {
    first.saturating_add_signed(by).min(count.saturating_sub(rows))
}

/// The first row shown so that row `at` is among the `rows` shown.
pub fn brought_in(first: usize, at: usize, rows: usize) -> usize {
    if at < first {
        at
    } else {
        first.max((at + 1).saturating_sub(rows))
    }
}

pub(super) fn words(text: String, color: Role, size: f32, max_width: f32) -> Node {
    Node::text(TextSpec {
        spans: vec![Span {
            text,
            color,
            weight: 400,
            after: 0.0,
            underline: false,
            italic: false,
            spacing: 0.0,
        }],
        font: FontRole::Ui,
        size,
        max_width: Some(max_width),
    })
}

/// An empty drawer: its icon, what it is for and that pictures can be pasted; lit while a
/// drag it would take is `over` it.
fn empty(over: bool, i18n: &I18n, size: f32, s: &TipStyle, d: &DrawerStyle) -> Node {
    let width = d.width - 2.0 * d.pad;
    let line = |key: &str, color: Role| Node::row(vec![words(i18n.tr(key), color, size, width - 2.0 * d.pad)]);
    let said = Node::column(vec![
        Node::icon("drawer", d.empty_icon, if over { Role::Accent } else { Role::Dim }),
        line("drawer-empty", Role::Fg),
        line("drawer-paste", Role::Dim),
    ])
    .gap(d.gap / 2.0)
    .align(Align::Center);
    // A layer centres what it holds.
    let place = Node::layer(vec![said]).size(Some(width), Some(d.empty)).paint(Paint {
        fill: Role::SurfaceAlt,
        border: Some((if over { Role::Accent } else { Role::SurfaceLine }, s.border)),
        radius: s.radius,
    });
    Node::row(vec![place]).padding(Insets::all(d.pad))
}

/// Where the middle of the picture of the file valued `at` is in the panel laid out, when
/// its row is shown.
pub fn picture_at(layout: &Layout, at: u32, d: &DrawerStyle) -> Option<Point> {
    let (row, _) = layout.hits.iter().find(|(_, h)| h.module == HIT && h.value == at)?;
    Some(Point {
        x: row.x + d.pad + d.picture / 2.0,
        y: row.y + row.h / 2.0,
    })
}

/// The panel for `items`, its first row the one at `first`; `over` as for [`empty`].
pub fn view(
    items: &[Item],
    (first, over): (usize, bool),
    i18n: &I18n,
    text_scale: f32,
    s: &TipStyle,
    d: &DrawerStyle,
) -> Node {
    let size = s.text * text_scale;
    let inner = d.width - 2.0 * d.pad;
    let mut lines = Vec::new();
    if items.is_empty() {
        lines.push(empty(over, i18n, size, s, d));
    }
    if items.len() > 1 {
        let all_width = (inner - d.gap) * ALL_SHARE;
        let all = i18n.tr_args("drawer-all", &[("count", items.len().to_string().into())]);
        let cell = |text: String, color: Role, width: f32, hit: &'static str| {
            Node::row(vec![words(text, color, size, width - 2.0 * d.pad)])
                .align(Align::Center)
                .size(Some(width), Some(d.line))
                .padding(Insets::symmetric(d.pad, 0.0))
                .paint(Paint {
                    fill: Role::SurfaceAlt,
                    border: None,
                    radius: s.radius,
                })
                .hit(hit, 0)
        };
        lines.push(
            Node::row(vec![
                cell(all, Role::Fg, all_width, ALL),
                cell(i18n.tr("drawer-clear"), Role::Dim, inner - d.gap - all_width, CLEAR),
            ])
            .gap(d.gap)
            .padding(Insets {
                left: d.pad,
                right: d.pad,
                top: 0.0,
                bottom: d.pad,
            }),
        );
    }
    let name_width = inner - d.picture - d.remove - 2.0 * d.gap;
    for (i, item) in items.iter().enumerate().skip(first).take(d.rows) {
        let at = u32::try_from(i).unwrap_or(u32::MAX);
        let picture = if item.arriving {
            Node::spacer(d.picture, d.picture)
        } else {
            // Growing about its middle, it moves nothing beside it.
            let grown = d.picture * (1.0 + d.lift_picture * item.lift);
            Node::layer(vec![super::drawer_motion::picture(item, grown)]).size(Some(d.picture), Some(d.picture))
        };
        let name = Node::row(vec![words(item.name.clone(), Role::Fg, size, name_width - d.lift_name)])
            .align(Align::Center)
            .padding(Insets {
                left: d.lift_name * item.lift,
                ..Insets::default()
            })
            .size(Some(name_width), Some(d.row));
        let remove = Node::row(vec![Node::icon("x", d.remove / 2.0, Role::Dim)])
            .align(Align::Center)
            .size(Some(d.remove), Some(d.remove))
            .hit(REMOVE, at);
        let row = Node::row(vec![picture, name, remove])
            .gap(d.gap)
            .align(Align::Center)
            .size(Some(d.width), Some(d.row))
            .padding(Insets::symmetric(d.pad, 0.0))
            .hit(HIT, at);
        lines.push(if item.lit {
            row.paint(Paint {
                fill: Role::SurfaceAlt,
                border: Some((Role::SurfaceLine, s.border)),
                radius: s.radius,
            })
        } else {
            row
        });
    }
    let hidden = items.len().saturating_sub(d.rows);
    if hidden > 0 {
        let more = i18n.tr_args("bar-tray-more", &[("value", hidden.to_string().into())]);
        lines.push(
            Node::row(vec![words(more, Role::Faint, size, inner)])
                .align(Align::Center)
                .size(None, Some(d.line))
                .padding(Insets::symmetric(d.pad, 0.0)),
        );
    }
    Node::column(lines)
        .align(Align::Start)
        .padding(Insets::all(s.pad_v + s.border))
        .paint(Paint {
            fill: Role::Surface,
            border: Some((Role::SurfaceLine, s.border)),
            radius: s.radius,
        })
}

#[cfg(test)]
mod tests {
    //! Edge cases: an empty drawer, one file (no first line), several, more than fit (from
    //! the top, scrolled, past the end), a picture not loaded yet, a drive.
    use super::*;
    use crate::bar::tooltip::TIP;
    use kabuk_ui::node::{layout, Draw, TextMeasure, TextMetrics};

    struct Fake;
    impl TextMeasure for Fake {
        fn measure(&self, t: &TextSpec) -> TextMetrics {
            TextMetrics {
                width: t.plain().chars().count() as f32 * t.size * 0.5,
                height: t.size * 1.5,
                baseline: t.size,
            }
        }
    }

    fn panel(count: usize, first: usize) -> Layout {
        let items: Vec<Item> = (0..count)
            .map(|i| Item {
                name: format!("dosya {i}.txt"),
                picture: (i % 2 == 0).then_some(i as u64 + 1),
                ..Item::default()
            })
            .collect();
        let i18n = I18n::new(kabuk_i18n::Lang::Tr);
        let node = view(&items, (first, false), &i18n, 1.0, &TIP, &DRAWER);
        layout(&node, Point::default(), &Fake)
    }

    fn values(l: &Layout, module: &str) -> Vec<u32> {
        l.hits
            .iter()
            .filter(|(_, h)| h.module == module)
            .map(|(_, h)| h.value)
            .collect()
    }

    fn said(l: &Layout) -> Vec<String> {
        l.draws
            .iter()
            .filter_map(|d| match d {
                Draw::Text { spec, .. } => Some(spec.plain()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_empty_drawer_says_what_it_is_for() {
        let l = panel(0, 0);
        assert!(l.hits.is_empty());
        assert_eq!(said(&l).len(), 2);
        assert!(l.size.h > DRAWER.empty, "a place to drop on, not a line: {:?}", l.size);
        assert!((l.size.w - panel(1, 0).size.w).abs() < 0.5, "as wide as with files");
        // Lit while a drag is over it.
        let i18n = I18n::new(kabuk_i18n::Lang::En);
        let lit = |over| {
            let l = layout(
                &view(&[], (0, over), &i18n, 1.0, &TIP, &DRAWER),
                Point::default(),
                &Fake,
            );
            l.draws
                .iter()
                .any(|d| matches!(d, Draw::Icon { spec, .. } if spec.color == Role::Accent))
        };
        assert!(lit(true) && !lit(false));
    }

    #[test]
    fn an_arriving_files_picture_is_left_clear_and_its_place_is_known() {
        let item = |arriving| Item {
            name: "a.png".into(),
            picture: Some(7),
            arriving,
            ..Item::default()
        };
        let i18n = I18n::new(kabuk_i18n::Lang::En);
        let items = [item(true), item(false)];
        let l = layout(
            &view(&items, (0, false), &i18n, 1.0, &TIP, &DRAWER),
            Point::default(),
            &Fake,
        );
        let drawn: Vec<_> = l
            .draws
            .iter()
            .filter_map(|d| match d {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(drawn.len(), 1, "only the one that is there");
        let at = picture_at(&l, 1, &DRAWER).unwrap();
        assert!((at.x - (drawn[0].x + drawn[0].w / 2.0)).abs() < 0.5);
        assert!((at.y - (drawn[0].y + drawn[0].h / 2.0)).abs() < 0.5);
        assert_eq!(picture_at(&l, 9, &DRAWER), None);
    }

    #[test]
    fn every_file_has_a_row_and_a_way_out() {
        let l = panel(1, 0);
        assert_eq!((values(&l, HIT), values(&l, REMOVE)), (vec![0], vec![0]));
        assert!(values(&l, ALL).is_empty(), "one file needs no line for all");
        let l = panel(3, 0);
        assert_eq!(values(&l, HIT), [0, 1, 2]);
        assert_eq!((values(&l, ALL).len(), values(&l, CLEAR).len()), (1, 1));
        // The × is on its row and wins over it.
        let (r, _) = l.hits.iter().find(|(_, h)| h.module == REMOVE && h.value == 1).unwrap();
        let at = Point {
            x: r.x + r.w / 2.0,
            y: r.y + r.h / 2.0,
        };
        assert_eq!(l.hit_test(at).map(|h| (h.module, h.value)), Some((REMOVE, 1)));
    }

    /// Asked for by the user: the row under the mouse comes forward; nothing else moves.
    #[test]
    fn the_row_under_the_mouse_comes_forward() {
        let i18n = I18n::new(kabuk_i18n::Lang::En);
        let at = |lift: f32| {
            let item = |n: u64, lift: f32| Item {
                name: "a.png".into(),
                picture: Some(n),
                lit: lift > 0.0,
                lift,
                ..Item::default()
            };
            let items = [item(1, lift), item(2, 0.0)];
            layout(
                &view(&items, (0, false), &i18n, 1.0, &TIP, &DRAWER),
                Point::default(),
                &Fake,
            )
        };
        let (rest, up) = (at(0.0), at(1.0));
        assert_eq!((rest.size, &rest.hits), (up.size, &up.hits));
        let pictures = |l: &Layout| -> Vec<kabuk_ui::geom::Rect> {
            l.draws
                .iter()
                .filter_map(|d| match d {
                    Draw::Image { rect, .. } => Some(*rect),
                    _ => None,
                })
                .collect()
        };
        let (a, b) = (pictures(&rest), pictures(&up));
        assert!(
            b[0].w > a[0].w && b[0].h < DRAWER.row,
            "bigger, inside its row: {:?}",
            b[0]
        );
        assert!((b[0].x + b[0].w / 2.0 - a[0].x - a[0].w / 2.0).abs() < 0.01);
        assert_eq!(a[1], b[1]);
        assert_eq!(up.draws.len(), rest.draws.len() + 1, "the lit row's ground");
    }

    #[test]
    fn more_files_than_fit_are_scrolled_to() {
        let rows = DRAWER.rows;
        let l = panel(rows + 3, 0);
        assert_eq!(values(&l, HIT).len(), rows);
        assert!(said(&l).iter().any(|t| t.contains('3')));
        assert_eq!(values(&panel(rows + 3, 3), HIT).first(), Some(&3));
        assert_eq!(scrolled(0, 1, rows + 3, rows), 1);
        assert_eq!(scrolled(2, 5, rows + 3, rows), 3, "the last page is full");
        assert_eq!(scrolled(1, -5, rows + 3, rows), 0);
        assert_eq!(scrolled(0, 1, 2, rows), 0);
        assert_eq!(brought_in(0, rows, rows), 1);
        assert_eq!(brought_in(4, 2, rows), 2);
        assert_eq!(brought_in(1, 3, rows), 1);
    }

    #[test]
    fn a_file_goes_by_its_name_and_a_drive_by_its_path() {
        assert_eq!(name_of(Path::new(r"C:\a\şema.pdf")), "şema.pdf");
        assert_eq!(name_of(Path::new(r"D:\")), r"D:\");
    }
}
