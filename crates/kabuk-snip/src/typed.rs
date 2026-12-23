//! Text being typed into a picture: the caret, what is selected, and the keys that change
//! them. Places are counted in characters.

/// Which way a key moves the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Start,
    End,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    chars: Vec<char>,
    caret: usize,
    /// The other end of what is selected.
    anchor: usize,
}

impl Typed {
    /// `text` with the caret at its end.
    pub fn new(text: &str) -> Typed {
        let chars: Vec<char> = text.chars().collect();
        let end = chars.len();
        Typed {
            chars,
            caret: end,
            anchor: end,
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The caret's place in UTF-16 units, as Windows' text layout counts.
    pub fn caret_units(&self) -> usize {
        units(&self.chars[..self.caret])
    }

    /// What is selected, in UTF-16 units; `None` when nothing is.
    pub fn selected_units(&self) -> Option<(usize, usize)> {
        let (a, b) = self.selected();
        (a < b).then(|| (units(&self.chars[..a]), units(&self.chars[..b])))
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.selected();
        self.chars[a..b].iter().collect()
    }

    fn selected(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    /// Puts `text` in the place of what is selected.
    pub fn insert(&mut self, text: &str) {
        let (a, b) = self.selected();
        let new: Vec<char> = text.replace("\r\n", "\n").replace('\r', "\n").chars().collect();
        self.go(a + new.len(), false);
        self.chars.splice(a..b, new);
    }

    /// Backspace, or Delete when `forward`; `word` takes a whole word.
    pub fn delete(&mut self, forward: bool, word: bool) {
        if self.caret == self.anchor {
            let to = match (forward, word) {
                (false, false) => Move::Left,
                (true, false) => Move::Right,
                (false, true) => Move::WordLeft,
                (true, true) => Move::WordRight,
            };
            self.caret = self.target(to);
        }
        self.insert("");
    }

    /// A key that moves the caret; with `select` the selection grows to it.
    pub fn step(&mut self, to: Move, select: bool) {
        let (a, b) = self.selected();
        let at = match to {
            // A plain arrow leaves a selection at its end on that side.
            Move::Left if !select && a < b => a,
            Move::Right if !select && a < b => b,
            _ => self.target(to),
        };
        self.go(at, select);
    }

    /// The caret to the place `units` UTF-16 units in.
    pub fn place(&mut self, units: usize, select: bool) {
        let mut left = units;
        let at = self
            .chars
            .iter()
            .take_while(|c| {
                let more = left >= c.len_utf16();
                left = left.saturating_sub(c.len_utf16());
                more
            })
            .count();
        self.go(at, select);
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.chars.len());
    }

    fn go(&mut self, at: usize, select: bool) {
        self.caret = at;
        if !select {
            self.anchor = at;
        }
    }

    fn target(&self, to: Move) -> usize {
        let (c, at) = (&self.chars, self.caret);
        match to {
            Move::Left => at.saturating_sub(1),
            Move::Right => (at + 1).min(c.len()),
            Move::WordLeft => {
                let gap = c[..at].iter().rposition(|c| !c.is_whitespace()).map_or(0, |i| i + 1);
                c[..gap].iter().rposition(|c| c.is_whitespace()).map_or(0, |i| i + 1)
            }
            Move::WordRight => {
                let word = c[at..]
                    .iter()
                    .position(|c| c.is_whitespace())
                    .map_or(c.len(), |i| at + i);
                c[word..]
                    .iter()
                    .position(|c| !c.is_whitespace())
                    .map_or(c.len(), |i| word + i)
            }
            Move::LineStart => c[..at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1),
            Move::LineEnd => c[at..].iter().position(|c| *c == '\n').map_or(c.len(), |i| at + i),
            Move::Start => 0,
            Move::End => c.len(),
        }
    }
}

fn units(chars: &[char]) -> usize {
    chars.iter().map(|c| c.len_utf16()).sum()
}

#[cfg(test)]
mod tests {
    //! Edge cases: a character of two UTF-16 units, keys at both ends, an empty text, a
    //! selection typed over, a pasted Windows line break.
    use super::*;

    #[test]
    fn typing_goes_where_the_caret_is() {
        let mut t = Typed::new("ab");
        t.step(Move::Left, false);
        t.insert("ş😀");
        assert_eq!((t.text().as_str(), t.caret_units()), ("aş😀b", 4));
        t.delete(false, false);
        t.delete(true, false);
        assert_eq!(t.text(), "aş");
        t.delete(true, false);
        t.step(Move::Start, false);
        t.delete(false, false);
        assert_eq!(t.text(), "aş");
        t.insert("1\r\n2");
        assert_eq!((t.text().as_str(), t.caret_units()), ("1\n2aş", 3));
    }

    #[test]
    fn a_selection_is_typed_over_and_left_at_its_sides() {
        let mut t = Typed::new("one two three");
        t.step(Move::WordLeft, true);
        assert_eq!(
            (t.selected_text().as_str(), t.selected_units()),
            ("three", Some((8, 13)))
        );
        t.insert("four");
        assert_eq!((t.text().as_str(), t.selected_units()), ("one two four", None));
        t.select_all();
        t.step(Move::Left, false);
        assert_eq!(t.caret_units(), 0);
        t.step(Move::WordRight, true);
        t.step(Move::Right, false);
        assert_eq!(t.caret_units(), 4);
        t.delete(true, true);
        assert_eq!(t.text(), "one four");
        t.delete(false, true);
        assert_eq!(t.text(), "four");
        t.select_all();
        t.delete(false, false);
        assert_eq!(t.text(), "");
        t.step(Move::WordLeft, false);
        t.step(Move::WordRight, false);
    }

    #[test]
    fn lines_have_their_own_ends() {
        let mut t = Typed::new("ab\ncd\nef");
        t.place(4, false);
        t.step(Move::LineStart, false);
        assert_eq!(t.caret_units(), 3);
        t.step(Move::LineEnd, true);
        assert_eq!(t.selected_text(), "cd");
        t.place(99, false);
        assert_eq!(t.caret_units(), 8);
        let mut wide = Typed::new("😀x");
        wide.place(1, false);
        assert_eq!(wide.caret_units(), 0, "never within a character");
        wide.place(2, false);
        assert_eq!(wide.caret_units(), 2);
    }
}
