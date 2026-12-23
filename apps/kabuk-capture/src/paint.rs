//! A picture and its marks as things to draw, the same on the screen and in the file.
//! A picture taller than one texture (a scrolled page) is drawn in tiles.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use kabuk_snip::marks::{Across, Color, Down, Drawing, Frame, Kind, Lettering, Mark, MarkId, Pt, Shape, Sheet};
use kabuk_snip::picture::Picture;
use kabuk_snip::select::{Area, Grip};
use kabuk_ui::geom::Rect;
use kabuk_ui::render::{Along, Gpu, Item, Pixels, Words};

/// The longest side of a tile, and of what is drawn into memory at once: any graphics
/// card has textures this large.
const TILE: u32 = 4096;
/// An arrow's head: its length in line widths, its least length, and half its width as a
/// part of its length.
const HEAD: f32 = 4.0;
const LEAST_HEAD: f32 = 12.0;
const HEAD_HALF: f32 = 0.5;
/// An emoji's size as a part of its box: its glyph reaches past the font's size.
const EMOJI: f32 = 0.74;
const EMOJI_FONT: &str = "Segoe UI Emoji";
const REDACTED: kabuk_theme::Color = kabuk_theme::Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1.0,
};

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// A key for a picture in the graphics card's store no other has.
pub fn new_key() -> u64 {
    NEXT_KEY.fetch_add(1, Ordering::Relaxed)
}

pub fn color(c: Color) -> kabuk_theme::Color {
    kabuk_theme::Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: f32::from(c.a) / 255.0,
    }
}

type Tiles = Rc<Vec<(u64, Rect)>>;

fn tiles(gpu: &Gpu, p: &Picture) -> Tiles {
    let mut out = Vec::new();
    for y in (0..p.h).step_by(TILE as usize) {
        for x in (0..p.w).step_by(TILE as usize) {
            let (w, h) = (TILE.min(p.w - x), TILE.min(p.h - y));
            let Some(part) = p.cut(Area::new(x as i32, y as i32, w as i32, h as i32)) else {
                continue;
            };
            let key = new_key();
            gpu.images.set_sized(key, w, h, premultiplied(part.px));
            out.push((key, Rect::new(x as f32, y as f32, w as f32, h as f32)));
        }
    }
    Rc::new(out)
}

fn premultiplied(mut px: Vec<u8>) -> Vec<u8> {
    for p in px.chunks_exact_mut(4).filter(|p| p[3] != 255) {
        let a = u32::from(p[3]);
        p[..3].iter_mut().for_each(|c| *c = (u32::from(*c) * a / 255) as u8);
    }
    px
}

/// What was drawn into memory, as a picture.
pub fn picture(p: Pixels) -> Option<Picture> {
    let mut px = p.rgba;
    px.chunks_exact_mut(4).for_each(|c| c.swap(0, 2));
    Picture::new(p.width, p.height, px)
}

/// `p` no wider or taller than `most` pixels.
pub fn small(gpu: &Rc<Gpu>, p: &Rc<Picture>, most: f32) -> Option<Picture> {
    let by = (most / p.w as f32).min(most / p.h as f32).min(1.0);
    let whole = Drawing::on(p.w, p.h);
    let canvas = Canvas::new(gpu.clone(), p.clone());
    let items = canvas.items(whole.sheet(), &[], true, None);
    let shown = Item::Moved {
        to: (0.0, 0.0),
        by,
        items,
    };
    let side = |v: u32| ((v as f32 * by).round() as u32).max(1);
    // The canvas gives its tiles back when it goes, so it is drawn before that.
    gpu.render_board(side(p.w), side(p.h), &[shown]).ok().and_then(picture)
}

/// A picture ready to be drawn, whole and with its text or faces made unreadable.
pub struct Canvas {
    gpu: Rc<Gpu>,
    picture: Rc<Picture>,
    tiles: Tiles,
    blurred: RefCell<BTreeMap<u32, Tiles>>,
}

impl Canvas {
    pub fn new(gpu: Rc<Gpu>, picture: Rc<Picture>) -> Canvas {
        let tiles = tiles(&gpu, &picture);
        Canvas {
            gpu,
            picture,
            tiles,
            blurred: RefCell::default(),
        }
    }

    pub fn picture(&self) -> &Rc<Picture> {
        &self.picture
    }

    fn blurred(&self, block: u32) -> Tiles {
        let make = || {
            let mut p = (*self.picture).clone();
            p.blur(p.area(), block);
            tiles(&self.gpu, &p)
        };
        self.blurred.borrow_mut().entry(block).or_insert_with(make).clone()
    }

    fn drawn(tiles: &Tiles, smooth: bool) -> impl Iterator<Item = Item<'static>> + '_ {
        tiles.iter().map(move |(key, rect)| Item::Picture {
            key: *key,
            from: None,
            to: *rect,
            smooth,
            opacity: 1.0,
        })
    }

    /// The picture as `sheet` shows it with `marks` on it, its corner at 0, 0. `typing`
    /// is a text being typed, left to its own drawing.
    pub fn items(&self, sheet: &Sheet, marks: &[Mark], smooth: bool, typing: Option<MarkId>) -> Vec<Item<'static>> {
        let mut inner: Vec<Item> = Canvas::drawn(&self.tiles, smooth).collect();
        for m in marks.iter().filter(|m| Some(m.id) != typing) {
            self.mark(m, smooth, &mut inner);
        }
        Canvas::placed(sheet, inner)
    }

    /// Things drawn on the picture's own pixels, where `sheet` shows them.
    pub fn placed(sheet: &Sheet, inner: Vec<Item<'static>>) -> Vec<Item<'static>> {
        let (w, h) = sheet.size();
        let (cw, ch) = (sheet.crop.w as f32, sheet.crop.h as f32);
        let to = match sheet.quarters % 4 {
            0 => (0.0, 0.0),
            1 => (ch, 0.0),
            2 => (cw, ch),
            _ => (0.0, cw),
        };
        vec![Item::Clip {
            rect: Rect::new(0.0, 0.0, w as f32, h as f32),
            items: vec![Item::Moved {
                to,
                by: 1.0,
                items: vec![Item::Turned {
                    degrees: (sheet.quarters % 4) as f32 * 90.0,
                    about: (0.0, 0.0),
                    items: vec![Item::Moved {
                        to: (-sheet.crop.x as f32, -sheet.crop.y as f32),
                        by: 1.0,
                        items: inner,
                    }],
                }],
            }],
        }]
    }

    fn mark(&self, m: &Mark, smooth: bool, out: &mut Vec<Item<'static>>) {
        match &m.kind {
            Kind::Ink {
                points,
                color: c,
                width,
                ..
            } => out.push(Item::Path {
                points: points.to_vec().into(),
                color: color(*c),
                width: *width,
            }),
            Kind::Shape {
                shape,
                frame,
                fill,
                line,
            } => shape_items(*shape, *frame, *fill, *line, out),
            Kind::Emoji { text, frame } => out.push(emoji(text, *frame)),
            Kind::Text { text, frame, lettering } => out.push(text_item(text, *frame, lettering)),
            Kind::Blur { frame, block } => {
                let about = frame.center();
                let whole = Item::Turned {
                    degrees: -frame.turn,
                    about,
                    items: Canvas::drawn(&self.blurred(*block), smooth).collect(),
                };
                out.push(Item::Turned {
                    degrees: frame.turn,
                    about,
                    items: vec![Item::Clip {
                        rect: rect(*frame),
                        items: vec![whole],
                    }],
                });
            }
            Kind::Redact { frame, .. } => out.push(upright(
                *frame,
                vec![Item::Fill {
                    rect: rect(*frame),
                    color: REDACTED,
                    radius: 0.0,
                }],
            )),
        }
    }

    /// The picture with its marks, cropped and turned, as it is saved. Without marks its
    /// own pixels, untouched.
    pub fn finished(&self, sheet: &Sheet) -> Option<Picture> {
        if sheet.marks.is_empty() {
            return Some(self.picture.cut(sheet.crop)?.turned(sheet.quarters));
        }
        let (w, h) = sheet.size();
        let (w, h) = (w as u32, h as u32);
        let mut px = vec![0u8; w as usize * h as usize * 4];
        for y in (0..h).step_by(TILE as usize) {
            for x in (0..w).step_by(TILE as usize) {
                let (tw, th) = (TILE.min(w - x), TILE.min(h - y));
                let items = vec![Item::Moved {
                    to: (-(x as f32), -(y as f32)),
                    by: 1.0,
                    items: self.items(sheet, &sheet.marks, false, None),
                }];
                let part = self
                    .gpu
                    .render_board(tw, th, &items)
                    .map_err(|e| tracing::error!(error = %e, "marks not drawn into the picture"))
                    .ok()
                    .and_then(picture)?;
                for row in 0..th {
                    let at = ((y + row) as usize * w as usize + x as usize) * 4;
                    px[at..at + tw as usize * 4].copy_from_slice(part.row(row));
                }
            }
        }
        Picture::new(w, h, px)
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        let blurred = self.blurred.borrow();
        let keys = self.tiles.iter().chain(blurred.values().flat_map(|t| t.iter()));
        self.gpu.images.forget(keys.map(|(k, _)| *k));
    }
}

/// `items` turned with the frame they are in.
pub fn upright(frame: Frame, items: Vec<Item<'static>>) -> Item<'static> {
    Item::Turned {
        degrees: frame.turn,
        about: frame.center(),
        items,
    }
}

/// The frame without its turn, its corner top left.
pub fn rect(f: Frame) -> Rect {
    Rect::new(f.x.min(f.x + f.w), f.y.min(f.y + f.h), f.w.abs(), f.h.abs())
}

pub fn words(text: &str, l: &Lettering) -> Words {
    Words {
        text: text.to_string(),
        font: l.font.clone(),
        size: l.size,
        color: color(l.color),
        bold: l.bold,
        italic: l.italic,
        underline: l.underline,
        across: match l.across {
            Across::Left => Along::Start,
            Across::Center => Along::Middle,
            Across::Right => Along::End,
        },
        down: match l.down {
            Down::Top => Along::Start,
            Down::Middle => Along::Middle,
            Down::Bottom => Along::End,
        },
    }
}

fn text_item(text: &str, frame: Frame, l: &Lettering) -> Item<'static> {
    let mut items = Vec::new();
    if let Some(c) = l.highlight {
        items.push(Item::Fill {
            rect: rect(frame),
            color: color(c),
            radius: 0.0,
        });
    }
    items.push(Item::Words {
        rect: rect(frame),
        words: words(text, l),
    });
    upright(frame, items)
}

fn emoji(text: &str, frame: Frame) -> Item<'static> {
    let r = rect(frame);
    upright(
        frame,
        vec![Item::Words {
            rect: r,
            words: Words {
                text: text.to_string(),
                font: EMOJI_FONT.into(),
                size: r.w.min(r.h) * EMOJI,
                color: kabuk_theme::Color::BLACK,
                bold: false,
                italic: false,
                underline: false,
                across: Along::Middle,
                down: Along::Middle,
            },
        }],
    )
}

fn shape_items(
    shape: Shape,
    frame: Frame,
    fill: Option<Color>,
    line: Option<(Color, f32)>,
    out: &mut Vec<Item<'static>>,
) {
    let (a, b) = (frame.at(Grip { x: -1, y: -1 }), frame.at(Grip { x: 1, y: 1 }));
    match (shape, line) {
        (Shape::Square, _) => {
            let mut items = Vec::new();
            items.extend(fill.map(|c| Item::Fill {
                rect: rect(frame),
                color: color(c),
                radius: 0.0,
            }));
            items.extend(line.map(|(c, width)| Item::Outline {
                rect: rect(frame),
                color: color(c),
                width,
                radius: 0.0,
                dashed: false,
            }));
            out.push(upright(frame, items));
        }
        (Shape::Oval, _) => out.push(upright(
            frame,
            vec![Item::Oval {
                rect: rect(frame),
                fill: fill.map(color),
                line: line.map(|(c, w)| (color(c), w)),
            }],
        )),
        (Shape::Line, Some((c, width))) => out.push(Item::Path {
            points: vec![a, b].into(),
            color: color(c),
            width,
        }),
        (Shape::Arrow, Some((c, width))) => {
            let (neck, head) = arrow(a, b, width);
            out.push(Item::Path {
                points: vec![a, neck].into(),
                color: color(c),
                width,
            });
            out.push(Item::Patch {
                points: head.to_vec().into(),
                color: color(c),
            });
        }
        (_, None) => {}
    }
}

/// Where an arrow's line ends, and its head's corners. The head is no longer than the
/// arrow.
fn arrow(a: Pt, b: Pt, width: f32) -> (Pt, [Pt; 3]) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx.hypot(dy).max(f32::EPSILON);
    let (ux, uy) = (dx / long, dy / long);
    let head = (width * HEAD).max(LEAST_HEAD).min(long);
    let half = head * HEAD_HALF;
    let base = (b.0 - ux * head, b.1 - uy * head);
    let corners = [
        b,
        (base.0 - uy * half, base.1 + ux * half),
        (base.0 + uy * half, base.1 - ux * half),
    ];
    (base, corners)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a picture larger than a tile, a crop of a turned picture, a turned
    //! blur, an arrow shorter than its head, a picture without marks.
    use super::*;
    use kabuk_snip::marks::Drawing;

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    /// Each pixel tells where it is.
    fn plotted(w: u32, h: u32) -> Picture {
        let px = (0..h)
            .flat_map(|y| (0..w).flat_map(move |x| [(x % 251) as u8, (y % 241) as u8, 7, 255]))
            .collect();
        Picture::new(w, h, px).unwrap()
    }

    fn canvas(p: Picture) -> Canvas {
        Canvas::new(Rc::new(Gpu::new().unwrap()), Rc::new(p))
    }

    fn redact(x: f32, y: f32, w: f32, h: f32) -> Kind {
        Kind::Redact {
            frame: Frame::new(x, y, w, h),
            quick: false,
        }
    }

    #[test]
    fn a_long_picture_keeps_every_pixel_under_its_marks() {
        let p = plotted(40, TILE + 50);
        let c = canvas(p.clone());
        let mut d = Drawing::on(p.w, p.h);
        d.add(redact(10.0, TILE as f32 - 5.0, 5.0, 10.0));
        let done = c.finished(d.sheet()).unwrap();
        assert_eq!((done.w, done.h), (p.w, p.h));
        assert_eq!(done.at(12, TILE), [0, 0, 0, 255]);
        for y in [0, TILE - 1, TILE, TILE + 49] {
            assert_eq!(done.at(20, y), p.at(20, y), "row {y}");
        }
    }

    #[test]
    fn marks_crop_and_turn_come_out_as_shown() {
        let p = plotted(60, 40);
        let c = canvas(p.clone());
        let mut d = Drawing::on(60, 40);
        d.crop(Area::new(10, 10, 40, 20));
        d.turn(1);
        let plain = c.finished(d.sheet()).unwrap();
        assert_eq!((plain.w, plain.h), (20, 40));
        d.add(redact(12.0, 12.0, 4.0, 4.0));
        let done = c.finished(d.sheet()).unwrap();
        // The crop's top left is top right now.
        assert_eq!(done.at(17, 3), [0, 0, 0, 255]);
        assert_eq!(done.at(3, 30), plain.at(3, 30), "drawn or cut, the same");
    }

    #[test]
    fn a_blur_leaves_the_rest_alone() {
        // A checkerboard: an even slope would come out of the blur as it was.
        let px = (0..60 * 60)
            .flat_map(|i| [[0, 0, 0, 255], [255; 4]][(i % 60 + i / 60) % 2])
            .collect();
        let p = Picture::new(60, 60, px).unwrap();
        let c = canvas(p.clone());
        let mut d = Drawing::on(60, 60);
        d.add(Kind::Blur {
            frame: Frame {
                turn: 90.0,
                ..Frame::new(20.0, 10.0, 20.0, 40.0)
            },
            block: 10,
        });
        let done = c.finished(d.sheet()).unwrap();
        assert_ne!(p.at(12, 25), p.at(13, 25));
        assert_eq!(done.at(12, 25), done.at(13, 25), "squares and lines are gone");
        assert_eq!(done.at(30, 15), p.at(30, 15), "outside the turned frame");
    }

    #[test]
    fn an_arrow_points_at_its_end() {
        let (neck, head) = arrow((0.0, 0.0), (100.0, 0.0), 5.0);
        assert_eq!((neck, head[0]), ((80.0, 0.0), (100.0, 0.0)));
        assert_eq!((head[1].1, head[2].1), (10.0, -10.0));
        assert_eq!(arrow((0.0, 0.0), (6.0, 0.0), 5.0).0, (0.0, 0.0), "never past its start");
        let c = canvas(plotted(50, 50));
        let mut d = Drawing::on(50, 50);
        d.add(Kind::Shape {
            shape: Shape::Arrow,
            frame: Frame::from_to((5.0, 25.0), (45.0, 25.0)),
            fill: None,
            line: Some((RED, 4.0)),
        });
        let done = c.finished(d.sheet()).unwrap();
        assert_eq!((done.at(10, 25), done.at(40, 25)), ([0, 0, 255, 255], [0, 0, 255, 255]));
    }

    #[test]
    fn a_small_copy_shows_the_picture() {
        let p = Picture::new(400, 200, [10, 20, 200, 255].repeat(400 * 200)).unwrap();
        let s = small(&Rc::new(Gpu::new().unwrap()), &Rc::new(p), 100.0).unwrap();
        assert_eq!((s.w, s.h), (100, 50));
        assert_eq!(s.at(50, 25), [10, 20, 200, 255]);
    }
}
