//! A text being typed onto a picture: its keys, its caret, and what it looks like
//! meanwhile. The mark itself is written once, when the typing ends.

use kabuk_snip::hand::Hand;
use kabuk_snip::marks::{Drawing, Frame, Kind, Lettering, Mark, MarkId};
use kabuk_snip::typed::{Move, Typed};
use kabuk_theme::Color;
use kabuk_ui::geom::Point;
use kabuk_ui::render::{Gpu, Item};
use kabuk_win::msgloop::vk;

use crate::paint::{rect, upright, words};

/// The caret's and the box's width in DIPs, and how strong a selection is.
const CARET: f32 = 1.5;
const BOX: f32 = 1.0;
const SELECTED: f32 = 0.35;

pub struct Typing {
    pub id: MarkId,
    typed: Typed,
    lit: bool,
    /// The first half of a character typed in two.
    half: Option<u16>,
}

fn text_of(m: &Mark) -> Option<(&str, Frame, &Lettering)> {
    match &m.kind {
        Kind::Text { text, frame, lettering } => Some((text, *frame, lettering)),
        _ => None,
    }
}

/// `frame` tall enough for `text`.
fn grown(gpu: &Gpu, text: &str, frame: Frame, l: &Lettering) -> Frame {
    let needs = gpu.words_height(&words(text, l), frame.w.abs()).unwrap_or(0.0);
    Frame {
        h: frame.h.abs().max(needs.ceil()),
        ..frame
    }
}

impl Typing {
    pub fn of(d: &Drawing, id: MarkId) -> Option<Typing> {
        let (text, ..) = text_of(d.mark(id)?)?;
        Some(Typing {
            id,
            typed: Typed::new(text),
            lit: true,
            half: None,
        })
    }

    pub fn blink(&mut self) {
        self.lit ^= true;
    }

    /// A character of `WM_CHAR`: UTF-16, so some come in two halves.
    pub fn char(&mut self, unit: u32) {
        let unit = unit as u16;
        self.lit = true;
        if (0xD800..0xDC00).contains(&unit) {
            self.half = Some(unit);
            return;
        }
        let units: Vec<u16> = self.half.take().into_iter().chain([unit]).collect();
        let text = String::from_utf16_lossy(&units);
        if text == "\r" {
            self.typed.insert("\n");
        } else if !text.chars().any(char::is_control) {
            self.typed.insert(&text);
        }
    }

    /// A key that is not a character; whether it was used.
    pub fn key(&mut self, key: usize, shift: bool, ctrl: bool) -> bool {
        self.lit = true;
        let to = match (key, ctrl) {
            (vk::LEFT, false) => Move::Left,
            (vk::RIGHT, false) => Move::Right,
            (vk::LEFT, true) => Move::WordLeft,
            (vk::RIGHT, true) => Move::WordRight,
            (vk::HOME, false) | (vk::UP, true) => Move::LineStart,
            (vk::END, false) | (vk::DOWN, true) => Move::LineEnd,
            (vk::HOME, true) => Move::Start,
            (vk::END, true) => Move::End,
            (vk::BACK | vk::DELETE, _) => {
                self.typed.delete(key == vk::DELETE, ctrl);
                return true;
            }
            (vk::A, true) => {
                self.typed.select_all();
                return true;
            }
            (vk::V, true) => {
                if let Some(t) = kabuk_win::clipboard::text() {
                    self.typed.insert(&t);
                }
                return true;
            }
            (k, true) if k == vk::letter('c') || k == vk::letter('x') => {
                let text = self.typed.selected_text();
                if !text.is_empty() && kabuk_win::clipboard::set_text(&text).is_ok() && k == vk::letter('x') {
                    self.typed.insert("");
                }
                return true;
            }
            _ => return false,
        };
        self.typed.step(to, shift);
        true
    }

    /// The mouse in the text at `p` (the picture's pixels): the caret goes there.
    pub fn place(&mut self, gpu: &Gpu, d: &Drawing, p: (f32, f32), select: bool) {
        let text = self.typed.text();
        let Some((_, frame, l)) = d.mark(self.id).and_then(text_of) else {
            return;
        };
        let frame = grown(gpu, &text, frame, l);
        let (s, c) = (-frame.turn).to_radians().sin_cos();
        let mid = frame.center();
        let (x, y) = (p.0 - mid.0, p.1 - mid.1);
        let at = Point {
            x: mid.0 + x * c - y * s,
            y: mid.1 + x * s + y * c,
        };
        if let Ok(units) = gpu.caret_at(&words(&text, l), rect(frame), at) {
            self.typed.place(units, select);
        }
    }

    pub fn items(&self, gpu: &Gpu, d: &Drawing, accent: Color, k: f32) -> Vec<Item<'static>> {
        let Some((_, frame, l)) = d.mark(self.id).and_then(text_of) else {
            return Vec::new();
        };
        let text = self.typed.text();
        let frame = grown(gpu, &text, frame, l);
        let (r, w) = (rect(frame), words(&text, l));
        let mut items = Vec::new();
        if let Some(c) = l.highlight {
            items.push(Item::Fill {
                rect: r,
                color: crate::paint::color(c),
                radius: 0.0,
            });
        }
        if let Some((from, to)) = self.typed.selected_units() {
            // Each character's own strip, so lines and directions need no thought.
            for at in from..to {
                let (Ok(a), Ok(b)) = (gpu.caret(&w, r, at), gpu.caret(&w, r, at + 1)) else {
                    continue;
                };
                if (a.y - b.y).abs() < 1.0 && a.x != b.x {
                    items.push(Item::Fill {
                        rect: kabuk_ui::geom::Rect::new(a.x.min(b.x), a.y, (a.x - b.x).abs(), a.h),
                        color: Color { a: SELECTED, ..accent },
                        radius: 0.0,
                    });
                }
            }
        }
        let caret = gpu.caret(&w, r, self.typed.caret_units());
        items.push(Item::Words { rect: r, words: w });
        items.push(Item::Outline {
            rect: r,
            color: accent,
            width: BOX * k,
            radius: 0.0,
            dashed: true,
        });
        if let (true, Ok(c)) = (self.lit, caret) {
            items.push(Item::Fill {
                rect: kabuk_ui::geom::Rect::new(c.x, c.y, (CARET * k).max(1.0), c.h),
                color: accent,
                radius: 0.0,
            });
        }
        vec![upright(frame, items)]
    }

    /// Writes the text into its mark; a mark without any is taken away.
    pub fn finish(self, gpu: &Gpu, d: &mut Drawing, hand: &mut Hand) {
        let typed = self.typed.text();
        let Some(mut m) = d.mark(self.id).cloned() else {
            return;
        };
        if typed.trim().is_empty() {
            d.remove(self.id);
            hand.pick(None);
            return;
        }
        if let Kind::Text { text, frame, lettering } = &mut m.kind {
            *frame = grown(gpu, &typed, *frame, lettering);
            if *text != typed {
                *text = typed;
                d.replace(m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: an emoji typed in two halves, control characters, Enter, a text left
    //! empty, more lines than the box has.
    use super::*;
    use kabuk_snip::hand::{Done, Pens, Tool, Touch};

    fn typed(units: &[u16]) -> (Typing, Drawing, Hand) {
        let (mut h, mut d) = (Hand::new(Tool::Text, Pens::default()), Drawing::on(400, 400));
        let t = Touch {
            reach: 4.0,
            above: 20.0,
            even: false,
        };
        h.press(&mut d, (10.0, 10.0), t);
        h.drag(&mut d, (200.0, 40.0), t);
        let Done::Type(id) = h.release(&mut d) else { panic!() };
        let mut typing = Typing::of(&d, id).unwrap();
        units.iter().for_each(|u| typing.char(u32::from(*u)));
        (typing, d, h)
    }

    #[test]
    fn what_is_typed_is_written_and_the_box_grows() {
        let gpu = Gpu::with(kabuk_ui::render::Raster::Software).unwrap();
        let mut units: Vec<u16> = "a😀".encode_utf16().collect();
        units.extend([8, 13, 13, 13, u16::from(b'b')]);
        let (t, mut d, mut h) = typed(&units);
        t.finish(&gpu, &mut d, &mut h);
        let Kind::Text { text, frame, .. } = &d.sheet().marks[0].kind else {
            panic!()
        };
        assert_eq!(text, "a😀\n\n\nb");
        assert!(frame.h > 60.0, "{frame:?}");
    }

    #[test]
    fn a_text_left_empty_is_gone() {
        let gpu = Gpu::with(kabuk_ui::render::Raster::Software).unwrap();
        let (mut t, mut d, mut h) = typed(&[32]);
        assert!(!t.key(vk::ESCAPE, false, false));
        assert!(t.key(vk::A, false, true) && t.key(vk::BACK, false, false));
        t.finish(&gpu, &mut d, &mut h);
        assert!(d.sheet().marks.is_empty() && h.picked().is_none());
    }
}
