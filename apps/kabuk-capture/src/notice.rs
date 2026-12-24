//! What was just captured, in the corner for a few seconds: a small picture of it and
//! what can be done with it next.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use kabuk_snip::marks::Color;
use kabuk_snip::picture::Picture;
use kabuk_ui::geom::Insets;
use kabuk_ui::node::{Align, Kind, Node, Role};
use kabuk_win::msgloop::Msg;
use kabuk_win::shell::Monitor;

use crate::env::Env;
use crate::popup::Popup;
use crate::ui::{group, panel, swatch_picture, words, Controls, Look};

/// How long it stays; the mouse on it keeps it.
pub const STAYS: Duration = Duration::from_secs(7);
/// Its distance from the edges of the work area, and the preview's largest size, in DIPs.
const FROM_EDGE: f32 = 16.0;
const PREVIEW: (f32, f32) = (300.0, 180.0);
const TEXT: f32 = 13.0;
/// How much of a copied text is shown, in characters.
const TEXT_SHOWN: usize = 160;
const TEXT_LINES: usize = 4;
const WIDE: f32 = 40.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Edit,
    Share,
    Folder,
    /// Into the bar's drawer (DECISIONS D112).
    Drawer,
    Close,
}

#[derive(Clone)]
pub enum About {
    Picture {
        picture: Rc<Picture>,
        file: Option<PathBuf>,
        copied: bool,
    },
    Text(String),
    Color(String, Color),
    /// Something that did not work, already in the user's words.
    Trouble(String),
}

pub struct Notice {
    pub popup: Popup<Do>,
    pub about: About,
    /// The preview's key and its size in DIPs.
    preview: Option<(u64, f32, f32)>,
}

impl Notice {
    pub fn open(
        env: &Env,
        monitor: &Monitor,
        about: About,
        handler: impl Fn(Msg) -> Option<isize> + 'static,
    ) -> std::io::Result<Notice> {
        let work = monitor.work_area;
        let edge = (FROM_EDGE * monitor.dpi as f32 / kabuk_ui::geom::Scale::BASE_DPI) as i32;
        let popup = Popup::open(
            env,
            env.tr("cap-title"),
            monitor,
            move |(w, h)| (work.right - w - edge, work.bottom - h - edge),
            handler,
        )?;
        let preview = match &about {
            About::Picture { picture, .. } => {
                let fit = (PREVIEW.0 / picture.w as f32)
                    .min(PREVIEW.1 / picture.h as f32)
                    .min(1.0);
                let key = crate::paint::new_key();
                let small = crate::paint::small(&env.gpu, picture, 2.0 * PREVIEW.0);
                small.map(|s| {
                    env.gpu.images.set_sized(key, s.w, s.h, s.px);
                    (key, picture.w as f32 * fit, picture.h as f32 * fit)
                })
            }
            About::Color(_, c) => {
                let (side, px) = swatch_picture(Some(*c));
                let key = crate::paint::new_key();
                env.gpu.images.set(key, side, px);
                Some((key, WIDE, WIDE))
            }
            _ => None,
        };
        let mut n = Notice { popup, about, preview };
        n.draw(env);
        n.popup.window.show();
        n.popup.window.announce(&n.title(env));
        Ok(n)
    }

    fn title(&self, env: &Env) -> String {
        match &self.about {
            About::Picture { copied, file, .. } => env.tr(match (copied, file) {
                (true, Some(_)) => "cap-done-both",
                (true, None) => "cap-done-copied",
                (false, Some(_)) => "cap-done-saved",
                (false, None) => "cap-done-neither",
            }),
            About::Text(_) => env.tr("cap-done-text"),
            About::Color(..) => env.tr("cap-done-color"),
            About::Trouble(what) => what.clone(),
        }
    }

    pub fn draw(&mut self, env: &Env) {
        let title = self.title(env);
        let (about, preview) = (&self.about, self.preview);
        self.popup.draw(env, |c| build(env, c, &title, about, preview));
    }
}

/// What can be done with a picture: its folder is shown only when it is `saved`, the
/// drawer only when the bar has one.
fn buttons(saved: bool, drawer: bool) -> Vec<(Do, &'static str, &'static str)> {
    let all = [
        (true, (Do::Edit, "pen", "cap-edit")),
        (true, (Do::Share, "share", "cap-share")),
        (drawer, (Do::Drawer, "drawer", "cap-drawer")),
        (saved, (Do::Folder, "folder", "cap-folder")),
    ];
    all.into_iter().filter(|b| b.0).map(|b| b.1).collect()
}

fn build(env: &Env, c: &mut Controls<Do>, title: &str, about: &About, preview: Option<(u64, f32, f32)>) -> Node {
    let mut column = Vec::new();
    let close = Look {
        icon: Some("x"),
        tip: env.tr("cap-close"),
        ..Look::default()
    };
    if let Some((key, w, h)) = preview {
        let picture = Node::picture(key, w, h).rounded(env.style.button_radius());
        column.push(match about {
            About::Picture { .. } => c.area(Do::Edit, picture, env.tr("cap-edit")),
            _ => picture,
        });
    }
    match about {
        About::Text(t) | About::Color(t, _) => {
            let mut shown: String = t.chars().take(TEXT_SHOWN).collect();
            if shown.len() < t.len() {
                shown.push('…');
            }
            let line = |l: &str| {
                let mut n = words(l, Role::Dim, TEXT * env.text_scale, 400);
                if let Kind::Text(spec) = &mut n.kind {
                    spec.max_width = Some(PREVIEW.0);
                }
                n
            };
            let lines = shown.lines().take(TEXT_LINES).map(line).collect();
            column.push(
                Node::column(lines)
                    .align(Align::Start)
                    .gap(4.0)
                    .padding(Insets::symmetric(8.0, 4.0)),
            );
        }
        _ => {}
    }
    let mut row = vec![words(title, Role::Fg, TEXT * env.text_scale, 600).padding(Insets::symmetric(8.0, 0.0))];
    let buttons = match about {
        About::Picture { file, .. } => buttons(file.is_some(), env.config.bar.modules.drawer),
        _ => Vec::new(),
    };
    for (a, icon, tip) in buttons {
        row.push(c.button(
            a,
            Look {
                icon: Some(icon),
                tip: env.tr(tip),
                ..Look::default()
            },
        ));
    }
    row.push(c.button(Do::Close, close));
    column.push(group(row));
    panel(&env.style, Node::column(column).gap(8.0))
}

#[cfg(test)]
mod tests {
    //! Edge cases: a picture that was not saved, a bar without its drawer, both.
    use super::*;

    #[test]
    fn a_picture_can_go_to_the_drawer_where_there_is_one() {
        let shown = |saved, drawer| buttons(saved, drawer).into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(shown(true, true), [Do::Edit, Do::Share, Do::Drawer, Do::Folder]);
        assert_eq!(shown(false, true), [Do::Edit, Do::Share, Do::Drawer]);
        assert_eq!(shown(true, false), [Do::Edit, Do::Share, Do::Folder]);
        assert_eq!(shown(false, false), [Do::Edit, Do::Share]);
    }
}
