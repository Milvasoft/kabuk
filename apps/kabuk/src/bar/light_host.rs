//! The light on the bar's part under the mouse (DECISIONS D116): it grows in where the mouse
//! comes to something to click, goes in while the button is held and springs back. The
//! compositor plays it; the bar is not drawn again for it.

use kabuk_ui::geom::Rect;
use kabuk_ui::motion::{self, Level};
use kabuk_ui::node::Layout;
use kabuk_ui::render::Gpu;

use super::{Bar, Look, Shared};
use crate::bar::view::hit;

/// Room (DIPs) the light has around its part, and what it keeps from the bar's borders.
const AROUND: f32 = 4.0;
const INSIDE: f32 = 3.0;
/// The most its corners are rounded, on a look with rounded corners.
const RADIUS: f32 = 9.0;
/// How long pressing it in, and letting it back, takes (seconds).
const PRESS: f32 = 0.09;
const RELEASE: f32 = 0.3;

/// The part under the light and where on the bar's window it is (DIPs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lit {
    part: (&'static str, u32),
    at: Rect,
}

/// Whether a part gets the light: what a click does something on, but the apps (they grow
/// themselves), what is as long as the bar has room for, and the corner that shows nothing.
fn takes_light(module: &str) -> bool {
    !matches!(module, hit::APP | hit::TITLE | hit::SHOW_DESKTOP | hit::EMPTY)
}

/// Where the light of `part` goes in a bar's window of `size`, whose content is at `origin`.
fn place(layout: &Layout, origin: (f32, f32), size: (f32, f32), part: (&'static str, u32)) -> Option<Rect> {
    let (r, _) = layout.hits.iter().rev().find(|(_, h)| (h.module, h.value) == part)?;
    let r = r.offset(origin.0, origin.1);
    let (x, right) = ((r.x - AROUND).max(INSIDE), (r.right() + AROUND).min(size.0 - INSIDE));
    let (y, bottom) = ((r.y - AROUND).max(INSIDE), (r.bottom() + AROUND).min(size.1 - INSIDE));
    (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
}

/// Puts the light of `bar` on `part`, or out; whether anything changed. The caller commits.
fn put(bar: &mut Bar, gpu: &Gpu, look: &Look, part: Option<(&'static str, u32)>, level: Level) -> bool {
    let size = (bar.scale.dips(bar.rect.w), bar.scale.dips(bar.rect.h));
    let now = part.and_then(|part| {
        let at = place(&bar.layout, (bar.origin.x, bar.origin.y), size, part)?;
        Some(Lit { part, at })
    });
    if now == bar.lit {
        return false;
    }
    // The same part somewhere else (the clock got wider): it is there at once.
    let moved = matches!((&now, &bar.lit), (Some(a), Some(b)) if a.part == b.part);
    let level = if moved { Level::Off } else { level };
    bar.lit = now;
    let Some(s) = bar.surface.as_mut() else { return false };
    let round = look.tokens.px("radius").unwrap_or(RADIUS).min(RADIUS);
    let at = now.map(|l| (l.at, round.min(l.at.w.min(l.at.h) / 2.0)));
    if let Err(e) = s.light(gpu, &look.palette, bar.scale, at, motion::LIGHT.at(level)) {
        tracing::warn!(error = %e, "the part under the mouse is not lit");
    }
    true
}

/// Keeps the light on its part after the bar was drawn again; whether it had to move.
pub(super) fn follow(bar: &mut Bar, gpu: &Gpu, look: &Look, level: Level) -> bool {
    match bar.lit {
        Some(l) => put(bar, gpu, look, Some(l.part), level),
        None => false,
    }
}

impl Shared {
    /// The mouse is on `part` of bar `index`, or on none of its parts.
    pub(super) fn light_part(&mut self, index: usize, part: Option<(&'static str, u32)>) {
        let part = part.filter(|(module, _)| takes_light(module));
        // Asked at every move of the mouse: nothing to do on the same part.
        if self.bars[index].lit.map(|l| l.part) == part {
            return;
        }
        let level = self.motion_level();
        if put(&mut self.bars[index], &self.gpu, &self.look, part, level) {
            let _ = self.gpu.commit();
        }
    }

    /// The left button went `down` on bar `index`, or up again.
    pub(super) fn press_part(&mut self, index: usize, down: bool) {
        let level = self.motion_level();
        let bar = &mut self.bars[index];
        if bar.lit.is_none() || level != Level::Full {
            return;
        }
        let Some(s) = bar.surface.as_mut() else { return };
        match s.press_light(&self.gpu, down, if down { PRESS } else { RELEASE }) {
            Ok(()) => {
                let _ = self.gpu.commit();
            }
            Err(e) => tracing::warn!(error = %e, "the press is not shown"),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a part at the bar's end, one as high as the bar, a part no longer on the
    //! bar, two parts of one module, and the parts that get no light.
    use super::*;
    use kabuk_ui::motion::Pose;
    use kabuk_ui::node::HitId;

    fn bar() -> Layout {
        let part = |x, y, w, h, module, value| (Rect::new(x, y, w, h), HitId { module, value });
        Layout {
            hits: vec![
                part(0.0, 0.0, 30.0, 40.0, hit::WORKSPACE, 0),
                part(30.0, 10.0, 30.0, 20.0, hit::WORKSPACE, 1),
                part(170.0, 10.0, 30.0, 20.0, hit::POWER, 0),
            ],
            ..Layout::default()
        }
    }

    #[test]
    fn the_light_is_around_its_part_and_inside_the_bar() {
        let at = |part| place(&bar(), (0.0, 0.0), (200.0, 40.0), part);
        assert_eq!(at((hit::WORKSPACE, 1)), Some(Rect::new(26.0, 6.0, 38.0, 28.0)));
        assert_eq!(at((hit::WORKSPACE, 0)), Some(Rect::new(3.0, 3.0, 31.0, 34.0)));
        assert_eq!(at((hit::POWER, 0)), Some(Rect::new(166.0, 6.0, 31.0, 28.0)));
        assert_eq!(at((hit::CLOCK, 0)), None);
        // The content moved (OLED shift).
        let shifted = place(&bar(), (2.0, 1.0), (200.0, 40.0), (hit::WORKSPACE, 1));
        assert_eq!(shifted, Some(Rect::new(28.0, 7.0, 38.0, 28.0)));
    }

    #[test]
    fn the_apps_and_what_shows_nothing_get_no_light() {
        for module in [hit::APP, hit::SHOW_DESKTOP, hit::EMPTY] {
            assert!(!takes_light(module), "{module}");
        }
        for module in [hit::WORKSPACE, hit::CLOCK, hit::VOLUME, hit::TRAY, hit::POWER] {
            assert!(takes_light(module), "{module}");
        }
        // Off, it is there at once; it never comes from a pose of its own then.
        assert_eq!(motion::LIGHT.at(Level::Off).1, 0.0);
        assert_eq!(motion::LIGHT.at(Level::Reduced).0.scale, Pose::SHOWN.scale);
    }
}
