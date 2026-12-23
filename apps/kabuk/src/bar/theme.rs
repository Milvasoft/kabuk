//! Theme tokens → the renderer's palette and font families.

use kabuk_theme::{Color, Tokens};
use kabuk_ui::node::Role;
use kabuk_ui::render::Palette;
use kabuk_ui::skin::{self, mix};

pub use kabuk_ui::skin::{families, BUSY_FG_SHARE, CONTRAST_SELECTION_SHARE};

/// The palette of `tokens`; `bar` is the bar strip's colour the user chose (the desk
/// colour when `None`).
pub fn palette(tokens: &Tokens, bar: Option<Color>) -> Palette {
    let mut colors = skin::colors(tokens, bar);
    if let (Some(accent), Some(desk)) = (tokens.color("accent-s"), tokens.color("desk")) {
        for share in [crate::notify::style::TINT_ADA, crate::notify::style::TINT_RAY] {
            colors.push((Role::AccentTint(share), mix(accent, desk, f32::from(share) / 100.0)));
        }
    }
    let tiles = super::dock::tiles().filter_map(|n| tokens.gradient(&format!("dock-a{n}")).map(|g| (Role::Tile(n), g)));
    Palette::new(colors).with_gradients(tiles)
}

/// The palette while Windows' high contrast is on (DECISIONS D97): every role takes the
/// contrast theme's system colour for what it is (text, background, selection, link,
/// line), and nothing is a gradient.
pub fn contrast_palette(c: &kabuk_win::system::ContrastColors) -> Palette {
    let rgb = |[r, g, b]: [u8; 3]| Color { r, g, b, a: 1.0 };
    let window = rgb(c.window);
    let mut colors = skin::contrast_colors(&skin::Contrast {
        window,
        text: rgb(c.window_text),
        link: rgb(c.hot_light),
        gray: rgb(c.gray_text),
        selection: rgb(c.highlight),
        selection_text: rgb(c.highlight_text),
    });
    for share in [crate::notify::style::TINT_ADA, crate::notify::style::TINT_RAY] {
        colors.push((Role::AccentTint(share), window));
    }
    colors.extend(super::dock::tiles().map(|n| (Role::Tile(n), rgb(c.button_face))));
    Palette::new(colors)
}

#[cfg(test)]
mod tests {
    //! Every role resolves for every look and mode, so nothing draws transparent by accident.
    use super::*;
    use kabuk_theme::{theme, Mode};

    #[test]
    fn every_role_has_a_colour_in_every_look() {
        for code in ["a", "b", "c", "d", "e", "f", "g"] {
            let t = theme(code).unwrap();
            for mode in [Mode::Dark, Mode::Light] {
                let p = palette(t.tokens(mode), None);
                for (role, name) in skin::ROLE_TOKENS {
                    // Only some looks define traces; the others never draw them.
                    if matches!(role, Role::Trace | Role::TraceStrong) {
                        continue;
                    }
                    assert!(p.get(role).a > 0.0, "{code} {mode:?} {name}");
                }
                assert!(p.get(Role::Busy).a > 0.0);
            }
        }
        // Rıhtım's dock tiles are gradients in both modes; other looks have none.
        for mode in [Mode::Dark, Mode::Light] {
            let p = palette(theme("f").unwrap().tokens(mode), None);
            assert!(crate::bar::dock::tiles().all(|n| p.gradient(Role::Tile(n)).is_some()));
            assert!(palette(theme("a").unwrap().tokens(mode), None)
                .gradient(Role::Tile(1))
                .is_none());
        }
        assert_eq!(
            palette(theme("a").unwrap().tokens(Mode::Dark), None).get(Role::White),
            Color::WHITE
        );
        // The bar strip's own colour: the desk colour, or the one chosen (D57).
        let ada = theme("a").unwrap();
        let a = ada.tokens(Mode::Dark);
        assert_eq!(palette(a, None).get(Role::BarFill), a.color("desk").unwrap());
        let chosen = Color {
            r: 30,
            g: 20,
            b: 51,
            a: 1.0,
        };
        assert_eq!(palette(a, Some(chosen)).get(Role::BarFill), chosen);
        let f = families(theme("a").unwrap().tokens(Mode::Dark));
        assert_eq!((f.ui.as_str(), f.num.as_str()), ("Geist", "Geist Mono"));
    }

    /// Windows 11's Night sky and Desert contrast themes, as `GetSysColor` gives them.
    fn night_sky() -> kabuk_win::system::ContrastColors {
        kabuk_win::system::ContrastColors {
            window: [0, 0, 0],
            window_text: [255, 255, 255],
            highlight: [209, 145, 255],
            highlight_text: [0, 0, 0],
            gray_text: [166, 166, 166],
            button_face: [0, 0, 0],
            button_text: [255, 255, 255],
            hot_light: [128, 128, 255],
        }
    }

    fn desert() -> kabuk_win::system::ContrastColors {
        kabuk_win::system::ContrastColors {
            window: [255, 250, 239],
            window_text: [61, 61, 61],
            highlight: [144, 57, 4],
            highlight_text: [255, 245, 227],
            gray_text: [103, 103, 103],
            button_face: [255, 250, 239],
            button_text: [32, 32, 32],
            hot_light: [29, 90, 143],
        }
    }

    fn rgba(c: Color) -> kabuk_theme::contrast::Rgba {
        kabuk_theme::contrast::Rgba {
            r: f64::from(c.r),
            g: f64::from(c.g),
            b: f64::from(c.b),
            a: 1.0,
        }
    }

    /// D97: under high contrast every role takes the system's colours: none is left
    /// transparent (but the clear one) or a gradient, text is the window text on the
    /// window, a fill and its text are the highlight pair, and a selected row shows while
    /// its text stays readable on it.
    #[test]
    fn high_contrast_takes_the_system_colours() {
        let rgb = |[r, g, b]: [u8; 3]| Color { r, g, b, a: 1.0 };
        for c in [night_sky(), desert()] {
            let p = contrast_palette(&c);
            let mut roles: Vec<Role> = skin::ROLE_TOKENS.iter().map(|(r, _)| *r).collect();
            roles.extend([Role::Busy, Role::BarFill, Role::Black, Role::White]);
            roles.extend(crate::bar::dock::tiles().map(Role::Tile));
            roles.extend([crate::notify::style::TINT_ADA, crate::notify::style::TINT_RAY].map(Role::AccentTint));
            for role in roles {
                assert_eq!(p.get(role).a, 1.0, "{role:?}");
                assert!(p.gradient(role).is_none(), "{role:?}");
            }
            assert_eq!(p.get(Role::Clear), Color::TRANSPARENT);
            assert_eq!(p.get(Role::Fg), rgb(c.window_text));
            assert_eq!(p.get(Role::Dim), rgb(c.window_text));
            assert_eq!(p.get(Role::Surface), rgb(c.window));
            assert_eq!(p.get(Role::BarFill), rgb(c.window));
            assert_eq!(p.get(Role::AccentFill), rgb(c.highlight));
            assert_eq!(p.get(Role::OnAccent), rgb(c.highlight_text));
            assert_eq!(p.get(Role::Accent), rgb(c.hot_light));
            assert_eq!(p.get(Role::Line), rgb(c.window_text));
            let sel = p.get(Role::SurfaceSel);
            assert_ne!(sel, p.get(Role::Surface));
            let readable = kabuk_theme::contrast::contrast(rgba(p.get(Role::Fg)), rgba(sel));
            assert!(readable >= kabuk_theme::contrast::MIN_TEXT, "{readable}");
        }
    }
}
