//! The text expansion thread (D115): takes the keys the keyboard hook tells of, finds the
//! triggers in them and puts the snippets' text in their place.
//!
//! It is a thread of its own because it waits: on the program in front, to learn whether a
//! password is typed there, and on the clipboard. It sleeps until a key is pressed; the
//! only timer is the one that gives the clipboard back once, after a paste. What was typed
//! is kept in memory only as far as the longest trigger, and never logged.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use kabuk_core::clock::WallTime;
use kabuk_core::config::{Expansion, Snippet};
use kabuk_core::expansion::espanso;
use kabuk_core::expansion::plan::{plan, Job, Key, Plan, Press};
use kabuk_core::expansion::text::{fill, wants_clipboard, Values};
use kabuk_core::expansion::typed::{Found, Typed, Watcher};
use kabuk_i18n::{I18n, Lang};
use kabuk_win::keyhook::{self, KeyPress, TypedKeys};
use kabuk_win::msgloop::{self, msg, Msg, Window};
use kabuk_win::shellitems::{known_folder, Folder};
use kabuk_win::window::Hwnd;
use kabuk_win::{clipboard, events, process, system, typing, uia};

const CLASS: &str = "Kabuk.Expansion";
/// A key pressed, or the caret moved ([`TypedKeys`]).
const MSG_KEY: u32 = msg::APP + 1;
/// Ends the thread.
const MSG_STOP: u32 = msg::APP + 2;
const TIMER_GIVE_BACK: usize = 1;
/// How long after a paste the clipboard is given back: programs read it when they get to
/// the keys, some a while later.
const GIVE_BACK_AFTER: Duration = Duration::from_millis(500);
/// The program the snippets are written in: a trigger typed there is meant as it is.
const SETTINGS_EXE: &str = "kabuk-settings.exe";

/// The desktop as an expansion needs it: the real one, or a test's.
trait Desk {
    fn front(&self) -> Option<Hwnd>;
    /// Whether Kabuk may type into `window`: it has no higher rights and is not Kabuk's.
    fn takes_text(&self, window: Hwnd) -> bool;
    /// Whether what has the keyboard is known to be no password field. May take a while.
    fn is_open(&mut self) -> bool;
    /// Whether anything was typed or clicked after the key with this number.
    fn typed_since(&self, count: isize) -> bool;
    fn held(&self) -> Vec<Key>;
    fn send(&mut self, presses: &[Press]) -> bool;
    fn now(&self) -> WallTime;
    /// The clipboard's text, `None` when it is empty; an error when it could not be put
    /// back.
    fn clipboard_text(&self) -> std::io::Result<Option<String>>;
    fn clipboard_holds_more_than_text(&self) -> bool;
    /// Changes with everything put on the clipboard.
    fn clipboard_sequence(&self) -> u32;
    /// Puts text on the clipboard for a moment, out of its history.
    fn lend(&mut self, text: &str) -> std::io::Result<()>;
    /// Puts back what the clipboard held.
    fn give_back(&mut self, text: Option<&str>) -> std::io::Result<()>;
}

/// What the clipboard held before a paste, and its number once Kabuk's text was on it.
struct Lent {
    before: Option<String>,
    sequence: u32,
}

/// The snippets, what was typed, and the clipboard while it is lent.
struct Expander<D> {
    desk: D,
    watcher: Watcher,
    paste_over: u32,
    i18n: I18n,
    front: Option<Hwnd>,
    lent: Option<Lent>,
}

impl<D: Desk> Expander<D> {
    fn new(desk: D, snippets: Vec<Snippet>, paste_over: u32, i18n: I18n) -> Expander<D> {
        Expander {
            desk,
            watcher: Watcher::new(snippets),
            paste_over,
            i18n,
            front: None,
            lent: None,
        }
    }

    /// What a key did, `count` being its message's number. True when it had something
    /// pasted: the clipboard is to be given back in a while ([`Expander::give_back`]).
    fn typed(&mut self, what: &Typed, count: isize) -> bool {
        let front = self.desk.front();
        if front != self.front {
            self.front = front;
            self.watcher.typed(&Typed::Elsewhere);
        }
        let Some(found) = self.watcher.typed(what) else {
            return false;
        };
        self.expand(&found, count).unwrap_or_else(|why| {
            tracing::debug!(why, "text not expanded");
            false
        })
    }

    /// Puts a snippet in place of its trigger; true when it was pasted. The error is what
    /// kept it from that, with nothing of what was typed: the program is left alone then.
    fn expand(&mut self, found: &Found, count: isize) -> Result<bool, &'static str> {
        let window = self.front.ok_or("no window in front")?;
        if !self.desk.takes_text(window) {
            return Err("the window in front takes no text from Kabuk");
        }
        if !self.desk.is_open() {
            return Err("a password field, or not known to be none");
        }
        // The last paste is long read: a whole trigger was typed since.
        self.give_back();
        let text = &found.snippet.text;
        let clipboard = if wants_clipboard(text) {
            self.desk.clipboard_text().ok().flatten().unwrap_or_default()
        } else {
            String::new()
        };
        let values = Values {
            now: self.desk.now(),
            clipboard: &clipboard,
            i18n: &self.i18n,
        };
        let filled = fill(text, found.case, &values);
        let held = self.desk.held();
        let job = Job {
            erase: &found.typed,
            text: &filled,
            paste_over: self.paste_over,
            may_paste: !self.desk.clipboard_holds_more_than_text(),
            held: &held,
        };
        let mut plan = plan_or_why(&job)?;
        self.still_there(window, count)?;
        if plan.paste.as_deref().is_some_and(|text| !self.lend(text)) {
            plan = plan_or_why(&Job {
                may_paste: false,
                ..job
            })?;
        }
        // The clipboard may have been waited for.
        let sent = self.still_there(window, count).and_then(|()| {
            let all = self.desk.send(&plan.presses);
            all.then_some(()).ok_or("Windows did not take the keys")
        });
        if sent.is_err() {
            self.give_back();
        }
        sent.map(|()| self.lent.is_some())
    }

    /// Whether the trigger is still the last thing typed, in the window in front.
    fn still_there(&self, window: Hwnd, count: isize) -> Result<(), &'static str> {
        let moved_on = self.desk.typed_since(count) || self.desk.front() != Some(window);
        (!moved_on).then_some(()).ok_or("more was typed meanwhile")
    }

    /// Puts `text` on the clipboard to be pasted; false when that cannot be, or what it
    /// holds could not be put back.
    fn lend(&mut self, text: &str) -> bool {
        let Ok(before) = self.desk.clipboard_text() else {
            return false;
        };
        let lent = self.desk.lend(text);
        self.lent = Some(Lent {
            before,
            sequence: self.desk.clipboard_sequence(),
        });
        if let Err(e) = &lent {
            tracing::debug!(error = %e, "clipboard not lent");
            // It may have failed half way, with the user's text gone already.
            self.give_back();
        }
        lent.is_ok()
    }

    /// Gives the clipboard back if it is lent, unless something was copied meanwhile.
    fn give_back(&mut self) {
        let Some(lent) = self.lent.take() else {
            return;
        };
        if self.desk.clipboard_sequence() != lent.sequence {
            return;
        }
        if let Err(e) = self.desk.give_back(lent.before.as_deref()) {
            tracing::warn!(error = %e, "clipboard not given back");
        }
    }
}

fn plan_or_why(job: &Job) -> Result<Plan, &'static str> {
    plan(job).ok_or("too long to type, and not to be pasted")
}

/// The real desktop.
#[derive(Default)]
struct RealDesk {
    focus: uia::Focus,
}

impl Desk for RealDesk {
    fn front(&self) -> Option<Hwnd> {
        events::foreground()
    }

    fn takes_text(&self, window: Hwnd) -> bool {
        let Some(pid) = window.pid() else {
            return false;
        };
        let program = || process::Process::query(pid).ok()?.image_name();
        pid != std::process::id()
            && !process::runs_elevated(pid)
            && !program().is_some_and(|n| n.eq_ignore_ascii_case(SETTINGS_EXE))
    }

    fn is_open(&mut self) -> bool {
        self.focus.is_open()
    }

    fn typed_since(&self, count: isize) -> bool {
        keyhook::typed_since(count)
    }

    fn held(&self) -> Vec<Key> {
        typing::held()
    }

    fn send(&mut self, presses: &[Press]) -> bool {
        typing::send(presses)
    }

    fn now(&self) -> WallTime {
        system::local_time()
    }

    fn clipboard_text(&self) -> std::io::Result<Option<String>> {
        clipboard::text_to_keep()
    }

    fn clipboard_holds_more_than_text(&self) -> bool {
        clipboard::holds_more_than_text()
    }

    fn clipboard_sequence(&self) -> u32 {
        clipboard::sequence()
    }

    fn lend(&mut self, text: &str) -> std::io::Result<()> {
        clipboard::lend_text(text)
    }

    fn give_back(&mut self, text: Option<&str>) -> std::io::Result<()> {
        match text {
            Some(t) => clipboard::set_text(t),
            None => clipboard::clear(),
        }
    }
}

/// The snippets to watch for: the user's own, and espanso's when they are asked for.
fn snippets_of(settings: &Expansion, i18n: &I18n) -> Vec<Snippet> {
    let app_data = settings
        .import_espanso
        .then(|| known_folder(Folder::RoamingAppData))
        .flatten();
    match app_data {
        Some(a) => espanso::merged(&settings.snippets, espanso::load(&espanso::folder(&a), i18n)),
        None => settings.snippets.clone(),
    }
}

/// The running thread; dropping it stops the watching, and gives the clipboard back if it
/// is still lent.
pub struct ExpansionThread {
    thread: Option<std::thread::JoinHandle<()>>,
    window: Hwnd,
    keys: Option<TypedKeys>,
}

impl ExpansionThread {
    /// Starts watching what is typed. espanso's files are read on the new thread, before
    /// the first key. `lang` is the language dates are written in.
    pub fn start(settings: Expansion, lang: Lang) -> std::io::Result<ExpansionThread> {
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("text-expansion".into())
            .spawn(move || {
                system::com_init_mta();
                let me: Rc<Cell<Option<Hwnd>>> = Rc::default();
                // Made first and filled once the starter goes on: files take a while.
                let expander = Rc::new(RefCell::new(None));
                let window = match Window::new(CLASS, "text expansion", handler(expander.clone(), me.clone())) {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                me.set(Some(window.hwnd()));
                let _ = ready_tx.send(Ok(window.hwnd()));
                let i18n = I18n::new(lang);
                let snippets = snippets_of(&settings, &i18n);
                tracing::info!(snippets = snippets.len(), "text expansion on");
                *expander.borrow_mut() = Some(Expander::new(RealDesk::default(), snippets, settings.paste_over, i18n));
                let _ = msgloop::run_until(&[], None);
                drop(window);
                tracing::info!("text expansion off");
            })?;
        let window = match ready_rx.recv() {
            Ok(Ok(window)) => window,
            other => {
                let _ = thread.join();
                return Err(match other {
                    Ok(Err(e)) => e,
                    _ => std::io::Error::other("text expansion thread ended during start"),
                });
            }
        };
        let mut started = ExpansionThread {
            thread: Some(thread),
            window,
            keys: None,
        };
        started.keys = Some(TypedKeys::watch(window, MSG_KEY)?);
        Ok(started)
    }
}

/// Handles the messages of the thread's window, `me`.
fn handler(
    expander: Rc<RefCell<Option<Expander<RealDesk>>>>,
    me: Rc<Cell<Option<Hwnd>>>,
) -> impl FnMut(Msg) -> Option<isize> {
    let mut reader = typing::Reader::default();
    move |m: Msg| {
        let mut expander = expander.borrow_mut();
        let expander = expander.as_mut()?;
        match m.id {
            MSG_KEY => {
                let what = match KeyPress::from_wparam(m.wparam) {
                    Some(key) => reader.read(key),
                    None => {
                        reader.forget();
                        Some(Typed::Elsewhere)
                    }
                };
                let pasted = what.is_some_and(|w| expander.typed(&w, m.lparam));
                if let (true, Some(window)) = (pasted, me.get()) {
                    msgloop::set_timer(window, TIMER_GIVE_BACK, GIVE_BACK_AFTER);
                }
                Some(0)
            }
            msg::TIMER if m.wparam == TIMER_GIVE_BACK => {
                if let Some(window) = me.get() {
                    msgloop::kill_timer(window, TIMER_GIVE_BACK);
                }
                expander.give_back();
                Some(0)
            }
            MSG_STOP => {
                expander.give_back();
                msgloop::post_quit(0);
                Some(0)
            }
            _ => None,
        }
    }
}

impl Drop for ExpansionThread {
    fn drop(&mut self) {
        // No key is told from here on; those told before come first.
        self.keys = None;
        let stop = Msg {
            id: MSG_STOP,
            wparam: 0,
            lparam: 0,
        };
        let _ = msgloop::post_message(self.window, stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases, on a desktop that is only a record of what was asked of it (no key is
    //! sent, no clipboard touched): a password field and a window with higher rights; more
    //! typed while the program was asked, and while the clipboard was; another window half
    //! way through a trigger; the clipboard empty, holding a picture, busy, failing half
    //! way, copied to after the paste; a second paste before the first was given back;
    //! keys Windows did not take.
    use super::*;

    const NOTES: Hwnd = Hwnd(1);
    const OTHER: Hwnd = Hwnd(2);

    struct FakeDesk {
        front: Hwnd,
        takes_text: bool,
        open: bool,
        /// More was typed after the trigger: before it is looked at, or as the clipboard is
        /// lent.
        newer: bool,
        newer_once_lent: bool,
        takes_keys: bool,
        clipboard: Option<String>,
        picture: bool,
        busy: bool,
        lending_fails: bool,
        sequence: u32,
        sent: Vec<Vec<Press>>,
        /// Everything put on the clipboard.
        put: Vec<Option<String>>,
        asked: u32,
    }

    impl Default for FakeDesk {
        fn default() -> FakeDesk {
            FakeDesk {
                front: NOTES,
                takes_text: true,
                open: true,
                newer: false,
                newer_once_lent: false,
                takes_keys: true,
                clipboard: Some("mine".into()),
                picture: false,
                busy: false,
                lending_fails: false,
                sequence: 1,
                sent: Vec::new(),
                put: Vec::new(),
                asked: 0,
            }
        }
    }

    impl FakeDesk {
        fn put(&mut self, text: Option<String>) {
            self.sequence += 1;
            self.clipboard = text.clone();
            self.put.push(text);
        }
    }

    impl Desk for FakeDesk {
        fn front(&self) -> Option<Hwnd> {
            Some(self.front)
        }
        fn takes_text(&self, _: Hwnd) -> bool {
            self.takes_text
        }
        fn is_open(&mut self) -> bool {
            self.asked += 1;
            self.open
        }
        fn typed_since(&self, _: isize) -> bool {
            self.newer
        }
        fn held(&self) -> Vec<Key> {
            Vec::new()
        }
        fn send(&mut self, presses: &[Press]) -> bool {
            self.sent.push(presses.to_vec());
            self.takes_keys
        }
        fn now(&self) -> WallTime {
            WallTime {
                hour: 9,
                minute: 5,
                ..WallTime::MIN
            }
        }
        fn clipboard_text(&self) -> std::io::Result<Option<String>> {
            if self.busy {
                return Err(std::io::Error::other("busy"));
            }
            Ok(self.clipboard.clone())
        }
        fn clipboard_holds_more_than_text(&self) -> bool {
            self.picture
        }
        fn clipboard_sequence(&self) -> u32 {
            self.sequence
        }
        fn lend(&mut self, text: &str) -> std::io::Result<()> {
            self.newer |= self.newer_once_lent;
            if self.lending_fails {
                self.put(None);
                return Err(std::io::Error::other("half way"));
            }
            self.put(Some(text.into()));
            Ok(())
        }
        fn give_back(&mut self, text: Option<&str>) -> std::io::Result<()> {
            self.put(text.map(String::from));
            Ok(())
        }
    }

    const LONG: &str = "a longer text than is typed";

    fn expander(desk: FakeDesk) -> Expander<FakeDesk> {
        let snippet = |trigger: &str, text: &str| Snippet {
            trigger: trigger.into(),
            text: text.into(),
            ..Snippet::default()
        };
        let snippets = vec![
            snippet(":a", "xy"),
            snippet(":long", LONG),
            snippet(":now", "{{time:%H.%M}}"),
            snippet(":clip", "<{{clipboard}}>"),
        ];
        Expander::new(desk, snippets, 20, I18n::new(Lang::En))
    }

    /// Types `text`, a key each; whether the last one had something pasted.
    fn type_in(e: &mut Expander<FakeDesk>, text: &str) -> bool {
        let mut pasted = false;
        for c in text.chars() {
            pasted = e.typed(&Typed::Text(c.into()), 0);
        }
        pasted
    }

    fn units(presses: &[Press]) -> String {
        let units: Vec<u16> = presses
            .iter()
            .filter_map(|p| match p {
                Press::UnitDown(u) => Some(*u),
                _ => None,
            })
            .collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn a_trigger_is_replaced_and_the_clipboard_left_alone() {
        let mut e = expander(FakeDesk::default());
        assert!(!type_in(&mut e, "so :a"));
        assert_eq!(e.desk.sent.len(), 1);
        assert_eq!(units(&e.desk.sent[0]), "xy");
        let erased = e.desk.sent[0].iter().filter(|p| **p == Press::Down(Key::Backspace));
        assert_eq!(erased.count(), 2);
        assert!(e.desk.put.is_empty());
    }

    #[test]
    fn the_time_and_the_clipboard_are_filled_in() {
        let mut e = expander(FakeDesk::default());
        type_in(&mut e, ":now:clip");
        let typed: Vec<String> = e.desk.sent.iter().map(|p| units(p)).collect();
        assert_eq!(typed, ["09.05", "<mine>"]);
    }

    /// The program is asked only once a trigger was typed.
    #[test]
    fn nothing_is_done_where_text_must_not_go() {
        for desk in [
            FakeDesk {
                open: false,
                ..FakeDesk::default()
            },
            FakeDesk {
                takes_text: false,
                ..FakeDesk::default()
            },
            FakeDesk {
                newer: true,
                ..FakeDesk::default()
            },
        ] {
            let mut e = expander(desk);
            assert!(!type_in(&mut e, ":lon"));
            assert_eq!(e.desk.asked, 0);
            assert!(!type_in(&mut e, "g"));
            assert!(e.desk.sent.is_empty() && e.desk.put.is_empty());
        }
    }

    #[test]
    fn another_window_starts_afresh() {
        let mut e = expander(FakeDesk::default());
        type_in(&mut e, ":");
        e.desk.front = OTHER;
        type_in(&mut e, "a");
        assert!(e.desk.sent.is_empty());
        type_in(&mut e, ":a");
        assert_eq!(e.desk.sent.len(), 1);
    }

    #[test]
    fn a_paste_borrows_the_clipboard_and_gives_it_back() {
        for before in [Some("mine".to_string()), None] {
            let mut e = expander(FakeDesk {
                clipboard: before.clone(),
                ..FakeDesk::default()
            });
            assert!(type_in(&mut e, ":long"));
            assert_eq!(e.desk.clipboard.as_deref(), Some(LONG));
            assert_eq!(units(&e.desk.sent[0]), "");
            e.give_back();
            assert_eq!(e.desk.clipboard, before);
            // Once.
            e.give_back();
            assert_eq!(e.desk.put.len(), 2);
        }
    }

    #[test]
    fn what_was_copied_after_a_paste_stays() {
        let mut e = expander(FakeDesk::default());
        type_in(&mut e, ":long");
        e.desk.put(Some("newer".into()));
        e.give_back();
        assert_eq!(e.desk.clipboard.as_deref(), Some("newer"));
    }

    #[test]
    fn a_second_paste_still_gives_back_the_users_own() {
        let mut e = expander(FakeDesk::default());
        type_in(&mut e, ":long:long");
        assert_eq!(e.desk.sent.len(), 2);
        e.give_back();
        assert_eq!(e.desk.clipboard.as_deref(), Some("mine"));
    }

    #[test]
    fn a_clipboard_that_could_not_be_put_back_is_not_used() {
        for desk in [
            FakeDesk {
                picture: true,
                ..FakeDesk::default()
            },
            FakeDesk {
                busy: true,
                ..FakeDesk::default()
            },
        ] {
            let mut e = expander(desk);
            assert!(!type_in(&mut e, ":long"));
            assert_eq!(units(&e.desk.sent[0]), LONG);
            assert!(e.desk.put.is_empty());
        }
    }

    #[test]
    fn a_clipboard_that_fails_half_way_is_mended_and_the_text_typed() {
        let mut e = expander(FakeDesk {
            lending_fails: true,
            ..FakeDesk::default()
        });
        assert!(!type_in(&mut e, ":long"));
        assert_eq!(e.desk.clipboard.as_deref(), Some("mine"));
        assert_eq!(units(&e.desk.sent[0]), LONG);
    }

    #[test]
    fn the_clipboard_comes_back_at_once_when_nothing_is_pasted() {
        for desk in [
            FakeDesk {
                newer_once_lent: true,
                ..FakeDesk::default()
            },
            FakeDesk {
                takes_keys: false,
                ..FakeDesk::default()
            },
        ] {
            let keys = usize::from(!desk.takes_keys);
            let mut e = expander(desk);
            assert!(!type_in(&mut e, ":long"));
            assert_eq!(e.desk.sent.len(), keys);
            assert_eq!(e.desk.clipboard.as_deref(), Some("mine"));
        }
    }
}
