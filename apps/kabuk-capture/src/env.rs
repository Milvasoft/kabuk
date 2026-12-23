//! What every part of the program draws and speaks with: the settings, the user's
//! language, the look's colours and the graphics device.

use std::rc::Rc;

use kabuk_core::config::{self, Config, THEME_ACCENT};
use kabuk_i18n::{Arg, I18n};
use kabuk_theme::resolve::{mode_now, resolve, ModeChoice, TextSize};
use kabuk_theme::{Color, Mode};
use kabuk_ui::render::{Gpu, Palette};
use kabuk_ui::skin;

pub struct Env {
    pub config: Config,
    pub i18n: I18n,
    pub gpu: Rc<Gpu>,
    pub palette: Palette,
    pub dark: bool,
    pub text_scale: f32,
    /// Extra arguments a copy of this program is started with, so it reads the same files.
    pub passed: Vec<String>,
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
        let palette = match kabuk_win::system::high_contrast() {
            Some(c) => {
                let rgb = |[r, g, b]: [u8; 3]| Color { r, g, b, a: 1.0 };
                Palette::new(skin::contrast_colors(&skin::Contrast {
                    window: rgb(c.window),
                    text: rgb(c.window_text),
                    link: rgb(c.hot_light),
                    gray: rgb(c.gray_text),
                    selection: rgb(c.highlight),
                    selection_text: rgb(c.highlight_text),
                }))
            }
            None => Palette::new(skin::colors(&look.tokens, None)),
        };
        Ok(Env {
            text_scale: match config.appearance.text_size {
                config::TextSize::Small => TextSize::Small,
                config::TextSize::Normal => TextSize::Normal,
                config::TextSize::Large => TextSize::Large,
            }
            .factor(),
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
