//! What every part of the program draws and speaks with: the settings, the user's
//! language, the look's colours and the graphics device.

use std::rc::Rc;

use kabuk_core::config::{self, Config, THEME_ACCENT};
use kabuk_i18n::{Arg, I18n};
use kabuk_theme::resolve::{mode_now, resolve, ModeChoice, TextSize};
use kabuk_theme::{Color, Mode, Tokens};
use kabuk_ui::node::Role;
use kabuk_ui::render::{Gpu, Palette};
use kabuk_ui::skin;
use kabuk_win::window::{Corners, FrameStyle};

use crate::ui::{Style, ON, ON_TINT};

pub struct Env {
    pub config: Config,
    pub i18n: I18n,
    pub gpu: Rc<Gpu>,
    pub palette: Palette,
    pub dark: bool,
    /// The look's title bar for the program's windows; Windows' own under high contrast.
    pub frame: Option<FrameStyle>,
    pub style: Style,
    pub text_scale: f32,
    /// Extra arguments a copy of this program is started with, so it reads the same files.
    pub passed: Vec<String>,
}

/// The largest radius (DIPs) of a look whose windows are barely round (Defter).
const BARELY_ROUND: f32 = 4.0;

/// The look's colours, and the one behind what is chosen: the accent mixed into the plate
/// it is on, so it shows on the looks whose selected rows are nearly their black.
pub fn colors(tokens: &Tokens, look: config::Look) -> Vec<(Role, Color)> {
    let mut colors = skin::colors(tokens, None);
    let get = |r: Role| colors.iter().find(|c| c.0 == r).map_or(Color::BLACK, |c| c.1);
    let plate = skin::over(get(skin::plate(look).fill), get(Role::Desk));
    let on = skin::mix(get(Role::Accent), plate, f32::from(ON_TINT) / 100.0);
    colors.push((ON, on));
    colors
}

impl Env {
    pub fn new(config: Config, i18n: I18n, passed: Vec<String>) -> kabuk_ui::render::Result<Env> {
        let gpu = Rc::new(Gpu::new()?);
        let mode = mode_now(
            match config.appearance.mode {
                config::Mode::Dark => ModeChoice::Dark,
                config::Mode::Light => ModeChoice::Light,
                config::Mode::System => ModeChoice::System,
                config::Mode::Time => ModeChoice::Time,
            },
            kabuk_win::system::apps_use_light_theme(),
            kabuk_win::system::local_time().hour,
        );
        let accent = (config.appearance.accent != THEME_ACCENT).then_some(config.appearance.accent.as_str());
        let look = resolve(config.appearance.look.code(), mode, accent)
            .or_else(|| resolve("a", mode, accent))
            .expect("the Ada theme is embedded");
        gpu.text.set_families(skin::families(&look.tokens));
        let contrast = kabuk_win::system::high_contrast();
        let palette = match &contrast {
            Some(c) => {
                let rgb = |[r, g, b]: [u8; 3]| Color { r, g, b, a: 1.0 };
                let mut colors = skin::contrast_colors(&skin::Contrast {
                    window: rgb(c.window),
                    text: rgb(c.window_text),
                    link: rgb(c.hot_light),
                    gray: rgb(c.gray_text),
                    selection: rgb(c.highlight),
                    selection_text: rgb(c.highlight_text),
                });
                colors.push((
                    ON,
                    skin::mix(rgb(c.window_text), rgb(c.window), skin::CONTRAST_SELECTION_SHARE),
                ));
                Palette::new(colors)
            }
            None => Palette::new(colors(&look.tokens, config.appearance.look)),
        };
        let plate = skin::plate(config.appearance.look);
        let frame = contrast.is_none().then(|| {
            let rgb = |c: Color| (c.r, c.g, c.b);
            FrameStyle {
                caption: rgb(skin::over(palette.get(Role::Surface), palette.get(Role::Desk))),
                text: rgb(palette.get(Role::Fg)),
                corners: match plate.radius {
                    0.0 => Corners::Square,
                    r if r <= BARELY_ROUND => Corners::RoundSmall,
                    _ => Corners::Round,
                },
            }
        });
        let text_scale = match config.appearance.text_size {
            config::TextSize::Small => TextSize::Small,
            config::TextSize::Normal => TextSize::Normal,
            config::TextSize::Large => TextSize::Large,
        }
        .factor();
        Ok(Env {
            style: Style { text_scale, plate },
            text_scale,
            frame,
            config,
            i18n,
            gpu,
            palette,
            dark: mode == Mode::Dark,
            passed,
        })
    }

    pub fn tr(&self, key: &str) -> String {
        self.i18n.tr(key)
    }

    pub fn tr_args(&self, key: &str, args: &[(&str, Arg)]) -> String {
        self.i18n.tr_args(key, args)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: the looks whose surface is see-through or as black as their desk, both
    //! modes.
    use super::*;
    use kabuk_core::config::Look;
    use kabuk_theme::contrast::{contrast, parse, Rgba};

    fn ratio(a: Color, b: Color) -> f64 {
        let of = |c: Color| -> Rgba { parse(&format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)).unwrap() };
        contrast(of(a), of(b))
    }

    /// WCAG AA: words 4.5, icons 3; and what is chosen or under the mouse is not the
    /// plate's own colour.
    #[test]
    fn every_look_shows_what_is_chosen_and_keeps_it_readable() {
        let mut wrong = Vec::new();
        for look in Look::ALL {
            for mode in [Mode::Dark, Mode::Light] {
                let tokens = resolve(look.code(), mode, None).unwrap().tokens;
                let palette = Palette::new(colors(&tokens, look));
                let get = |r| palette.get(r);
                let plate = skin::over(get(skin::plate(look).fill), get(Role::Desk));
                let hover = skin::over(get(Role::SurfaceSel), plate);
                for (what, ink, under, least) in [
                    ("words on a chosen button", get(Role::Fg), get(ON), 4.5),
                    ("a chosen icon", get(Role::Accent), get(ON), 3.0),
                    ("a button", get(Role::Fg), plate, 4.5),
                    ("a button under the mouse", get(Role::Fg), hover, 4.5),
                    ("the hint", get(Role::Dim), plate, 4.5),
                    ("chosen", get(ON), plate, 1.1),
                ] {
                    let c = ratio(ink, under);
                    if c < least {
                        wrong.push(format!("{look:?} {mode:?}: {what} {c:.2}"));
                    }
                }
                if hover == plate {
                    wrong.push(format!("{look:?} {mode:?}: under the mouse"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
