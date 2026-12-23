//! The command line: what to capture or which file to open. Pure.

use std::path::PathBuf;

use crate::overlay::{Shape, What};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// The overlay, `delay` seconds from now.
    Capture { what: What, shape: Shape, delay: u32 },
    /// The editor or the player, with a file or empty.
    Open(Option<PathBuf>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub task: Task,
    /// `--config <file>`: `kabuk.toml` (default: the user's).
    pub config: Option<PathBuf>,
    /// `--state-dir <folder>`: where the logs go (default: the user's).
    pub state_dir: Option<PathBuf>,
}

/// The arguments after the program's name:
/// `picture|record|text|color [--shape rectangle|window|screen|all|free] [--delay <s>]`,
/// `open [<file>]`, or a file alone; nothing opens the empty window.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let (mut config, mut state_dir, mut delay) = (None, None, 0);
    let mut shape = Shape::Rectangle;
    let mut words: Vec<&String> = Vec::new();
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        let mut value = || rest.next().cloned().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(value()?)),
            "--state-dir" => state_dir = Some(PathBuf::from(value()?)),
            "--delay" => delay = value()?.parse().map_err(|_| "--delay needs seconds".to_string())?,
            "--shape" => {
                shape = match value()?.as_str() {
                    "rectangle" => Shape::Rectangle,
                    "window" => Shape::Window,
                    "screen" => Shape::Screen,
                    "all" => Shape::All,
                    "free" => Shape::Free,
                    other => return Err(format!("unknown shape {other}")),
                }
            }
            _ if a.starts_with("--") => return Err(format!("unknown option {a}")),
            _ => words.push(a),
        }
    }
    let capture = |what| Task::Capture { what, shape, delay };
    let task = match words[..] {
        [] => Task::Open(None),
        [w] => match w.as_str() {
            "picture" => capture(What::Picture),
            "record" => capture(What::Video),
            "text" => capture(What::Text),
            "color" => capture(What::Color),
            "open" => Task::Open(None),
            file => Task::Open(Some(PathBuf::from(file))),
        },
        [w, file] if w == "open" => Task::Open(Some(PathBuf::from(file))),
        _ => return Err("too many arguments".into()),
    };
    Ok(Args {
        task,
        config,
        state_dir,
    })
}

#[cfg(test)]
mod tests {
    //! Edge cases: nothing at all, a file alone, an option without its value, an unknown
    //! one, two files.
    use super::*;

    fn task(line: &[&str]) -> Result<Task, String> {
        parse(&line.iter().map(|s| (*s).to_string()).collect::<Vec<_>>()).map(|a| a.task)
    }

    #[test]
    fn each_command_is_understood() {
        let t = |what, shape, delay| Ok(Task::Capture { what, shape, delay });
        assert_eq!(task(&["picture"]), t(What::Picture, Shape::Rectangle, 0));
        assert_eq!(
            task(&["picture", "--delay", "3", "--shape", "window"]),
            t(What::Picture, Shape::Window, 3)
        );
        assert_eq!(task(&["record"]), t(What::Video, Shape::Rectangle, 0));
        assert_eq!(task(&["text"]), t(What::Text, Shape::Rectangle, 0));
        assert_eq!(task(&["color"]), t(What::Color, Shape::Rectangle, 0));
        assert_eq!(task(&[]), Ok(Task::Open(None)));
        assert_eq!(task(&["open"]), Ok(Task::Open(None)));
        let file = Ok(Task::Open(Some("a b.png".into())));
        assert_eq!(task(&["a b.png"]), file);
        assert_eq!(task(&["open", "a b.png"]), file);
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        for line in [
            &["--delay"][..],
            &["picture", "--delay", "x"],
            &["--shape", "star"],
            &["--fast"],
            &["a.png", "b.png"],
        ] {
            assert!(task(line).is_err(), "{line:?}");
        }
        let a = parse(&["--config".into(), "k.toml".into(), "text".into()]).unwrap();
        assert_eq!(a.config, Some("k.toml".into()));
    }
}
