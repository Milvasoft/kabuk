//! A recording under way (PLAN M24): the countdown, the outline of what is recorded and
//! the bar that pauses, mutes, stops or throws it away. None of these is in the film.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kabuk_snip::select::Area;
use kabuk_theme::Color;
use kabuk_ui::geom::{Insets, Rect, Scale};
use kabuk_ui::node::Role;
use kabuk_ui::render::{Item, WindowSurface};
use kabuk_win::capture::Source;
use kabuk_win::msgloop::{msg, vk, Msg, PxRect, Window};
use kabuk_win::record::{Event, Plan, Recording, Sound};
use kabuk_win::shell::Monitor;
use kabuk_win::window::Hwnd;

use crate::env::Env;
use crate::popup::{Out, Popup};
use crate::screen::Sounds;
use crate::ui::{divider, group, panel, words, Look};

/// The outline's window: a second start of a recording finds the first by it.
pub const CLASS: &str = "Kabuk.Capture.Recording";
/// Posted to that window: end the recording and keep it.
pub const MSG_END: u32 = msg::APP + 3;
/// Seconds counted before the recording starts.
pub const COUNT: u32 = 3;
/// How often the bar looks at the clock.
pub const TICK: Duration = Duration::from_millis(250);
/// The outline's thickness and the bar's distance from the area, in DIPs.
const LINE: f32 = 3.0;
const GAP: f32 = 10.0;
const DIGIT: f32 = 72.0;
const TIME: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Pause,
    Microphone,
    Sound,
    Stop,
    Discard,
}

/// What is recorded.
pub struct Scene {
    pub source: Source,
    /// The part of the monitor, in its own pixels.
    pub part: Option<Area>,
    /// Where it is on the desktop.
    pub area: Area,
    pub monitor: Monitor,
}

/// How long the film is.
#[derive(Default)]
struct Clock {
    before: Duration,
    since: Option<Instant>,
}

impl Clock {
    fn run(&mut self, on: bool, now: Instant) {
        self.before = self.length(now);
        self.since = on.then_some(now);
    }

    fn length(&self, now: Instant) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s))
    }
}

pub struct Recorder {
    pub bar: Popup<Do>,
    digit: Option<Popup<()>>,
    outline: Window,
    surface: WindowSurface,
    scene: Scene,
    sounds: Sounds,
    microphone: Option<String>,
    file: PathBuf,
    /// Seconds until it starts.
    count: u32,
    recording: Option<Recording>,
    clock: Clock,
    paused: bool,
    shown: String,
}

impl Recorder {
    pub fn open(
        env: &Env,
        (scene, (sounds, microphone), file): (Scene, (Sounds, Option<String>), PathBuf),
        on_bar: impl Fn(Msg) -> Option<isize> + 'static,
        on_outline: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Recorder> {
        let k = Scale::from_dpi(scene.monitor.dpi).0;
        let title = env.tr("cap-video");
        let line = (LINE * k).ceil() as i32;
        let r = outside(scene.area, line);
        let outline = Window::input_surface(CLASS, &title, r, on_outline)?;
        outline.hide_from_captures();
        outline.pass_input();
        let surface = WindowSurface::new(&env.gpu, outline.hwnd().0 as isize, r.w as u32, r.h as u32)
            .map_err(std::io::Error::other)?;
        let work = scene.monitor.work_area;
        let work = Area::new(work.left, work.top, work.right - work.left, work.bottom - work.top);
        let (area, gap) = (scene.area, (GAP * k) as i32);
        let bar = Popup::open(
            env,
            title.clone(),
            &scene.monitor,
            move |s| beside(area, work, s, gap),
            on_bar,
        )?;
        let digit = Popup::open(
            env,
            title,
            &scene.monitor,
            move |(w, h)| (area.x + (area.w - w) / 2, area.y + (area.h - h) / 2),
            |_| None,
        )?;
        digit.window.pass_input();
        let mut r = Recorder {
            bar,
            digit: Some(digit),
            outline,
            surface,
            scene,
            sounds,
            microphone,
            file,
            count: COUNT,
            recording: None,
            clock: Clock::default(),
            paused: false,
            shown: String::new(),
        };
        r.draw_outline(env);
        r.outline.show();
        r.draw(env);
        r.bar.window.show();
        Ok(r)
    }

    /// A tick of the timer: every second while counting, then every [`TICK`]. `true`
    /// when the counting is over and it is to be started.
    pub fn tick(&mut self, env: &Env) -> bool {
        if self.count > 0 {
            self.count -= 1;
            if self.count == 0 {
                if let Some(d) = self.digit.take() {
                    d.window.hide();
                }
            }
            self.draw(env);
            return self.count == 0;
        }
        self.follow(env);
        if self.time() != self.shown {
            self.draw(env);
        }
        false
    }

    pub fn is_counting(&self) -> bool {
        self.count > 0
    }

    pub fn start(&mut self, env: &Env, tell: impl Fn(Event) + Send + 'static) -> std::io::Result<()> {
        let plan = Plan {
            source: self.scene.source,
            area: self.scene.part,
            pointer: self.sounds.pointer,
            hdr: env.config.capture.hdr,
            microphone: self.sounds.microphone,
            microphone_id: self.microphone.clone(),
            system_sound: self.sounds.system,
            file: self.file.clone(),
        };
        self.recording = Some(Recording::start(plan, tell)?);
        Ok(())
    }

    /// The first picture is in the film.
    pub fn started(&mut self, env: &Env) {
        self.clock.run(!self.paused, Instant::now());
        self.draw(env);
    }

    pub fn sound_lost(&mut self, env: &Env, which: Sound) {
        match which {
            Sound::Microphone => self.sounds.microphone = false,
            Sound::System => self.sounds.system = false,
        }
        self.draw(env);
    }

    /// A message of the bar; `Some(keep)` when it is to end.
    pub fn on(&mut self, env: &Env, m: Msg) -> (Option<isize>, Option<bool>) {
        let a = match self.bar.on(m) {
            Out::Do(a) => a,
            Out::Redraw => {
                self.draw(env);
                return (Some(0), None);
            }
            Out::Nothing if m.id == msg::KEYDOWN => match m.wparam {
                k if k == vk::letter('m') => Do::Microphone,
                vk::ESCAPE if self.is_counting() => Do::Discard,
                vk::SPACE => Do::Pause,
                _ => return (None, None),
            },
            Out::Nothing => return (None, None),
        };
        let end = match a {
            Do::Stop | Do::Discard => Some(a == Do::Stop && !self.is_counting()),
            _ => {
                self.change(a);
                self.draw(env);
                None
            }
        };
        (Some(0), end)
    }

    fn change(&mut self, a: Do) {
        let r = self.recording.as_ref();
        match a {
            Do::Pause if r.is_some() => {
                self.paused = !self.paused;
                self.clock.run(!self.paused, Instant::now());
                r.iter().for_each(|r| r.pause(self.paused));
            }
            Do::Microphone => {
                self.sounds.microphone ^= true;
                r.iter()
                    .for_each(|r| r.sound(Sound::Microphone, self.sounds.microphone));
            }
            Do::Sound => {
                self.sounds.system ^= true;
                r.iter().for_each(|r| r.sound(Sound::System, self.sounds.system));
            }
            _ => {}
        }
    }

    /// Ends it; the recording tells when the file is whole. `false` when there was none.
    pub fn end(&self, keep: bool) -> bool {
        self.bar.window.hide();
        self.outline.hide();
        self.digit.iter().for_each(|d| d.window.hide());
        match &self.recording {
            Some(r) if keep => r.stop(),
            Some(r) => r.discard(),
            None => return false,
        }
        true
    }

    fn time(&self) -> String {
        let s = self.clock.length(Instant::now()).as_secs();
        clock_text(s)
    }

    /// Takes the look in use; the recording goes on.
    pub fn dress(&mut self, env: &Env) {
        self.draw_outline(env);
        self.draw(env);
    }

    pub fn draw(&mut self, env: &Env) {
        let size = DIGIT * env.text_scale;
        if let Some(d) = &mut self.digit {
            let text = self.count.to_string();
            d.draw(env, |_| {
                panel(
                    &env.style,
                    words(&text, Role::Fg, size, 600).padding(Insets::symmetric(24.0, 0.0)),
                )
            });
            d.window.show();
        }
        let counting = self.is_counting();
        let (time, sounds, paused) = (self.time(), self.sounds, self.paused);
        self.bar.draw(env, |c| {
            let mut one = |a, icon, tip: &str, on| {
                let look = Look {
                    icon: Some(icon),
                    tip: env.tr(tip),
                    on,
                    ..Look::default()
                };
                c.button(a, look)
            };
            let mut row = Vec::new();
            if !counting {
                row.push(one(Do::Stop, "stop", "cap-stop", false));
                row.push(match paused {
                    true => one(Do::Pause, "play", "cap-resume", true),
                    false => one(Do::Pause, "pause", "cap-pause", false),
                });
            }
            row.push(
                words(
                    &time,
                    if paused { Role::Dim } else { Role::Fg },
                    TIME * env.text_scale,
                    600,
                )
                .padding(Insets::symmetric(10.0, 0.0)),
            );
            row.push(divider());
            let mic = if sounds.microphone { "mic" } else { "mic-off" };
            row.push(one(Do::Microphone, mic, "cap-microphone", sounds.microphone));
            let sound = if sounds.system { "vol" } else { "vol-off" };
            row.push(one(Do::Sound, sound, "cap-sound", sounds.system));
            row.push(divider());
            row.push(one(
                Do::Discard,
                if counting { "x" } else { "trash" },
                "cap-discard",
                false,
            ));
            panel(&env.style, group(row))
        });
        self.shown = time;
    }

    /// The outline goes with the window that is recorded.
    fn follow(&mut self, env: &Env) {
        let Source::Window(w) = self.scene.source else { return };
        let Some(r) = w.frame_rect() else { return };
        let area = Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        if area != self.scene.area && area.w > 0 && area.h > 0 {
            self.scene.area = area;
            self.draw_outline(env);
        }
    }

    fn draw_outline(&mut self, env: &Env) {
        let k = Scale::from_dpi(self.scene.monitor.dpi).0;
        let line = (LINE * k).ceil();
        let r = outside(self.scene.area, line as i32);
        self.outline.set_rect(r);
        let item = Item::Outline {
            rect: Rect::new(0.0, 0.0, r.w as f32, r.h as f32),
            color: Color {
                a: 1.0,
                ..env.palette.get(Role::Accent)
            },
            width: line,
            radius: 0.0,
            dashed: false,
        };
        let drawn = self
            .surface
            .resize(&env.gpu, r.w as u32, r.h as u32)
            .and_then(|()| self.surface.draw_board(&env.gpu, &[item]))
            .and_then(|()| env.gpu.commit());
        if let Err(e) = drawn {
            tracing::warn!(error = %e, "outline not drawn");
        }
    }
}

/// The recording of another copy of this program, to be ended by [`MSG_END`].
pub fn elsewhere() -> Option<Hwnd> {
    crate::app::elsewhere(CLASS)
}

fn outside(a: Area, line: i32) -> PxRect {
    PxRect {
        x: a.x - line,
        y: a.y - line,
        w: a.w + 2 * line,
        h: a.h + 2 * line,
    }
}

/// Where a bar of `size` goes: under the area, over it, or inside at its lower edge when
/// neither has room; always within the work area.
fn beside(area: Area, work: Area, (w, h): (i32, i32), gap: i32) -> (i32, i32) {
    let under = area.bottom() + gap;
    let over = area.y - gap - h;
    let y = if under + h <= work.bottom() {
        under
    } else if over >= work.y {
        over
    } else {
        area.bottom() - gap - h
    };
    let within = |v: i32, from: i32, to: i32| v.min(to).max(from);
    (
        within(area.x + (area.w - w) / 2, work.x, work.right() - w),
        within(y, work.y, work.bottom() - h),
    )
}

/// `0:07`, `12:30`, `1:02:03`.
pub fn clock_text(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a whole monitor, an area at the lower or the left edge, a pause, a
    //! film of more than an hour.
    use super::*;

    #[test]
    fn the_bar_keeps_out_of_the_area_when_it_can() {
        let work = Area::new(0, 0, 1000, 900);
        let at = |a| beside(a, work, (200, 50), 10);
        assert_eq!(at(Area::new(400, 100, 300, 300)), (450, 410));
        assert_eq!(at(Area::new(400, 500, 300, 380)), (450, 440), "over it");
        assert_eq!(at(Area::new(0, 0, 1000, 1000)), (400, 850), "inside, over the taskbar");
        assert_eq!(at(Area::new(0, 100, 50, 50)), (0, 160), "at the edge");
    }

    #[test]
    fn a_pause_is_not_counted() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut c = Clock::default();
        assert_eq!(c.length(at(5)), Duration::ZERO);
        c.run(true, t);
        c.run(false, at(4));
        assert_eq!(c.length(at(9)), Duration::from_secs(4));
        c.run(true, at(10));
        assert_eq!(c.length(at(13)), Duration::from_secs(7));
    }

    #[test]
    fn times_are_read_at_a_glance() {
        assert_eq!(clock_text(7), "0:07");
        assert_eq!(clock_text(750), "12:30");
        assert_eq!(clock_text(3723), "1:02:03");
    }
}
