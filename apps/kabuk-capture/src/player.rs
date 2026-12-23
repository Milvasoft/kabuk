//! A recording's window: played, trimmed, made a moving GIF, and given to others
//! (PLAN M24).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kabuk_snip::frames::{Quality, LONGEST_MS};
use kabuk_ui::geom::{Insets, Rect};
use kabuk_ui::node::{Node, Role};
use kabuk_ui::render::Item;
use kabuk_win::film::{Film, Moment};
use kabuk_win::handover;
use kabuk_win::msgloop::{self, msg, vk, Msg};
use kabuk_win::shell::Monitor;

use crate::editor::Want;
use crate::env::Env;
use crate::keep;
use crate::overlay::What;
use crate::paint::new_key;
use crate::recorder::clock_text;
use crate::stage::{Hit, Stage};
use crate::timeline::{bytes, exact, Held, Timeline};
use crate::ui::{divider, group, panel, words, Controls, Look, Placed};

pub const CLASS: &str = "Kabuk.Capture.Player";

/// Sizes in DIPs, as the editor's.
const GAP: f32 = 8.0;
const LEAST: (f32, f32) = (640.0, 440.0);
const MENU: f32 = 250.0;
const MENU_ROW: f32 = 34.0;
const TEXT: f32 = 13.0;
const HINT: f32 = 15.0;
/// The timeline: its place's height, its line's, a handle's width and the knob's.
const LINE_BOX: f32 = 40.0;
const LINE: f32 = 6.0;
const HANDLE: f32 = 8.0;
const KNOB: f32 = 14.0;
const REACH: f32 = 12.0;
/// How often the film is asked for a new picture while it plays.
const FRAME: Duration = Duration::from_millis(15);
const TIMER_FRAME: usize = 1;
/// How far a key moves the film, in ms: with Ctrl, alone, with Shift.
const STEPS: [i64; 3] = [10, 1000, 5000];
/// The same for the handles.
const TRIM_STEPS: [i64; 3] = [1, 33, 1000];
/// How much louder a step is.
const LOUDER: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    New(What),
    OpenFile,
    Copy,
    Save,
    Share,
    Menu,
    Folder,
    Clipchamp,
    Settings,
    Play,
    Mute,
    Loud(i32),
    Trim,
    TrimDone,
    TrimUndo,
    Gif,
    Quality(Quality),
    GifSave,
    GifCopy,
    SaveAndClose,
    Drop,
    Stay,
}

/// What is to be made of the film, on a thread of its own.
#[derive(Clone, Debug)]
pub struct Work {
    pub film: PathBuf,
    pub to: PathBuf,
    pub part: (u64, u64),
    /// A GIF of this quality; a shorter film otherwise.
    pub gif: Option<Quality>,
    pub stop: Arc<AtomicBool>,
}

struct GifMade {
    quality: Quality,
    /// How far it is, or the file and its size.
    share: f32,
    file: Option<(PathBuf, u64)>,
    stop: Arc<AtomicBool>,
}

pub struct Player {
    pub id: u32,
    pub stage: Stage<Do>,
    film: Option<Film>,
    file: PathBuf,
    /// The film before it was trimmed.
    before: Option<PathBuf>,
    /// The file is where the user wants it.
    kept: bool,
    key: u64,
    has_picture: bool,
    /// A picture is waited for though it does not play.
    waits: bool,
    line: Timeline,
    loud: f32,
    muted: bool,
    menu: bool,
    asking: bool,
    /// The trimmed film is being made.
    cutting: Option<Arc<AtomicBool>>,
    gif: Option<GifMade>,
}

/// Opens the film; what it tells goes to `tell`.
type Tell = Box<dyn Fn(Moment) + Send + Sync>;

impl Player {
    pub fn open(
        env: &Env,
        id: u32,
        monitor: &Monitor,
        (file, kept): (PathBuf, bool),
        tell: Tell,
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Player> {
        let film = Film::open(&file, tell)?;
        let k = monitor.dpi as f32 / kabuk_ui::geom::Scale::BASE_DPI;
        let want = ((960.0 * k) as i32, (680.0 * k) as i32);
        let stage = Stage::open(env, CLASS, &title(env, &file), monitor, (want, LEAST), handler)?;
        let mut p = Player {
            id,
            stage,
            film: Some(film),
            file,
            before: None,
            kept,
            key: new_key(),
            has_picture: false,
            waits: true,
            line: Timeline::default(),
            loud: 1.0,
            muted: false,
            menu: false,
            asking: false,
            cutting: None,
            gif: None,
        };
        p.draw(env);
        p.stage.window.activate();
        Ok(p)
    }

    fn k(&self) -> f32 {
        self.stage.scale.0
    }

    /// The film told something.
    pub fn moment(&mut self, env: &Env, m: Moment) -> Option<Want> {
        match m {
            Moment::Ready => {
                let length = self.film.as_ref().map_or(0, Film::length_ms);
                self.line = Timeline::of(length);
                self.sound();
                self.look();
            }
            Moment::Ended => self.line.now = self.line.length,
            Moment::Failed => {
                self.stage.window.kill_timer(TIMER_FRAME);
                self.film = None;
                self.draw(env);
                return Some(Want::Say("cap-not-readable"));
            }
        }
        self.draw(env);
        None
    }

    /// Waits for the picture of where the film is now.
    fn look(&mut self) {
        self.waits = true;
        self.stage.window.set_timer(TIMER_FRAME, FRAME);
    }

    fn sound(&self) {
        if let Some(f) = &self.film {
            f.volume(self.loud, self.muted);
        }
    }

    fn is_playing(&self) -> bool {
        self.film.as_ref().is_some_and(Film::is_playing)
    }

    fn play(&mut self, on: bool) {
        let Some(f) = &self.film else { return };
        if on {
            let from = self.line.start();
            if from != self.line.now {
                f.move_to(from);
            }
            self.stage.window.set_timer(TIMER_FRAME, FRAME);
        }
        f.play(on);
    }

    /// The film goes to where the timeline is.
    fn go(&mut self) {
        if let Some(f) = &self.film {
            f.play(false);
            f.move_to(self.line.now);
        }
        self.look();
    }

    /// The picture's place: between the upper bars and the timeline.
    fn view(&self) -> Rect {
        let gap = GAP * self.k();
        let w = self.stage.size.0 as f32;
        let (top, bottom) = self.stage.strips;
        let (top, bottom) = (top + gap, bottom - gap);
        Rect::new(gap, top, (w - 2.0 * gap).max(1.0), (bottom - top).max(1.0))
    }

    /// Where the strips that `bars` stand on end and begin; the timeline is on the lower.
    fn strips(&self, bars: &[Placed<Do>]) -> (f32, f32) {
        let gap = GAP * self.k();
        let h = self.stage.size.1 as f32;
        let bars = bars.iter().take(3).map(Placed::rect);
        let (mut top, mut bottom) = (0.0f32, h);
        for r in bars {
            if r.y < h / 2.0 {
                top = top.max(r.bottom() + gap);
            } else {
                bottom = bottom.min(r.y);
            }
        }
        (top.round(), (bottom - LINE_BOX * self.k()).round())
    }

    /// Where the film's picture is in it, whole.
    fn place(&self) -> Option<Rect> {
        let v = self.view();
        let (w, h) = self.film.as_ref()?.size()?;
        let z = (v.w / w as f32).min(v.h / h as f32).min(1.0);
        let (w, h) = ((w as f32 * z).round().max(1.0), (h as f32 * z).round().max(1.0));
        Some(Rect::new(
            (v.x + (v.w - w) / 2.0).round(),
            (v.y + (v.h - h) / 2.0).round(),
            w,
            h,
        ))
    }

    /// The timeline's line, in pixels.
    fn track(&self) -> Rect {
        let (v, k) = (self.view(), self.k());
        let side = 2.0 * HANDLE * k;
        let middle = self.stage.strips.1 + LINE_BOX * k / 2.0;
        Rect::new(
            v.x + side,
            middle - LINE * k / 2.0,
            (v.w - 2.0 * side).max(1.0),
            LINE * k,
        )
    }

    fn share_at(&self, x: i32) -> f32 {
        let t = self.track();
        (x as f32 - t.x) / t.w
    }

    fn on_track(&self, p: (i32, i32)) -> bool {
        let (t, k) = (self.track(), self.k());
        let half = LINE_BOX * k / 2.0;
        let y = p.1 as f32 - (t.y + t.h / 2.0);
        y.abs() <= half && !self.asking && !self.menu
    }

    fn bars(&mut self, env: &Env) {
        let (scale, k) = (self.stage.scale, self.k());
        let gap = GAP * k;
        let size = (self.stage.size.0 as f32, self.stage.size.1 as f32);
        let stage = &self.stage;
        let mut bars: Vec<Placed<Do>> = Vec::new();
        let make = |bars: &Vec<Placed<Do>>| Controls::new(stage.hover(bars.len()), env.style);
        let icon = |c: &mut Controls<Do>, a: Do, icon: &'static str, tip: &str, on: bool| {
            let look = Look {
                icon: Some(icon),
                tip: env.tr(tip),
                on,
                ..Look::default()
            };
            c.button(a, look)
        };
        let said = |c: &mut Controls<Do>, a: Do, icon: Option<&'static str>, key: &str, (main, on, off)| {
            let text = env.tr(key);
            let look = Look {
                icon,
                text: Some(&text),
                main,
                on,
                off,
                ..Look::default()
            };
            c.button(a, look)
        };
        let label =
            |text: &str| words(text, Role::Dim, TEXT * env.text_scale, 500).padding(Insets::symmetric(8.0, 0.0));
        let mut c = make(&bars);
        let row = vec![
            icon(&mut c, Do::New(What::Picture), "plus", "cap-new", false),
            icon(&mut c, Do::New(What::Video), "cam", "cap-new-video", false),
            icon(&mut c, Do::OpenFile, "folder", "cap-open", false),
        ];
        bars.push(Placed::new(&env.gpu, c, &group(row), scale, |_| (gap, gap)));
        let mut c = make(&bars);
        let row = vec![
            icon(&mut c, Do::Copy, "copy", "cap-copy", false),
            icon(&mut c, Do::Save, "save", "cap-save-as", false),
            icon(&mut c, Do::Share, "share", "cap-share", false),
            icon(&mut c, Do::Menu, "more", "cap-menu", self.menu),
        ];
        bars.push(Placed::new(&env.gpu, c, &group(row), scale, |(w, _)| {
            (size.0 - w - gap, gap)
        }));
        let mut c = make(&bars);
        let mut row = Vec::new();
        row.push(match self.is_playing() {
            true => icon(&mut c, Do::Play, "pause", "cap-pause", false),
            false => icon(&mut c, Do::Play, "play", "cap-play", false),
        });
        if self.line.trims {
            let part = format!("{} – {}", exact(self.line.from), exact(self.line.to));
            row.push(label(&part));
            row.push(divider());
            if self.cutting.is_some() {
                row.push(label(&env.tr("cap-working")));
            } else {
                let off = !self.line.is_shorter();
                row.push(said(
                    &mut c,
                    Do::TrimDone,
                    Some("check"),
                    "cap-trim-done",
                    (!off, false, off),
                ));
            }
            row.push(icon(&mut c, Do::Trim, "x", "cap-cancel", false));
        } else {
            let time = format!(
                "{} / {}",
                clock_text(self.line.now / 1000),
                clock_text(self.line.length / 1000)
            );
            row.push(label(&time));
            row.push(divider());
            let silent = self.muted || self.loud == 0.0;
            row.push(icon(
                &mut c,
                Do::Mute,
                if silent { "vol-off" } else { "vol" },
                if silent { "cap-unmute" } else { "cap-mute" },
                false,
            ));
            row.push(icon(&mut c, Do::Loud(-1), "minus", "cap-quieter", false));
            row.push(label(&format!("{:.0} %", self.loud * 100.0)));
            row.push(icon(&mut c, Do::Loud(1), "plus", "cap-louder", false));
            row.push(divider());
            row.push(said(&mut c, Do::Trim, Some("trim"), "cap-trim", (false, false, false)));
            if self.before.is_some() {
                row.push(icon(&mut c, Do::TrimUndo, "undo", "cap-trim-undo", false));
            }
            row.push(said(
                &mut c,
                Do::Gif,
                Some("gif"),
                "cap-gif",
                (false, self.gif.is_some(), false),
            ));
        }
        bars.push(Placed::new(&env.gpu, c, &group(row), scale, |(w, h)| {
            ((size.0 - w) / 2.0, size.1 - gap - h)
        }));
        let top = bars[1].rect().bottom() + gap;
        let over_line = bars[2].rect().y - LINE_BOX * k - gap;
        if let Some(g) = &self.gif {
            let mut c = make(&bars);
            let of = |q| (false, g.quality == q, false);
            let quality = vec![
                said(&mut c, Do::Quality(Quality::Low), None, "cap-gif-low", of(Quality::Low)),
                said(
                    &mut c,
                    Do::Quality(Quality::High),
                    None,
                    "cap-gif-high",
                    of(Quality::High),
                ),
            ];
            let done = g.file.is_some();
            let state = match &g.file {
                Some((_, size)) => bytes(*size),
                None => format!("{} {:.0} %", env.tr("cap-working"), g.share * 100.0),
            };
            let row = vec![
                label(&state),
                said(&mut c, Do::GifSave, Some("save"), "cap-save-as", (done, false, !done)),
                said(&mut c, Do::GifCopy, Some("copy"), "cap-copy", (false, false, !done)),
                icon(&mut c, Do::Gif, "x", "cap-close", false),
            ];
            let mut column = vec![group(quality)];
            if self.line.length > LONGEST_MS {
                column.push(label(&env.tr("cap-gif-long")));
            }
            column.push(group(row));
            let node = panel(&env.style, Node::column(column).gap(6.0));
            bars.push(Placed::new(&env.gpu, c, &node, scale, |(w, h)| {
                ((size.0 - w) / 2.0, over_line - h)
            }));
        }
        if self.menu {
            let mut c = make(&bars);
            let rows = [
                (Do::Folder, "folder", "cap-folder", true),
                (Do::Clipchamp, "cam", "cap-clipchamp", handover::opens(keep::CLIPCHAMP)),
                (Do::Settings, "gear", "cap-settings", true),
            ]
            .into_iter()
            .filter(|(.., shown)| *shown)
            .map(|(a, i, key, _)| said(&mut c, a, Some(i), key, (false, false, false)).size(Some(MENU), Some(MENU_ROW)))
            .collect();
            let node = panel(&env.style, Node::column(rows));
            bars.push(Placed::new(&env.gpu, c, &node, scale, |(w, _)| (size.0 - w - gap, top)));
        }
        if self.asking {
            let mut c = make(&bars);
            let row = vec![
                said(&mut c, Do::SaveAndClose, None, "cap-ask-save", (true, false, false)),
                said(&mut c, Do::Drop, None, "cap-ask-drop", (false, false, false)),
                said(&mut c, Do::Stay, None, "cap-cancel", (false, false, false)),
            ];
            let node = panel(
                &env.style,
                Node::column(vec![
                    words(&env.tr("cap-ask-video"), Role::Fg, HINT * env.text_scale, 600),
                    group(row),
                ])
                .gap(14.0)
                .padding(Insets::all(14.0)),
            );
            bars.push(Placed::new(&env.gpu, c, &node, scale, |(w, h)| {
                ((size.0 - w) / 2.0, (size.1 - h) / 2.0)
            }));
        }
        self.stage.strips = self.strips(&bars);
        self.stage.bars = bars;
    }

    /// Takes the look and the language in use.
    pub fn dress(&mut self, env: &Env) {
        self.stage.dress(env);
        self.stage.window.set_title(&title(env, &self.file));
        self.draw(env);
    }

    pub fn draw(&mut self, env: &Env) {
        self.bars(env);
        let place = self.place();
        if let Some((r, f)) = place.zip(self.film.as_mut()) {
            if let Some(p) = f.picture((r.w as u32, r.h as u32)) {
                env.gpu.images.set_sized(self.key, p.w, p.h, p.px);
                (self.has_picture, self.waits) = (true, false);
            }
        }
        let items = self.items(env, place);
        self.stage.show(env, &items);
    }

    fn items<'a>(&'a self, env: &'a Env, place: Option<Rect>) -> Vec<Item<'a>> {
        let k = self.k();
        let accent = env.palette.get(Role::Accent);
        let fill = |rect, color, radius| Item::Fill { rect, color, radius };
        let mut items = self.stage.ground(env);
        if let Some(to) = place.filter(|_| self.has_picture) {
            items.push(Item::Picture {
                key: self.key,
                from: None,
                to,
                smooth: true,
                opacity: 1.0,
            });
        }
        let t = self.track();
        let x = |ms| t.x + t.w * self.line.share(ms);
        items.push(fill(t, env.palette.get(Role::Faint), t.h / 2.0));
        let from = if self.line.trims { x(self.line.from) } else { t.x };
        let to = if self.line.trims {
            x(self.line.to)
        } else {
            x(self.line.now)
        };
        items.push(fill(Rect::new(from, t.y, (to - from).max(0.0), t.h), accent, t.h / 2.0));
        let middle = t.y + t.h / 2.0;
        if self.line.trims {
            for (what, ms) in [(Held::From, self.line.from), (Held::To, self.line.to)] {
                let r = Rect::new(
                    x(ms) - HANDLE * k / 2.0,
                    middle - HANDLE * k * 1.5,
                    HANDLE * k,
                    HANDLE * k * 3.0,
                );
                items.push(fill(r, accent, HANDLE * k / 2.0));
                if self.line.near == Some(what) {
                    items.push(Item::Outline {
                        rect: r,
                        color: env.palette.get(Role::Fg),
                        width: 2.0 * k,
                        radius: HANDLE * k / 2.0,
                        dashed: false,
                    });
                }
            }
        }
        let knob = KNOB * k;
        items.push(Item::Oval {
            rect: Rect::new(x(self.line.now) - knob / 2.0, middle - knob / 2.0, knob, knob),
            fill: Some(env.palette.get(Role::Fg)),
            line: None,
        });
        items.extend(self.stage.over(env, self.asking, !self.menu && !self.asking));
        items
    }

    pub fn on(&mut self, env: &Env, m: Msg) -> (Option<isize>, Option<Want>) {
        let p = msg::point(m.lparam);
        if !self.line.is_held() {
            match self.stage.on(env, m) {
                Hit::Not => {}
                Hit::Held => return (Some(0), None),
                Hit::Redraw => {
                    self.draw(env);
                    return (Some(0), None);
                }
                Hit::Do(a) => {
                    let want = self.act(env, a);
                    return (Some(0), want);
                }
            }
        }
        let mut want = None;
        match m.id {
            msg::MOUSEMOVE => {
                if self.line.drag(self.share_at(p.0)) {
                    self.go();
                    self.draw(env);
                }
            }
            msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => {
                if self.asking {
                    return (Some(0), None);
                }
                if std::mem::take(&mut self.menu) {
                    self.draw(env);
                } else if self.on_track(p) {
                    self.stage.window.capture_mouse(true);
                    let reach = REACH * self.k() / self.track().w;
                    self.line.press(self.share_at(p.0), reach);
                    self.go();
                    self.draw(env);
                } else if !self.stage.on_strip(p) {
                    want = self.act(env, Do::Play);
                }
            }
            msg::LBUTTONUP => {
                self.stage.window.capture_mouse(false);
                self.line.release();
            }
            msg::MOUSEWHEEL => {
                self.louder(msg::wheel(m.wparam).signum());
                self.draw(env);
            }
            msg::TIMER if m.wparam == TIMER_FRAME => self.frame(env),
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                let (taken, w) = self.key(env, m.wparam);
                if !taken {
                    return (None, None);
                }
                want = w;
            }
            msg::DROPFILES => want = handover::dropped(m).map(Want::Open),
            msg::CLOSE => want = self.close(env),
            _ => return (None, None),
        }
        (Some(0), want)
    }

    /// The timer: the next picture, and where it is.
    fn frame(&mut self, env: &Env) {
        let playing = self.is_playing();
        if playing {
            let at = self.film.as_ref().map_or(0, Film::at_ms);
            if self.line.runs(at) {
                self.play(false);
                self.line.now = self.line.to;
            }
        }
        self.draw(env);
        if !self.is_playing() && !self.waits {
            self.stage.window.kill_timer(TIMER_FRAME);
        }
    }

    fn louder(&mut self, steps: i32) {
        self.loud = ((self.loud + steps as f32 * LOUDER).clamp(0.0, 1.0) * 10.0).round() / 10.0;
        self.muted = false;
        self.sound();
    }

    fn key(&mut self, env: &Env, key: usize) -> (bool, Option<Want>) {
        let (shift, ctrl) = (msgloop::shift_held(), msgloop::ctrl_held());
        let letter = |c| key == vk::letter(c);
        if !ctrl {
            // In the trimmer Tab also goes to the handles, before the buttons.
            match self.stage.key(key, shift) {
                Hit::Do(a) => return (true, self.act(env, a)),
                Hit::Redraw => {
                    self.draw(env);
                    return (true, None);
                }
                Hit::Held => return (true, None),
                Hit::Not => {}
            }
        }
        let act = match () {
            () if ctrl && letter('n') => Do::New(What::Picture),
            () if ctrl && letter('r') => Do::New(What::Video),
            () if ctrl && letter('o') => Do::OpenFile,
            () if ctrl && letter('w') => return (true, self.close(env)),
            () if ctrl && letter('s') => Do::Save,
            () if ctrl && letter('c') => Do::Copy,
            () if ctrl && letter('e') => Do::Trim,
            () if ctrl && letter('g') => Do::Gif,
            () if ctrl && letter('z') && self.before.is_some() => Do::TrimUndo,
            () if letter('m') => Do::Mute,
            () if key == vk::SPACE => Do::Play,
            () if key == vk::RETURN && self.line.trims => Do::TrimDone,
            () if key == vk::ESCAPE => {
                self.escape();
                self.draw(env);
                return (true, None);
            }
            () => {
                let steps = if self.line.trims { TRIM_STEPS } else { STEPS };
                let step = steps[if ctrl { 0 } else { 1 + usize::from(shift) }];
                match key {
                    vk::LEFT => self.line.nudge(-step),
                    vk::RIGHT => self.line.nudge(step),
                    vk::HOME => self.line.nudge(-(self.line.length as i64)),
                    vk::END => self.line.nudge(self.line.length as i64),
                    vk::UP | vk::DOWN if self.line.trims => self.line.next(),
                    vk::UP => self.louder(1),
                    vk::DOWN => self.louder(-1),
                    _ => return (false, None),
                }
                if !matches!(key, vk::UP | vk::DOWN) {
                    self.go();
                }
                self.draw(env);
                return (true, None);
            }
        };
        (true, self.act(env, act))
    }

    fn escape(&mut self) {
        if self.asking {
            self.asking = false;
        } else if self.menu {
            self.menu = false;
        } else if self.gif.is_some() {
            self.end_gif();
        } else if self.line.trims {
            self.stop_cutting();
            self.line.trim(false);
        }
    }

    fn act(&mut self, env: &Env, a: Do) -> Option<Want> {
        let menu = std::mem::take(&mut self.menu);
        let want = self.do_it(env, a, menu);
        self.draw(env);
        want
    }

    fn do_it(&mut self, env: &Env, a: Do, menu: bool) -> Option<Want> {
        match a {
            Do::New(what) => {
                self.play(false);
                return Some(Want::New(what));
            }
            Do::OpenFile => return Some(Want::Pick),
            Do::Settings => return Some(Want::Settings),
            Do::Menu => self.menu = !menu,
            Do::Stay => self.asking = false,
            Do::Drop => return Some(Want::Close),
            Do::SaveAndClose => {
                self.asking = false;
                return match self.save(env) {
                    Some(true) => Some(Want::Close),
                    Some(false) => Some(Want::Say("cap-not-saved")),
                    None => None,
                };
            }
            Do::Save => {
                if self.save(env) == Some(false) {
                    return Some(Want::Say("cap-not-saved"));
                }
            }
            Do::Copy => return Some(copied(&self.file)),
            Do::Share => {
                let title = name(&self.file);
                if let Err(e) = handover::share(self.stage.window.hwnd(), &self.file, &title) {
                    tracing::warn!(error = %e, "share sheet not shown");
                    return Some(Want::Say("cap-not-shared"));
                }
            }
            Do::Clipchamp => {
                self.play(false);
                return Some(Want::Give(self.file.clone()));
            }
            Do::Folder => {
                self.play(false);
                if let Err(e) = kabuk_win::shellitems::show_in_folder(&self.file) {
                    tracing::warn!(error = %e, "folder not opened");
                    return Some(Want::Say("cap-not-opened"));
                }
            }
            Do::Play => self.play(!self.is_playing()),
            Do::Mute => {
                self.muted = !self.muted;
                self.sound();
            }
            Do::Loud(by) => self.louder(by),
            Do::Trim => {
                self.stop_cutting();
                self.end_gif();
                self.line.trim(!self.line.trims);
                self.line.near = self.line.trims.then_some(Held::From);
            }
            Do::TrimDone => {
                if !self.line.is_shorter() || self.cutting.is_some() {
                    return None;
                }
                self.play(false);
                let to = keep::temporary_file(env, "cap-file-video", keep::VIDEO)?;
                let stop = Arc::<AtomicBool>::default();
                self.cutting = Some(stop.clone());
                return Some(Want::Make(Work {
                    film: self.file.clone(),
                    to,
                    part: (self.line.from, self.line.to),
                    gif: None,
                    stop,
                }));
            }
            Do::TrimUndo => {
                let before = self.before.take()?;
                return Some(Want::Show(before));
            }
            Do::Gif if self.gif.is_some() => self.end_gif(),
            Do::Gif => return self.make_gif(env, Quality::Low),
            Do::Quality(q) => return self.make_gif(env, q),
            Do::GifSave | Do::GifCopy => {
                let (file, _) = self.gif.as_ref()?.file.clone()?;
                if a == Do::GifCopy {
                    return Some(copied(&file));
                }
                return match keep::save_file_as(env, &file, "cap-files-gif", keep::GIF)? {
                    Ok(_) => Some(Want::Say("cap-done-saved")),
                    Err(e) => {
                        tracing::warn!(error = %e, "GIF not saved");
                        Some(Want::Say("cap-not-saved"))
                    }
                };
            }
        }
        None
    }

    fn make_gif(&mut self, env: &Env, quality: Quality) -> Option<Want> {
        self.end_gif();
        let to = keep::temporary_file(env, "cap-file-video", keep::GIF)?;
        let stop = Arc::<AtomicBool>::default();
        self.gif = Some(GifMade {
            quality,
            share: 0.0,
            file: None,
            stop: stop.clone(),
        });
        Some(Want::Make(Work {
            film: self.file.clone(),
            to,
            part: (0, self.line.length),
            gif: Some(quality),
            stop,
        }))
    }

    fn end_gif(&mut self) {
        if let Some(g) = self.gif.take() {
            g.stop.store(true, Ordering::Relaxed);
        }
    }

    fn stop_cutting(&mut self) {
        if let Some(stop) = self.cutting.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// How far the GIF is.
    pub fn progress(&mut self, env: &Env, stop: &Arc<AtomicBool>, share: f32) {
        if let Some(g) = self.gif.as_mut().filter(|g| Arc::ptr_eq(&g.stop, stop)) {
            g.share = share;
            self.draw(env);
        }
    }

    /// What was asked to be made is there, or not.
    pub fn made(&mut self, env: &Env, work: &Work, done: bool) -> Option<Want> {
        let mut want = None;
        if self.cutting.as_ref().is_some_and(|s| Arc::ptr_eq(s, &work.stop)) {
            self.cutting = None;
            want = Some(if done {
                // The first one is the one to go back to, however often it is trimmed.
                self.before.get_or_insert_with(|| self.file.clone());
                Want::Show(work.to.clone())
            } else {
                Want::Say("cap-not-trimmed")
            });
        }
        if let Some(g) = self.gif.as_mut().filter(|g| Arc::ptr_eq(&g.stop, &work.stop)) {
            let size = std::fs::metadata(&work.to).map(|m| m.len()).ok().filter(|_| done);
            match size {
                Some(n) => g.file = Some((work.to.clone(), n)),
                None => {
                    self.gif = None;
                    want = Some(Want::Say("cap-not-made"));
                }
            }
        }
        self.draw(env);
        want
    }

    /// Shows another state of the same film: trimmed, or as it was.
    pub fn show(&mut self, env: &Env, file: PathBuf, tell: Tell) -> std::io::Result<()> {
        self.film = None;
        self.film = Some(Film::open(&file, tell)?);
        self.kept = self.before.is_none() && keep::is_kept(&file);
        self.stage.window.set_title(&title(env, &file));
        (self.file, self.line, self.waits) = (file, Timeline::default(), true);
        self.draw(env);
        Ok(())
    }

    /// `None` when the user changed their mind.
    fn save(&mut self, env: &Env) -> Option<bool> {
        match keep::save_file_as(env, &self.file, "cap-files-videos", keep::VIDEO)? {
            Ok(_) => {
                self.kept = true;
                Some(true)
            }
            Err(e) => {
                tracing::warn!(error = %e, "film not saved");
                Some(false)
            }
        }
    }

    /// Closes, or asks first.
    fn close(&mut self, env: &Env) -> Option<Want> {
        self.play(false);
        if self.kept || !env.config.capture.ask_videos || self.film.is_none() {
            return Some(Want::Close);
        }
        self.asking = true;
        self.draw(env);
        None
    }

    /// Nothing is heard or made any more.
    pub fn end(&mut self, env: &Env) {
        self.stage.window.kill_timer(TIMER_FRAME);
        self.stop_cutting();
        self.end_gif();
        self.film = None;
        env.gpu.images.forget([self.key]);
    }
}

fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn title(env: &Env, file: &Path) -> String {
    format!("{} · {}", name(file), env.tr("cap-title"))
}

fn copied(file: &Path) -> Want {
    match kabuk_win::clipboard::set_files(&[file]) {
        Ok(()) => Want::Say("cap-done-copied"),
        Err(e) => {
            tracing::warn!(error = %e, "file not copied");
            Want::Say("cap-not-copied")
        }
    }
}
