//! A scrolling capture (PLAN M24): the wheel is turned over the chosen area and what
//! comes into view is joined into one long picture. Esc, taking the mouse out of the area,
//! or the end of the content ends it.

use std::time::{Duration, Instant};

use kabuk_snip::picture::Picture;
use kabuk_snip::select::Area;
use kabuk_snip::stitch::{is_resting, Step, Stitch};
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
/// How long the content must stand still to be done gliding, and how long it is waited for
/// at most.
const CALM: Duration = Duration::from_millis(120);
const LONGEST: Duration = Duration::from_millis(2000);
/// How long a program is given to answer the wheel before nothing new is taken for the end,
/// and the screen to give its first picture.
const ANSWERS: Duration = Duration::from_millis(600);
const FIRST: Duration = Duration::from_secs(2);
/// How many times nothing new may come before it is the end.
const ENDS: u32 = 2;
/// How many pictures in a row may not fit, each after a shorter turn than the one before.
const TRIES: u32 = 3;
/// How far a wheel's notch is taken to scroll until it is known, in DIPs, and the share of the area's height
/// scrolled at once: the rest is what the pictures are joined by.
const NOTCH: f32 = 120.0;
const SHARE: f32 = 0.5;
/// Notches turned at once at most.
const MOST: i32 = 20;
/// How long the hand that chose the area may go on moving: the mouse is put back meanwhile.
const HAND: Duration = Duration::from_millis(1000);
const EDGE: f32 = 16.0;
const TEXT: f32 = 14.0;

pub struct Scroll {
    popup: Popup<()>,
    monitor: Monitor,
    area: Area,
    watch: Watch,
    opened: Instant,
    turned: Instant,
    pace: Pace,
    stitch: Option<Stitch>,
    last: Option<Picture>,
    /// Since when the content stands still.
    calm: Instant,
    nothing: u32,
    lost: u32,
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
            calm: Instant::now(),
            nothing: 0,
            lost: 0,
            notches: pace.notches(area.h),
            pace,
            watch,
            opened: Instant::now(),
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

    fn rows(&self) -> u32 {
        self.stitch.as_ref().map_or(0, Stitch::rows)
    }

    pub fn draw(&mut self, env: &Env) {
        let rows = self.rows();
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
        let mouse = Mouse::of(self.area, msgloop::mouse_at(), self.opened.elapsed());
        if mouse == Mouse::Settling {
            msgloop::move_mouse(self.middle());
        }
        if mouse == Mouse::Left || input::escape_pressed() {
            tracing::info!(?mouse, rows = self.rows(), "scrolling stopped");
            return true;
        }
        let part = Area {
            x: self.area.x - self.monitor.rect.left,
            y: self.area.y - self.monitor.rect.top,
            ..self.area
        };
        let seen = self.watch.newest().and_then(|p| p.cut(part));
        if let Some(p) = seen {
            if !self.last.as_ref().is_some_and(|l| is_resting(l, &p)) {
                self.calm = Instant::now();
            }
            self.last = Some(p);
        }
        let Some(p) = &self.last else {
            return self.turned.elapsed() >= FIRST;
        };
        let moved = self.stitch.as_ref().is_none_or(|s| s.has_moved(p));
        if !is_done(self.turned.elapsed(), self.calm.elapsed(), moved) {
            return false;
        }
        let p = p.clone();
        match &mut self.stitch {
            None => self.stitch = Some(Stitch::new(p)),
            Some(s) => {
                let step = s.add(p);
                let rows = s.rows();
                tracing::debug!(?step, rows, notches = self.notches, "scrolled");
                match step {
                    Step::Added(new) => {
                        (self.nothing, self.lost) = (0, 0);
                        if !self.back {
                            self.pace.learn(new, self.notches);
                            self.notches = self.pace.notches(self.area.h);
                        }
                    }
                    // Back where the last picture was taken, after a jump too far.
                    Step::Still if self.back => {}
                    Step::Still => self.nothing += 1,
                    Step::Lost => {
                        self.lost += 1;
                        self.back = true;
                        self.turn(self.notches);
                        self.notches = (self.notches / 2).max(1);
                        let over = self.lost >= TRIES;
                        if over {
                            tracing::info!(rows, "scrolled pictures do not fit together");
                        }
                        return over;
                    }
                    Step::Full => return true,
                }
            }
        }
        self.back = false;
        if self.nothing >= ENDS {
            tracing::info!(rows = self.rows(), "scrolled to the end");
            return true;
        }
        self.draw(env);
        self.turn(-self.notches);
        false
    }

    /// Turned over the middle, wherever in the area the mouse went meanwhile.
    fn turn(&mut self, notches: i32) {
        msgloop::move_mouse(self.middle());
        input::turn_wheel(notches);
        self.turned = Instant::now();
    }

    pub fn finish(&mut self) -> Option<Picture> {
        self.popup.window.hide();
        // Stopped before the first picture was at rest: that one is it.
        self.stitch.take().map(Stitch::finish).or_else(|| self.last.take())
    }
}

/// Whether the program is done with the turn of the wheel `turned` ago: its content stands
/// still for `calm`, and `moved` or had the time to.
fn is_done(turned: Duration, calm: Duration, moved: bool) -> bool {
    turned >= LONGEST || (calm >= CALM && (moved || turned >= ANSWERS))
}

/// Where the mouse is while the area scrolls under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mouse {
    Inside,
    /// Still on its way from choosing the area.
    Settling,
    /// Taken out of the area to stop.
    Left,
}

impl Mouse {
    fn of(area: Area, at: (i32, i32), since: Duration) -> Mouse {
        match area.holds(at) {
            true => Mouse::Inside,
            false if since < HAND => Mouse::Settling,
            false => Mouse::Left,
        }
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
    //! scrolls by a pixel, a hand that still moves after the area was
    //! chosen, a page that glides, answers late or never stands still.
    use super::*;

    #[test]
    fn a_page_that_glides_or_answers_late_is_waited_for() {
        let ms = Duration::from_millis;
        assert!(is_done(ms(200), ms(130), true));
        assert!(!is_done(ms(200), ms(40), true), "still gliding");
        assert!(!is_done(ms(200), ms(200), false), "not answered yet");
        assert!(is_done(ms(600), ms(600), false), "the end");
        assert!(is_done(ms(2000), ms(0), true), "it never stands still");
    }

    #[test]
    fn a_hand_that_still_moves_does_not_stop_it() {
        let area = Area::new(100, 100, 400, 300);
        let at = |x, ms| Mouse::of(area, (x, 250), Duration::from_millis(ms));
        assert_eq!(at(340, 40), Mouse::Inside);
        assert_eq!(at(340, 5000), Mouse::Inside, "moving inside the area is no stop");
        assert_eq!(at(560, 40), Mouse::Settling);
        assert_eq!(at(560, 5000), Mouse::Left);
    }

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
