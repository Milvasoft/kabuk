//! `kabuk-setup.exe`: one file to give someone, which installs Kabuk for them without
//! administrator rights (PLAN M14, DECISIONS D38). It holds the five programs; it asks
//! whether to go on and whether Kabuk starts at sign-in, stops a Kabuk already installed
//! (as `kabuk --restore` does), puts the programs in a temporary folder and runs
//! `kabuk --install` from there (programs, Start menu and desktop shortcuts, `Path`, the
//! uninstall entry), then starts Kabuk.
//!
//! `/S` (or `--quiet`) installs without asking anything and does not start Kabuk, for
//! scripts; with `--start` it starts Kabuk at the end all the same, for the Kabuk that
//! updates itself (DECISIONS D120). Exit codes: 0 installed, 1602 cancelled by the user, others failed.

#![windows_subsystem = "windows"]

use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use kabuk_core::install::{Roots, START};
use kabuk_i18n::I18n;

mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

/// Exit codes: the user said no (Windows Installer's own code), the
/// setup holds no programs, installing failed.
const CANCELLED: i32 = 1602;
const EMPTY: i32 = 2;
const FAILED: i32 = 1;

fn main() {
    std::process::exit(run(std::env::args().skip(1).collect()));
}

/// Whether the arguments ask for a silent install.
fn quiet(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.to_ascii_lowercase().as_str(),
            "/s" | "/silent" | "/verysilent" | "--quiet" | "-q"
        )
    })
}

/// Whether a silent install starts Kabuk at the end.
fn starts(args: &[String]) -> bool {
    args.iter().any(|a| a == kabuk_core::update::SETUP_START)
}

fn run(args: Vec<String>) -> i32 {
    let quiet = quiet(&args);
    // Started from the Downloads folder: libraries and the programs started later are not
    // looked for there.
    kabuk_win::system::settle_process();
    kabuk_win::system::com_init();
    let i18n = kabuk_win::system::i18n(None);
    let title = i18n.tr("setup-title");
    let warn = |text: &str| {
        if !quiet {
            kabuk_win::system::warning_box(&title, text);
        }
    };
    if payload::FILES.is_empty() {
        warn(&i18n.tr("setup-no-payload"));
        return EMPTY;
    }
    if !quiet && !kabuk_win::system::question_box(&title, &i18n.tr("setup-confirm")) {
        return CANCELLED;
    }
    let Some(roots) = Roots::of_user(|k| std::env::var(k).ok()) else {
        warn(&failed(&i18n, "no user folders"));
        return FAILED;
    };
    let startup = start_at_sign_in(quiet, kabuk_win::install::starts_at_sign_in(&roots), || {
        kabuk_win::system::question_box(&title, &i18n.tr("setup-ask-startup"))
    });
    // Asked before installing: Kabuk's folder alone in `Path` afterwards is no sign.
    let emptied = kabuk_win::install::path_was_emptied(&roots);
    let done = install(&roots, startup);
    if quiet && starts(&args) {
        // Also when it failed: the Kabuk it stopped comes back.
        if let Err(e) = Command::new(roots.program_dir().join(START)).spawn() {
            eprintln!("Kabuk not started: {e}");
        }
    }
    match done {
        Ok(()) => {
            if emptied {
                warn(&i18n.tr("setup-path-emptied"));
            }
            if !quiet {
                // Kabuk starts (it takes over from any other running), then says how.
                let _ = Command::new(roots.program_dir().join(START)).spawn();
                kabuk_win::system::info_box(&title, &i18n.tr("setup-done"));
            }
            0
        }
        Err(e) => {
            warn(&failed(&i18n, &e.to_string()));
            FAILED
        }
    }
}

/// Whether Kabuk starts at sign-in after this setup: asked (`ask`) when it can ask; a
/// silent setup, which cannot, keeps what the installation had (`installed_on`) (found
/// by the user: each silent update turned starting at sign-in off).
fn start_at_sign_in(quiet: bool, installed_on: bool, ask: impl FnOnce() -> bool) -> bool {
    if quiet {
        installed_on
    } else {
        ask()
    }
}

fn failed(i18n: &I18n, error: &str) -> String {
    i18n.tr_args("setup-failed", &[("error", error.to_string().into())])
}

/// Stops a Kabuk already installed, puts the programs in a temporary folder and installs
/// from there.
fn install(roots: &Roots, startup: bool) -> std::io::Result<()> {
    // A running Kabuk holds its programs open: it stops first, putting Windows back.
    let installed = roots.program_dir().join("kabuk.exe");
    if installed.is_file() {
        let _ = Command::new(&installed).arg("--restore").status();
    }
    let dir = unpack_dir();
    let result = unpack(&dir, payload::FILES).and_then(|_held| {
        // `_held` keeps every program open, unchangeable, until the install has read it.
        let status = Command::new(dir.join("kabuk.exe"))
            .args(["--install", "--quiet", "--startup", if startup { "on" } else { "off" }])
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!("kabuk --install: {status}")))
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// A temporary folder of a name nobody can guess beforehand (it was the setup's process
/// id: security review KBK-APP-03).
fn unpack_dir() -> PathBuf {
    use std::hash::BuildHasher;
    let random = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
    std::env::temp_dir().join(format!("kabuk-setup-{random:016x}"))
}

/// Who else may open a program the setup holds open: readers only, nobody who would
/// write, rename or delete it (`FILE_SHARE_READ`).
const SHARE_READ: u32 = 1;

/// Writes `files` (the programs the setup holds) into `dir`, a folder made new for them
/// (one already there is refused), and returns them held open so that nothing can change
/// them before they run; each is read back and must be what the setup holds (security
/// review KBK-APP-03).
fn unpack(dir: &Path, files: &[(&str, &[u8])]) -> std::io::Result<Vec<File>> {
    std::fs::create_dir(dir)?;
    let mut held = Vec::new();
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, bytes))?;
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .open(&path)?;
        let mut written = Vec::with_capacity(bytes.len());
        file.read_to_end(&mut written)?;
        if written != *bytes {
            return Err(std::io::Error::other(format!("{name} changed after it was written")));
        }
        held.push(file);
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    //! Edge cases: the silent switches in any case, and none; the programs the setup holds
    //! (when built with them) are exactly the ones Kabuk installs.
    use super::*;
    use kabuk_core::install::PROGRAMS;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn silent_switches_are_understood() {
        assert!(quiet(&args(&["/S"])) && quiet(&args(&["/silent"])) && quiet(&args(&["--quiet"])));
        assert!(!quiet(&args(&[])) && !quiet(&args(&["/x"])));
    }

    /// DECISIONS D120: what Kabuk starts the setup with is understood here.
    #[test]
    fn a_kabuk_that_updates_itself_is_not_asked_and_comes_back() {
        let own = args(&kabuk_core::update::SETUP_ARGS);
        assert!(quiet(&own) && starts(&own));
        assert!(!starts(&args(&["/S"])), "scripts start nothing");
    }

    /// Found by the user: Kabuk stopped starting at sign-in after silent updates.
    #[test]
    fn a_silent_setup_keeps_starting_at_sign_in() {
        let never = || panic!("a silent setup asks nothing");
        assert!(start_at_sign_in(true, true, never), "on stays on");
        assert!(!start_at_sign_in(true, false, never), "off stays off");
        assert!(start_at_sign_in(false, false, || true), "asked: the answer");
        assert!(!start_at_sign_in(false, true, || false), "asked: the answer");
    }

    /// Security review KBK-APP-03: the folder is new each time and refused when it is
    /// already there; the programs written into it are held so that nothing can replace
    /// or delete them, while they can still be read (and run).
    #[test]
    fn the_programs_are_unpacked_into_a_new_folder_and_held() {
        assert_ne!(unpack_dir(), unpack_dir(), "names are not guessable");
        let root = tempfile::tempdir().unwrap();
        let taken = root.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        let files: &[(&str, &[u8])] = &[("kabuk.exe", b"MZ one"), ("kabuk-watchdog.exe", b"MZ two")];
        assert!(unpack(&taken, files).is_err(), "a folder already there");
        let dir = root.path().join("new");
        let held = unpack(&dir, files).unwrap();
        assert_eq!(held.len(), files.len());
        for (name, bytes) in files {
            let path = dir.join(name);
            assert!(
                std::fs::OpenOptions::new().write(true).open(&path).is_err(),
                "{name} writable"
            );
            assert!(std::fs::remove_file(&path).is_err(), "{name} deletable");
            assert_eq!(std::fs::read(&path).unwrap(), *bytes, "{name} readable");
        }
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_payload_holds_kabuks_programs() {
        if payload::FILES.is_empty() {
            return;
        }
        let names: Vec<&str> = payload::FILES.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, PROGRAMS);
        assert!(payload::FILES.iter().all(|(_, b)| b.starts_with(b"MZ")), "not programs");
    }
}
