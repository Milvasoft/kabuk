//! What was used last, offered first the next time: the shape, and a recording's area.
//! Kept in a small file of its own in the state folder.

use std::path::Path;

use kabuk_snip::select::Area;

use crate::overlay::Shape;

const FILE: &str = "capture-last";

const SHAPES: [(Shape, &str); 5] = [
    (Shape::Rectangle, "rectangle"),
    (Shape::Window, "window"),
    (Shape::Screen, "screen"),
    (Shape::All, "all"),
    (Shape::Free, "free"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Last {
    pub shape: Option<Shape>,
    /// In pixels of the whole desktop.
    pub area: Option<Area>,
    /// The microphone recordings use; Windows' default one when there is none.
    pub microphone: Option<String>,
}

impl Last {
    /// What the file says; what it does not say right is not there.
    fn parse(text: &str) -> Last {
        let mut last = Last::default();
        for (name, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match name {
                "shape" => last.shape = SHAPES.iter().find(|(_, n)| *n == value).map(|(s, _)| *s),
                "area" => {
                    let n: Vec<i32> = value.split(',').filter_map(|v| v.trim().parse().ok()).collect();
                    last.area = match n[..] {
                        [x, y, w, h] if w > 0 && h > 0 => Some(Area::new(x, y, w, h)),
                        _ => None,
                    };
                }
                "microphone" => last.microphone = Some(value.to_string()).filter(|v| !v.is_empty()),
                _ => {}
            }
        }
        last
    }

    fn text(&self) -> String {
        let shape = SHAPES.iter().find(|(s, _)| Some(*s) == self.shape);
        let mut out = String::new();
        if let Some((_, name)) = shape {
            out += &format!("shape={name}\n");
        }
        if let Some(a) = self.area {
            out += &format!("area={},{},{},{}\n", a.x, a.y, a.w, a.h);
        }
        if let Some(m) = &self.microphone {
            out += &format!("microphone={m}\n");
        }
        out
    }

    pub fn read(state_dir: &Path) -> Last {
        std::fs::read_to_string(state_dir.join(FILE)).map_or_else(|_| Last::default(), |t| Last::parse(&t))
    }

    pub fn write(&self, state_dir: &Path) {
        if let Err(e) = kabuk_core::fsutil::write_atomic(&state_dir.join(FILE), self.text().as_bytes()) {
            tracing::warn!(error = %e, "last capture not remembered");
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: no file, a broken one, an area of no size, a monitor left of the main.
    use super::*;

    #[test]
    fn what_is_written_is_read_again() {
        for (shape, _) in SHAPES {
            let last = Last {
                shape: Some(shape),
                area: Some(Area::new(-1920, 0, 30, 40)),
                microphone: Some("{0.0.1.00000000}.{a=b}".into()),
            };
            assert_eq!(Last::parse(&last.text()), last);
        }
        assert_eq!(Last::parse(&Last::default().text()), Last::default());
    }

    #[test]
    fn a_broken_file_offers_nothing() {
        for text in ["", "shape=star\narea=1,2,3", "area=1,2,0,5", "area=a,b,c,d", "nonsense"] {
            assert_eq!(Last::parse(text), Last::default(), "{text}");
        }
    }
}
