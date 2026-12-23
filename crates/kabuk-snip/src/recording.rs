//! A recording's time and sound: moments of the computer's clock become moments of the
//! film, pauses left out, and what the microphone and the computer sound like at each
//! moment is mixed into one track. Times are in hundreds of nanoseconds, as Windows
//! counts them.

use crate::select::Area;

/// A second.
pub const SECOND: i64 = 10_000_000;
/// The sound track: samples a second, of two channels.
pub const RATE: i64 = 48_000;
pub const CHANNELS: usize = 2;
/// A packet this near the end of the one before it follows it without a gap: packets'
/// times waver, and a gap of a few samples is heard as a click.
const WAVER: i64 = RATE / 100;

/// When the film runs.
#[derive(Clone, Debug)]
pub struct Timeline {
    started: i64,
    /// Pauses, each from when to when; the last may still go on.
    pauses: Vec<(i64, Option<i64>)>,
}

impl Timeline {
    pub fn from(now: i64) -> Timeline {
        Timeline {
            started: now,
            pauses: Vec::new(),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pauses.last().is_some_and(|p| p.1.is_none())
    }

    pub fn pause(&mut self, now: i64) {
        if !self.is_paused() {
            self.pauses.push((now, None));
        }
    }

    pub fn resume(&mut self, now: i64) {
        if let Some((from, to @ None)) = self.pauses.last_mut() {
            *to = Some(now.max(*from));
        }
    }

    /// The film's moment at `at`; `None` before it started and during a pause.
    pub fn film(&self, at: i64) -> Option<i64> {
        if at < self.started {
            return None;
        }
        let mut out = 0;
        for (from, to) in &self.pauses {
            if at < *from {
                break;
            }
            match to {
                Some(to) if at >= *to => out += to - from,
                _ => return None,
            }
        }
        Some(at - self.started - out)
    }

    /// How long the film is at `now`.
    pub fn length(&self, now: i64) -> i64 {
        let held = self
            .pauses
            .last()
            .filter(|p| p.1.is_none())
            .map_or(now, |p| p.0.min(now));
        // The moment a pause begins is not in it; the one before it is.
        self.film(held)
            .or_else(|| self.film(held - 1).map(|t| t + 1))
            .unwrap_or(0)
    }
}

/// The sample nearest to a moment.
fn frames(at: i64) -> i64 {
    (at * RATE + SECOND / 2) / SECOND
}

/// The film's sound as it is put together from its sources.
#[derive(Debug, Default)]
pub struct Mixer {
    /// Samples given out so far (per channel).
    out: i64,
    /// The sound after them, sources added up.
    ahead: Vec<f32>,
    /// Where each source's last packet ended.
    ends: Vec<i64>,
}

impl Mixer {
    pub fn new(sources: usize) -> Mixer {
        Mixer {
            ends: vec![i64::MIN / 2; sources],
            ..Default::default()
        }
    }

    /// `samples` (both channels in turn) of `source`, heard from the film's moment `at`.
    pub fn add(&mut self, source: usize, at: i64, samples: &[f32]) {
        let mut from = frames(at);
        let end = &mut self.ends[source];
        if (from - *end).abs() <= WAVER {
            from = *end;
        }
        *end = from + (samples.len() / CHANNELS) as i64;
        // What comes too late for its moment is gone.
        let late = usize::try_from(self.out - from).unwrap_or(0) * CHANNELS;
        let Some(samples) = samples.get(late..) else { return };
        let place = usize::try_from(from - self.out).unwrap_or(0) * CHANNELS;
        if self.ahead.len() < place + samples.len() {
            self.ahead.resize(place + samples.len(), 0.0);
        }
        self.ahead[place..].iter_mut().zip(samples).for_each(|(a, s)| *a += s);
    }

    /// The sound up to the film's moment `until`, silence where no source had any: where
    /// it begins (in the film's time) and its samples.
    pub fn take(&mut self, until: i64) -> Option<(i64, Vec<i16>)> {
        let count = usize::try_from(frames(until) - self.out).ok().filter(|&n| n > 0)?;
        let at = self.out * SECOND / RATE;
        let wanted = count * CHANNELS;
        if self.ahead.len() < wanted {
            self.ahead.resize(wanted, 0.0);
        }
        let samples = self
            .ahead
            .drain(..wanted)
            .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
            .collect();
        self.out += count as i64;
        Some((at, samples))
    }
}

/// The shortest side of a video, in pixels: H.264 encoders refuse sides of 32 and less.
pub const SHORTEST: u32 = 48;

/// The size a `w` × `h` area is recorded at: even sides, as video needs, no shorter than
/// [`SHORTEST`] and no longer than H.264 allows; its shape is kept.
pub fn video_size(w: u32, h: u32) -> (u32, u32) {
    const LARGEST: (u32, u32) = (4096, 2304);
    let by = (f64::from(LARGEST.0) / f64::from(w.max(1)))
        .min(f64::from(LARGEST.1) / f64::from(h.max(1)))
        .min(1.0);
    let even = |v: u32| ((f64::from(v) * by) as u32 & !1).max(SHORTEST);
    (even(w), even(h))
}

/// The `area` of a picture (`rows` of blue, green, red and a spare byte, `pitch` bytes from
/// one to the next, `content` large) as a video's picture of `size`, whose sides are even:
/// all the brightness, then blue and red for each 2 × 2 pixels (NV12, BT.709, 16 to 235).
/// What of the area lies outside the picture is black.
pub fn nv12(rows: &[u8], pitch: usize, content: (i32, i32), area: Area, size: (u32, u32)) -> Vec<u8> {
    const RED: f32 = 0.2126;
    const BLUE: f32 = 0.0722;
    const LIGHT: (f32, f32) = (16.0, 219.0 / 255.0);
    const TINT: (f32, f32) = (128.0, 224.0 / 255.0);
    let (w, h) = (size.0 as usize, size.1 as usize);
    // For each pixel the two of the area it lies between, and how near it is to the second.
    let between = |n: usize, from: i32| -> Vec<(i32, i32, f32)> {
        let step = from as f32 / n as f32;
        (0..n)
            .map(|i| {
                let at = ((i as f32 + 0.5) * step - 0.5).clamp(0.0, (from - 1).max(0) as f32);
                let first = at as i32;
                (first, (first + 1).min((from - 1).max(0)), at - at.floor())
            })
            .collect()
    };
    let (across, down) = (between(w, area.w), between(h, area.h));
    let pixel = |x: i32, y: i32| -> [f32; 3] {
        let (x, y) = (x + area.x, y + area.y);
        if x < 0 || y < 0 || x >= content.0 || y >= content.1 {
            return [0.0; 3];
        }
        match rows.get(y as usize * pitch + x as usize * 4..) {
            Some([b, g, r, ..]) => [f32::from(*b), f32::from(*g), f32::from(*r)],
            _ => [0.0; 3],
        }
    };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    let mut out = vec![0; w * h * 3 / 2];
    let (light, tints) = out.split_at_mut(w * h);
    let mut sums = vec![[0.0f32; 3]; w / 2];
    for (y, &(top, bottom, v)) in down.iter().enumerate() {
        for (x, &(left, right, u)) in across.iter().enumerate() {
            let mut c = pixel(left, top);
            if u > 0.0 {
                c = mix(c, pixel(right, top), u);
            }
            if v > 0.0 {
                let mut under = pixel(left, bottom);
                if u > 0.0 {
                    under = mix(under, pixel(right, bottom), u);
                }
                c = mix(c, under, v);
            }
            let l = c[0] * BLUE + c[1] * (1.0 - RED - BLUE) + c[2] * RED;
            light[y * w + x] = (LIGHT.0 + l * LIGHT.1).round() as u8;
            if let Some(s) = sums.get_mut(x / 2) {
                *s = [s[0] + c[0], s[1] + l, s[2] + c[2]];
            }
        }
        if y % 2 == 1 {
            let row = &mut tints[y / 2 * w..][..w];
            for (to, s) in row.chunks_exact_mut(2).zip(&mut sums) {
                let tint =
                    |c: f32, share: f32| (TINT.0 + (c - s[1]) / 4.0 / (2.0 * (1.0 - share)) * TINT.1).round() as u8;
                (to[0], to[1]) = (tint(s[0], BLUE), tint(s[2], RED));
                *s = [0.0; 3];
            }
        }
    }
    out
}

/// Bits a second for a video of this size and rate: enough for sharp text.
pub fn bitrate((w, h): (u32, u32), fps: u32) -> u32 {
    /// Bits for each pixel shown.
    const PER_PIXEL: f64 = 0.12;
    const RANGE: (f64, f64) = (1_500_000.0, 40_000_000.0);
    (f64::from(w) * f64::from(h) * f64::from(fps) * PER_PIXEL).clamp(RANGE.0, RANGE.1) as u32
}

#[cfg(test)]
mod tests {
    //! Edge cases: a moment before the start, in a pause and at its ends, pausing twice,
    //! resuming when not paused; packets that waver, come late, overlap, leave a gap; a
    //! screen wider than video can be, an area of one pixel.
    use super::*;

    /// Edge cases: each pure colour, a part of the picture with bytes between its rows, a
    /// part that reaches past it, a picture made smaller.
    #[test]
    fn pictures_take_the_videos_colours() {
        let of = |c: [u8; 3]| {
            let rows = [c[0], c[1], c[2], 0].repeat(4);
            let v = nv12(&rows, 8, (2, 2), Area::new(0, 0, 2, 2), (2, 2));
            assert!(v[..4].iter().all(|l| *l == v[0]), "{v:?}");
            [v[0], v[4], v[5]]
        };
        assert_eq!(of([0, 0, 0]), [16, 128, 128]);
        assert_eq!(of([255, 255, 255]), [235, 128, 128]);
        assert_eq!(of([0, 0, 255]), [63, 102, 240]);
        assert_eq!(of([0, 255, 0]), [173, 42, 26]);
        assert_eq!(of([255, 0, 0]), [32, 240, 118]);

        // 4 × 2, white in its last two columns, four bytes after each row.
        let row: Vec<u8> = [[0; 4], [0; 4], [255; 4], [255; 4], [9; 4]].concat();
        let rows = [row.clone(), row].concat();
        let light = |area, size: (u32, u32)| nv12(&rows, 20, (4, 2), area, size)[..size.0 as usize].to_vec();
        assert_eq!(light(Area::new(1, 0, 2, 2), (2, 2)), [16, 235]);
        assert_eq!(
            light(Area::new(2, 0, 4, 2), (4, 2)),
            [235, 235, 16, 16],
            "past its edge"
        );
        assert_eq!(light(Area::new(0, 0, 4, 2), (2, 2)), [16, 235], "smaller");
    }

    #[test]
    fn pauses_are_not_in_the_film() {
        let mut t = Timeline::from(100);
        assert_eq!((t.film(99), t.film(100), t.film(150)), (None, Some(0), Some(50)));
        t.resume(120);
        t.pause(200);
        t.pause(220);
        assert!(t.is_paused());
        assert_eq!((t.film(200), t.length(999)), (None, 100));
        t.resume(300);
        assert_eq!(
            (t.film(199), t.film(250), t.film(300), t.length(310)),
            (Some(99), None, Some(100), 110)
        );
        t.pause(400);
        t.resume(500);
        assert_eq!(t.film(600), Some(300));
    }

    fn packet(value: f32, frames: usize) -> Vec<f32> {
        vec![value; frames * CHANNELS]
    }

    fn at(frame: i64) -> i64 {
        frame * SECOND / RATE
    }

    #[test]
    fn sources_are_added_up_and_silence_fills_the_rest() {
        let mut m = Mixer::new(2);
        m.add(0, 0, &packet(0.25, 480));
        m.add(1, at(240), &packet(0.5, 480));
        let (from, s) = m.take(SECOND / 50).unwrap();
        assert_eq!((from, s.len()), (0, 960 * CHANNELS));
        let level = |frame: usize| (f32::from(s[frame * CHANNELS]) / f32::from(i16::MAX) * 100.0).round();
        assert_eq!([level(0), level(300), level(600), level(800)], [25.0, 75.0, 50.0, 0.0]);
        assert_eq!(m.take(SECOND / 50), None);
        assert_eq!(m.take(SECOND / 25).unwrap().0, SECOND / 50);
    }

    #[test]
    fn wavering_packets_leave_no_gap_and_late_ones_no_echo() {
        let mut m = Mixer::new(1);
        m.add(0, 0, &packet(0.5, 480));
        m.add(0, at(483), &packet(0.5, 480));
        assert!(m.take(at(960)).unwrap().1.iter().all(|&s| s > 16_000));
        m.add(0, at(0), &packet(0.5, 480));
        assert!(m.take(at(1200)).unwrap().1.iter().all(|&s| s == 0));
        assert!(m.take(at(4900)).is_some());
        // Farther from the last packet than they waver, so it stands at its own time.
        m.add(0, at(4800), &packet(9.0, 200));
        let s = m.take(at(5100)).unwrap().1;
        assert_eq!((s[0], s[100 * CHANNELS]), (i16::MAX, 0));
    }

    #[test]
    fn video_sizes_are_even_and_within_the_limit() {
        assert_eq!(video_size(1921, 1081), (1920, 1080));
        // A side of 32 and less fails with 0xC00D36B4 as the recording starts.
        assert_eq!(video_size(1, 1), (SHORTEST, SHORTEST));
        assert_eq!(video_size(4000, 20), (4000, SHORTEST));
        assert_eq!(video_size(5120, 1440), (4096, 1152));
        assert_eq!(video_size(1080, 3840).1, 2304);
        assert!(bitrate((1920, 1080), 30) > 5_000_000 && bitrate((4, 4), 30) == 1_500_000);
    }
}
