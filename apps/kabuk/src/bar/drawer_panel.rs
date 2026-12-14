//! The drawer's panel (DECISIONS D112): the files waiting in it, one under the other with
//! their pictures, in the tray panel's surface (D21, D26). A row is dragged out or
//! clicked to open its file; its × takes the file out of the drawer (never off the disk).
//! With several files a first line drags all of them and empties the drawer. Pure.

use std::path::Path;

use kabuk_i18n::I18n;
use kabuk_ui::geom::Insets;
use kabuk_ui::node::{Align, FontRole, Node, Paint, Role, Span, TextSpec};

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
};

/// How much of the first line dragging every file takes; emptying the drawer, the rest.
const ALL_SHARE: f32 = 0.65;

/// A file as its row needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    /// The renderer's key of its picture, once loaded.
    pub picture: Option<u64>,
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

fn words(text: String, color: Role, size: f32, max_width: f32) -> Node {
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

/// The panel for `items`, its first row the one at `first`.
pub fn view(items: &[Item], first: usize, i18n: &I18n, text_scale: f32, s: &TipStyle, d: &DrawerStyle) -> Node {
    let size = s.text * text_scale;
    let inner = d.width - 2.0 * d.pad;
    let mut lines = Vec::new();
    if items.is_empty() {
        lines.push(
            Node::row(vec![words(i18n.tr("drawer-empty"), Role::Dim, size, inner)])
                .align(Align::Center)
                .size(None, Some(d.row))
                .padding(Insets::symmetric(d.pad, 0.0)),
        );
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
        let picture = match item.picture {
            Some(key) => Node::image(key, d.picture),
            None => Node::icon("file", d.picture, Role::Dim),
        };
        let name = Node::row(vec![words(item.name.clone(), Role::Fg, size, name_width)])
            .align(Align::Center)
            .size(Some(name_width), Some(d.row));
        let remove = Node::row(vec![Node::icon("x", d.remove / 2.0, Role::Dim)])
            .align(Align::Center)
            .size(Some(d.remove), Some(d.remove))
            .hit(REMOVE, at);
        lines.push(
            Node::row(vec![picture, name, remove])
                .gap(d.gap)
                .align(Align::Center)
                .size(Some(d.width), Some(d.row))
                .padding(Insets::symmetric(d.pad, 0.0))
                .hit(HIT, at),
        );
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
    use kabuk_ui::geom::Point;
    use kabuk_ui::node::{layout, Draw, Layout, TextMeasure, TextMetrics};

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
            })
            .collect();
        let i18n = I18n::new(kabuk_i18n::Lang::Tr);
        layout(&view(&items, first, &i18n, 1.0, &TIP, &DRAWER), Point::default(), &Fake)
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
        assert_eq!(said(&l).len(), 1);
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
