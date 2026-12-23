//! A scrolling capture (PLAN M24): the wheel is turned over the chosen area and what
//! comes into view is joined into one long picture. Moving the mouse, Esc, or the end of
//! the content ends it.

use std::time::{Duration, Instant};

use kabuk_snip::picture::Picture;
use kabuk_snip::select::Area;
use kabuk_snip::stitch::{Step, Stitch};
use kabuk_ui::geom::Insets;
use kabuk_ui::node::Role;
use kabuk_win::capture::Watch;
use kabuk_win::input;
use kabuk_win::msgloop::{self, Msg};
use kabuk_win::shell::Monitor;

use crate::env::Env;
use crate::popup::Popup;
use crate::ui::{panel, words};

pub const TICK: Duration = Duration::from_millis(40);
/// Pictures looked at while the content still moves, before one is taken as it is.
const SETTLES: u32 = 30;
/// How long a program is given to answer the wheel, and the screen to give its first
/// picture.
const ANSWERS: Duration = Duration::from_millis(120);
const FIRST: Duration = Duration::from_secs(2);
/// How many times nothing new may come before it is the end.
const ENDS: u32 = 3;
/// How far a wheel's notch is taken to scroll until it is known, in DIPs, and the share of the area's height
/// scrolled at once: the rest is what the pictures are joined by.
const NOTCH: f32 = 120.0;
const SHARE: f32 = 0.5;
/// Notches turned at once at most.
const MOST: i32 = 20;
/// How far the mouse may be from where it was put before it counts as the user's.
const NUDGE: i32 = 12;
const EDGE: f32 = 16.0;
const TEXT: f32 = 14.0;

pub struct Scroll {
    popup: Popup<()>,
    monitor: Monitor,
    area: Area,
    watch: Watch,
    turned: Instant,
    pace: Pace,
    stitch: Option<Stitch>,
    last: Option<Picture>,
    moving: u32,
    nothing: u32,
    notches: i32,
    /// The last picture jumped too far and the content was scrolled back.
    back: bool,
}

impl Scroll {
    pub fn open(
        env: &Env,
        monitor: Monitor,
        area: Area,
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Scroll> {
        let watch = Watch::start(&monitor, env.config.capture.hdr)?;
        let k = monitor.dpi as f32 / kabuk_ui::geom::Scale::BASE_DPI;
        let work = monitor.work_area;
        let popup = Popup::open(
            env,
            env.tr("cap-scroll"),
            &monitor,
            move |(w, _)| ((work.left + work.right - w) / 2, work.top + (EDGE * k) as i32),
            handler,
        )?;
        popup.window.pass_input();
        let pace = Pace::of(NOTCH * k);
        let mut s = Scroll {
            popup,
            monitor,
            area,
            stitch: None,
            last: None,
            moving: 0,
            nothing: 0,
            notches: pace.notches(area.h),
            pace,
            watch,
            turned: Instant::now(),
            back: false,
        };
        // An Esc from before does not end it.
        let _ = input::escape_pressed();
        msgloop::move_mouse(s.middle());
        s.draw(env);
        s.popup.window.show();
        Ok(s)
    }

    fn middle(&self) -> (i32, i32) {
        (self.area.x + self.area.w / 2, self.area.y + self.area.h / 2)
    }

    pub fn draw(&mut self, env: &Env) {
        let rows = self.stitch.as_ref().map_or(0, Stitch::rows);
        let text = env.tr_args("cap-scrolling", &[("n", rows.into())]);
        self.popup.draw(env, |_| {
            panel(
                &env.style,
                words(&text, Role::Fg, TEXT * env.text_scale, 500).padding(Insets::symmetric(10.0, 8.0)),
            )
        });
    }

    /// Looks, and scrolls once more when the content rests; `true` when it is over.
    pub fn tick(&mut self, env: &Env) -> bool {
        let (at, to) = (msgloop::mouse_at(), self.middle());
        let moved = (at.0 - to.0).abs().max((at.1 - to.1).abs()) > NUDGE;
        if moved || input::escape_pressed() {
            return true;
        }
        let part = Area {
            x: self.area.x - self.monitor.rect.left,
            y: self.area.y - self.monitor.rect.top,
            ..self.area
        };
        let seen = self.watch.newest().and_then(|p| p.cut(part));
        let changed = seen.is_some() && seen != self.last;
        if seen.is_some() {
            self.last = seen;
        }
        // A page that glides is waited for, and one that is slow to answer the wheel.
        if changed && self.moving < SETTLES {
            self.moving += 1;
            return false;
        }
        if self.turned.elapsed() < ANSWERS {
            return false;
        }
        let Some(p) = self.last.clone() else {
            return self.turned.elapsed() >= FIRST;
        };
        self.moving = 0;
        match &mut self.stitch {
            None => self.stitch = Some(Stitch::new(p)),
            Some(s) => {
                let step = s.add(p);
                tracing::debug!(?step, rows = s.rows(), notches = self.notches, "scrolled");
                match step {
                    Step::Added(rows) => {
                        self.nothing = 0;
                        if !self.back {
                            self.pace.learn(rows, self.notches);
                            self.notches = self.pace.notches(self.area.h);
                        }
                    }
                    // Back where the last picture was taken, after a jump too far.
                    Step::Still if self.back => {}
                    Step::Still => self.nothing += 1,
                    Step::Lost => {
                        self.nothing += 1;
                        self.back = true;
                        self.turn(self.notches);
                        self.notches = (self.notches / 2).max(1);
                        return self.nothing >= ENDS;
                    }
                    Step::Full => return true,
                }
            }
        }
        self.back = false;
        if self.nothing >= ENDS {
            return true;
        }
        self.draw(env);
        self.turn(-self.notches);
        false
    }

    fn turn(&mut self, notches: i32) {
        input::turn_wheel(notches);
        self.turned = Instant::now();
    }

    pub fn finish(&mut self) -> Option<Picture> {
        self.popup.window.hide();
        self.stitch.take().map(Stitch::finish)
    }
}

/// How many pixels a notch of the wheel scrolls. A program has its own idea of it, which
/// shows with the first step.
struct Pace {
    rows: f32,
    known: bool,
}

impl Pace {
    fn of(rows: f32) -> Pace {
        Pace { rows, known: false }
    }

    /// `rows` came with `notches`. The last step of a page is short, so only a longer way
    /// than was thought counts, or the first one.
    fn learn(&mut self, rows: u32, notches: i32) {
        let seen = rows as f32 / notches.max(1) as f32;
        self.rows = if self.known { self.rows.max(seen) } else { seen };
        self.known = true;
    }

    /// How many notches an area `h` pixels high is scrolled at once.
    fn notches(&self, h: i32) -> i32 {
        ((h as f32 * SHARE / self.rows.max(1.0)) as i32).clamp(1, MOST)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: an area lower than a notch, a page's short last step, a program that
    //! scrolls by a pixel.
    use super::*;

    #[test]
    fn half_of_the_area_is_scrolled_at_once() {
        assert_eq!(Pace::of(120.0).notches(1000), 4);
        assert_eq!(Pace::of(240.0).notches(1000), 2);
        assert_eq!(Pace::of(120.0).notches(60), 1);
    }

    #[test]
    fn a_programs_own_pace_is_learned() {
        let mut p = Pace::of(180.0);
        assert_eq!(p.notches(600), 1);
        p.learn(60, 1);
        assert_eq!(p.notches(600), 5);
        p.learn(10, 5);
        assert_eq!(p.notches(600), 5, "the end of the page says nothing");
        p.learn(500, 5);
        assert_eq!(p.notches(600), 3);
        let mut slow = Pace::of(120.0);
        slow.learn(1, 1);
        assert_eq!(slow.notches(2000), MOST);
    }
}
