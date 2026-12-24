//! The program: what is on the screen now, and what happens after each choice. It ends
//! when nothing of it is on the screen any more.

use std::any::Any;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use kabuk_snip::picture::Picture;
use kabuk_snip::recording::SHORTEST;
use kabuk_snip::select::Area;
use kabuk_snip::words::{with_codes, Word};
use kabuk_ui::node::{Node, Role};
use kabuk_win::capture::Source;
use kabuk_win::film::{self, Moment};
use kabuk_win::msgloop::{self, msg, post_message, post_quit, Msg, Window};
use kabuk_win::record::{self, End, Event};
use kabuk_win::shell::{monitors, Monitor};
use kabuk_win::window::Hwnd;

use crate::args::Task;
use crate::editor::{self, Editor, Want};
use crate::env::Env;
use crate::keep;
use crate::last::Last;
use crate::notice::{self, About, Notice};
use crate::overlay::{Shape, Taken, What};
use crate::player::{Player, Work};
use crate::popup::{Out, Popup};
use crate::recorder::{self, Recorder, Scene};
use crate::screen::{self, area_of, Ask, Copied, Frozen, Still, Then};
use crate::scroll::{self, Scroll};
use crate::ui::{panel, words};

const HUB_CLASS: &str = "Kabuk.Capture.Hub";
/// Posted to the hub: windows closed inside their own handlers can go now; another
/// thread has news.
const MSG_RETIRE: u32 = msg::APP + 1;
const MSG_NEWS: u32 = msg::APP + 2;
const TIMER_DELAY: usize = 1;
const TIMER_NOTICE: usize = 2;
const TIMER_NEW: usize = 3;
const TIMER_RECORD: usize = 4;
const TIMER_SCROLL: usize = 5;
const TIMER_LOOK: usize = 6;
/// How long Windows takes to minimise our own window before a new capture.
const SETTLE: Duration = Duration::from_millis(350);
const SETTINGS_EXE: &str = "kabuk-settings.exe";
const SETTINGS_PAGE: [&str; 2] = ["--module", "capture"];
const SECOND: Duration = Duration::from_secs(1);
/// The countdown's digit in DIPs.
const DIGIT: f32 = 56.0;

/// What another thread tells.
pub enum News {
    /// The words and codes of a picture; for the editor of that number, or the screen.
    Read {
        editor: Option<u32>,
        words: std::io::Result<Option<Vec<Word>>>,
        codes: Vec<(Area, String)>,
    },
    Recording(Event),
    /// The film of the player of that number.
    Film(u32, Moment),
    /// How far a player's GIF is.
    Share(u32, Arc<AtomicBool>, f32),
    Made(u32, Work, bool),
    /// Another program did not take a file.
    NotOpened,
    /// The settings, or Windows' mode or contrast, may have changed.
    Look,
}

/// The way for other threads to tell it.
#[derive(Clone)]
pub struct Post {
    to: Sender<News>,
    hub: Hwnd,
}

impl Post {
    pub fn send(&self, news: News) {
        if self.to.send(news).is_ok() {
            self.wake();
        }
    }

    fn wake(&self) {
        let _ = post_message(
            self.hub,
            Msg {
                id: MSG_NEWS,
                wparam: 0,
                lparam: 0,
            },
        );
    }
}

struct Delay {
    left: u32,
    what: What,
    shape: Shape,
    popup: Popup<()>,
}

pub struct App {
    pub env: Env,
    state_dir: Option<PathBuf>,
    last: Last,
    hub: Window,
    pub post: Post,
    news: Receiver<News>,
    me: Weak<RefCell<App>>,
    retired: Vec<Box<dyn Any>>,
    /// Begun before the program was ready.
    still: Option<Still>,
    frozen: Option<Frozen>,
    delay: Option<Delay>,
    notice: Option<Notice>,
    editors: Vec<Editor>,
    players: Vec<Player>,
    recorder: Option<Recorder>,
    scroll: Option<Scroll>,
    next_id: u32,
    /// Captured once our own windows are out of the way.
    new: Option<What>,
}

/// A window of `class` that another copy of this program has open.
pub fn elsewhere(class: &str) -> Option<Hwnd> {
    kabuk_win::window::find_windows_of_class(class)
        .into_iter()
        .find(|w| w.is_visible() && w.pid().is_some_and(|p| p != std::process::id()))
}

/// The monitor the mouse is on.
pub fn monitor_here() -> Option<Monitor> {
    let (x, y) = msgloop::mouse_at();
    let all = monitors();
    let on = all
        .iter()
        .position(|m| (m.rect.left..m.rect.right).contains(&x) && (m.rect.top..m.rect.bottom).contains(&y));
    all.into_iter().nth(on.unwrap_or(0))
}

/// The monitor the middle of `area` is on.
fn monitor_of(area: Area) -> Option<Monitor> {
    let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
    let all = monitors();
    let on = |m: &Monitor| (m.rect.left..m.rect.right).contains(&x) && (m.rect.top..m.rect.bottom).contains(&y);
    let at = all.iter().position(on).unwrap_or(0);
    all.into_iter().nth(at)
}

/// Whether Windows tells that its mode or its contrast colours may have changed.
fn tells_of_look(m: &Msg) -> bool {
    matches!(m.id, msg::SETTINGCHANGE | msg::SYSCOLORCHANGE)
}

/// A window's handler that hands its messages to the program while it is not busy.
fn handler(
    me: &Weak<RefCell<App>>,
    post: &Post,
    on: impl Fn(&mut App, Msg) -> Option<isize>,
) -> impl Fn(Msg) -> Option<isize> {
    let (me, post) = (me.clone(), post.clone());
    move |m| {
        if tells_of_look(&m) {
            post.send(News::Look);
        }
        let app = me.upgrade()?;
        let mut app = app.try_borrow_mut().ok()?;
        let answer = on(&mut app, m);
        // A dialog that was open kept the hub from hearing these.
        app.hear();
        app.end_if_done();
        answer
    }
}

impl App {
    pub fn start(
        env: Env,
        state_dir: Option<PathBuf>,
        task: Task,
        still: Option<Still>,
    ) -> std::io::Result<Rc<RefCell<App>>> {
        let (to, news) = channel();
        let slot: Rc<RefCell<Weak<RefCell<App>>>> = Rc::default();
        let hub = {
            let slot = slot.clone();
            Window::new(HUB_CLASS, "", move |m| {
                let app = slot.borrow().upgrade()?;
                let Ok(mut app) = app.try_borrow_mut() else {
                    return None;
                };
                let answer = app.on_hub(m);
                app.end_if_done();
                answer
            })?
        };
        let last = state_dir.as_deref().map(Last::read).unwrap_or_default();
        let app = Rc::new_cyclic(|me| {
            RefCell::new(App {
                env,
                state_dir,
                last,
                post: Post { to, hub: hub.hwnd() },
                hub,
                news,
                me: me.clone(),
                retired: Vec::new(),
                still,
                frozen: None,
                delay: None,
                notice: None,
                editors: Vec::new(),
                players: Vec::new(),
                recorder: None,
                scroll: None,
                next_id: 0,
                new: None,
            })
        });
        *slot.borrow_mut() = Rc::downgrade(&app);
        {
            let mut a = app.borrow_mut();
            a.expect_mode();
            match task {
                Task::Capture { what, shape, delay } => a.capture(what, shape, delay),
                Task::Open(file) => a.open(file),
            }
            a.end_if_done();
        }
        Ok(app)
    }

    fn end_if_done(&mut self) {
        let windows = self.editors.is_empty() && self.players.is_empty();
        let captures =
            self.frozen.is_some() || self.delay.is_some() || self.recorder.is_some() || self.scroll.is_some();
        if windows && !captures && self.notice.is_none() && self.new.is_none() {
            post_quit(0);
        }
    }

    /// Lets go of a window outside its own handler.
    fn retire(&mut self, what: impl Any) {
        self.retired.push(Box::new(what));
        let _ = post_message(
            self.hub.hwnd(),
            Msg {
                id: MSG_RETIRE,
                wparam: 0,
                lparam: 0,
            },
        );
    }

    fn on_hub(&mut self, m: Msg) -> Option<isize> {
        match m.id {
            MSG_RETIRE => self.retired.clear(),
            MSG_NEWS => self.hear(),
            msg::TIMER if m.wparam == TIMER_LOOK => self.follow_look(),
            msg::TIMER if m.wparam == TIMER_DELAY => self.count(),
            msg::TIMER if m.wparam == TIMER_RECORD => self.tick_recorder(),
            msg::TIMER if m.wparam == TIMER_SCROLL => self.tick_scroll(),
            msg::TIMER if m.wparam == TIMER_NEW => {
                self.hub.kill_timer(TIMER_NEW);
                if let Some(what) = self.new.take() {
                    self.capture(what, self.last.shape.unwrap_or(Shape::Rectangle), 0);
                }
            }
            msg::TIMER if m.wparam == TIMER_NOTICE => {
                if self.notice.as_ref().is_some_and(|n| !n.popup.is_over) {
                    self.close_notice();
                }
            }
            _ => return None,
        }
        Some(0)
    }

    fn hear(&mut self) {
        while let Ok(n) = self.news.try_recv() {
            self.on_news(n);
        }
    }

    fn on_news(&mut self, news: News) {
        match news {
            News::Recording(e) => self.on_recording(e),
            News::Film(id, m) => self.with_player(id, |env, p| p.moment(env, m)),
            News::Share(id, stop, share) => self.with_player(id, |env, p| {
                p.progress(env, &stop, share);
                None
            }),
            News::NotOpened => self.trouble("cap-not-opened"),
            News::Look => self.follow_look(),
            News::Made(id, work, done) => self.with_player(id, |env, p| p.made(env, &work, done)),
            News::Read { editor, words, codes } => {
                let words = match words {
                    Ok(Some(w)) => w,
                    Ok(None) => {
                        self.close_frozen();
                        self.trouble("cap-no-language");
                        Vec::new()
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "text not read");
                        Vec::new()
                    }
                };
                if let Some(id) = editor {
                    if let Some(e) = self.editors.iter_mut().find(|e| e.id == id) {
                        e.read(&self.env, words, codes);
                    }
                    return;
                }
                let ask = self
                    .frozen
                    .as_mut()
                    .and_then(|f| f.read(&self.env, with_codes(words, codes)));
                self.ask(ask);
            }
        }
    }

    /// In the mode that follows the time of day, wakes when it changes.
    fn expect_mode(&self) {
        match self.env.next_mode() {
            Some(after) => self.hub.set_timer(TIMER_LOOK, after),
            None => self.hub.kill_timer(TIMER_LOOK),
        }
    }

    /// Everything that is open takes the look now in use.
    fn follow_look(&mut self) {
        let changed = self.env.refresh();
        self.expect_mode();
        if !changed {
            return;
        }
        for e in &mut self.editors {
            e.dress(&self.env);
        }
        for p in &mut self.players {
            p.dress(&self.env);
        }
        if let Some(n) = &mut self.notice {
            n.draw(&self.env);
        }
        if let Some(r) = &mut self.recorder {
            r.dress(&self.env);
        }
        if let Some(s) = &mut self.scroll {
            s.draw(&self.env);
        }
        if let Some(f) = &mut self.frozen {
            f.draw(&self.env);
        }
        self.draw_delay();
    }

    /// Freezes the screen, `delay` seconds from now.
    pub fn capture(&mut self, what: What, shape: Shape, delay: u32) {
        self.close_frozen();
        self.close_notice();
        let still = self.still.take();
        // The recording's shortcut also ends the recording, whoever makes it.
        if what == What::Video {
            if self.recorder.is_some() {
                return self.end_recording(true);
            }
            if let Some(w) = recorder::elsewhere() {
                let _ = post_message(
                    w,
                    Msg {
                        id: recorder::MSG_END,
                        wparam: 0,
                        lparam: 0,
                    },
                );
                return;
            }
        }
        // The screen is frozen already.
        if elsewhere(screen::CLASS).is_some() {
            return;
        }
        if delay > 0 {
            self.wait(what, shape, delay);
            return;
        }
        let still = still.unwrap_or_else(|| Still::take(self.env.config.capture.hdr));
        let (me, post) = (self.me.clone(), self.post.clone());
        let opened = Frozen::open(&self.env, still, (what, shape), |i| {
            handler(&me, &post, move |app, m| app.on_frozen(i, m))
        });
        match opened {
            Ok(mut f) => {
                f.microphone = self.last.microphone.clone();
                if let Some(a) = self.last.area {
                    f.offer(&self.env, a);
                }
                self.frozen = Some(f);
            }
            Err(e) => {
                tracing::error!(error = %e, "screen not captured");
                self.trouble("cap-no-capture");
            }
        }
    }

    fn on_frozen(&mut self, i: usize, m: Msg) -> Option<isize> {
        let (answer, ask) = self.frozen.as_mut()?.on(&self.env, i, m);
        self.ask(ask);
        answer
    }

    fn close_frozen(&mut self) {
        if let Some(f) = self.frozen.take() {
            f.hide();
            self.retire(f);
        }
    }

    fn ask(&mut self, ask: Option<Ask>) {
        let Some(ask) = ask else { return };
        let shown = self.frozen.as_ref().map(|f| (f.model.what(), f.model.shape()));
        if let Some((_, shape)) = shown {
            self.last.shape = Some(shape);
        }
        let area = match &ask {
            Ask::Record(_, a) | Ask::Scroll(a) | Ask::Picture(_, _, a) => Some(*a),
            _ => None,
        };
        let protected = area.is_some_and(|a| self.frozen.as_ref().is_some_and(|f| f.is_protected(a)));
        match ask {
            Ask::Close => self.close_frozen(),
            Ask::Later(seconds) => {
                let (what, shape) = shown.unwrap_or((What::Picture, Shape::Rectangle));
                self.capture(what, shape, seconds);
            }
            Ask::Read(p) => {
                self.read(p, None);
            }
            Ask::Copied(text, kind) => {
                self.close_frozen();
                if let Err(e) = kabuk_win::clipboard::set_text(&text) {
                    tracing::warn!(error = %e, "text not copied");
                    self.trouble("cap-not-copied");
                    return;
                }
                self.tell(match kind {
                    Copied::Text => About::Text(text),
                    Copied::Color(c) => About::Color(text, c),
                });
            }
            Ask::Picture(p, then, _) => {
                self.close_frozen();
                self.taken(p, then);
            }
            Ask::Record(t, a) => self.record(&t, a),
            Ask::Scroll(a) => self.scroll(a),
        }
        if protected {
            self.trouble("cap-protected");
        }
        self.remember();
    }

    /// Starts counting down to a recording of what was chosen.
    fn record(&mut self, t: &Taken, mut area: Area) {
        let Some(f) = self.frozen.take() else { return };
        let (sounds, microphone) = (f.sounds, f.microphone.clone());
        f.hide();
        self.retire(f);
        self.last.microphone = microphone.clone();
        let Some(monitor) = monitor_of(area) else { return };
        let (source, part) = match t {
            Taken::Window(w) => (Source::Window(Hwnd(w.id)), None),
            Taken::Screen(_) => (Source::Monitor(monitor.handle), None),
            _ => {
                // A film is of one monitor, and of no less than video allows.
                let desk = area_of(monitor.rect);
                area = area.within(desk).unwrap_or(area).at_least(SHORTEST as i32, desk);
                self.last.area = Some(area);
                let part = Area {
                    x: area.x - monitor.rect.left,
                    y: area.y - monitor.rect.top,
                    ..area
                };
                (Source::Monitor(monitor.handle), Some(part))
            }
        };
        let Some(file) = keep::new_recording(&self.env) else {
            return self.trouble("cap-no-folder");
        };
        if !record::has_room(&file) {
            return self.trouble("cap-end-disk");
        }
        let scene = Scene {
            source,
            part,
            area,
            monitor,
        };
        let (me, post) = (self.me.clone(), self.post.clone());
        let opened = Recorder::open(
            &self.env,
            (scene, (sounds, microphone), file),
            handler(&me, &post, |app, m| app.on_recorder(m)),
            handler(&me, &post, |app, m| app.on_outline(m)),
        );
        match opened {
            Ok(r) => {
                self.recorder = Some(r);
                self.hub.set_timer(TIMER_RECORD, SECOND);
            }
            Err(e) => {
                tracing::error!(error = %e, "recording's bar not shown");
                self.trouble("cap-end-failed");
            }
        }
    }

    fn tick_recorder(&mut self) {
        let Some(r) = &mut self.recorder else { return };
        if !r.tick(&self.env) {
            return;
        }
        let post = self.post.clone();
        match r.start(&self.env, move |e| post.send(News::Recording(e))) {
            Ok(()) => self.hub.set_timer(TIMER_RECORD, recorder::TICK),
            Err(e) => {
                tracing::error!(error = %e, "recording not started");
                self.end_recording(false);
                self.trouble("cap-end-failed");
            }
        }
    }

    fn on_recorder(&mut self, m: Msg) -> Option<isize> {
        let (answer, end) = self.recorder.as_mut()?.on(&self.env, m);
        if let Some(keep) = end {
            self.end_recording(keep);
        }
        answer
    }

    fn on_outline(&mut self, m: Msg) -> Option<isize> {
        match m.id {
            recorder::MSG_END => {
                let counts = self.recorder.as_ref().is_some_and(Recorder::is_counting);
                self.end_recording(!counts);
                Some(0)
            }
            // Windows is closing: the file is made whole before it does.
            msg::QUERYENDSESSION => {
                self.recorder = None;
                Some(1)
            }
            _ => None,
        }
    }

    /// Ends the recording; [`Self::on_recording`] hears when its file is whole.
    fn end_recording(&mut self, keep: bool) {
        self.hub.kill_timer(TIMER_RECORD);
        if !self.recorder.as_ref().is_some_and(|r| r.end(keep)) {
            if let Some(r) = self.recorder.take() {
                self.retire(r);
            }
        }
    }

    fn on_recording(&mut self, e: Event) {
        let (end, file) = match e {
            Event::Started => {
                if let Some(r) = &mut self.recorder {
                    r.started(&self.env);
                }
                return;
            }
            Event::SoundLost(which) => {
                if let Some(r) = &mut self.recorder {
                    r.sound_lost(&self.env, which);
                }
                return self.trouble(match which {
                    record::Sound::Microphone => "cap-no-microphone",
                    record::Sound::System => "cap-no-sound",
                });
            }
            Event::Ended { end, file, .. } => (end, file),
        };
        self.hub.kill_timer(TIMER_RECORD);
        if let Some(r) = self.recorder.take() {
            r.end(false);
            self.retire(r);
        }
        if let Some(f) = file {
            if self.env.config.capture.copy_videos {
                if let Err(e) = kabuk_win::clipboard::set_files(&[&f]) {
                    tracing::warn!(error = %e, "recording not copied");
                }
            }
            self.play(f);
        }
        match end {
            End::Stopped | End::Discarded => {}
            End::DiskFull => self.trouble("cap-end-disk"),
            End::SourceGone => self.trouble("cap-end-gone"),
            End::TooLong => self.trouble("cap-end-long"),
            End::Failed(e) => {
                tracing::error!(error = %e, "recording failed");
                self.trouble("cap-end-failed");
            }
        }
    }

    /// Scrolls the area and joins what comes into view.
    fn scroll(&mut self, area: Area) {
        self.close_frozen();
        let Some(monitor) = monitor_of(area) else { return };
        match Scroll::open(&self.env, monitor, area, |_| None) {
            Ok(s) => {
                self.scroll = Some(s);
                self.hub.set_timer(TIMER_SCROLL, scroll::TICK);
            }
            Err(e) => {
                tracing::error!(error = %e, "scrolling not started");
                self.trouble("cap-no-capture");
            }
        }
    }

    fn tick_scroll(&mut self) {
        if self.scroll.as_mut().is_some_and(|s| !s.tick(&self.env)) {
            return;
        }
        self.hub.kill_timer(TIMER_SCROLL);
        let Some(mut s) = self.scroll.take() else { return };
        let picture = s.finish();
        self.retire(s);
        match picture {
            Some(p) => {
                let p = keep::with_border(&self.env.config.capture, p);
                self.taken(Rc::new(p), Then::Notice);
            }
            None => self.trouble("cap-no-capture"),
        }
    }

    fn remember(&self) {
        if let Some(dir) = &self.state_dir {
            self.last.write(dir);
        }
    }

    /// A new screenshot: on the clipboard, in its folder, then what was asked for.
    fn taken(&mut self, p: Rc<Picture>, then: Then) {
        if then == Then::Save {
            match keep::save_as(&self.env, &p) {
                Some(Ok(file)) => self.tell(About::Picture {
                    picture: p,
                    file: Some(file),
                    copied: false,
                }),
                Some(Err(e)) => {
                    tracing::warn!(error = %e, "picture not saved");
                    self.trouble("cap-not-saved");
                }
                None => {}
            }
            return;
        }
        let file = keep::save_new(&self.env, &p);
        let copied = keep::copy(&p, file.as_deref());
        match then {
            Then::Edit => return self.edit(p, file),
            Then::Share => {
                self.tell(About::Picture {
                    picture: p,
                    file,
                    copied,
                });
                return self.share_notice();
            }
            _ => {}
        }
        self.tell(About::Picture {
            picture: p,
            file,
            copied,
        });
    }

    /// Opens a file from the disk in its own window, or an empty window.
    pub fn open(&mut self, file: Option<PathBuf>) {
        let Some(file) = file else {
            return self.window(None);
        };
        if keep::is_film(&file) {
            return self.play(file);
        }
        match kabuk_win::picture_file::open(&file) {
            Ok(p) => self.edit(Rc::new(p), Some(file)),
            Err(e) => {
                tracing::warn!(error = %e, file = %file.display(), "picture not opened");
                self.trouble("cap-not-readable");
            }
        }
    }

    /// Shows a picture in a window to draw on: a new one, or with one window for all the
    /// one that is open, in this program or another copy of it.
    fn edit(&mut self, p: Rc<Picture>, file: Option<PathBuf>) {
        if !self.env.config.capture.several_windows {
            let free = |e: &&mut Editor| e.is_empty() || !e.would_lose(&self.env);
            if let Some(e) = self.editors.iter_mut().find(free) {
                e.load(&self.env, p, file);
                e.stage.window.activate();
                return self.scan();
            }
            let own = std::process::id();
            let other = kabuk_win::window::find_windows_of_class(editor::CLASS)
                .into_iter()
                .find(|w| w.pid().is_some_and(|pid| pid != own));
            let there = other.zip(file.as_deref());
            if there.is_some_and(|(w, f)| kabuk_win::handover::send_file(w, f)) {
                return;
            }
        }
        self.window(Some((p, file)));
        self.scan();
    }

    /// Reads the newest window's picture by itself, when the settings say so.
    fn scan(&mut self) {
        if !self.env.config.capture.scan_text {
            return;
        }
        let wanted = self.editors.last().and_then(|e| Some((e.id, e.words_wanted()?)));
        if let Some((id, Want::Read(p))) = wanted {
            self.read(p, Some(id));
        }
    }

    fn window(&mut self, picture: Option<(Rc<Picture>, Option<PathBuf>)>) {
        let Some(monitor) = monitor_here() else { return };
        self.next_id += 1;
        let (id, me, post) = (self.next_id, self.me.clone(), self.post.clone());
        let opened = Editor::open(
            &self.env,
            id,
            &monitor,
            picture,
            handler(&me, &post, move |app, m| app.on_editor(id, m)),
        );
        match opened {
            Ok(e) => self.editors.push(e),
            Err(e) => tracing::error!(error = %e, "window not opened"),
        }
    }

    /// Shows a film in a window of its own.
    fn play(&mut self, file: PathBuf) {
        let Some(monitor) = monitor_here() else { return };
        self.next_id += 1;
        let (id, me, post) = (self.next_id, self.me.clone(), self.post.clone());
        let kept = keep::is_kept(&file);
        let opened = Player::open(
            &self.env,
            id,
            &monitor,
            (file, kept),
            self.film_tells(id),
            handler(&me, &post, move |app, m| app.on_player(id, m)),
        );
        match opened {
            Ok(p) => self.players.push(p),
            Err(e) => {
                tracing::error!(error = %e, "player not opened");
                self.trouble("cap-not-readable");
            }
        }
    }

    fn film_tells(&self, id: u32) -> Box<dyn Fn(Moment) + Send + Sync> {
        let post = self.post.clone();
        Box::new(move |m| post.send(News::Film(id, m)))
    }

    fn on_player(&mut self, id: u32, m: Msg) -> Option<isize> {
        let p = self.players.iter_mut().find(|p| p.id == id)?;
        let (answer, want) = p.on(&self.env, m);
        self.player_wants(id, want);
        answer
    }

    fn with_player(&mut self, id: u32, what: impl FnOnce(&Env, &mut Player) -> Option<Want>) {
        // One closed meanwhile wants nothing any more.
        if let Some(p) = self.players.iter_mut().find(|p| p.id == id) {
            let want = what(&self.env, p);
            self.player_wants(id, want);
        }
    }

    fn player_wants(&mut self, id: u32, want: Option<Want>) {
        let Some(want) = want else { return };
        let Some(i) = self.players.iter().position(|p| p.id == id) else {
            return;
        };
        match want {
            Want::Close => {
                let mut p = self.players.remove(i);
                p.stage.window.hide();
                p.end(&self.env);
                self.retire(p);
            }
            Want::New(what) => self.start_new(what),
            Want::Pick => {
                if let Some(f) = self.pick() {
                    self.open(Some(f));
                }
            }
            Want::Open(f) => self.open(Some(f)),
            Want::Settings => self.settings(),
            Want::Say(key) => self.trouble(key),
            Want::Make(work) => self.make(id, work),
            Want::Give(file) => self.give(file),
            Want::Show(file) => {
                let tell = self.film_tells(id);
                if let Err(e) = self.players[i].show(&self.env, file, tell) {
                    tracing::warn!(error = %e, "film not shown");
                    self.trouble("cap-not-readable");
                }
            }
            Want::Read(_) => {}
        }
    }

    /// Cuts a film or makes a GIF of it, on a thread of its own.
    fn make(&self, id: u32, work: Work) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            kabuk_win::system::com_init_mta();
            let done = match work.gif {
                Some(quality) => film::gif(&work.film, &work.to, work.part, quality, |share| {
                    post.send(News::Share(id, work.stop.clone(), share));
                    !work.stop.load(Ordering::Relaxed)
                }),
                None => film::cut(&work.film, &work.to, work.part).map(|()| true),
            };
            if let Err(e) = &done {
                tracing::warn!(error = %e, "film not made");
            }
            post.send(News::Made(id, work, matches!(done, Ok(true))));
        });
    }

    /// Opens a film in Clipchamp, on a thread of its own: its first start takes long.
    fn give(&self, file: PathBuf) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            kabuk_win::system::com_init();
            let done = kabuk_win::handover::open_in_app(keep::CLIPCHAMP_APP, &file).or_else(|e| {
                tracing::warn!(error = %e, "film not taken; opened without it");
                kabuk_win::shellitems::open(&format!("{}:", keep::CLIPCHAMP))
            });
            if let Err(e) = done {
                tracing::warn!(error = %e, "film not handed over");
                post.send(News::NotOpened);
            }
        });
    }

    /// A new capture from a window of ours, which would be on the picture.
    fn start_new(&mut self, what: What) {
        let editors = self.editors.iter().map(|e| e.stage.window.hwnd());
        for w in editors.chain(self.players.iter().map(|p| p.stage.window.hwnd())) {
            let _ = w.minimize_async();
        }
        self.hub.set_timer(TIMER_NEW, SETTLE);
        self.new = Some(what);
    }

    /// Asks for a picture or a film to open.
    fn pick(&self) -> Option<PathBuf> {
        let films: String = keep::FILMS.iter().map(|f| format!(";*.{f}")).collect();
        let kind = self.env.tr("cap-files-all");
        let pick = kabuk_win::shellitems::Pick::File {
            kind: &kind,
            patterns: &format!("{}{films}", keep::OPENED),
        };
        kabuk_win::shellitems::pick(pick, &self.env.tr("cap-open"))
    }

    fn on_editor(&mut self, id: u32, m: Msg) -> Option<isize> {
        let i = self.editors.iter().position(|e| e.id == id)?;
        let (answer, want) = self.editors[i].on(&self.env, m);
        match want {
            None => {}
            Some(Want::Close) => {
                let e = self.editors.remove(i);
                e.stage.window.hide();
                self.retire(e);
            }
            Some(Want::New(what)) => self.start_new(what),
            Some(Want::Pick) => {
                if let Some(f) = self.pick() {
                    self.open_in(i, f);
                }
            }
            Some(Want::Open(f)) => self.open_in(i, f),
            Some(Want::Read(p)) => self.read(p, Some(id)),
            Some(Want::Settings) => self.settings(),
            Some(Want::Say(key)) => self.trouble(key),
            Some(Want::Make(_) | Want::Show(_) | Want::Give(_)) => {}
        }
        answer
    }

    /// Opens a file from the window `i`: there when it is empty.
    fn open_in(&mut self, i: usize, file: PathBuf) {
        if !self.editors.get(i).is_some_and(Editor::is_empty) || keep::is_film(&file) {
            return self.open(Some(file));
        }
        match kabuk_win::picture_file::open(&file) {
            Ok(p) => {
                self.editors[i].load(&self.env, Rc::new(p), Some(file));
                self.scan();
            }
            Err(e) => {
                tracing::warn!(error = %e, file = %file.display(), "picture not opened");
                self.trouble("cap-not-readable");
            }
        }
    }

    /// Kabuk's settings at the capture page.
    fn settings(&mut self) {
        let exe = std::env::current_exe()
            .ok()
            .and_then(|e| Some(e.parent()?.join(SETTINGS_EXE)));
        let args: Vec<String> = SETTINGS_PAGE
            .map(String::from)
            .into_iter()
            .chain(self.env.passed.clone())
            .collect();
        let started = exe.map(|e| std::process::Command::new(e).args(args).spawn());
        if !matches!(started, Some(Ok(_))) {
            tracing::warn!("settings not opened");
            self.trouble("cap-not-opened");
        }
    }

    /// Looks for words and codes in `p` on a thread of its own.
    fn read(&self, p: Picture, editor: Option<u32>) {
        let post = self.post.clone();
        std::thread::spawn(move || {
            kabuk_win::system::com_init_mta();
            post.send(News::Read {
                editor,
                words: kabuk_win::ocr::read(&p),
                codes: kabuk_snip::qr::find(&p),
            });
        });
    }

    /// Windows' share sheet over the notice, which stays until its time is up.
    fn share_notice(&mut self) {
        let Some(n) = &self.notice else { return };
        let file = match &n.about {
            About::Picture { picture, file, .. } => file.clone().or_else(|| keep::temporary(&self.env, picture)),
            _ => None,
        };
        let Some(file) = file else { return };
        n.popup.window.activate();
        let title = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Err(e) = kabuk_win::handover::share(n.popup.window.hwnd(), &file, &title) {
            tracing::warn!(error = %e, "share sheet not shown");
            self.trouble("cap-not-shared");
        }
    }

    /// Puts a picture in the bar's drawer; one that was not saved is kept in the drawer's
    /// own folder.
    fn send_to_drawer(&self, picture: &Picture, file: Option<PathBuf>) -> bool {
        let Some(dir) = &self.state_dir else { return false };
        let file = file.filter(|f| f.exists());
        let Some(file) = file.or_else(|| keep::for_drawer(&self.env, dir, picture)) else {
            return false;
        };
        match kabuk_win::pipe::tell_shell(dir, &["drawer".into(), file.to_string_lossy().into_owned()]) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "not put in the drawer");
                false
            }
        }
    }

    fn trouble(&mut self, key: &str) {
        let what = self.env.tr(key);
        self.tell(About::Trouble(what));
    }

    /// Says what happened, in the corner of the monitor the mouse is on.
    fn tell(&mut self, about: About) {
        self.close_notice();
        let Some(monitor) = monitor_here() else { return };
        let (me, post) = (self.me.clone(), self.post.clone());
        match Notice::open(
            &self.env,
            &monitor,
            about,
            handler(&me, &post, |app, m| app.on_notice(m)),
        ) {
            Ok(n) => {
                self.notice = Some(n);
                self.hub.set_timer(TIMER_NOTICE, notice::STAYS);
            }
            Err(e) => tracing::warn!(error = %e, "notice not shown"),
        }
    }

    fn on_notice(&mut self, m: Msg) -> Option<isize> {
        let n = self.notice.as_mut()?;
        match n.popup.on(m) {
            Out::Nothing => return None,
            Out::Redraw => n.draw(&self.env),
            Out::Do(what) => self.do_notice(what),
        }
        Some(0)
    }

    fn do_notice(&mut self, what: notice::Do) {
        let Some(about) = self.notice.as_ref().map(|n| n.about.clone()) else {
            return;
        };
        let file = match &about {
            About::Picture { file, .. } => file.clone(),
            _ => None,
        };
        match what {
            notice::Do::Folder => {
                if let Some(f) = &file {
                    if let Err(e) = kabuk_win::shellitems::show_in_folder(f) {
                        tracing::warn!(error = %e, "folder not opened");
                    }
                }
            }
            notice::Do::Share => return self.share_notice(),
            notice::Do::Drawer => {
                if let About::Picture { picture, file, .. } = about {
                    if !self.send_to_drawer(&picture, file) {
                        return self.trouble("cap-not-in-drawer");
                    }
                }
            }
            notice::Do::Edit => {
                if let About::Picture { picture, file, .. } = about {
                    self.edit(picture, file);
                }
            }
            notice::Do::Close => {}
        }
        self.close_notice();
    }

    fn close_notice(&mut self) {
        self.hub.kill_timer(TIMER_NOTICE);
        if let Some(n) = self.notice.take() {
            n.popup.window.hide();
            self.retire(n);
        }
    }

    /// Counts down in the middle of the monitor the mouse is on; a click ends it.
    fn wait(&mut self, what: What, shape: Shape, left: u32) {
        let Some(monitor) = monitor_here() else { return };
        let r = monitor.rect;
        let (me, post) = (self.me.clone(), self.post.clone());
        let popup = Popup::open(
            &self.env,
            self.env.tr("cap-delay"),
            &monitor,
            move |(w, h)| ((r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2),
            handler(&me, &post, |app, m| {
                if m.id != msg::LBUTTONUP {
                    return None;
                }
                app.end_delay();
                Some(0)
            }),
        );
        match popup {
            Ok(popup) => {
                self.delay = Some(Delay {
                    left,
                    what,
                    shape,
                    popup,
                });
                self.draw_delay();
                self.hub.set_timer(TIMER_DELAY, SECOND);
            }
            Err(e) => {
                tracing::warn!(error = %e, "countdown not shown");
                self.capture(what, shape, 0);
            }
        }
    }

    fn draw_delay(&mut self) {
        let size = DIGIT * self.env.text_scale;
        if let Some(d) = &mut self.delay {
            let text = d.left.to_string();
            d.popup.draw(&self.env, |_| {
                panel(&self.env.style, Node::row(vec![words(&text, Role::Fg, size, 600)]))
            });
            d.popup.window.show();
        }
    }

    fn end_delay(&mut self) -> Option<(What, Shape)> {
        self.hub.kill_timer(TIMER_DELAY);
        let d = self.delay.take()?;
        d.popup.window.hide();
        let was = (d.what, d.shape);
        self.retire(d);
        Some(was)
    }

    fn count(&mut self) {
        let Some(d) = &mut self.delay else { return };
        d.left = d.left.saturating_sub(1);
        if d.left > 0 {
            self.draw_delay();
        } else if let Some((what, shape)) = self.end_delay() {
            self.capture(what, shape, 0);
        }
    }
}
