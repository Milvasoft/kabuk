//! How Kabuk's own surfaces come and go (SPEC §8.19, ARCHITECTURE §7): a pose (opacity
//! and scale) eased out over a time, run by DirectComposition on the compositor so the
//! thread draws nothing while it plays. An animation that is interrupted starts the next
//! one from where it is, so it always settles in the right end state. Pure.

use std::time::{Duration, Instant};

/// How much moves (`appearance.animations`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Full,
    /// Opacity only: nothing changes size or place.
    Reduced,
    Off,
}

impl Level {
    /// The level in force: the setting, off while Windows' "Animation effects" is off or
    /// a game is full screen (SPEC §2.4).
    pub fn effective(setting: Level, windows_animates: bool, game_mode: bool) -> Level {
        if !windows_animates || game_mode {
            Level::Off
        } else {
            setting
        }
    }
}

/// One segment of a composition animation: `value(t) = constant + linear·t +
/// quadratic·t² + cubic·t³`, `t` in seconds from the segment's start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub constant: f32,
    pub linear: f32,
    pub quadratic: f32,
    pub cubic: f32,
}

impl Cubic {
    pub fn at(&self, t: f32) -> f32 {
        self.constant + t * (self.linear + t * (self.quadratic + t * self.cubic))
    }
}

/// The cubic ease-out from `from` to `to` over `seconds`: `1 − (1 − u)³` with
/// `u = t / seconds`, which starts fast and lands without a bounce.
pub fn ease_out(from: f32, to: f32, seconds: f32) -> Cubic {
    let d = to - from;
    let s = seconds.max(f32::EPSILON);
    Cubic {
        constant: from,
        linear: 3.0 * d / s,
        quadratic: -3.0 * d / (s * s),
        cubic: d / (s * s * s),
    }
}

/// [`ease_out`] that goes past `to` and comes back to it (the "back" ease): `spring` 0 is
/// the plain ease-out, and [`overshoot`] says how far past it goes. One cubic, so the
/// compositor plays it in a single segment.
pub fn ease_back(from: f32, to: f32, seconds: f32, spring: f32) -> Cubic {
    let d = to - from;
    let s = seconds.max(f32::EPSILON);
    Cubic {
        constant: from,
        linear: (3.0 + spring) * d / s,
        quadratic: -(3.0 + 2.0 * spring) * d / (s * s),
        cubic: (1.0 + spring) * d / (s * s * s),
    }
}

/// How far past its end [`ease_back`] goes, as a share of the whole way.
pub fn overshoot(spring: f32) -> f32 {
    4.0 * spring.powi(3) / (27.0 * (1.0 + spring).powi(2))
}

/// What a surface looks like at a moment: its opacity, its scale about its centre and
/// how far below its place it is (DIPs; negative is above).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    pub scale: f32,
    pub y: f32,
}

impl Pose {
    pub const SHOWN: Pose = Pose {
        opacity: 1.0,
        scale: 1.0,
        y: 0.0,
    };
}

/// A move from one pose to another; `seconds` 0 is a jump. With a `spring` its size and
/// place go a little past the end and settle back ([`ease_back`]); its opacity never does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub from: Pose,
    pub to: Pose,
    pub seconds: f32,
    pub spring: f32,
}

impl Transition {
    pub fn opacity(&self) -> Cubic {
        ease_out(self.from.opacity, self.to.opacity, self.seconds)
    }

    pub fn scale(&self) -> Cubic {
        ease_back(self.from.scale, self.to.scale, self.seconds, self.spring)
    }

    pub fn y(&self) -> Cubic {
        ease_back(self.from.y, self.to.y, self.seconds, self.spring)
    }

    /// The pose `t` seconds after the start; the end pose from `seconds` on.
    pub fn at(&self, t: f32) -> Pose {
        if t >= self.seconds {
            return self.to;
        }
        let t = t.max(0.0);
        Pose {
            opacity: self.opacity().at(t),
            scale: self.scale().at(t),
            y: self.y().at(t),
        }
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f32(self.seconds.max(0.0))
    }
}

/// How a kind of surface comes and goes: the pose it is hidden in, the time it takes to
/// come and how much it springs into place. It goes in [`LEAVE_SHARE`] of the time, without
/// a spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrance {
    pub hidden: Pose,
    pub seconds: f32,
    pub spring: f32,
}

/// What is on its way out is no longer looked at: it takes this share of the time it came in.
pub const LEAVE_SHARE: f32 = 0.6;

impl Entrance {
    /// The hidden pose and time at `level`: opacity only when reduced, nothing when off.
    pub fn at(&self, level: Level) -> (Pose, f32) {
        match level {
            Level::Full => (self.hidden, self.seconds),
            Level::Reduced => (
                Pose {
                    opacity: self.hidden.opacity,
                    ..Pose::SHOWN
                },
                self.seconds,
            ),
            Level::Off => (self.hidden, 0.0),
        }
    }

    /// The room (DIPs above, below) the surface's window needs besides its content, so
    /// neither the slide nor its spring past the end is cut off by the window's edge.
    pub fn room(&self) -> (f32, f32) {
        let y = self.hidden.y;
        let past = (y.abs() * overshoot(self.spring)).ceil();
        if y < 0.0 {
            (-y, past)
        } else {
            (past, y)
        }
    }
}

// Kabuk's motion rule (DECISIONS D116): what the user opened moves enough to be seen, in
// 200-420 ms, and is ready to use from its first frame; what goes, goes sooner. Only small
// things and what slides in from an edge spring past their end. (The design page's own rule,
// 120-220 ms and nothing over 8 px, was too quiet: a user saw no motion at all.)

/// A change of look, mode or active workspace blends the old picture into the new one
/// ("mod değişimi yumuşak bir geçişle olur"; the design's `.ws` changes in .25 s, kept
/// a little under it), in seconds.
pub const BLEND: f32 = 0.22;

/// Other programs' windows moving to new places (ARCHITECTURE §7), in seconds.
pub const WINDOW_MOVE: f32 = 0.28;
/// A window pouring into its icon on the bar or back out (the genie, seconds): about
/// as long as macOS's.
pub const WINDOW_GENIE: f32 = 0.45;

/// An auto-hiding bar sliding onto the screen or off it (seconds), as quick as a menu.
pub const BAR_SLIDE: f32 = 0.24;

/// A bar or dock that was just made comes in from its edge over this time (seconds).
pub const BAR_ENTER: f32 = 0.42;

/// How a bar or dock comes in: from `away` (DIPs; negative is up) towards its place; one at
/// the side of the monitor (`away` 0) fades in.
pub fn bar_entrance(away: f32) -> Entrance {
    Entrance {
        hidden: Pose {
            opacity: 0.0,
            scale: 1.0,
            y: away,
        },
        seconds: BAR_ENTER,
        spring: 0.0,
    }
}

/// The overview's windows flying from their places into their cells and back (seconds).
pub const OVERVIEW_FLY: f32 = 0.32;

/// The overview's sheet: it fades in without growing, so the windows' live pictures flying
/// over it stay where they are drawn.
pub const OVERVIEW: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 1.0,
        y: 0.0,
    },
    seconds: OVERVIEW_FLY,
    spring: 0.0,
};

/// How far a notice slides (DIPs).
pub const NOTICE_SLIDE: f32 = 30.0;

/// A notice at the top of the screen: it slides down into place, springing a little.
pub const NOTICE: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 1.0,
        y: -NOTICE_SLIDE,
    },
    seconds: 0.38,
    spring: 1.2,
};

/// The volume OSD at the bottom: it slides up into place.
pub const OSD: Entrance = Entrance {
    hidden: Pose {
        y: NOTICE_SLIDE,
        ..NOTICE.hidden
    },
    ..NOTICE
};

/// The launcher, menus, panels and tooltips: they grow out of where they were opened
/// ([`pivot`]) as they fade in. No spring: the window is as large as its content, and what
/// goes past it would be cut off.
pub const MENU: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 0.9,
        y: 0.0,
    },
    seconds: 0.26,
    spring: 0.0,
};

/// A popup with live pictures of windows over it, which Windows draws and which do not grow
/// with it: `tileIn`'s `scale(.985)`, too little for the two to come apart.
pub const PREVIEW: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 0.985,
        y: 0.0,
    },
    seconds: 0.2,
    spring: 0.0,
};

/// The light under the mouse on the bar: it grows to its part's size, a little past it.
pub const LIGHT: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 0.7,
        y: 0.0,
    },
    seconds: 0.28,
    spring: 1.6,
};
/// The size of the light while its part is pressed.
pub const LIGHT_PRESSED: f32 = 0.86;
/// How strong the light is, at rest and pressed (of the text's colour).
pub const LIGHT_OPACITY: f32 = 0.11;
pub const LIGHT_OPACITY_PRESSED: f32 = 0.2;

/// How near to a popup's border (DIPs) the mouse has to be for the popup to grow from it.
pub const PIVOT_NEAR: f32 = 120.0;

/// Where in a popup of `w` by `h` it grows from, as shares of its size: the point of its
/// border nearest to the mouse at (`x`, `y`) (from the popup's corner), so a menu comes out
/// of the button it belongs to; the middle when the mouse is not `near`.
pub fn pivot((w, h): (f32, f32), (x, y): (f32, f32), near: f32) -> (f32, f32) {
    const MIDDLE: (f32, f32) = (0.5, 0.5);
    if w <= 0.0 || h <= 0.0 {
        return MIDDLE;
    }
    let (cx, cy) = (x.clamp(0.0, w), y.clamp(0.0, h));
    let out = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    let deep = cx.min(w - cx).min(cy).min(h - cy);
    if out > near || deep > near {
        return MIDDLE;
    }
    (cx / w, cy / h)
}

/// The grid of every app (DECISIONS D56): its icons come in from a little larger as they
/// fade in, as macOS's Launchpad, and go back out the same way.
pub const APP_GRID: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 1.14,
        y: 0.0,
    },
    seconds: 0.32,
    spring: 0.0,
};

/// The app grid's blurred wallpaper under it: it only fades.
pub const APP_GRID_BACKDROP: Entrance = Entrance {
    hidden: Pose {
        opacity: 0.0,
        scale: 1.0,
        y: 0.0,
    },
    ..APP_GRID
};

/// A page of the app grid sliding in from the side, or back when a swipe falls short
/// (seconds).
pub const PAGE_SLIDE: f32 = 0.32;

/// A value following its target on a damped spring, stepped frame by frame: retargeted
/// on the way it keeps its speed, so a change of mind bends the motion instead of
/// restarting it (Damla's island, DECISIONS D99).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    stiffness: f32,
    damping: f32,
}

/// Longest step of a spring's integration (seconds): a late frame is cut up, so it stays
/// stable however long the frame took.
const SPRING_STEP: f32 = 1.0 / 240.0;
/// How near, and how slow, counts as arrived.
const SPRING_NEAR: f32 = 0.02;
const SPRING_SLOW: f32 = 0.2;

impl Spring {
    /// A spring at rest at `value`.
    pub fn at(value: f32, stiffness: f32, damping: f32) -> Spring {
        Spring {
            value,
            velocity: 0.0,
            target: value,
            stiffness,
            damping,
        }
    }

    /// Moves on by `dt` seconds; once it has arrived it stays exactly on its target.
    pub fn step(&mut self, dt: f32) {
        let mut left = dt.max(0.0);
        while left > 0.0 {
            let h = left.min(SPRING_STEP);
            let accel = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if (self.value - self.target).abs() < SPRING_NEAR && self.velocity.abs() < SPRING_SLOW {
            self.snap();
        }
    }

    /// Jumps to its target.
    pub fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
    }

    pub fn settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }
}

/// The transitions started on one surface, so the next starts from where the last is.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    last: Transition,
    started: Instant,
}

impl Motion {
    /// A surface at rest in `pose`.
    pub fn at_rest(pose: Pose, now: Instant) -> Motion {
        Motion {
            last: Transition {
                from: pose,
                to: pose,
                seconds: 0.0,
                spring: 0.0,
            },
            started: now,
        }
    }

    /// The pose at `now`.
    pub fn pose(&self, now: Instant) -> Pose {
        self.last.at(now.saturating_duration_since(self.started).as_secs_f32())
    }

    /// Where the surface is headed.
    pub fn target(&self) -> Pose {
        self.last.to
    }

    /// When the last transition ends.
    pub fn ends(&self) -> Instant {
        self.started + self.last.duration()
    }

    /// Starts towards `to` from the pose at `now`. The time is shortened by the share of
    /// the opacity's way (0 to 1) already behind, so a half-faded surface fades back in
    /// half the time; a change of scale or place alone takes the whole time.
    pub fn towards(&mut self, to: Pose, seconds: f32, now: Instant) -> Transition {
        self.springing(to, seconds, 0.0, now)
    }

    /// [`Motion::towards`] with a `spring` past the end.
    pub fn springing(&mut self, to: Pose, seconds: f32, spring: f32, now: Instant) -> Transition {
        let from = self.pose(now);
        let share = if from.opacity != to.opacity {
            (to.opacity - from.opacity).abs().min(1.0)
        } else if from.scale != to.scale || from.y != to.y {
            1.0
        } else {
            0.0
        };
        let t = Transition {
            from,
            to,
            seconds: seconds * share,
            spring,
        };
        self.last = t;
        self.started = now;
        t
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: the ease lands exactly on its end without overshoot, the springing one
    //! goes as far past it as said and lands too, a zero time is a jump, a reversed
    //! animation starts where the other stopped, a popup away from the mouse grows from its
    //! middle, and the levels.
    use super::*;

    const HIDDEN: Pose = Pose {
        opacity: 0.0,
        scale: 0.985,
        y: -8.0,
    };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_spring_arrives_exactly_and_stays() {
        let mut s = Spring::at(0.0, 420.0, 30.0);
        s.target = 100.0;
        let mut most = 0.0f32;
        for _ in 0..600 {
            s.step(1.0 / 60.0);
            most = most.max(s.value);
        }
        assert!(s.settled() && s.value == 100.0, "{s:?}");
        assert!(most > 100.0 && most < 112.0, "overshoot {most}");
    }

    #[test]
    fn a_spring_keeps_its_speed_when_retargeted_and_survives_a_late_frame() {
        let mut s = Spring::at(0.0, 420.0, 30.0);
        s.target = 100.0;
        s.step(0.05);
        let speed = s.velocity;
        s.target = 0.0;
        assert_eq!(s.velocity, speed);
        s.step(0.002);
        assert!(s.value > 0.0 && s.velocity > 0.0, "{s:?}");
        s.target = 50.0;
        s.step(5.0);
        assert!((s.value - 50.0).abs() < 0.1, "{s:?}");
    }

    #[test]
    fn the_ease_starts_and_lands_on_its_values_without_overshoot() {
        for (from, to, s) in [(0.0, 1.0, 0.3), (1.0, 0.0, 0.18), (0.985, 1.0, 0.3), (12.0, -4.0, 1.2)] {
            let c = ease_out(from, to, s);
            assert!(close(c.at(0.0), from));
            assert!(
                (c.at(s) - to).abs() < 1e-4 * (to - from).abs().max(1.0),
                "{from}→{to}: {}",
                c.at(s)
            );
            // f32 rounding, relative to the way.
            let slack = 1e-5 * (to - from) * (to - from);
            let mut last = from;
            for i in 1..=100 {
                let v = c.at(s * i as f32 / 100.0);
                // Monotonic towards the end, never past it.
                assert!((v - last) * (to - from) >= -slack, "{from}→{to} step {i}");
                assert!((v - to) * (from - to) >= -slack, "{from}→{to} step {i}");
                last = v;
            }
        }
        // Ease-out: more than half the way in the first quarter of the time.
        assert!(ease_out(0.0, 1.0, 1.0).at(0.25) > 0.5);
    }

    #[test]
    fn a_spring_ease_goes_as_far_past_its_end_as_it_says_and_lands() {
        assert_eq!(ease_back(3.0, 9.0, 0.4, 0.0), ease_out(3.0, 9.0, 0.4));
        assert_eq!(overshoot(0.0), 0.0);
        for (from, to, spring) in [(-30.0, 0.0, 1.2), (0.7, 1.0, 1.6), (4.0, -2.0, 0.5)] {
            let c = ease_back(from, to, 0.4, spring);
            let way: f32 = to - from;
            assert!(close(c.at(0.0), from));
            assert!((c.at(0.4) - to).abs() < 1e-3, "{from}→{to}: {}", c.at(0.4));
            let past = (0..=400)
                .map(|i| (c.at(i as f32 / 1000.0) - to) / way)
                .fold(f32::MIN, f32::max);
            assert!((past - overshoot(spring)).abs() < 1e-3, "{past} past, spring {spring}");
        }
        // Only size and place spring: an opacity over 1 means nothing.
        let t = Transition {
            from: HIDDEN,
            to: Pose::SHOWN,
            seconds: 0.4,
            spring: 1.6,
        };
        assert!((0..=400).all(|i| t.at(i as f32 / 1000.0).opacity <= 1.0 + 1e-5));
        assert!((0..=400).any(|i| t.at(i as f32 / 1000.0).scale > 1.0));
    }

    #[test]
    fn a_popup_grows_from_the_mouse_beside_it_or_from_its_middle() {
        let size = (200.0, 100.0);
        // The button above it, the menu at the mouse, a bar at its left.
        assert_eq!(pivot(size, (50.0, -20.0), 120.0), (0.25, 0.0));
        assert_eq!(pivot(size, (0.0, 0.0), 120.0), (0.0, 0.0));
        assert_eq!(pivot(size, (-30.0, 50.0), 120.0), (0.0, 0.5));
        // Opened with a key while the mouse is elsewhere, or deep inside a large card.
        assert_eq!(pivot(size, (900.0, 50.0), 120.0), (0.5, 0.5));
        assert_eq!(pivot((800.0, 600.0), (380.0, 290.0), 120.0), (0.5, 0.5));
        assert_eq!(pivot((0.0, 0.0), (5.0, 5.0), 120.0), (0.5, 0.5));
    }

    #[test]
    fn a_transition_holds_its_end_and_a_zero_time_jumps() {
        let t = Transition {
            from: HIDDEN,
            to: Pose::SHOWN,
            seconds: 0.3,
            spring: 0.0,
        };
        assert_eq!(t.at(-1.0), HIDDEN);
        assert_eq!(t.at(0.3), Pose::SHOWN);
        assert_eq!(t.at(5.0), Pose::SHOWN);
        let jump = Transition { seconds: 0.0, ..t };
        assert_eq!(jump.at(0.0), Pose::SHOWN);
        assert_eq!(jump.duration(), Duration::ZERO);
    }

    #[test]
    fn an_interrupted_animation_goes_back_from_where_it_is() {
        let t0 = Instant::now();
        let mut m = Motion::at_rest(HIDDEN, t0);
        let enter = m.towards(Pose::SHOWN, 0.3, t0);
        assert_eq!(enter.from, HIDDEN);
        assert!(close(enter.seconds, 0.3));
        // Halfway in, the surface is asked to leave.
        let mid = t0 + Duration::from_millis(150);
        let seen = m.pose(mid);
        assert!(seen.opacity > 0.5 && seen.opacity < 1.0);
        let exit = m.towards(HIDDEN, 0.3, mid);
        assert_eq!(exit.from, seen);
        assert_eq!(exit.to, HIDDEN);
        // Less of the way is left, so it takes less time; it ends hidden.
        assert!(exit.seconds < 0.3 && exit.seconds > 0.0);
        assert_eq!(m.pose(mid + exit.duration()), HIDDEN);
        assert_eq!(m.target(), HIDDEN);
        assert_eq!(m.ends(), mid + exit.duration());
        // Asked to show again at rest: already there, so nothing is left to run.
        let mut shown = Motion::at_rest(Pose::SHOWN, t0);
        assert_eq!(shown.towards(Pose::SHOWN, 0.3, t0).seconds, 0.0);
    }

    #[test]
    fn the_presets_follow_the_motion_rule() {
        for e in [NOTICE, OSD, MENU, PREVIEW, LIGHT, bar_entrance(-40.0)] {
            assert!((0.2..=0.42).contains(&e.seconds), "{e:?}");
            assert_eq!(e.hidden.opacity, 0.0);
        }
        for s in [WINDOW_MOVE, BLEND, BAR_SLIDE, OVERVIEW_FLY] {
            assert!((0.2..=0.42).contains(&s), "{s}");
        }
        // A notice above slides down, the OSD below slides up; the launcher grows.
        const { assert!(NOTICE.hidden.y < 0.0 && OSD.hidden.y > 0.0) };
        assert_eq!(NOTICE.hidden.y.abs(), NOTICE_SLIDE);
        const { assert!(MENU.hidden.scale < 1.0 && MENU.hidden.y == 0.0) };
        // Room on the side it slides in from and for the spring on the other; none for the
        // launcher, which therefore does not spring.
        assert_eq!(NOTICE.room(), (NOTICE_SLIDE, 2.0));
        assert_eq!(OSD.room(), (2.0, NOTICE_SLIDE));
        assert_eq!((MENU.room(), MENU.spring), ((0.0, 0.0), 0.0));
    }

    /// The app grid follows the rule too: its icons shrink into place as they fade in
    /// (macOS's Launchpad), its wallpaper only fades, and its pages slide as quickly.
    #[test]
    fn the_app_grid_follows_the_motion_rule() {
        for e in [APP_GRID, APP_GRID_BACKDROP] {
            assert!((0.2..=0.42).contains(&e.seconds), "{e:?}");
            assert_eq!(e.hidden.opacity, 0.0);
            assert_eq!(e.room(), (0.0, 0.0));
        }
        assert!((0.2..=0.42).contains(&PAGE_SLIDE));
        const { assert!(APP_GRID.hidden.scale > 1.0 && APP_GRID_BACKDROP.hidden.scale == 1.0) };
    }

    #[test]
    fn levels_reduce_and_turn_off() {
        let e = Entrance {
            hidden: HIDDEN,
            seconds: 0.3,
            spring: 0.0,
        };
        assert_eq!(e.at(Level::Full), (HIDDEN, 0.3));
        let (pose, s) = e.at(Level::Reduced);
        assert_eq!((pose.opacity, pose.scale, pose.y, s), (0.0, 1.0, 0.0, 0.3));
        assert_eq!(e.at(Level::Off).1, 0.0);
        assert_eq!(Level::effective(Level::Full, true, false), Level::Full);
        assert_eq!(Level::effective(Level::Reduced, true, false), Level::Reduced);
        assert_eq!(Level::effective(Level::Full, false, false), Level::Off);
        assert_eq!(Level::effective(Level::Full, true, true), Level::Off);
    }
}
