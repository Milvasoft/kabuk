//! The question whether to get a newer Kabuk (DECISIONS D118): a notice of the look
//! (SPEC §2.6) with three answers under it. Pure.

use kabuk_i18n::I18n;
use kabuk_ui::geom::Insets;
use kabuk_ui::node::{Align, FontRole, Node, Paint, Role, Span, TextSpec};

use crate::notify::style::NotifyStyle;
use crate::notify::view::toast;

/// Hit-test id of an answer; the value is an [`Answer`].
pub const HIT: &str = "update-card";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The release's page in the browser.
    Get = 0,
    /// Asked again in a few days.
    Later = 1,
    /// Not asked about this version again.
    Skip = 2,
}

impl Answer {
    pub const ALL: [Answer; 3] = [Answer::Get, Answer::Later, Answer::Skip];

    pub fn from_value(v: u32) -> Option<Answer> {
        Answer::ALL.into_iter().find(|a| *a as u32 == v)
    }

    pub fn key(self) -> &'static str {
        match self {
            Answer::Get => "update-get",
            Answer::Later => "update-later",
            Answer::Skip => "update-skip",
        }
    }
}

/// An answer's text, the space in its button and between buttons, and its corners (DIPs).
const TEXT: f32 = 12.5;
const PAD: Insets = Insets {
    left: 12.0,
    top: 7.0,
    right: 12.0,
    bottom: 7.0,
};
const GAP: f32 = 8.0;
const RADIUS: f32 = 6.0;
/// Above this text size the answers stand under each other: in a row the longest ones
/// would not fit the notice.
const ROW_UP_TO: f32 = 1.0;

fn button(a: Answer, hovered: bool, i18n: &I18n, text_scale: f32) -> Node {
    let primary = a == Answer::Get;
    let words = Node::text(TextSpec {
        spans: vec![Span {
            text: i18n.tr(a.key()),
            color: if primary { Role::OnAccent } else { Role::Fg },
            weight: if primary { 600 } else { 400 },
            after: 0.0,
            underline: false,
            italic: false,
            spacing: 0.0,
        }],
        font: FontRole::Ui,
        size: TEXT * text_scale,
        max_width: None,
    });
    Node::row(vec![words])
        .padding(PAD)
        .paint(Paint {
            fill: match (primary, hovered) {
                (true, _) => Role::AccentFill,
                (false, true) => Role::SurfaceSel,
                (false, false) => Role::Clear,
            },
            border: Some((if hovered { Role::Accent } else { Role::SurfaceLine }, 1.0)),
            radius: RADIUS,
        })
        .hit(HIT, a as u32)
}

/// The title and the line under it, for `version` over the running `current`.
pub fn words(version: &str, current: &str, i18n: &I18n) -> (String, String) {
    (
        i18n.tr_args("update-out", &[("value", version.to_string().into())]),
        i18n.tr_args("update-ask", &[("value", current.to_string().into())]),
    )
}

/// The card, with the answer under the mouse drawn so.
pub fn view(words: &(String, String), hovered: Option<Answer>, s: &NotifyStyle, text_scale: f32, i18n: &I18n) -> Node {
    // The notice without its panel, which goes round the answers too.
    let mut plain = *s;
    plain.toast_panel = Paint {
        fill: Role::Clear,
        border: None,
        radius: 0.0,
    };
    let notice = toast(&words.0, &words.1, "down", &plain, text_scale, i18n);
    let answers = Answer::ALL
        .into_iter()
        .map(|a| button(a, hovered == Some(a), i18n, text_scale))
        .collect();
    let answers = if text_scale > ROW_UP_TO {
        Node::column(answers).align(Align::Start)
    } else {
        Node::row(answers)
    };
    Node::column(vec![
        notice,
        answers.gap(GAP).padding(Insets {
            left: s.toast_pad.left,
            top: 0.0,
            right: s.toast_pad.right,
            bottom: s.toast_pad.bottom.max(GAP),
        }),
    ])
    .align(Align::Start)
    .size(Some(s.toast_width), None)
    .paint(s.toast_panel)
}

#[cfg(test)]
mod tests {
    //! Edge cases: every look, both languages, text at its normal and its largest size:
    //! three answers inside the card, none over another; a value that is no answer.
    use super::*;
    use kabuk_core::config::Look;
    use kabuk_i18n::Lang;
    use kabuk_ui::geom::Point;
    use kabuk_ui::node::{layout, TextMeasure, TextMetrics};

    struct Wide;
    impl TextMeasure for Wide {
        fn measure(&self, t: &TextSpec) -> TextMetrics {
            let chars: usize = t.spans.iter().map(|s| s.text.chars().count()).sum();
            // Wider than the looks' fonts, so what fits here fits there.
            let whole = chars as f32 * t.size * 0.6;
            let width = t.max_width.map_or(whole, |m| whole.min(m));
            TextMetrics {
                width,
                height: t.size * 1.4,
                baseline: t.size,
            }
        }
    }

    #[test]
    fn three_answers_fit_the_card_in_every_look() {
        for look in Look::ALL {
            let s = NotifyStyle::of(look);
            for lang in [Lang::Tr, Lang::En] {
                let i18n = I18n::new(lang);
                let said = words("1.0.30", "1.0.29", &i18n);
                assert!(said.0.contains("1.0.30") && said.1.contains("1.0.29"), "{said:?}");
                for scale in [1.0, 1.15, 1.5] {
                    let l = layout(&view(&said, None, &s, scale, &i18n), Point::default(), &Wide);
                    let hits: Vec<_> = l.hits.iter().filter(|(_, h)| h.module == HIT).collect();
                    assert_eq!(hits.iter().map(|(_, h)| h.value).collect::<Vec<_>>(), [0, 1, 2]);
                    for (r, h) in &hits {
                        assert!(
                            r.x >= 0.0 && r.x + r.w <= l.size.w && r.y + r.h <= l.size.h,
                            "{look:?} {lang:?} {scale}: {h:?} {r:?} in {:?}",
                            l.size
                        );
                    }
                    for pair in hits.windows(2) {
                        let (a, b) = (pair[0].0, pair[1].0);
                        assert!(
                            a.x + a.w <= b.x || a.y + a.h <= b.y,
                            "{look:?} {scale}: one over another"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_answer_is_known_by_its_value() {
        for a in Answer::ALL {
            assert_eq!(Answer::from_value(a as u32), Some(a));
        }
        assert_eq!(Answer::from_value(3), None);
    }
}
