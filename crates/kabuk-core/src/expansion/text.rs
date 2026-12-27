//! What a snippet's text becomes: its placeholders filled in, its capitals, and where the
//! caret goes.

use kabuk_i18n::I18n;

use super::typed::Case;
use crate::clock::WallTime;

/// Where the caret goes.
pub const CARET: &str = "$|$";
const OPEN: &str = "{{";
const CLOSE: &str = "}}";
const DATE: &str = "date";
const TIME: &str = "time";
const CLIPBOARD: &str = "clipboard";

/// What the placeholders are filled in from.
#[derive(Clone, Copy)]
pub struct Values<'a> {
    pub now: WallTime,
    pub clipboard: &'a str,
    pub i18n: &'a I18n,
}

/// A snippet's text, ready to be put in: with `\n` as its only line end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Before the caret; all of it when the snippet says nothing of the caret.
    pub before: String,
    pub after: String,
}

/// The placeholder at the start of `text` (which starts with `{{`): its name, its format
/// and what follows it. `None` when it is none of Kabuk's.
fn placeholder(text: &str) -> Option<(&str, Option<&str>, &str)> {
    let (inside, rest) = text.strip_prefix(OPEN)?.split_once(CLOSE)?;
    let (name, format) = match inside.split_once(':') {
        Some((name, format)) => (name.trim(), Some(format)),
        None => (inside.trim(), None),
    };
    let known = match name {
        DATE | TIME => true,
        CLIPBOARD => format.is_none(),
        _ => false,
    };
    known.then_some((name, format, rest))
}

/// A date's or time's placeholder with this format, for a snippet's text.
pub(super) fn date_placeholder(format: &str) -> String {
    format!("{OPEN}{DATE}:{format}{CLOSE}")
}

pub(super) fn clipboard_placeholder() -> String {
    format!("{OPEN}{CLIPBOARD}{CLOSE}")
}

/// Whether the clipboard has to be read for `text`.
pub fn wants_clipboard(text: &str) -> bool {
    text.match_indices(OPEN)
        .filter_map(|(i, _)| placeholder(&text[i..]))
        .any(|(name, ..)| name == CLIPBOARD)
}

/// Fills `text` in. What is between braces and no placeholder stays as it is written; the
/// caret's mark counts only in the snippet itself, not in what the clipboard holds.
pub fn fill(text: &str, case: Case, values: &Values) -> Filled {
    let (before, after) = text.split_once(CARET).unwrap_or((text, ""));
    let mut filled = Filled {
        before: fill_part(before, values),
        after: fill_part(&after.replace(CARET, ""), values),
    };
    match case {
        Case::AsWritten => {}
        Case::Upper => {
            filled.before = values.i18n.upper(&filled.before);
            filled.after = values.i18n.upper(&filled.after);
        }
        Case::Capital => {
            let part = if filled.before.contains(char::is_alphabetic) {
                &mut filled.before
            } else {
                &mut filled.after
            };
            *part = capital(part, values.i18n);
        }
    }
    filled
}

fn fill_part(text: &str, values: &Values) -> String {
    let mut out = String::with_capacity(text.len());
    let mut left = text;
    while let Some(at) = left.find(OPEN) {
        out.push_str(&left[..at]);
        left = &left[at..];
        match placeholder(left) {
            Some((name, format, rest)) => {
                match name {
                    CLIPBOARD => out.push_str(values.clipboard),
                    name => {
                        let default = values.i18n.tr(if name == DATE {
                            "expansion-date"
                        } else {
                            "expansion-time"
                        });
                        out.push_str(&written(values.now, format.unwrap_or(&default), values.i18n));
                    }
                }
                left = rest;
            }
            None => {
                // One brace on: `{{{date}}` has a placeholder in it.
                out.push_str(&left[..1]);
                left = &left[1..];
            }
        }
    }
    out.push_str(left);
    plain(&out)
}

/// `text` with `\n` for every line end and no other control character but the tab: typed
/// into a terminal, one from the clipboard could be a command.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn capital(text: &str, i18n: &I18n) -> String {
    let Some((at, first)) = text.char_indices().find(|(_, c)| c.is_alphabetic()) else {
        return text.to_string();
    };
    let rest = &text[at + first.len_utf8()..];
    format!("{}{}{rest}", &text[..at], i18n.upper(&first.to_string()))
}

/// The codes of a format, as `strftime` has them (espanso's too), each with what it writes.
/// `-` after the `%` leaves the leading zero out.
fn code(c: char, bare: bool, t: WallTime, i18n: &I18n) -> Option<String> {
    let two = |n: u8| if bare { n.to_string() } else { format!("{n:02}") };
    let half = match t.hour % 12 {
        0 => 12,
        h => h,
    };
    let month = t.month.clamp(1, 12) - 1;
    let weekday = t.weekday.min(6);
    Some(match c {
        'd' => two(t.day),
        'm' => two(t.month),
        'H' => two(t.hour),
        'I' => two(half),
        'M' => two(t.minute),
        'S' => two(t.second),
        _ if bare => return None,
        'Y' => t.year.to_string(),
        'y' => format!("{:02}", t.year % 100),
        'e' => format!("{:>2}", t.day),
        'p' => i18n.tr(if t.hour < 12 { "am" } else { "pm" }),
        'A' => i18n.tr(&format!("day-long-{weekday}")),
        'a' => i18n.tr(&format!("days-{weekday}")),
        'B' => i18n.tr(&format!("month-long-{month}")),
        'b' => i18n.tr(&format!("months-{month}")),
        'F' => written(t, "%Y-%m-%d", i18n),
        'D' => written(t, "%m/%d/%y", i18n),
        'T' => written(t, "%H:%M:%S", i18n),
        'R' => written(t, "%H:%M", i18n),
        '%' => "%".to_string(),
        _ => return None,
    })
}

/// `t` as `format` says; a code Kabuk does not know stays as it is written.
fn written(t: WallTime, format: &str, i18n: &I18n) -> String {
    let mut out = String::new();
    each_code(format, |piece| match piece {
        Piece::Text(s) => out.push(s),
        Piece::Code(c, bare) => match code(c, bare, t, i18n) {
            Some(s) => out.push_str(&s),
            None => {
                out.push('%');
                out.extend(bare.then_some('-'));
                out.push(c);
            }
        },
    });
    out
}

/// Whether Kabuk knows every code of `format`.
pub(super) fn known_format(format: &str, i18n: &I18n) -> bool {
    let mut known = true;
    each_code(format, |piece| {
        if let Piece::Code(c, bare) = piece {
            known &= code(c, bare, WallTime::MIN, i18n).is_some();
        }
    });
    known
}

enum Piece {
    Text(char),
    /// The letter, and whether `-` stood before it.
    Code(char, bool),
}

fn each_code(format: &str, mut each: impl FnMut(Piece)) {
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            each(Piece::Text(c));
            continue;
        }
        let bare = chars.next_if_eq(&'-').is_some();
        match chars.next() {
            Some(c) => each(Piece::Code(c, bare)),
            None => {
                each(Piece::Text('%'));
                if bare {
                    each(Piece::Text('-'));
                }
            }
        }
    }
}

/// How many times an arrow (or Backspace) steps over `text`: once for each character as it
/// is seen, though a letter with its accent or an emoji may be several in Unicode.
pub fn steps(text: &str) -> usize {
    const JOINER: char = '\u{200D}';
    let mut n = 0;
    let mut joined = false;
    let mut flag_open = false;
    for c in text.chars() {
        let flag = ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
        if c == JOINER {
            joined = true;
        } else if std::mem::take(&mut joined) || goes_on(c) || (flag && flag_open) {
            flag_open = false;
        } else {
            n += 1;
            flag_open = flag;
        }
    }
    n
}

/// Whether `c` belongs to the character before it: a combining mark, a variation selector,
/// an emoji's skin tone or its tag.
fn goes_on(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{20D0}'..='\u{20FF}'
        | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}')
}

#[cfg(test)]
mod tests {
    //! Edge cases: the default formats in both languages, each code, one Kabuk does not
    //! know, a `%` at the end; midnight and noon; braces that are no placeholder, or never
    //! close; the clipboard empty, with lines, with control characters, with a caret's mark
    //! or a placeholder in it; two caret marks; capitals in Turkish; characters made of
    //! several.
    use super::*;
    use kabuk_i18n::Lang;

    /// Tuesday, 5 January 2027, 09:07:03.
    const NOW: WallTime = WallTime {
        year: 2027,
        month: 1,
        day: 5,
        weekday: 2,
        hour: 9,
        minute: 7,
        second: 3,
        millisecond: 0,
    };

    fn filled(text: &str, case: Case, lang: Lang, clipboard: &str, now: WallTime) -> Filled {
        let i18n = I18n::new(lang);
        let values = Values {
            now,
            clipboard,
            i18n: &i18n,
        };
        fill(text, case, &values)
    }

    fn en(text: &str) -> String {
        let f = filled(text, Case::AsWritten, Lang::En, "copied", NOW);
        assert_eq!(f.after, "");
        f.before
    }

    #[test]
    fn dates_and_times_are_written_as_asked() {
        assert_eq!(en("on {{date}} at {{time}}."), "on 2027-01-05 at 09:07.");
        let tr = filled("{{date}} {{ time }}", Case::AsWritten, Lang::Tr, "", NOW);
        assert_eq!(tr.before, "05.01.2027 09:07");
        let tr = filled("{{date:%-d %B %Y %A, %a %b}}", Case::AsWritten, Lang::Tr, "", NOW);
        assert_eq!(tr.before, "5 Ocak 2027 Salı, Sal Oca");
        assert_eq!(en("{{date:%d/%m/%y %e %F %D}}"), "05/01/27  5 2027-01-05 01/05/27");
        assert_eq!(en("{{time:%H:%M:%S %T %R %-H:%-M}}"), "09:07:03 09:07:03 09:07 9:7");
        assert_eq!(en("{{time:%I %-I %p}}"), "09 9 AM");
        assert_eq!(en("{{date:%Q %-Y %% 5%}}"), "%Q %-Y % 5%");
        for (hour, text) in [(0, "12 AM"), (12, "12 PM"), (23, "11 PM")] {
            let f = filled(
                "{{time:%I %p}}",
                Case::AsWritten,
                Lang::En,
                "",
                WallTime { hour, ..NOW },
            );
            assert_eq!(f.before, text);
        }
    }

    #[test]
    fn only_known_formats_are_known() {
        let i18n = I18n::new(Lang::En);
        for f in ["%d.%m.%Y", "%-d %B", "at 5", "%%", ""] {
            assert!(known_format(f, &i18n), "{f}");
        }
        for f in ["%Q", "%-Y", "%d %U"] {
            assert!(!known_format(f, &i18n), "{f}");
        }
    }

    #[test]
    fn what_is_no_placeholder_stays_as_written() {
        for text in [
            "{{name}}",
            "{{date",
            "{ {date} }",
            "{{}}",
            "{{clipboard:x}}",
            "a }} b",
            "{{Date}}",
        ] {
            assert_eq!(en(text), text);
        }
        assert_eq!(en("{{{clipboard}}}"), "{copied}");
        assert_eq!(en("{{name}} {{clipboard}}"), "{{name}} copied");
        assert_eq!(en("ş{{clipboard}}ş"), "şcopiedş");
        assert_eq!(en(""), "");
    }

    #[test]
    fn the_clipboard_is_put_in_as_plain_text() {
        let with = |clipboard: &str| filled("[{{clipboard}}]", Case::AsWritten, Lang::En, clipboard, NOW);
        assert_eq!(with("").before, "[]");
        assert_eq!(with("a\r\nb\rc\nd\te").before, "[a\nb\nc\nd\te]");
        assert_eq!(with("rm\u{8}\u{1b}[A\0").before, "[rm[A]");
        // What it holds is text, not a snippet.
        let f = with("$|$ {{date}}");
        assert_eq!((f.before.as_str(), f.after.as_str()), ("[$|$ {{date}}]", ""));
        assert!(wants_clipboard("a {{ clipboard }}") && !wants_clipboard("{{date}} clipboard {{x}}"));
    }

    #[test]
    fn the_caret_goes_where_the_mark_is() {
        let f = filled("Dear $|$,\r\nBye$|$!", Case::AsWritten, Lang::En, "", NOW);
        assert_eq!((f.before.as_str(), f.after.as_str()), ("Dear ", ",\nBye!"));
        let f = filled("$|$x", Case::AsWritten, Lang::En, "", NOW);
        assert_eq!((f.before.as_str(), f.after.as_str()), ("", "x"));
    }

    #[test]
    fn capitals_follow_the_trigger() {
        let of = |text, case, lang| {
            let f = filled(text, case, lang, "", NOW);
            format!("{}|{}", f.before, f.after)
        };
        assert_eq!(of("istanbul ili", Case::Capital, Lang::Tr), "İstanbul ili|");
        assert_eq!(of("istanbul ili", Case::Capital, Lang::En), "Istanbul ili|");
        assert_eq!(of("(best $|$wishes)", Case::Capital, Lang::En), "(Best |wishes)");
        assert_eq!(of("\"$|$best\"", Case::Capital, Lang::En), "\"|Best\"");
        assert_eq!(of("istanbul $|$ili", Case::Upper, Lang::Tr), "İSTANBUL |İLİ");
        assert_eq!(of("12 $|$34", Case::Capital, Lang::En), "12 |34");
    }

    #[test]
    fn a_character_of_several_is_one_step() {
        for (text, n) in [
            ("", 0),
            ("abc", 3),
            ("şİ\n", 3),
            ("e\u{301}x", 2),
            ("👍🏽", 1),
            ("👩‍💻!", 2),
            ("❤\u{FE0F}", 1),
            ("🇹🇷🇬🇧", 2),
            ("🇹🇷a", 2),
        ] {
            assert_eq!(steps(text), n, "{text:?}");
        }
    }
}
