//! Kabuk looks for a newer version of itself once a day and asks about it (DECISIONS
//! D118; when is [`kabuk_core::update::Memory`], the card [`crate::bar::update_card`]).
//! One timer and, for the request, a thread that ends with it. The Microsoft Store's
//! Kabuk never looks: the Store updates it (D84). The answer "get it" opens the release's
//! page (D39); only with `updates.install` on does Kabuk fetch the setup and run it, while
//! nobody uses the computer (D120). What cannot be installed is asked about.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kabuk_core::update::{Found, Installed, Memory, Setup};
use kabuk_ui::geom::{Point, Scale};
use kabuk_ui::motion;
use kabuk_ui::node::Layout;
use kabuk_win::msgloop::{self, msg, Msg, Window};

use super::motion_host::Shown;
use super::{timer, Shared};
use crate::bar::update_card::{self, Answer};
use crate::notify::{style::NotifyStyle, Failure, Notice};

const CARD_CLASS: &str = "Kabuk.UpdateCard";
/// A thread's answer (about the latest release, its setup) is there, posted from the thread that asked.
pub(super) const MSG_RELEASE: u32 = msg::APP + 138;
/// How long a question held back by game mode or do not disturb waits before it is tried
/// again.
const HELD: Duration = Duration::from_secs(10 * 60);
/// How long nobody has used the computer before Kabuk stops to install.
const AWAY: Duration = Duration::from_secs(5 * 60);
/// The shortest wait until that is looked at again.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
/// A setup that has not stopped this Kabuk by now did not work.
const SETUP_TIME: Duration = Duration::from_secs(5 * 60);
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// A newer version and its release's page.
#[derive(Clone, Debug)]
struct Newer {
    version: String,
    page: String,
    setup: Option<Setup>,
}

/// What a thread did.
enum News {
    Release(Result<Found, String>),
    /// The setup is there, or could not be had or started.
    Fetched(Newer, Result<PathBuf, String>),
    NotStarted(Newer, String),
}

#[derive(Default)]
pub(super) struct UpdateState {
    /// From the threads to the bar thread.
    news: Arc<Mutex<Vec<News>>>,
    /// Found, not asked about yet.
    waiting: Option<Newer>,
    /// Fetched, installed once the computer is not used.
    ready: Option<(Newer, PathBuf)>,
    /// Its setup runs and is about to stop this Kabuk.
    installing: Option<Newer>,
    card: Option<UpdateCard>,
}

struct UpdateCard {
    shown: Shown,
    layout: Layout,
    scale: Scale,
    /// The room above the card for its entrance, in DIPs.
    above: f32,
    newer: Newer,
    hovered: Option<Answer>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Shared {
    /// Whether this Kabuk looks for updates: not one from the Store, nor a test's (it has
    /// no shortcuts), nor when the user turned it off.
    fn looks_for_updates(&self) -> bool {
        self.shortcuts && self.config().updates.check && !crate::store::store_version()
    }

    fn update_memory(&self) -> Memory {
        self.state.path().parent().map(Memory::read).unwrap_or_default()
    }

    fn remember_update(&self, change: impl FnOnce(&mut Memory)) {
        let Some(dir) = self.state.path().parent() else { return };
        let mut memory = Memory::read(dir);
        change(&mut memory);
        if let Err(e) = memory.write(dir) {
            tracing::warn!(error = %e, "update check not recorded");
        }
    }

    fn update_timer(&self, after: Duration) {
        if let Some(c) = &self.control {
            c.set_timer(timer::UPDATE, after);
        }
    }

    /// Runs `work` on a thread of its own and hands what it says to the bar thread.
    fn update_thread(&mut self, work: impl FnOnce() -> Option<News> + Send + 'static) {
        let Some(control) = self.control.as_ref().map(Window::hwnd) else {
            return;
        };
        let news = self.updates.news.clone();
        let spawned = std::thread::Builder::new().name("update".into()).spawn(move || {
            let Some(said) = work() else { return };
            news.lock().unwrap_or_else(PoisonError::into_inner).push(said);
            let _ = msgloop::post_message(
                control,
                Msg {
                    id: MSG_RELEASE,
                    wparam: 0,
                    lparam: 0,
                },
            );
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "update thread not started");
            self.update_timer(kabuk_core::update::RETRY);
        }
    }

    /// At the start: says that Kabuk installed this version, or remembers that it could not.
    pub(super) fn update_arrived(&mut self) {
        if !self.shortcuts {
            return;
        }
        let mut arrived = None;
        let begun = self.update_memory();
        if !begun.installing.is_empty() {
            self.remember_update(|m| arrived = m.arrived(CURRENT));
        }
        match arrived {
            Some(Installed::Done) => {
                tracing::info!(version = CURRENT, "Kabuk updated itself");
                if let Some(dir) = self.state.path().parent() {
                    kabuk_win::update::clear(dir);
                }
                self.notify(Notice::Updated);
            }
            Some(Installed::Failed(version)) => tracing::warn!(%version, "update not installed"),
            None => {}
        }
        self.schedule_update_check();
    }

    /// When the settings are read again, `installs` being whether Kabuk installed by itself
    /// before: the next look is planned, at once when it may install now, or everything of
    /// it goes when it is turned off.
    pub(super) fn updates_set(&mut self, installs: bool) {
        if self.config().updates.install && !installs {
            self.remember_update(|m| m.checked = 0);
        }
        self.schedule_update_check();
    }

    fn schedule_update_check(&mut self) {
        self.kill(timer::UPDATE);
        if !self.looks_for_updates() {
            self.updates.waiting = None;
            self.updates.ready = None;
            self.close_update_card();
            return;
        }
        self.update_timer(self.update_memory().next(now()));
    }

    /// The timer: asks the question that waits, or GitHub when a day has passed.
    pub(super) fn update_due(&mut self) {
        self.kill(timer::UPDATE);
        if !self.looks_for_updates() {
            return;
        }
        if let Some(newer) = self.updates.installing.take() {
            return self.update_failed(newer, "the setup ended without installing");
        }
        if self.updates.ready.is_some() {
            return self.install_when_away();
        }
        if self.updates.waiting.is_some() {
            return self.ask_about_update();
        }
        let memory = self.update_memory();
        if !memory.due(now()) {
            return self.update_timer(memory.next(now()));
        }
        self.update_thread(|| Some(News::Release(kabuk_win::update::latest(CURRENT))));
    }

    /// The threads' news.
    pub(super) fn update_news(&mut self) {
        let news = std::mem::take(&mut *self.updates.news.lock().unwrap_or_else(PoisonError::into_inner));
        for n in news {
            match n {
                News::Release(answer) => self.release_known(answer),
                News::Fetched(newer, Ok(file)) => {
                    tracing::info!(version = %newer.version, "newer Kabuk fetched");
                    // Looked for again after a restart before it is installed.
                    self.remember_update(|m| m.checked = 0);
                    self.updates.ready = Some((newer, file));
                    self.install_when_away();
                }
                News::Fetched(newer, Err(e)) => {
                    tracing::warn!(error = %e, "newer Kabuk not fetched");
                    self.ask_unless_told(newer);
                }
                News::NotStarted(newer, e) => {
                    self.updates.installing = None;
                    self.update_failed(newer, &e);
                }
            }
        }
    }

    /// GitHub answered, or could not be reached (no network at the start: tried again
    /// later, without a word).
    fn release_known(&mut self, answer: Result<Found, String>) {
        let found = match answer {
            Ok(f) => f,
            Err(e) => {
                tracing::info!(error = %e, "update check failed");
                return self.update_timer(kabuk_core::update::RETRY);
            }
        };
        self.remember_update(|m| m.checked = now());
        self.update_timer(self.update_memory().next(now()));
        match found {
            Found::Newer { version, page, setup } if self.looks_for_updates() => {
                tracing::info!(%version, "a newer Kabuk is out");
                let newer = Newer { version, page, setup };
                match self.setup_to_install(&newer) {
                    Some(setup) => self.fetch_update(newer, setup),
                    None => self.ask_unless_told(newer),
                }
            }
            _ => tracing::info!("no newer Kabuk to ask about"),
        }
    }

    /// The setup Kabuk may run by itself: the user turned that on, this Kabuk is the one a
    /// setup installed, and the version is neither skipped nor failed before.
    fn setup_to_install(&self, newer: &Newer) -> Option<Setup> {
        let may = self.config().updates.install
            && self.update_memory().installs(&newer.version)
            && kabuk_win::install::runs_installed();
        newer.setup.clone().filter(|_| may)
    }

    fn fetch_update(&mut self, newer: Newer, setup: Setup) {
        let Some(dir) = self.state.path().parent().map(std::path::Path::to_path_buf) else {
            return;
        };
        self.close_update_card();
        self.update_thread(move || {
            let file = kabuk_win::update::fetch(&dir, &setup);
            Some(News::Fetched(newer, file))
        });
    }

    /// Installs what was fetched once nobody has used the computer for [`AWAY`]: no input,
    /// nothing playing or shown full screen, no game.
    fn install_when_away(&mut self) {
        let Some((newer, file)) = self.updates.ready.take() else {
            return;
        };
        // Turned off meanwhile: asked about.
        let Some(setup) = self.setup_to_install(&newer) else {
            return self.ask_unless_told(newer);
        };
        let idle = kabuk_win::idle::idle_time();
        let busy = self.notices.holding() || self.screen_in_use();
        if busy || idle < AWAY {
            self.updates.ready = Some((newer, file));
            return self.update_timer(if busy { AWAY } else { (AWAY - idle).max(LOOK_AGAIN) });
        }
        tracing::info!(version = %newer.version, "installing a newer Kabuk");
        // Written before the setup stops this Kabuk; the next one reads how it went.
        self.remember_update(|m| m.installing.clone_from(&newer.version));
        self.updates.installing = Some(newer.clone());
        self.update_timer(SETUP_TIME);
        self.update_thread(move || {
            kabuk_win::update::start(&file, &setup)
                .err()
                .map(|e| News::NotStarted(newer, e))
        });
    }

    /// This Kabuk still runs: the version is not tried again but asked about.
    fn update_failed(&mut self, newer: Newer, why: &str) {
        tracing::warn!(version = %newer.version, error = why, "update not installed");
        self.remember_update(|m| {
            m.installing.clear();
            m.failed.clone_from(&newer.version);
        });
        self.ask_unless_told(newer);
    }

    /// Asks about `newer`, unless the user skipped it or put it off.
    fn ask_unless_told(&mut self, newer: Newer) {
        self.update_timer(self.update_memory().next(now()));
        if self.update_memory().asks(&newer.version, now()) {
            self.updates.waiting = Some(newer);
            self.ask_about_update();
        }
    }

    /// Shows the question, unless notices are held back now: then a little later.
    fn ask_about_update(&mut self) {
        if self.notices.holding() {
            return self.update_timer(HELD);
        }
        let Some(newer) = self.updates.waiting.take() else {
            return;
        };
        self.close_update_card();
        self.update_timer(self.update_memory().next(now()));
        let words = update_card::words(&newer.version, &self.i18n);
        let layout = self.update_card_layout(&newer, None);
        let Some((bar, monitor, space)) = self.notice_monitor() else {
            return;
        };
        let style = NotifyStyle::of(self.look.style.look);
        let pad = self.look.tokens.px("pad").unwrap_or(style.toast_margin);
        let at = crate::notify::place::toast(&style, monitor, space, pad, layout.size);
        let weak = self.me.clone();
        let shown = self.popup(CARD_CLASS, &layout, motion::NOTICE, (bar, at), move |m| {
            // Answered by the mouse, without taking the keyboard from what is in front.
            if m.id == msg::MOUSEACTIVATE {
                return Some(msg::MA_NOACTIVATE);
            }
            let rc = weak.upgrade()?;
            let mut s = rc.try_borrow_mut().ok()?;
            s.on_update_card(m)
        });
        let Some(shown) = shown else { return };
        tracing::info!(version = %newer.version, "asked about a newer Kabuk");
        shown.window().announce(&format!("{}. {}", words.0, words.1));
        self.updates.card = Some(UpdateCard {
            shown,
            layout,
            scale: self.bars[bar].scale,
            above: motion::NOTICE.room().0,
            newer,
            hovered: None,
        });
        self.tell_update_card();
    }

    /// Tells screen readers its answers (D97).
    fn tell_update_card(&self) {
        let Some(c) = &self.updates.card else { return };
        let (title, _) = update_card::words(&c.newer.version, &self.i18n);
        super::access_host::tell_panel(
            &c.shown,
            &title,
            (&c.layout, c.scale),
            update_card::HIT,
            None,
            |v, _| Answer::from_value(v).map(|a| self.i18n.tr(a.key())),
        );
    }

    fn update_card_layout(&self, newer: &Newer, hovered: Option<Answer>) -> Layout {
        let words = update_card::words(&newer.version, &self.i18n);
        let style = NotifyStyle::of(self.look.style.look);
        let node = update_card::view(&words, hovered, &style, self.look.style.text_scale, &self.i18n);
        kabuk_ui::node::layout(&node, Point::default(), &self.gpu.text)
    }

    fn close_update_card(&mut self) {
        let card = self.updates.card.take().map(|c| c.shown);
        self.retire(card);
    }

    fn update_card_hover(&mut self, over: Option<Answer>) {
        let Some(newer) = self
            .updates
            .card
            .as_ref()
            .filter(|c| c.hovered != over)
            .map(|c| c.newer.clone())
        else {
            return;
        };
        let layout = self.update_card_layout(&newer, over);
        let Some(c) = self.updates.card.as_mut() else { return };
        if let Some(s) = c.shown.surface_mut() {
            if let Err(e) = s.render(&self.gpu, &layout, &self.look.palette, c.scale, (0.0, c.above), None) {
                tracing::warn!(error = %e, "update card not drawn");
            }
        }
        let _ = self.gpu.commit();
        c.layout = layout;
        c.hovered = over;
        msgloop::track_mouse_leave(c.shown.window().hwnd());
    }

    fn update_answered(&mut self, answer: Answer) {
        let Some(newer) = self.updates.card.as_ref().map(|c| c.newer.clone()) else {
            return;
        };
        tracing::info!(?answer, version = %newer.version, "update question answered");
        self.close_update_card();
        match answer {
            Answer::Skip => self.remember_update(|m| m.skipped = newer.version),
            Answer::Later => self.remember_update(|m| m.put_off = now()),
            Answer::Get => {
                // The setup is the user's to run; until then it is not asked every day.
                self.remember_update(|m| m.put_off = now());
                self.open_off_thread(newer.page, Failure::Open);
            }
        }
    }

    fn on_update_card(&mut self, m: Msg) -> Option<isize> {
        let answer_at = |c: &UpdateCard| {
            let (x, y) = msg::point(m.lparam);
            let at = Point {
                x: c.scale.dips(x),
                y: c.scale.dips(y) - c.above,
            };
            let hit = c.layout.hit_test(at).filter(|h| h.module == update_card::HIT)?;
            Answer::from_value(hit.value)
        };
        match m.id {
            msg::MOUSEMOVE => {
                let over = answer_at(self.updates.card.as_ref()?);
                self.update_card_hover(over);
                Some(0)
            }
            msg::MOUSELEAVE => {
                self.update_card_hover(None);
                Some(0)
            }
            msg::LBUTTONUP => {
                if let Some(a) = answer_at(self.updates.card.as_ref()?) {
                    self.update_answered(a);
                }
                Some(0)
            }
            _ => None,
        }
    }
}
