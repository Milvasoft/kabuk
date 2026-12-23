//! Text found in a picture: selected, copied as lines or as a table, and searched for
//! what should not be shown.

use std::ops::RangeInclusive;

use crate::select::Area;

/// A word, where it stands, and the line it is on (lines are numbered top to bottom, the
/// words of a line stand left to right).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub area: Area,
    pub line: usize,
}

/// The digits a phone number has (E.164 allows 15; fewer than 7 is a price or a year).
const PHONE_DIGITS: RangeInclusive<usize> = 7..=15;

/// Which kinds of text are hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hide {
    pub emails: bool,
    pub phones: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Private {
    Email,
    Phone,
}

pub fn is_email(s: &str) -> bool {
    let Some((name, host)) = s.split_once('@') else {
        return false;
    };
    let name_ok = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "._%+-".contains(c));
    let mut parts = host.split('.');
    let host_ok = parts.clone().count() >= 2
        && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '-'));
    let end_ok = host
        .rsplit('.')
        .next()
        .is_some_and(|t| t.chars().count() >= 2 && t.chars().all(char::is_alphabetic));
    name_ok && host_ok && end_ok
}

pub fn is_phone(s: &str) -> bool {
    let s = s.trim();
    let digits = s.chars().filter(char::is_ascii_digit).count();
    PHONE_DIGITS.contains(&digits)
        && s.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '(')
        && s.chars().skip(1).all(|c| c.is_ascii_digit() || " ()-./".contains(c))
}

/// Punctuation around a word in running text.
fn bare(s: &str) -> &str {
    s.trim_matches(|c: char| ",;:!?\"'<>[]".contains(c))
        .trim_end_matches('.')
}

/// The runs of words that are of a hidden kind, first to last word.
pub fn private(words: &[Word], hide: Hide) -> Vec<(Private, RangeInclusive<usize>)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut next = i + 1;
        if hide.emails
            && is_email(
                bare(&words[i].text)
                    .trim_start_matches("mailto:")
                    .trim_matches(['(', ')']),
            )
        {
            found.push((Private::Email, i..=i));
        } else if hide.phones {
            // A number is often several words; the longest run on the line that is one.
            let on_line = words[i..].iter().take_while(|w| w.line == words[i].line).count();
            let run = (1..=on_line).rev().find(|&n| {
                let joined: Vec<&str> = words[i..i + n].iter().map(|w| w.text.as_str()).collect();
                let joined = joined.join(" ");
                let joined = bare(&joined);
                is_phone(joined) && !is_date(joined)
            });
            if let Some(n) = run {
                found.push((Private::Phone, i..=i + n - 1));
                next = i + n;
            }
        }
        i = next;
    }
    found
}

/// `2026-12-22`, `22.12.2026`, `22/12/2026`, with a time after it or not: as many digits
/// as a phone number, but none.
fn is_date(s: &str) -> bool {
    let first = s.split(' ').next().unwrap_or_default();
    let parts: Vec<&str> = first.split(['-', '.', '/']).collect();
    let [a, b, c] = parts[..] else { return false };
    let number = |p: &str| p.parse::<u32>().ok();
    let (Some(x), Some(y), Some(z)) = (number(a), number(b), number(c)) else {
        return false;
    };
    let year = |p: &str, v: u32| p.len() == 4 && (1900..2200).contains(&v);
    let day = |v: u32| (1..=31).contains(&v);
    day(y) && (year(a, x) && day(z) || year(c, z) && day(x))
}

/// `words` with each code found beside them as a line of its own at the end; what was read
/// into a code's own squares is no text and goes.
pub fn with_codes(mut words: Vec<Word>, codes: Vec<(Area, String)>) -> Vec<Word> {
    let middle = |a: Area| (a.x + a.w / 2, a.y + a.h / 2);
    words.retain(|w| !codes.iter().any(|(c, _)| c.holds(middle(w.area))));
    let next = words.iter().map(|w| w.line + 1).max().unwrap_or(0);
    let lines = (next..).zip(codes);
    words.extend(lines.map(|(line, (area, text))| Word { text, area, line }));
    words
}

/// The words `picked`, as text: a space between words, a new line between lines.
pub fn text(words: &[Word], picked: &[usize]) -> String {
    let mut out = String::new();
    let mut last: Option<usize> = None;
    for w in picked.iter().filter_map(|&i| words.get(i)) {
        match last {
            Some(line) if line != w.line => out.push('\n'),
            Some(_) => out.push(' '),
            None => {}
        }
        out.push_str(&w.text);
        last = Some(w.line);
    }
    out
}

/// Lines joined to one; a word divided at a line's end is put together again.
pub fn without_breaks(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let divided = out.ends_with('-')
            && out.chars().rev().nth(1).is_some_and(char::is_alphabetic)
            && line.starts_with(char::is_lowercase);
        if divided {
            out.pop();
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// The words between two places, as text is selected: from the word at or after `from` to
/// the one at or before `to`, whichever way it was dragged.
pub fn between(words: &[Word], from: (i32, i32), to: (i32, i32)) -> Vec<usize> {
    let lines = line_spans(words);
    let place = |p: (i32, i32)| {
        // The line at that height, or the next one down.
        let line = lines.iter().position(|(_, b)| p.1 < *b).unwrap_or(lines.len());
        (line, p.0)
    };
    let (mut a, mut b) = (place(from), place(to));
    if a > b {
        std::mem::swap(&mut a, &mut b);
    }
    let after = |w: &Word| (w.line, w.area.right()) > a;
    let before = |w: &Word| (w.line, w.area.x) <= b;
    (0..words.len())
        .filter(|&i| after(&words[i]) && before(&words[i]))
        .collect()
}

/// Top and bottom of each line.
fn line_spans(words: &[Word]) -> Vec<(i32, i32)> {
    let mut spans: Vec<(i32, i32)> = Vec::new();
    for w in words {
        if spans.len() <= w.line {
            spans.resize(w.line + 1, (i32::MAX, i32::MIN));
        }
        let s = &mut spans[w.line];
        *s = (s.0.min(w.area.y), s.1.max(w.area.bottom()));
    }
    spans
}

/// The words as a table: rows of cells. Words closer together than a letter's height are
/// one cell; cells whose left, middle or right line up are one column. `None` when there
/// is only one column.
pub fn table(words: &[Word], picked: &[usize]) -> Option<Vec<Vec<String>>> {
    struct Cell {
        line: usize,
        text: String,
        l: i32,
        r: i32,
    }
    let mut cells: Vec<Cell> = Vec::new();
    for w in picked.iter().filter_map(|&i| words.get(i)) {
        match cells.last_mut() {
            Some(c) if c.line == w.line && w.area.x - c.r < w.area.h => {
                c.text.push(' ');
                c.text.push_str(&w.text);
                c.r = w.area.right();
            }
            _ => cells.push(Cell {
                line: w.line,
                text: w.text.clone(),
                l: w.area.x,
                r: w.area.right(),
            }),
        }
    }
    // Columns are the stretches cells cover, joined where they overlap.
    let mut spans: Vec<(i32, i32)> = cells.iter().map(|c| (c.l, c.r)).collect();
    spans.sort_unstable();
    let mut columns: Vec<(i32, i32)> = Vec::new();
    for (l, r) in spans {
        match columns.last_mut() {
            Some(c) if l < c.1 => c.1 = c.1.max(r),
            _ => columns.push((l, r)),
        }
    }
    if columns.len() < 2 {
        return None;
    }
    let mut rows: Vec<(usize, Vec<String>)> = Vec::new();
    for c in cells {
        let at = columns.iter().position(|k| c.l < k.1)?;
        if rows.last().is_none_or(|r| r.0 != c.line) {
            rows.push((c.line, vec![String::new(); columns.len()]));
        }
        let cell = &mut rows.last_mut()?.1[at];
        if !cell.is_empty() {
            cell.push(' ');
        }
        cell.push_str(&c.text);
    }
    Some(rows.into_iter().map(|r| r.1).collect())
}

/// A table as spreadsheets and editors paste it.
pub fn tabbed(rows: &[Vec<String>]) -> String {
    let rows: Vec<String> = rows.iter().map(|r| r.join("\t")).collect();
    rows.join("\n")
}

#[cfg(test)]
mod tests {
    //! Edge cases: addresses with punctuation around them, a number in several words, a
    //! date, a price and a year (none a phone number), text selected backwards and past
    //! the last line, an empty cell, plain text that is no table.
    use super::*;

    /// Lines of words; a wider gap is written as `|`. Letters are 10 wide and 10 high.
    fn page(lines: &[&str]) -> Vec<Word> {
        let mut out = Vec::new();
        for (n, line) in lines.iter().enumerate() {
            let mut x = 0;
            for word in line.split(' ') {
                let len = word.chars().count() as i32 * 10;
                if !word.chars().all(|c| c == '|') {
                    out.push(Word {
                        text: word.into(),
                        area: Area::new(x, n as i32 * 20, len, 10),
                        line: n,
                    });
                }
                x += len + 5;
            }
        }
        out
    }

    fn all(w: &[Word]) -> Vec<usize> {
        (0..w.len()).collect()
    }

    #[test]
    fn addresses_are_known() {
        for ok in ["a@b.co", "first.last+tag@mail.example.com", "ç@örnek.com"] {
            assert!(is_email(ok), "{ok}");
        }
        for no in ["a@b", "@b.co", "a@.co", "a@b..co", "a b@c.de", "a@b.c1", "a@b@c.de"] {
            assert!(!is_email(no), "{no}");
        }
    }

    #[test]
    fn private_text_is_found_with_its_words() {
        let w = page(&[
            "Write to: ada@example.com, or",
            "call +90 555 123 45 67 today",
            "(212) 555-0199",
        ]);
        let both = Hide {
            emails: true,
            phones: true,
        };
        assert_eq!(
            private(&w, both),
            [
                (Private::Email, 2..=2),
                (Private::Phone, 5..=9),
                (Private::Phone, 11..=12)
            ]
        );
        assert_eq!(
            private(
                &w,
                Hide {
                    emails: true,
                    phones: false
                }
            )
            .len(),
            1
        );
        assert_eq!(private(&w, Hide::default()), []);
    }

    #[test]
    fn dates_prices_and_years_are_no_phone_numbers() {
        let w = page(&["2026-12-22 23:41", "22.12.2026", "1999 2026", "12.50", "version 1.0.25"]);
        let phones: Vec<_> = private(
            &w,
            Hide {
                emails: false,
                phones: true,
            },
        );
        assert!(phones.iter().all(|(_, r)| w[*r.start()].line == 2), "{phones:?}");
    }

    #[test]
    fn words_are_selected_as_in_a_text() {
        let w = page(&["one two three", "four five"]);
        let got = between(&w, (40, 5), (30, 25));
        assert_eq!(text(&w, &got), "two three\nfour");
        assert_eq!(between(&w, (30, 25), (40, 5)), got);
        assert_eq!(between(&w, (0, 0), (999, 999)), all(&w));
        assert_eq!(between(&[], (0, 0), (9, 9)), Vec::<usize>::new());
    }

    #[test]
    fn line_breaks_are_taken_out() {
        assert_eq!(
            without_breaks("A long-\nword in\n\n  two lines"),
            "A longword in two lines"
        );
        assert_eq!(without_breaks("1-\n2"), "1- 2");
        assert_eq!(without_breaks("East-\nWest"), "East- West");
    }

    #[test]
    fn a_table_keeps_its_columns() {
        let w = page(&[
            "Name |||||| Age ||| City",
            "Ada L |||||||||||||| Ankara",
            "Bo |||||||| 7 ||||| Rize",
        ]);
        let t = table(&w, &all(&w)).unwrap();
        assert_eq!(
            t,
            [["Name", "Age", "City"], ["Ada L", "", "Ankara"], ["Bo", "7", "Rize"]]
        );
        assert_eq!(tabbed(&t).lines().nth(1), Some("Ada L\t\tAnkara"));
        let plain = page(&["just some text", "and more"]);
        assert!(table(&plain, &all(&plain)).is_none());
    }

    #[test]
    fn a_code_is_a_line_and_what_was_read_into_it_goes() {
        let all = |w: &[Word]| text(w, &(0..w.len()).collect::<Vec<_>>());
        let code = |x, y| (Area::new(x, y, 60, 60), "https://kabuk.app".to_string());
        // The code covers the second line.
        let found = with_codes(page(&["Scan me", "IZI", "Thanks"]), vec![code(0, 15)]);
        assert_eq!(all(&found), "Scan me\nhttps://kabuk.app");
        assert_eq!(all(&with_codes(Vec::new(), vec![code(0, 0)])), "https://kabuk.app");
        assert_eq!(with_codes(page(&["one"]), Vec::new()), page(&["one"]));
    }
}
