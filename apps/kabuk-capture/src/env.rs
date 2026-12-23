//! What every part of the program draws and speaks with: the settings, the user's
//! language, the look's colours and the graphics device.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use kabuk_core::config::{self, Config, THEME_ACCENT};
use kabuk_i18n::{Arg, I18n};
use kabuk_theme::resolve::{minutes_to_next_flip, mode_now, resolve, ModeChoice, TextSize};
use kabuk_theme::{Color, Mode, Tokens};
use kabuk_ui::node::Role;
use kabuk_ui::render::{Families, Gpu, Palette};
use kabuk_ui::skin;
use kabuk_win::system::ContrastColors;
use kabuk_win::window::{Corners, FrameStyle};

use crate::ui::{Style, ON, ON_TINT};

pub struct Env {
    pub config: Config,
    /// Where they were read from.
    file: Option<PathBuf>,
    around: Around,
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
/// In a minute.
const SECONDS: u64 = 60;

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

/// What the look depends on besides the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Around {
    mode: Mode,
    contrast: Option<ContrastColors>,
}

impl Around {
    fn now(config: &Config) -> Around {
        Around {
            mode: mode_now(
                match config.appearance.mode {
                    config::Mode::Dark => ModeChoice::Dark,
                    config::Mode::Light => ModeChoice::Light,
                    config::Mode::System => ModeChoice::System,
                    config::Mode::Time => ModeChoice::Time,
                },
                kabuk_win::system::apps_use_light_theme(),
                kabuk_win::system::local_time().hour,
            ),
            contrast: kabuk_win::system::high_contrast(),
        }
    }
}

/// The look, ready to draw with.
struct Dress {
    families: Families,
    palette: Palette,
    frame: Option<FrameStyle>,
    style: Style,
}

fn dress(config: &Config, around: &Around) -> Dress {
    let accent = (config.appearance.accent != THEME_ACCENT).then_some(config.appearance.accent.as_str());
    let look = resolve(config.appearance.look.code(), around.mode, accent)
        .or_else(|| resolve("a", around.mode, accent))
        .expect("the Ada theme is embedded");
    let palette = match &around.contrast {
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
    let frame = around.contrast.is_none().then(|| {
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
    Dress {
        families: skin::families(&look.tokens),
        palette,
        frame,
        style: Style { text_scale, plate },
    }
}

impl Env {
    /// `config` as read from `file`, which [`Env::refresh`] reads again.
    pub fn new(config: Config, file: Option<PathBuf>, passed: Vec<String>) -> kabuk_ui::render::Result<Env> {
        let gpu = Rc::new(Gpu::new()?);
        let around = Around::now(&config);
        let d = dress(&config, &around);
        gpu.text.set_families(d.families);
        Ok(Env {
            i18n: kabuk_win::system::i18n(Some(&config)),
            text_scale: d.style.text_scale,
            style: d.style,
            frame: d.frame,
            palette: d.palette,
            dark: around.mode == Mode::Dark,
            config,
            file,
            around,
            gpu,
            passed,
        })
    }

    /// Reads the settings, Windows' mode and its contrast colours again. `true` when
    /// something changed and what is open is to be drawn again; a file that cannot be
    /// read or is wrong changes nothing.
    pub fn refresh(&mut self) -> bool {
        let read = self.file.as_deref().map(config::load_file);
        let config = match read {
            Some(Ok(l)) => l.config,
            Some(Err(e)) => {
                tracing::warn!(error = %e, "settings not read again");
                self.config.clone()
            }
            None => self.config.clone(),
        };
        let around = Around::now(&config);
        if config == self.config && around == self.around {
            return false;
        }
        let d = dress(&config, &around);
        self.gpu.text.set_families(d.families);
        self.i18n = kabuk_win::system::i18n(Some(&config));
        (self.palette, self.frame, self.text_scale, self.style) = (d.palette, d.frame, d.style.text_scale, d.style);
        self.dark = around.mode == Mode::Dark;
        (self.config, self.around) = (config, around);
        true
    }

    /// How long until the mode that follows the time of day changes by itself.
    pub fn next_mode(&self) -> Option<Duration> {
        (self.config.appearance.mode == config::Mode::Time).then(|| {
            let now = kabuk_win::system::local_time();
            let minutes = minutes_to_next_flip(now.hour, now.minute);
            Duration::from_secs(u64::from(minutes) * SECONDS).saturating_sub(Duration::from_secs(u64::from(now.second)))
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

    /// Edge cases: another look, accent, mode, text size and language at once; the same
    /// file again; a file that is wrong keeps what is in use.
    #[test]
    fn a_changed_setting_changes_what_is_drawn_with() {
        let file = std::env::temp_dir().join(format!("kabuk-capture-look-{}.toml", std::process::id()));
        let write = |look: &str, mode: &str, accent: &str, size: &str, lang: &str| {
            let text = format!(
                "[appearance]\nlook = {look:?}\nmode = {mode:?}\naccent = {accent:?}\ntext_size = {size:?}\n[language]\nlanguage = {lang:?}\n"
            );
            std::fs::write(&file, text).unwrap();
        };
        write("konsol", "dark", "#fbc419", "small", "tr");
        let config = config::load_file(&file).unwrap().config;
        let mut env = Env::new(config, Some(file.clone()), Vec::new()).unwrap();
        let seen = |e: &Env| {
            let c = |r| e.palette.get(r);
            (
                [c(Role::Desk), c(Role::Accent), c(ON)],
                (e.dark, e.text_scale, e.style.plate, e.tr("cap-copy")),
            )
        };
        let before = seen(&env);
        assert!(!env.refresh(), "nothing changed");
        write("ada", "light", "#1e66f5", "large", "en");
        assert!(env.refresh());
        let after = seen(&env);
        for (was, is) in before.0.iter().zip(&after.0) {
            assert_ne!(was, is);
        }
        let ((dark, scale, plate, word), (dark_now, scale_now, plate_now, word_now)) = (before.1, after.1);
        assert!(dark && !dark_now && scale_now > scale);
        assert_ne!((plate, word), (plate_now, word_now));
        std::fs::write(&file, "[appearance\n").unwrap();
        assert!(!env.refresh(), "a wrong file");
        assert!(!env.dark);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn only_the_timed_mode_changes_by_itself() {
        let mut config = Config::default();
        config.appearance.mode = config::Mode::Dark;
        let mut env = Env::new(config, None, Vec::new()).unwrap();
        assert_eq!(env.next_mode(), None);
        env.config.appearance.mode = config::Mode::Time;
        let next = env.next_mode().unwrap();
        assert!(next <= Duration::from_secs(12 * 60 * SECONDS), "{next:?}");
    }
}
