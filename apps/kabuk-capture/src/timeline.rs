//! Where a film is and which part of it is kept: the player's timeline. Pure.

/// The shortest part that can be kept, in ms.
pub const LEAST: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Now,
    From,
    To,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    pub length: u64,
    pub now: u64,
    /// The part between the handles.
    pub from: u64,
    pub to: u64,
    /// The handles are out.
    pub trims: bool,
    held: Option<Held>,
    /// What the keys move: what was held last.
    pub near: Option<Held>,
}

impl Timeline {
    pub fn of(length: u64) -> Timeline {
        Timeline {
            length,
            to: length,
            ..Timeline::default()
        }
    }

    pub fn trim(&mut self, on: bool) {
        (self.from, self.to, self.trims) = (0, self.length, on);
        (self.held, self.near) = (None, None);
    }

    /// Whether the handles leave something out.
    pub fn is_shorter(&self) -> bool {
        self.trims && (self.from > 0 || self.to < self.length)
    }

    /// How far along `ms` is, 0 to 1.
    pub fn share(&self, ms: u64) -> f32 {
        if self.length == 0 {
            return 0.0;
        }
        (ms.min(self.length) as f64 / self.length as f64) as f32
    }

    fn at(&self, share: f32) -> u64 {
        (f64::from(share.clamp(0.0, 1.0)) * self.length as f64).round() as u64
    }

    /// The mouse goes down at `share`; a handle within `reach` of it is taken, the place
    /// itself otherwise.
    pub fn press(&mut self, share: f32, reach: f32) {
        let off = |ms| (self.share(ms) - share).abs();
        let (from, to) = (off(self.from), off(self.to));
        let held = if !self.trims || from.min(to) > reach {
            Held::Now
        } else if from < to || (from == to && share > self.share(self.from)) {
            Held::From
        } else {
            Held::To
        };
        (self.held, self.near) = (Some(held), Some(held));
        if held == Held::Now {
            self.drag(share);
        }
    }

    /// Moves what is held; `true` when something is.
    pub fn drag(&mut self, share: f32) -> bool {
        let Some(held) = self.held else { return false };
        self.put(held, self.at(share));
        true
    }

    pub fn release(&mut self) -> bool {
        self.held.take().is_some()
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    fn put(&mut self, what: Held, ms: u64) {
        let ms = ms.min(self.length);
        let least = LEAST.min(self.length);
        match what {
            Held::Now => {}
            Held::From => self.from = ms.min(self.to.saturating_sub(least)),
            Held::To => self.to = ms.max(self.from + least).min(self.length),
        }
        // A handle shows the picture it stands on.
        self.now = match what {
            Held::Now => ms.clamp(self.from, self.to),
            Held::From => self.from,
            Held::To => self.to,
        };
    }

    /// Moves what the keys move by `ms`.
    pub fn nudge(&mut self, ms: i64) {
        let what = self.near.filter(|_| self.trims).unwrap_or(Held::Now);
        let at = match what {
            Held::Now => self.now,
            Held::From => self.from,
            Held::To => self.to,
        };
        self.put(what, at.saturating_add_signed(ms));
    }

    /// Tab between the handles and the place.
    pub fn next(&mut self) {
        self.near = Some(match self.near {
            Some(Held::From) => Held::To,
            Some(Held::To) => Held::Now,
            _ => Held::From,
        });
    }

    /// It plays and is at `ms` now; `true` when the part is over.
    pub fn runs(&mut self, ms: u64) -> bool {
        self.now = ms.min(self.length);
        self.trims && self.now >= self.to
    }

    /// Where playing begins: here, or at the start when it is at the end.
    pub fn start(&self) -> u64 {
        const END: u64 = 30;
        if self.now + END >= self.to || self.now < self.from {
            self.from
        } else {
            self.now
        }
    }
}

/// `0:07.250`: a moment as exact as it can be moved.
pub fn exact(ms: u64) -> String {
    format!("{}.{:03}", crate::recorder::clock_text(ms / 1000), ms % 1000)
}

/// A file's size as people read it.
pub fn bytes(n: u64) -> String {
    const STEP: f64 = 1024.0;
    let kb = n as f64 / STEP;
    if kb < STEP {
        format!("{:.0} KB", kb.ceil())
    } else {
        format!("{:.1} MB", kb / STEP)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: handles dragged past each other and past the ends, both at one place,
    //! a film without a length, keys past the ends, playing from the end.
    use super::*;

    fn trimmed() -> Timeline {
        let mut t = Timeline::of(10_000);
        t.trim(true);
        t
    }

    #[test]
    fn the_place_follows_the_mouse() {
        let mut t = Timeline::of(10_000);
        assert!(!t.drag(0.5), "nothing held");
        t.press(0.25, 0.01);
        assert_eq!(t.now, 2500);
        assert!(t.drag(2.0));
        assert_eq!(t.now, 10_000);
        assert!(t.release() && !t.release());
    }

    #[test]
    fn handles_never_cross() {
        let mut t = trimmed();
        t.press(0.0, 0.01);
        t.drag(0.4);
        t.release();
        assert_eq!((t.from, t.now), (4000, 4000));
        t.press(1.0, 0.01);
        t.drag(0.1);
        assert_eq!((t.from, t.to), (4000, 4100));
        t.release();
        t.press(0.4, 0.01);
        t.drag(0.9);
        assert_eq!(t.from, 4000);
        assert!(t.is_shorter());
        t.trim(false);
        assert!(!t.is_shorter());
    }

    #[test]
    fn the_place_stays_in_the_part() {
        let mut t = trimmed();
        t.press(0.0, 0.01);
        t.drag(0.4);
        t.release();
        t.press(0.2, 0.01);
        assert_eq!(t.now, 4000);
        assert_eq!(t.start(), 4000);
        t.now = 9_990;
        assert_eq!(t.start(), 4000, "from the start again");
        assert!(!t.runs(9_000));
        assert!(t.runs(10_000));
    }

    #[test]
    fn keys_move_what_was_held() {
        let mut t = trimmed();
        t.nudge(500);
        assert_eq!(t.now, 500);
        t.next();
        t.nudge(33);
        assert_eq!((t.from, t.now), (33, 33));
        t.nudge(-100);
        assert_eq!(t.from, 0);
        t.next();
        t.nudge(100);
        assert_eq!(t.to, 10_000);
        t.nudge(-1);
        assert_eq!((t.to, t.now), (9_999, 9_999));
    }

    #[test]
    fn a_film_without_a_length_is_no_trouble() {
        let mut t = Timeline::of(0);
        t.trim(true);
        t.press(0.5, 0.01);
        t.nudge(5);
        assert_eq!((t.from, t.to, t.now, t.share(9)), (0, 0, 0, 0.0));
    }

    #[test]
    fn moments_and_sizes_are_read() {
        assert_eq!(exact(61_007), "1:01.007");
        assert_eq!(bytes(10), "1 KB");
        assert_eq!(bytes(1_572_864), "1.5 MB");
    }
}
