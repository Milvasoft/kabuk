//! Which moments of a recording become a GIF's frames.

/// The longest GIF, in milliseconds; of a longer recording the first part is taken.
pub const LONGEST_MS: u64 = 30_000;
/// GIF times are counted in hundredths of a second.
const TICK_MS: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Low,
    High,
}

impl Quality {
    pub fn per_second(self) -> u64 {
        match self {
            Quality::Low => 12,
            Quality::High => 24,
        }
    }

    /// The longest side of the picture; a larger one is made smaller.
    pub fn longest_side(self) -> u32 {
        match self {
            Quality::Low => 960,
            Quality::High => 1920,
        }
    }

    pub fn size(self, (w, h): (u32, u32)) -> (u32, u32) {
        let long = w.max(h).max(1);
        let to = self.longest_side().min(long);
        let fit = |v: u32| ((u64::from(v) * u64::from(to) + u64::from(long) / 2) / u64::from(long)).max(1) as u32;
        (fit(w), fit(h))
    }
}

/// A frame: the moment of the recording it shows, and for how many hundredths it stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub at_ms: u64,
    pub hundredths: u16,
}

/// The frames of `[from, to)`. Hundredths do not divide evenly by 12 or 24, so each frame
/// ends at the hundredth nearest its true end and the GIF stays as long as the recording.
pub fn plan(from_ms: u64, to_ms: u64, quality: Quality) -> Vec<Frame> {
    let length = to_ms.saturating_sub(from_ms).min(LONGEST_MS);
    let rate = quality.per_second();
    let count = (length * rate).div_ceil(1000);
    let end = |n: u64| (n * 1000 / rate).min(length) / TICK_MS;
    (0..count)
        .map(|n| Frame {
            at_ms: from_ms + n * 1000 / rate,
            hundredths: (end(n + 1) - end(n)).max(1) as u16,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Edge cases: nothing recorded, an end before the start, a recording over the limit,
    //! a picture already small enough and one with a side that would round to nothing.
    use super::*;

    #[test]
    fn a_gif_is_as_long_as_what_it_shows() {
        for q in [Quality::Low, Quality::High] {
            let p = plan(500, 5500, q);
            assert_eq!(p.len() as u64, 5 * q.per_second());
            assert_eq!(p[0].at_ms, 500);
            assert_eq!(p.iter().map(|f| u64::from(f.hundredths)).sum::<u64>(), 500);
        }
    }

    #[test]
    fn a_long_recording_gives_its_first_thirty_seconds() {
        let p = plan(0, 90_000, Quality::Low);
        assert_eq!(p.len(), 360);
        assert!(p.iter().all(|f| f.at_ms < LONGEST_MS));
        assert!(plan(0, 0, Quality::Low).is_empty());
        assert!(plan(9, 3, Quality::High).is_empty());
    }

    #[test]
    fn a_large_picture_is_made_smaller_in_its_own_shape() {
        assert_eq!(Quality::High.size((3840, 2160)), (1920, 1080));
        assert_eq!(Quality::Low.size((400, 300)), (400, 300));
        assert_eq!(Quality::Low.size((9600, 1)), (960, 1));
    }
}
