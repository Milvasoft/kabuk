//! The keys that put a snippet's text in place of its trigger, as a list to send in one go.

use super::text::{steps, Filled};

/// A key Kabuk presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Enter,
    Left,
    V,
    LeftAlt,
    RightAlt,
    LeftCtrl,
    RightCtrl,
    LeftShift,
    RightShift,
}

impl Key {
    /// The keys that would change what the others do while held. Alt first: let go while
    /// Ctrl is still down (AltGr is both), it does not open the program's menu.
    pub const MODIFIERS: [Key; 6] = [
        Key::RightAlt,
        Key::LeftAlt,
        Key::LeftCtrl,
        Key::RightCtrl,
        Key::LeftShift,
        Key::RightShift,
    ];
}

/// One key event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Down(Key),
    Up(Key),
    /// A UTF-16 unit typed as a character, whatever the keyboard's layout.
    UnitDown(u16),
    UnitUp(u16),
}

/// What is to be done.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    /// The trigger as it was typed.
    pub erase: &'a str,
    pub text: &'a Filled,
    /// Longer text is pasted (characters); text of several lines always is.
    pub paste_over: u32,
    /// Whether what the clipboard holds could be given back.
    pub may_paste: bool,
    /// The [`Key::MODIFIERS`] held now: the trigger's last character may need Shift or
    /// AltGr, which would turn Backspace, Ctrl+V and the arrows into something else.
    pub held: &'a [Key],
}

/// The keys to send, and the text to put on the clipboard first when they paste it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// With Windows' line ends.
    pub paste: Option<String>,
    pub presses: Vec<Press>,
}

/// The most characters typed when the clipboard cannot be used: more would keep the
/// program busy for long.
const TYPED_MOST: usize = 5000;

/// The plan for `job`; `None` when the text is too long to type and may not be pasted.
pub fn plan(job: &Job) -> Option<Plan> {
    let Filled { before, after } = job.text;
    let length = before.chars().count() + after.chars().count();
    let long = length > job.paste_over as usize || before.contains('\n') || after.contains('\n');
    let paste = long && job.may_paste;
    if !paste && length > TYPED_MOST {
        return None;
    }
    let mut presses = Vec::new();
    let mut tap = |k: Key| presses.extend([Press::Down(k), Press::Up(k)]);
    for _ in 0..steps(job.erase) {
        tap(Key::Backspace);
    }
    if paste {
        presses.push(Press::Down(Key::LeftCtrl));
        presses.extend([Press::Down(Key::V), Press::Up(Key::V)]);
        presses.push(Press::Up(Key::LeftCtrl));
    } else {
        presses.extend(before.chars().chain(after.chars()).flat_map(typed));
    }
    for _ in 0..steps(after) {
        presses.extend([Press::Down(Key::Left), Press::Up(Key::Left)]);
    }
    let release = Key::MODIFIERS.iter().filter(|m| job.held.contains(m));
    presses.splice(0..0, release.map(|m| Press::Up(*m)));
    Some(Plan {
        paste: paste.then(|| format!("{before}{after}").replace('\n', "\r\n")),
        presses,
    })
}

fn typed(c: char) -> Vec<Press> {
    if c == '\n' {
        return vec![Press::Down(Key::Enter), Press::Up(Key::Enter)];
    }
    c.encode_utf16(&mut [0; 2])
        .iter()
        .flat_map(|u| [Press::UnitDown(*u), Press::UnitUp(*u)])
        .collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases: text at the length it is pasted from and one over; several lines, with
    //! and without the clipboard; more than can be typed; an emoji, which is two units but
    //! one step; Shift or AltGr still held; the caret in the middle.
    use super::*;

    fn filled(before: &str, after: &str) -> Filled {
        Filled {
            before: before.into(),
            after: after.into(),
        }
    }

    fn job<'a>(erase: &'a str, text: &'a Filled) -> Job<'a> {
        Job {
            erase,
            text,
            paste_over: 20,
            may_paste: true,
            held: &[],
        }
    }

    fn tap(k: Key, times: usize) -> Vec<Press> {
        [Press::Down(k), Press::Up(k)].repeat(times)
    }

    fn units(text: &str) -> Vec<Press> {
        text.encode_utf16()
            .flat_map(|u| [Press::UnitDown(u), Press::UnitUp(u)])
            .collect()
    }

    const PASTE: [Press; 4] = [
        Press::Down(Key::LeftCtrl),
        Press::Down(Key::V),
        Press::Up(Key::V),
        Press::Up(Key::LeftCtrl),
    ];

    #[test]
    fn short_text_is_typed_over_the_trigger() {
        let p = plan(&job(":şa", &filled("ışık 👍", ""))).unwrap();
        assert_eq!(p.paste, None);
        assert_eq!(p.presses, [tap(Key::Backspace, 3), units("ışık 👍")].concat());
    }

    #[test]
    fn long_text_is_pasted() {
        let (most, over) = ("a".repeat(20), "a".repeat(21));
        assert_eq!(plan(&job(":a", &filled(&most, ""))).unwrap().paste, None);
        let p = plan(&job(":a", &filled(&over, ""))).unwrap();
        assert_eq!(p.paste, Some(over));
        assert_eq!(p.presses, [tap(Key::Backspace, 2), PASTE.to_vec()].concat());
        // Both sides of the caret count.
        assert!(plan(&job(":a", &filled(&most, "b"))).unwrap().paste.is_some());
    }

    #[test]
    fn several_lines_are_pasted_or_typed_with_enter() {
        let text = filled("a\nb", "");
        let p = plan(&job(":", &text)).unwrap();
        assert_eq!(p.paste.as_deref(), Some("a\r\nb"));
        let p = plan(&Job {
            may_paste: false,
            ..job(":", &text)
        })
        .unwrap();
        assert_eq!(p.paste, None);
        assert_eq!(
            p.presses,
            [tap(Key::Backspace, 1), units("a"), tap(Key::Enter, 1), units("b")].concat()
        );
    }

    #[test]
    fn the_caret_goes_back_over_what_follows_it() {
        let p = plan(&job(":", &filled("<b>", "👍🏽</b>"))).unwrap();
        assert_eq!(
            p.presses,
            [tap(Key::Backspace, 1), units("<b>👍🏽</b>"), tap(Key::Left, 5)].concat()
        );
        let p = plan(&job(":", &filled("Dear ", ",\nBye"))).unwrap();
        assert_eq!(p.paste.as_deref(), Some("Dear ,\r\nBye"));
        assert_eq!(p.presses[2..], [PASTE.to_vec(), tap(Key::Left, 5)].concat());
    }

    #[test]
    fn held_modifiers_are_let_go_first() {
        let text = filled("x", "");
        let p = plan(&Job {
            held: &[Key::LeftCtrl, Key::RightAlt, Key::LeftShift],
            ..job(":", &text)
        })
        .unwrap();
        assert_eq!(
            p.presses[..3],
            [
                Press::Up(Key::RightAlt),
                Press::Up(Key::LeftCtrl),
                Press::Up(Key::LeftShift)
            ]
        );
        assert_eq!(p.presses[3..], [tap(Key::Backspace, 1), units("x")].concat());
    }

    #[test]
    fn text_too_long_to_type_is_left_alone() {
        let text = filled(&"a".repeat(TYPED_MOST + 1), "");
        assert!(plan(&job(":", &text)).is_some());
        let typed = Job {
            may_paste: false,
            ..job(":", &text)
        };
        assert_eq!(plan(&typed), None);
    }
}
