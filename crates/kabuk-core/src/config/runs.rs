//! What a settings file would start that the settings in use do not (security review
//! KBK-CRT-08): the drop-down terminal's command, and the programs of saved desktops and
//! layout profiles. A theme file carries none of these; a whole settings file from
//! someone else can, so Settings lists them and asks before it takes such a file.

use super::Config;

/// Where a program that would start comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The drop-down terminal (Win+Enter).
    Dropdown,
    /// A saved desktop, by name.
    Desktop(String),
    /// A layout profile, by name.
    Profile(String),
}

/// A program a settings file would start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub source: Source,
    /// The program and its arguments, as written.
    pub command: String,
    /// It would start as administrator (Windows asks first).
    pub elevated: bool,
}

/// Every program `cfg` would start, with where from.
fn all(cfg: &Config) -> Vec<Run> {
    let mut out = Vec::new();
    let command = cfg.dropdown.command.trim();
    if !command.is_empty() {
        out.push(Run {
            source: Source::Dropdown,
            command: command.to_string(),
            elevated: false,
        });
    }
    for d in &cfg.desktops {
        for w in &d.windows {
            out.push(Run {
                source: Source::Desktop(d.name.clone()),
                command: line(&w.open, &w.args),
                elevated: w.elevated,
            });
        }
    }
    for p in &cfg.profiles {
        for w in &p.windows {
            out.push(Run {
                source: Source::Profile(p.name.clone()),
                command: w.open.trim().to_string(),
                elevated: false,
            });
        }
    }
    out.retain(|r| !r.command.is_empty());
    out
}

fn line(open: &str, args: &str) -> String {
    let (open, args) = (open.trim(), args.trim());
    if args.is_empty() {
        open.to_string()
    } else {
        format!("{open} {args}")
    }
}

/// The programs `imported` would start that `current` does not already start the same
/// way (the same command, from the same place, as administrator or not), in the file's
/// order.
pub fn new_runs(current: &Config, imported: &Config) -> Vec<Run> {
    let known = all(current);
    let mut out: Vec<Run> = Vec::new();
    for r in all(imported) {
        if !known.contains(&r) && !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! Edge cases: nothing new in the file's own copy; a new terminal command, a desktop's
    //! program with its arguments and as administrator, a profile's program; a program
    //! the user already starts from the same place is not new, one moved to another place
    //! or now as administrator is; blank commands are no program; duplicates once.
    use super::*;
    use crate::config::{Dropdown, Profile, ProfileWindow, SavedDesktop, SavedWindow};

    fn terminal(command: &str) -> Dropdown {
        Dropdown {
            command: command.into(),
            ..Default::default()
        }
    }

    fn desktop(name: &str, open: &str, args: &str, elevated: bool) -> SavedDesktop {
        SavedDesktop {
            name: name.into(),
            windows: vec![SavedWindow {
                open: open.into(),
                args: args.into(),
                elevated,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn profile(name: &str, open: &str) -> Profile {
        Profile {
            name: name.into(),
            windows: vec![ProfileWindow {
                open: open.into(),
                ..Default::default()
            }],
        }
    }

    #[test]
    fn the_same_settings_start_nothing_new() {
        let c = Config {
            dropdown: terminal("wt.exe -w new"),
            desktops: vec![desktop("Work", "code.exe", "", false)],
            ..Default::default()
        };
        assert_eq!(new_runs(&c, &c.clone()), vec![]);
        assert_eq!(new_runs(&Config::default(), &Config::default()), vec![]);
    }

    #[test]
    fn every_program_a_file_would_add_is_listed() {
        let current = Config::default();
        let file = Config {
            dropdown: terminal("  calc.exe "),
            desktops: vec![desktop("Work", r"C:\x\tool.exe", "--go", true)],
            profiles: vec![profile("Day", "notepad.exe"), profile("Blank", "  ")],
            ..Default::default()
        };
        assert_eq!(
            new_runs(&current, &file),
            vec![
                Run {
                    source: Source::Dropdown,
                    command: "calc.exe".into(),
                    elevated: false
                },
                Run {
                    source: Source::Desktop("Work".into()),
                    command: r"C:\x\tool.exe --go".into(),
                    elevated: true
                },
                Run {
                    source: Source::Profile("Day".into()),
                    command: "notepad.exe".into(),
                    elevated: false
                },
            ]
        );
    }

    #[test]
    fn a_program_already_started_the_same_way_is_not_new() {
        let current = Config {
            desktops: vec![desktop("Work", "code.exe", "", false)],
            ..Default::default()
        };
        let mut file = current.clone();
        file.desktops.push(desktop("Work", "code.exe", "", false));
        assert_eq!(new_runs(&current, &file), vec![], "the same once more");
        file.desktops = vec![desktop("Home", "code.exe", "", false)];
        assert_eq!(new_runs(&current, &file).len(), 1, "another desktop");
        file.desktops = vec![desktop("Work", "code.exe", "", true)];
        assert!(new_runs(&current, &file)[0].elevated, "now as administrator");
    }
}
