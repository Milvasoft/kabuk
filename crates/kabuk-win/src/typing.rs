//! Keys to text and text to keys, for text expansion (D115): what a key pressed wrote in
//! the window in front, and typing for the user.
//!
//! A key is turned into text with the layout of the window in front and with the flag that
//! leaves Windows' keyboard state alone, so an accent waiting for its letter (a dead key)
//! still reaches the program. Windows then does not join the two for Kabuk, so [`Reader`]
//! does.

use kabuk_core::expansion::plan::{Key, Press};
use kabuk_core::expansion::typed::Typed;
use windows::Win32::Globalization::{NormalizationC, NormalizationD, NormalizeString, NORM_FORM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, ToUnicodeEx, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
    VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_MEDIA_PLAY_PAUSE, VK_MENU,
    VK_NUMLOCK, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_V, VK_VOLUME_MUTE,
};

use crate::keyhook::KeyPress;

/// `ToUnicodeEx`: leave the keyboard's state as it is.
const LEAVE_STATE: u32 = 0x4;
/// A key's bits in the state `ToUnicodeEx` reads: held down, and (a lock key's) on.
const HELD: u8 = 0x80;
const ON: u8 = 0x01;

/// What a key gives by its layout.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Glyph {
    None,
    /// An accent that waits for its letter.
    Dead(char),
    Text(String),
}

/// Turns the keys pressed into what they wrote, one after another.
#[derive(Debug, Default)]
pub struct Reader {
    dead: Option<char>,
}

impl Reader {
    /// What `key` did in the window in front; `None` when it did nothing to the text yet.
    pub fn read(&mut self, key: KeyPress) -> Option<Typed> {
        self.read_as(key, glyph)
    }

    /// The caret moved: an accent no longer waits.
    pub fn forget(&mut self) {
        self.dead = None;
    }

    fn read_as(&mut self, key: KeyPress, glyph: impl FnOnce(KeyPress) -> Glyph) -> Option<Typed> {
        if leaves_text_alone(key.vk) {
            return None;
        }
        let dead = self.dead.take();
        // Ctrl with Alt is AltGr, which writes on many layouts.
        if key.mods.win || key.mods.ctrl != key.mods.alt {
            return Some(Typed::Elsewhere);
        }
        if key.vk == VK_BACK.0 {
            // What it takes away with an accent waiting differs from program to program.
            let plain = dead.is_none() && !key.mods.ctrl;
            return Some(if plain { Typed::Backspace } else { Typed::Elsewhere });
        }
        match glyph(key) {
            Glyph::Text(t) if !t.chars().any(char::is_control) => Some(Typed::Text(match dead {
                Some(d) => joined(d, &t),
                None => t,
            })),
            Glyph::Dead(d) => match dead {
                // Two accents: both are written.
                Some(first) => Some(Typed::Text([first, d].iter().collect())),
                None => {
                    self.dead = Some(d);
                    None
                }
            },
            Glyph::Text(_) | Glyph::None => Some(Typed::Elsewhere),
        }
    }
}

/// Keys that neither write nor move the caret: the locks, Print Screen, volume and media.
fn leaves_text_alone(vk: u16) -> bool {
    [VK_CAPITAL.0, VK_NUMLOCK.0, VK_SCROLL.0, VK_SNAPSHOT.0].contains(&vk)
        || (VK_VOLUME_MUTE.0..=VK_MEDIA_PLAY_PAUSE.0).contains(&vk)
}

/// The mark Unicode joins to a letter for the accent a dead key shows.
fn mark_of(dead: char) -> Option<char> {
    Some(match dead {
        '`' => '\u{0300}',
        '´' | '\'' => '\u{0301}',
        '^' => '\u{0302}',
        '~' => '\u{0303}',
        '¯' => '\u{0304}',
        '˘' => '\u{0306}',
        '˙' => '\u{0307}',
        '¨' | '"' => '\u{0308}',
        '˚' | '°' => '\u{030A}',
        '˝' => '\u{030B}',
        'ˇ' => '\u{030C}',
        '¸' => '\u{0327}',
        '˛' => '\u{0328}',
        _ => return None,
    })
}

/// What an accent and the text typed after it give: one letter, or both when they do not
/// join. Windows may have joined them already, when the program was faster to read the
/// accent than Kabuk: then the text is whole as it is.
fn joined(dead: char, text: &str) -> String {
    let mut chars = text.chars();
    let (Some(letter), None) = (chars.next(), chars.next()) else {
        return if text.starts_with(dead) {
            text.to_string()
        } else {
            format!("{dead}{text}")
        };
    };
    if letter == ' ' {
        return dead.to_string();
    }
    // The US international keyboard's apostrophe makes these.
    match (dead, letter) {
        ('\'', 'c' | 'ç') => return "ç".into(),
        ('\'', 'C' | 'Ç') => return "Ç".into(),
        _ => {}
    }
    if let Some(mark) = mark_of(dead) {
        if normalized(NormalizationD, text).contains(mark) {
            return text.to_string();
        }
        let one = normalized(NormalizationC, &format!("{letter}{mark}"));
        if one.chars().count() == 1 {
            return one;
        }
    }
    format!("{dead}{letter}")
}

/// `text` in a form of Unicode's; as it is should Windows refuse.
fn normalized(form: NORM_FORM, text: &str) -> String {
    /// The most units one letter with its mark takes in any form.
    const ROOM: usize = 64;
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut out = [0u16; ROOM];
    // SAFETY: both slices carry their lengths.
    let n = unsafe { NormalizeString(form, &wide, Some(&mut out)) };
    match usize::try_from(n) {
        Ok(n) if n > 0 => String::from_utf16_lossy(&out[..n.min(ROOM)]),
        _ => text.to_string(),
    }
}

/// The state of the keys `ToUnicodeEx` needs for `key`.
fn state_of(key: KeyPress) -> [u8; 256] {
    let mut state = [0u8; 256];
    for (vk, held) in [
        (VK_SHIFT, key.mods.shift),
        (VK_CONTROL, key.mods.ctrl),
        (VK_MENU, key.mods.alt),
    ] {
        if held {
            state[usize::from(vk.0)] = HELD;
        }
    }
    if key.caps_lock {
        state[usize::from(VK_CAPITAL.0)] = ON;
    }
    state
}

fn glyph(key: KeyPress) -> Glyph {
    let layout = crate::input_lang::current().unwrap_or_default();
    let mut out = [0u16; 8];
    // SAFETY: a state of 256 keys and a buffer whose length is passed; the layout is one
    // Windows gave, or none.
    let n = unsafe {
        ToUnicodeEx(
            u32::from(key.vk),
            u32::from(key.scan),
            &state_of(key),
            &mut out,
            LEAVE_STATE,
            Some(HKL(layout as *mut _)),
        )
    };
    glyph_of(n, &out)
}

/// `ToUnicodeEx`'s answer: below 0 a dead key, whose accent is in the buffer.
fn glyph_of(n: i32, out: &[u16]) -> Glyph {
    let first = |units: &[u16]| char::decode_utf16(units.iter().copied()).next().and_then(Result::ok);
    match usize::try_from(n) {
        Err(_) => first(out).map_or(Glyph::None, Glyph::Dead),
        Ok(0) => Glyph::None,
        Ok(n) => Glyph::Text(String::from_utf16_lossy(&out[..n.min(out.len())])),
    }
}

/// The virtual key, and whether it is one of the keys Windows calls extended.
fn key_of(key: Key) -> (VIRTUAL_KEY, bool) {
    match key {
        Key::Backspace => (VK_BACK, false),
        Key::Enter => (VK_RETURN, false),
        Key::Left => (VK_LEFT, true),
        Key::V => (VK_V, false),
        Key::LeftAlt => (VK_LMENU, false),
        Key::RightAlt => (VK_RMENU, true),
        Key::LeftCtrl => (VK_LCONTROL, false),
        Key::RightCtrl => (VK_RCONTROL, true),
        Key::LeftShift => (VK_LSHIFT, false),
        Key::RightShift => (VK_RSHIFT, false),
    }
}

fn event_of(press: Press) -> KEYBDINPUT {
    let up = |yes: bool| {
        if yes {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS::default()
        }
    };
    let key = |key: Key, released: bool| {
        let (vk, extended) = key_of(key);
        let mut flags = up(released);
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        KEYBDINPUT {
            wVk: vk,
            // Remote desktops and terminals look at the key's place too.
            // SAFETY: plain query.
            wScan: unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) } as u16,
            dwFlags: flags,
            ..Default::default()
        }
    };
    let unit = |unit: u16, released: bool| KEYBDINPUT {
        wScan: unit,
        dwFlags: KEYEVENTF_UNICODE | up(released),
        ..Default::default()
    };
    match press {
        Press::Down(k) => key(k, false),
        Press::Up(k) => key(k, true),
        Press::UnitDown(u) => unit(u, false),
        Press::UnitUp(u) => unit(u, true),
    }
}

/// Presses the keys in one go, so nothing the user types comes in between. Windows marks
/// them as injected, which the keyboard hook passes over. False when Windows did not take
/// them all (a window with higher rights is in front).
pub fn send(presses: &[Press]) -> bool {
    let inputs: Vec<INPUT> = presses
        .iter()
        .map(|p| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: event_of(*p) },
        })
        .collect();
    // SAFETY: fully initialised keyboard inputs and their size.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// The modifiers held now.
pub fn held() -> Vec<Key> {
    let down = |k: &Key| {
        // SAFETY: plain query.
        (unsafe { GetAsyncKeyState(i32::from(key_of(*k).0 .0)) }) < 0
    };
    Key::MODIFIERS.into_iter().filter(down).collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases (no key is sent): layouts as plain data, not the ones installed; an
    //! accent before a letter it joins with, one it does not, a space, another accent and
    //! Backspace; the accent already joined by Windows; AltGr that writes and Ctrl+Alt
    //! that does not; shortcuts; keys that write control characters; lock and volume keys
    //! between two letters; each key's flags as Windows wants them.
    use super::*;
    use kabuk_core::config::shortcut::Mods;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F3, VK_HOME, VK_TAB, VK_VOLUME_UP};

    fn press(vk: u16) -> KeyPress {
        KeyPress {
            vk,
            ..KeyPress::default()
        }
    }

    fn with(ctrl: bool, alt: bool, win: bool) -> KeyPress {
        KeyPress {
            mods: Mods {
                ctrl,
                alt,
                win,
                shift: false,
            },
            ..press(0x51)
        }
    }

    fn text(s: &str) -> Option<Typed> {
        Some(Typed::Text(s.into()))
    }

    /// Types what a layout gives, one after another; what the last did.
    fn typed(glyphs: &[Glyph]) -> Option<Typed> {
        let mut r = Reader::default();
        let mut last = None;
        for g in glyphs {
            last = r.read_as(press(0x41), |_| g.clone());
        }
        last
    }

    fn glyph_text(s: &str) -> Glyph {
        Glyph::Text(s.into())
    }

    #[test]
    fn letters_are_what_the_layout_says() {
        for s in ["a", "ş", "İ", ":", "€", "א"] {
            assert_eq!(typed(&[glyph_text(s)]), text(s));
        }
    }

    #[test]
    fn an_accent_waits_for_its_letter() {
        assert_eq!(typed(&[Glyph::Dead('^')]), None);
        for (dead, letter, both) in [
            ('^', "a", "â"),
            ('´', "E", "É"),
            ('"', "u", "ü"),
            ('\'', "c", "ç"),
            ('^', " ", "^"),
            ('^', "x", "^x"),
            // Windows joined them first.
            ('^', "â", "â"),
            ('^', "^x", "^x"),
        ] {
            assert_eq!(
                typed(&[Glyph::Dead(dead), glyph_text(letter)]),
                text(both),
                "{dead}{letter}"
            );
        }
        assert_eq!(typed(&[Glyph::Dead('~'), Glyph::Dead('~')]), text("~~"));
        // It does not wait on after that.
        assert_eq!(typed(&[Glyph::Dead('^'), glyph_text("a"), glyph_text("a")]), text("a"));
    }

    #[test]
    fn an_accent_is_forgotten_with_the_caret() {
        let mut r = Reader::default();
        assert_eq!(r.read_as(press(1), |_| Glyph::Dead('^')), None);
        r.forget();
        assert_eq!(r.read_as(press(1), |_| glyph_text("a")), text("a"));
    }

    #[test]
    fn backspace_takes_one_away_unless_an_accent_waits() {
        let mut r = Reader::default();
        let back = |r: &mut Reader| r.read_as(press(VK_BACK.0), |_| Glyph::None);
        assert_eq!(back(&mut r), Some(Typed::Backspace));
        r.read_as(press(1), |_| Glyph::Dead('^'));
        assert_eq!(back(&mut r), Some(Typed::Elsewhere));
        assert_eq!(back(&mut r), Some(Typed::Backspace));
        let word = KeyPress {
            vk: VK_BACK.0,
            ..with(true, false, false)
        };
        assert_eq!(r.read_as(word, |_| Glyph::None), Some(Typed::Elsewhere), "a word");
    }

    #[test]
    fn shortcuts_lose_the_place_and_altgr_writes() {
        let read = |k: KeyPress, g: Glyph| Reader::default().read_as(k, |_| g);
        for k in [
            with(true, false, false),
            with(false, true, false),
            with(false, false, true),
            with(true, true, true),
        ] {
            assert_eq!(read(k, glyph_text("q")), Some(Typed::Elsewhere));
        }
        assert_eq!(read(with(true, true, false), glyph_text("@")), text("@"));
        assert_eq!(read(with(true, true, false), Glyph::None), Some(Typed::Elsewhere));
    }

    #[test]
    fn keys_that_write_nothing_lose_the_place() {
        for (vk, g) in [
            (VK_HOME, Glyph::None),
            (VK_F3, Glyph::None),
            (VK_TAB, glyph_text("\t")),
            (VK_RETURN, glyph_text("\r")),
        ] {
            let read = Reader::default().read_as(press(vk.0), |_| g);
            assert_eq!(read, Some(Typed::Elsewhere), "{vk:?}");
        }
    }

    #[test]
    fn locks_and_the_volume_change_nothing() {
        let mut r = Reader::default();
        r.read_as(press(1), |_| Glyph::Dead('^'));
        for vk in [VK_CAPITAL, VK_NUMLOCK, VK_VOLUME_UP, VK_SNAPSHOT] {
            assert_eq!(r.read_as(press(vk.0), |_| Glyph::None), None);
        }
        assert_eq!(r.read_as(press(1), |_| glyph_text("o")), text("ô"));
    }

    #[test]
    fn windows_answers_are_read() {
        assert_eq!(glyph_of(0, &[0; 8]), Glyph::None);
        assert_eq!(glyph_of(1, &[0x131, 7, 7]), glyph_text("ı"));
        assert_eq!(glyph_of(-1, &[0xB4, 0]), Glyph::Dead('´'));
        assert_eq!(glyph_of(2, &[0x5E, 0x78]), glyph_text("^x"));
    }

    #[test]
    fn the_state_holds_what_was_held() {
        let s = state_of(KeyPress {
            caps_lock: true,
            ..with(true, true, false)
        });
        let at = |vk: VIRTUAL_KEY| s[usize::from(vk.0)];
        assert_eq!(
            [at(VK_CONTROL), at(VK_MENU), at(VK_SHIFT), at(VK_CAPITAL)],
            [HELD, HELD, 0, ON]
        );
    }

    #[test]
    fn keys_become_windows_events() {
        let e = |p| {
            let k = event_of(p);
            (k.wVk, k.dwFlags)
        };
        assert_eq!(e(Press::Down(Key::Backspace)), (VK_BACK, KEYBD_EVENT_FLAGS(0)));
        assert_eq!(e(Press::Up(Key::V)), (VK_V, KEYEVENTF_KEYUP));
        assert_eq!(e(Press::Down(Key::Left)), (VK_LEFT, KEYEVENTF_EXTENDEDKEY));
        assert_eq!(
            e(Press::Up(Key::RightAlt)),
            (VK_RMENU, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)
        );
        let unit = event_of(Press::UnitUp(0x131));
        assert_eq!((unit.wVk, unit.wScan), (VIRTUAL_KEY(0), 0x131));
        assert_eq!(unit.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
    }
}
