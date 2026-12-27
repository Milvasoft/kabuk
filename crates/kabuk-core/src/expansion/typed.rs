//! The last characters typed, and the snippet they end with.

use std::collections::VecDeque;

use crate::config::Snippet;

/// What a key did to the text before the caret, as far as it can be known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// It wrote this (two characters after a dead key that joins with nothing).
    Text(String),
    /// It took the last character away.
    Backspace,
    /// The caret may be anywhere now: an arrow, Enter, a shortcut, a click, another window.
    Elsewhere,
}

/// The capitals a trigger was typed with, for its text to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    AsWritten,
    /// `:Mail`: the text's first letter becomes a capital.
    Capital,
    /// `:MAIL`: every letter does.
    Upper,
}

/// A snippet whose trigger was just typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub snippet: Snippet,
    /// The trigger as it was typed: what is to be erased.
    pub typed: String,
    pub case: Case,
}

/// Follows what is typed and tells when it ends with a trigger.
#[derive(Debug, Default)]
pub struct Watcher {
    snippets: Vec<Snippet>,
    last: VecDeque<char>,
    /// How many characters are kept: the longest trigger, and one before it to tell
    /// whether a word starts there.
    room: usize,
    /// Characters before the kept ones were dropped: a word may go on to the left.
    cut: bool,
}

impl Watcher {
    pub fn new(snippets: Vec<Snippet>) -> Watcher {
        let longest = snippets.iter().map(|s| s.trigger.chars().count()).max();
        Watcher {
            snippets,
            last: VecDeque::new(),
            room: longest.map_or(0, |n| n + 1),
            cut: false,
        }
    }

    /// Takes what a key did; the snippet whose trigger it completed, if any. The longest
    /// trigger wins, the first of two as long. What was typed is forgotten then: the text
    /// put in its place starts no other snippet.
    pub fn typed(&mut self, what: &Typed) -> Option<Found> {
        match what {
            Typed::Elsewhere => {
                self.forget();
                None
            }
            Typed::Backspace => {
                self.last.pop_back();
                None
            }
            Typed::Text(t) => {
                self.last.extend(t.chars());
                while self.last.len() > self.room {
                    self.last.pop_front();
                    self.cut = true;
                }
                let found = self.found();
                if found.is_some() {
                    self.forget();
                }
                found
            }
        }
    }

    fn forget(&mut self) {
        self.last.clear();
        self.cut = false;
    }

    fn found(&self) -> Option<Found> {
        let typed: Vec<char> = self.last.iter().copied().collect();
        let mut best: Option<(usize, Found)> = None;
        for s in &self.snippets {
            let trigger: Vec<char> = s.trigger.chars().collect();
            let Some(start) = typed.len().checked_sub(trigger.len()) else {
                continue;
            };
            if trigger.is_empty() || best.as_ref().is_some_and(|(n, _)| *n >= trigger.len()) {
                continue;
            }
            if s.word && !self.word_starts(&typed, start) {
                continue;
            }
            if let Some(case) = case_of(&trigger, &typed[start..], s.propagate_case) {
                let found = Found {
                    snippet: s.clone(),
                    typed: typed[start..].iter().collect(),
                    case,
                };
                best = Some((trigger.len(), found));
            }
        }
        best.map(|(_, f)| f)
    }

    /// Whether no word goes on to the left of `start`. Where typing began counts as a
    /// word's start: what stands before the caret there cannot be known.
    fn word_starts(&self, typed: &[char], start: usize) -> bool {
        match start.checked_sub(1) {
            Some(before) => !(typed[before].is_alphanumeric() || typed[before] == '_'),
            None => !self.cut,
        }
    }
}

/// Whether `typed` is `trigger`, and with which capitals; other than as written only when
/// they are to be followed.
fn case_of(trigger: &[char], typed: &[char], follow: bool) -> Option<Case> {
    if trigger == typed {
        return Some(Case::AsWritten);
    }
    if !follow {
        return None;
    }
    // Of each small letter of the trigger, whether it was typed as a capital.
    let mut raised = Vec::new();
    for (&t, &c) in trigger.iter().zip(typed) {
        let is_capital = capital_of(t, c);
        if t != c && !is_capital {
            return None;
        }
        if t.is_lowercase() {
            raised.push(is_capital);
        }
    }
    if raised.len() > 1 && raised.iter().all(|r| *r) {
        return Some(Case::Upper);
    }
    let (first, others) = raised.split_first()?;
    (*first && others.iter().all(|r| !r)).then_some(Case::Capital)
}

/// Whether `c` is the capital of `small`, in Turkish (`i`, `İ`) or any other language.
fn capital_of(small: char, c: char) -> bool {
    small != c && ((small == 'i' && c == 'İ') || small.to_uppercase().eq([c]))
}

#[cfg(test)]
mod tests {
    //! Edge cases: a trigger at the start and in the middle of what is typed; a mistake
    //! taken back; the caret moved half way; word triggers after a letter, a digit, a
    //! space, at the very start and after more was typed than is kept; of two triggers
    //! ending at once the longest; capitals followed and not, in Turkish too, and capitals
    //! that are neither; letters outside ASCII; no snippets at all.
    use super::*;
    use proptest::prelude::*;

    fn snippet(trigger: &str) -> Snippet {
        Snippet {
            trigger: trigger.into(),
            text: format!("<{trigger}>"),
            ..Snippet::default()
        }
    }

    fn word(trigger: &str) -> Snippet {
        Snippet {
            word: true,
            ..snippet(trigger)
        }
    }

    fn cased(trigger: &str) -> Snippet {
        Snippet {
            propagate_case: true,
            ..snippet(trigger)
        }
    }

    /// Types `text` a character at a time (`<` takes one back, `|` moves the caret) and
    /// gives every trigger found.
    fn type_in(w: &mut Watcher, text: &str) -> Vec<(String, Case)> {
        text.chars()
            .filter_map(|c| {
                w.typed(&match c {
                    '<' => Typed::Backspace,
                    '|' => Typed::Elsewhere,
                    c => Typed::Text(c.to_string()),
                })
            })
            .map(|f| (f.typed, f.case))
            .collect()
    }

    fn found(snippets: &[Snippet], text: &str) -> Vec<String> {
        let mut w = Watcher::new(snippets.to_vec());
        type_in(&mut w, text).into_iter().map(|(t, _)| t).collect()
    }

    #[test]
    fn a_trigger_is_found_as_its_last_character_is_typed() {
        let s = [snippet(":mail"), snippet(":şık")];
        assert_eq!(found(&s, ":mail"), [":mail"]);
        assert_eq!(found(&s, "send it to me:mail now :mail"), [":mail", ":mail"]);
        assert_eq!(found(&s, "çok :şık"), [":şık"]);
        assert!(found(&s, ":mai l :Mail mail").is_empty());
        assert!(found(&[], ":mail").is_empty());
    }

    #[test]
    fn backspace_takes_the_last_character_back() {
        let s = [snippet(":mail")];
        assert_eq!(found(&s, ":maol<<il"), [":mail"]);
        assert!(found(&s, ":ma<il").is_empty());
        assert_eq!(found(&s, "<<<:mail"), [":mail"], "nothing left to take back");
    }

    #[test]
    fn moving_the_caret_forgets_what_was_typed() {
        let s = [snippet(":mail")];
        assert!(found(&s, ":ma|il").is_empty());
        assert_eq!(found(&s, ":ma|:mail"), [":mail"]);
    }

    #[test]
    fn a_word_trigger_needs_a_words_start() {
        let s = [word("brb")];
        assert_eq!(found(&s, "brb"), ["brb"], "where typing began");
        assert_eq!(found(&s, "ok brb"), ["brb"]);
        assert_eq!(found(&s, "(brb"), ["brb"]);
        for inside in ["abrb", "şbrb", "1brb", "_brb"] {
            assert!(found(&s, inside).is_empty(), "{inside}");
        }
        assert_eq!(found(&s, "a|brb"), ["brb"], "the caret moved");
    }

    /// More was typed than is kept, then taken back: the word before the kept part goes on.
    #[test]
    fn a_word_too_long_to_keep_is_still_a_word() {
        let s = [word("brb")];
        assert!(found(&s, "abcdefgh<<<<brb").is_empty());
        assert_eq!(found(&s, "abcdefgh<<<<|brb"), ["brb"]);
    }

    #[test]
    fn the_longest_trigger_wins() {
        let s = [snippet("il"), snippet(":mail"), snippet("mail")];
        assert_eq!(found(&s, ":mail"), [":mail"]);
        assert_eq!(found(&s, "mail"), ["mail"]);
        // Of two the same (the user's own, then an imported one) the first.
        let mut two = [snippet(":a"), snippet(":a")];
        two[1].text = "other".into();
        let mut w = Watcher::new(two.to_vec());
        w.typed(&Typed::Text(":".into()));
        let f = w.typed(&Typed::Text("a".into())).unwrap();
        assert_eq!(f.snippet.text, "<:a>");
    }

    /// The trigger is gone from the program then, and so from what is kept.
    #[test]
    fn a_found_trigger_is_forgotten() {
        assert_eq!(found(&[snippet("aa")], "aaa"), ["aa"]);
        assert_eq!(found(&[snippet("aa")], "aaaa"), ["aa", "aa"]);
    }

    #[test]
    fn capitals_are_followed_only_when_asked_for() {
        let cases = |s: Snippet, text: &str| type_in(&mut Watcher::new(vec![s]), text);
        let one = |t: &str, c| vec![(t.to_string(), c)];
        assert_eq!(cases(cased(":mail"), ":mail"), one(":mail", Case::AsWritten));
        assert_eq!(cases(cased(":mail"), ":Mail"), one(":Mail", Case::Capital));
        assert_eq!(cases(cased(":mail"), ":MAIL"), one(":MAIL", Case::Upper));
        assert!(cases(cased(":mail"), ":MaIl").is_empty());
        assert!(cases(cased(":mail"), ":mAIL").is_empty());
        assert!(cases(snippet(":mail"), ":Mail").is_empty());
        assert_eq!(cases(cased(":a"), ":A"), one(":A", Case::Capital), "one letter");
        assert_eq!(cases(cased(":imza"), ":İmza"), one(":İmza", Case::Capital));
        assert_eq!(cases(cased(":imza"), ":Imza"), one(":Imza", Case::Capital));
        assert_eq!(cases(cased(":ığ"), ":IĞ"), one(":IĞ", Case::Upper));
        // No small letter to raise, and a trigger with a capital of its own.
        assert!(cases(cased(":12"), ":13").is_empty());
        assert_eq!(cases(cased(":Ab"), ":AB"), one(":AB", Case::Capital));
    }

    #[test]
    fn a_key_may_write_two_characters() {
        let mut w = Watcher::new(vec![snippet("^x")]);
        assert!(w.typed(&Typed::Text("^x".into())).is_some());
    }

    proptest! {
        /// Never kept: more than the longest trigger and one character.
        #[test]
        fn little_of_what_is_typed_is_kept(text in "[a-z:<| ]{0,60}") {
            let mut w = Watcher::new(vec![snippet(":mail"), word("brb")]);
            for c in text.chars() {
                type_in(&mut w, &c.to_string());
                prop_assert!(w.last.len() <= ":mail".len() + 1);
            }
        }
    }
}
