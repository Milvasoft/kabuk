//! The text found in a picture, and what of it is selected. Places are the picture's
//! own pixels.

use kabuk_snip::select::Area;
use kabuk_snip::words::{self, Word};
use kabuk_theme::Color;
use kabuk_ui::geom::Rect;
use kabuk_ui::render::Item;

/// How strongly a word is tinted, and a selected one.
const TINT: f32 = 0.16;
const SELECTED: f32 = 0.45;
const RADIUS: f32 = 2.0;

pub struct Found {
    pub words: Vec<Word>,
    /// Where the selection was begun and where it ends.
    chosen: Option<((i32, i32), (i32, i32))>,
    all: bool,
    held: bool,
}

impl Found {
    pub fn new(words: Vec<Word>) -> Found {
        Found {
            words,
            chosen: None,
            all: false,
            held: false,
        }
    }

    pub fn picked(&self) -> Vec<usize> {
        match self.chosen {
            _ if self.all => (0..self.words.len()).collect(),
            Some((from, to)) => words::between(&self.words, from, to),
            None => Vec::new(),
        }
    }

    pub fn holds(&self, p: (i32, i32)) -> bool {
        self.words.iter().any(|w| w.area.holds(p))
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Begins a selection; whether there is a word at `p`. Beside them it ends the old one.
    pub fn press(&mut self, p: (i32, i32)) -> bool {
        self.all = false;
        self.held = self.holds(p);
        self.chosen = self.held.then_some((p, p));
        self.held
    }

    pub fn drag(&mut self, p: (i32, i32)) -> bool {
        if self.held {
            self.chosen = self.chosen.map(|(from, _)| (from, p));
        }
        self.held
    }

    pub fn release(&mut self) -> bool {
        std::mem::take(&mut self.held)
    }

    pub fn select_all(&mut self) {
        self.all = !self.words.is_empty();
    }

    /// What is selected, or everything: as lines, joined, or as a table for a
    /// spreadsheet.
    pub fn text(&self, table: bool, join: bool) -> Option<String> {
        let mut picked = self.picked();
        if picked.is_empty() {
            picked = (0..self.words.len()).collect();
        }
        let text = words::text(&self.words, &picked);
        let text = match words::table(&self.words, &picked).filter(|_| table) {
            Some(rows) => words::tabbed(&rows),
            None if join => words::without_breaks(&text),
            None => text,
        };
        Some(text).filter(|t| !t.is_empty())
    }

    pub fn items(&self, accent: Color) -> Vec<Item<'static>> {
        let picked = self.picked();
        let one = |(n, w): (usize, &Word)| Item::Fill {
            rect: rect(w.area),
            color: Color {
                a: if picked.contains(&n) { SELECTED } else { TINT },
                ..accent
            },
            radius: RADIUS,
        };
        self.words.iter().enumerate().map(one).collect()
    }
}

pub fn rect(a: Area) -> Rect {
    Rect::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a press beside every word, nothing selected (everything is meant), no
    //! words at all.
    use super::*;

    fn found() -> Found {
        let w = |text: &str, x, line| Word {
            text: text.into(),
            area: Area::new(x, line as i32 * 20, 30, 10),
            line,
        };
        Found::new(vec![w("one", 0, 0), w("two", 40, 0), w("three", 0, 1)])
    }

    #[test]
    fn what_is_dragged_over_is_copied() {
        let mut f = found();
        assert!(f.press((45, 5)) && f.drag((10, 25)) && f.release());
        assert_eq!(f.text(false, false).unwrap(), "two\nthree");
        assert_eq!(f.text(false, true).unwrap(), "two three");
        assert!(!f.drag((0, 0)));
        assert!(!f.press((200, 200)));
        assert_eq!(f.text(false, false).unwrap(), "one two\nthree");
    }

    #[test]
    fn everything_or_nothing() {
        let mut f = found();
        f.select_all();
        assert_eq!(f.picked(), [0, 1, 2]);
        let mut none = Found::new(Vec::new());
        none.select_all();
        assert!(none.picked().is_empty() && none.text(true, false).is_none());
    }
}
