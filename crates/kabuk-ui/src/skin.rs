//! A look's tokens as the renderer's palette and font families: what every Kabuk program
//! that draws for itself has in common.

use kabuk_core::config::Look;
use kabuk_theme::{Color, Tokens};

use crate::node::{Paint, Role};
use crate::render::Families;

/// Which token each colour role reads.
pub const ROLE_TOKENS: [(Role, &str); 18] = [
    (Role::Fg, "fg-s"),
    (Role::Dim, "dim"),
    (Role::Faint, "faint"),
    (Role::Accent, "accent-s"),
    (Role::AccentFill, "accent-fill"),
    (Role::OnAccent, "on-accent"),
    (Role::Accent2, "accent2"),
    (Role::Warning, "err-fg"),
    (Role::Surface, "surf"),
    (Role::SurfaceSel, "surf-sel"),
    (Role::SurfaceLine, "surf-line"),
    (Role::SurfaceAlt, "surf-alt"),
    (Role::Line, "line-s"),
    (Role::Trace, "trace"),
    (Role::TraceStrong, "trace-strong"),
    (Role::Glass, "glass"),
    (Role::GlassLine, "glass-line"),
    (Role::Desk, "desk"),
];

/// Share of `fg-s` in Çizgi's occupied-workspace text
/// (`color-mix(in srgb, var(--fg-s) 65%, var(--dim))`).
pub const BUSY_FG_SHARE: f32 = 0.65;

/// The colour of every role `tokens` has one for; `bar` is the bar strip's colour the user
/// chose (the desk colour when `None`).
pub fn colors(tokens: &Tokens, bar: Option<Color>) -> Vec<(Role, Color)> {
    let mut colors: Vec<(Role, Color)> = ROLE_TOKENS
        .iter()
        .filter_map(|(role, name)| tokens.color(name).map(|c| (*role, c)))
        .collect();
    if let Some(fill) = bar.or_else(|| tokens.color("desk")) {
        colors.push((Role::BarFill, fill));
    }
    if let (Some(fg), Some(dim)) = (tokens.color("fg-s"), tokens.color("dim")) {
        colors.push((Role::Busy, mix(fg, dim, BUSY_FG_SHARE)));
    }
    colors.push((Role::Black, Color::BLACK));
    colors.push((Role::White, Color::WHITE));
    colors.push((Role::Clear, Color::TRANSPARENT));
    colors
}

/// Share of the text colour in a selected row's fill under high contrast: the contrast
/// themes' own button face is their window colour, so a selection filled with it did not
/// show; this much text colour does, with the text still far off it.
pub const CONTRAST_SELECTION_SHARE: f32 = 0.25;

/// A contrast theme's system colours, by what they are for.
pub struct Contrast {
    pub window: Color,
    pub text: Color,
    pub link: Color,
    pub gray: Color,
    pub selection: Color,
    pub selection_text: Color,
}

/// Every role's colour while Windows' high contrast is on (DECISIONS D97).
pub fn contrast_colors(c: &Contrast) -> Vec<(Role, Color)> {
    let (window, text, link) = (c.window, c.text, c.link);
    vec![
        (Role::Fg, text),
        (Role::Dim, text),
        (Role::Busy, text),
        (Role::White, text),
        (Role::Faint, c.gray),
        (Role::Accent, link),
        (Role::Accent2, link),
        (Role::Warning, link),
        (Role::AccentFill, c.selection),
        (Role::OnAccent, c.selection_text),
        (Role::Surface, window),
        (Role::SurfaceAlt, window),
        (Role::SurfaceSel, mix(text, window, CONTRAST_SELECTION_SHARE)),
        (Role::Glass, window),
        (Role::Desk, window),
        (Role::BarFill, window),
        (Role::Black, window),
        (Role::SurfaceLine, text),
        (Role::Line, text),
        (Role::GlassLine, text),
        (Role::TraceStrong, text),
        (Role::Trace, c.gray),
        (Role::Clear, Color::TRANSPARENT),
    ]
}

/// `color-mix(in srgb, a share, b)` for opaque colours.
pub fn mix(a: Color, b: Color, share: f32) -> Color {
    let ch = |x: u8, y: u8| (f32::from(x) * share + f32::from(y) * (1.0 - share)).round() as u8;
    Color {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
        a: 1.0,
    }
}

/// The plate of a bar or a menu that floats over the screen in `look`: the launcher's own
/// panel, or the notices' where the launcher has none that floats (Çizgi, Etkinlik).
pub fn plate(look: Look) -> Paint {
    let (fill, border, radius) = match look {
        Look::Ada => (Role::Surface, Some((Role::SurfaceLine, 1.0)), 22.0),
        Look::Cizgi => (Role::Desk, Some((Role::Line, 1.0)), 0.0),
        Look::Devre => (Role::Surface, Some((Role::Accent, 1.5)), 6.0),
        Look::Ray => (Role::Surface, Some((Role::Line, 1.0)), 20.0),
        Look::Konsol => (Role::Desk, Some((Role::Accent, 1.0)), 0.0),
        Look::Rihtim => (Role::Surface, Some((Role::GlassLine, 1.0)), 16.0),
        Look::Etkinlik => (Role::Surface, None, 14.0),
        Look::Pano => (Role::Surface, Some((Role::SurfaceLine, 1.0)), 10.0),
        Look::Izgara => (Role::Desk, Some((Role::Fg, 3.0)), 0.0),
        Look::Defter => (Role::Surface, Some((Role::SurfaceLine, 1.0)), 3.0),
        Look::Cam | Look::Damla => (Role::Surface, Some((Role::SurfaceLine, 1.0)), 20.0),
    };
    Paint { fill, border, radius }
}

/// `top` laid over the opaque `under`.
pub fn over(top: Color, under: Color) -> Color {
    mix(top, under, top.a)
}

pub fn families(tokens: &Tokens) -> Families {
    Families {
        ui: tokens.font_family("ui").unwrap_or_else(|| "Geist".into()),
        num: tokens.font_family("num").unwrap_or_else(|| "Geist Mono".into()),
    }
}
