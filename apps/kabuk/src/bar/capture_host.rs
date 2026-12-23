//! Screen capture on the bar thread (PLAN M24, DECISIONS D113): its shortcuts, Windows'
//! own among them while `capture.take_over` is on, and the start of `kabuk-capture.exe`,
//! a program of its own next to Kabuk that does the work.

use kabuk_core::config::shortcut::{own_captures, Chord};
use kabuk_core::ipc::CaptureWhat;
use kabuk_win::msgloop::msg;

use super::Shared;

/// The capture shortcuts' ids on the control window (the bar's keys start at 600, the
/// quick settings' follow them).
const HOTKEY_FIRST: i32 = 900;
/// `kabuk msg capture` and the others: `wparam` is what [`wparam`] makes of it.
pub const MSG_CAPTURE: u32 = msg::APP + 136;
const CAPTURE_EXE: &str = "kabuk-capture.exe";

#[derive(Default)]
pub(super) struct CaptureState {
    hotkeys: Vec<(kabuk_win::keyhook::Bound, CaptureWhat)>,
}

/// What is captured as one number for a message; a delay follows the kind.
pub fn wparam(what: CaptureWhat) -> usize {
    match what {
        CaptureWhat::Record => 1,
        CaptureWhat::Text => 2,
        CaptureWhat::Color => 3,
        CaptureWhat::Picture { delay } => (delay as usize) << 8,
    }
}

fn from_wparam(w: usize) -> CaptureWhat {
    match w {
        1 => CaptureWhat::Record,
        2 => CaptureWhat::Text,
        3 => CaptureWhat::Color,
        w => CaptureWhat::Picture { delay: (w >> 8) as u32 },
    }
}

/// The capture program's arguments for `what`.
fn arguments(what: CaptureWhat) -> Vec<String> {
    match what {
        CaptureWhat::Picture { delay: 0 } => vec!["picture".into()],
        CaptureWhat::Picture { delay } => vec!["picture".into(), "--delay".into(), delay.to_string()],
        CaptureWhat::Record => vec!["record".into()],
        CaptureWhat::Text => vec!["text".into()],
        CaptureWhat::Color => vec!["color".into()],
    }
}

impl Shared {
    /// Binds the capture shortcuts; without `take_over`, Windows' own are left to it.
    pub(super) fn bind_capture_keys(&mut self) {
        if !self.shortcuts {
            return;
        }
        let s = self.config().shortcuts.clone();
        let take_over = self.config().capture.take_over;
        let Some(control) = self.control.as_ref() else { return };
        self.capture.hotkeys.clear();
        for (list, what) in [
            (&s.capture, CaptureWhat::Picture { delay: 0 }),
            (&s.record, CaptureWhat::Record),
            (&s.extract_text, CaptureWhat::Text),
        ] {
            for chord in own_captures(list, take_over) {
                let id = HOTKEY_FIRST + self.capture.hotkeys.len() as i32;
                match kabuk_win::keyhook::bind_in_games(control, id, chord) {
                    Ok(h) => self.capture.hotkeys.push((h, what)),
                    Err(e) => tracing::warn!(chord = %chord, error = %e, "capture shortcut taken by another program"),
                }
            }
        }
    }

    /// `WM_HOTKEY` on the control window; true when it was a capture's.
    pub(super) fn capture_hotkey(&mut self, id: usize) -> bool {
        let at = id.checked_sub(HOTKEY_FIRST as usize);
        let what = at.and_then(|i| self.capture.hotkeys.get(i)).map(|h| h.1);
        if let Some(what) = what {
            self.capture_now(what);
        }
        what.is_some()
    }

    pub(super) fn capture_asked(&mut self, w: usize) {
        self.capture_now(from_wparam(w));
    }

    pub(super) fn capture_now(&mut self, what: CaptureWhat) {
        if let Err(e) = self.start_capture(what) {
            tracing::error!(error = %e, "screen capture not started");
        }
    }

    /// Starts the capture program on this instance's configuration and lets it come to
    /// the front.
    pub(super) fn start_capture(&self, what: CaptureWhat) -> std::io::Result<()> {
        let exe = std::env::current_exe()?.with_file_name(CAPTURE_EXE);
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(arguments(what)).arg("--config").arg(&self.config_file);
        if let Some(dir) = self.state.path().parent() {
            cmd.arg("--state-dir").arg(dir);
        }
        let child = cmd.spawn()?;
        kabuk_win::process::allow_foreground(child.id());
        tracing::info!(pid = child.id(), ?what, "screen capture started");
        Ok(())
    }
}

/// A capture shortcut as it is shown: none that is left to Windows.
pub fn shown(list: &[String], take_over: bool) -> String {
    let own: Vec<Chord> = own_captures(list, take_over).collect();
    own.first().map(Chord::to_string).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    //! Edge cases: every request survives its message, delays included; Windows' keys
    //! left alone when Kabuk does not take them.
    use super::*;

    #[test]
    fn a_request_survives_its_message() {
        for what in [
            CaptureWhat::Record,
            CaptureWhat::Text,
            CaptureWhat::Color,
            CaptureWhat::Picture { delay: 0 },
            CaptureWhat::Picture { delay: 10 },
        ] {
            assert_eq!(from_wparam(wparam(what)), what);
        }
        assert_eq!(
            arguments(CaptureWhat::Picture { delay: 3 }),
            ["picture", "--delay", "3"]
        );
        assert_eq!(arguments(CaptureWhat::Picture { delay: 0 }), ["picture"]);
    }

    #[test]
    fn keys_left_to_windows_are_not_shown() {
        let list = ["Win+Shift+S".to_string(), "Ctrl+Alt+S".to_string()];
        assert_eq!(shown(&list, true), "Win+Shift+S");
        assert_eq!(shown(&list, false), "Ctrl+Alt+S");
        assert_eq!(shown(&list[..1], false), "");
    }
}
