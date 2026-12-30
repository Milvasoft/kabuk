//! Kabuk's latest release asked of GitHub (DECISIONS D39, D118; how the answer is read is
//! [`kabuk_core::update`]), and its setup fetched and started (D120): blocking, for a
//! worker thread.

use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kabuk_core::update::{self, Found, Setup};

/// How long GitHub may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// GitHub's answer read from this file instead, for trying the question by hand.
const ANSWER_ENV: &str = "KABUK_RELEASE_ANSWER";
const OK: u16 = 200;
/// How long each step of the setup's download may take (it may take minutes in all).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// Where the setup is kept in the state folder until it has run.
const FOLDER: &str = "update";
/// Who else may open the setup while it is checked and started: readers only, nobody who
/// would write, rename or delete it (`FILE_SHARE_READ`; as in the setup, KBK-APP-03).
const SHARE_READ: u32 = 1;

/// The latest release against the running `current` version; the reason in words for the
/// log when it cannot be had.
pub fn latest(current: &str) -> Result<Found, String> {
    if let Some(file) = std::env::var_os(ANSWER_ENV).filter(|f| !f.is_empty()) {
        let body = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        return update::read(current, OK, &body).map_err(|e| e.to_string());
    }
    let headers = [(update::ACCEPT.0.to_string(), update::ACCEPT.1.to_string())];
    let answer = crate::http::send(update::LATEST_RELEASE_API, &headers, None, TIMEOUT).map_err(|e| e.to_string())?;
    update::read(current, answer.status, &answer.body).map_err(|e| e.to_string())
}

/// Opens `file` so that nobody can change it, and checks that it is `setup`.
fn held(file: &Path, setup: &Setup) -> Result<File, String> {
    let held = File::options()
        .read(true)
        .share_mode(SHARE_READ)
        .open(file)
        .map_err(|e| e.to_string())?;
    let found = kabuk_core::plugins::sha256_hex(&held).map_err(|e| e.to_string())?;
    if found == setup.sha256 {
        Ok(held)
    } else {
        Err(format!("the setup's SHA-256 is {found}, not {}", setup.sha256))
    }
}

/// The checked setup in `state_dir`, downloaded unless it is there already.
pub fn fetch(state_dir: &Path, setup: &Setup) -> Result<PathBuf, String> {
    let folder = state_dir.join(FOLDER);
    let file = folder.join(update::SETUP_FILE);
    if file.is_file() && held(&file, setup).is_ok() {
        return Ok(file);
    }
    clear(state_dir);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let done = crate::http::download(&setup.url, &file, setup.size, DOWNLOAD_TIMEOUT, &mut |_| {})
        .map_err(|e| e.to_string())
        .and_then(|_| held(&file, setup).map(drop));
    if done.is_err() {
        clear(state_dir);
    }
    done.map(|()| file)
}

/// Starts the setup, checked once more and held unchanged until it runs. It asks nothing,
/// stops the running Kabuk, installs over it and starts it again.
pub fn start(file: &Path, setup: &Setup) -> Result<(), String> {
    let _held = held(file, setup)?;
    std::process::Command::new(file)
        .args(update::SETUP_ARGS)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Removes a setup fetched before.
pub fn clear(state_dir: &Path) {
    let folder = state_dir.join(FOLDER);
    if folder.is_dir() {
        if let Err(e) = std::fs::remove_dir_all(&folder) {
            tracing::warn!(error = %e, "fetched setup not removed");
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: the setup there already, another file in its place (neither started nor
    //! kept), nothing there; while it is held it cannot be changed. Nothing is started.
    use super::*;

    fn setup(bytes: &[u8]) -> Setup {
        Setup {
            // Refused by the downloader, so no test goes online.
            url: "http://localhost/kabuk-setup.exe".into(),
            sha256: kabuk_core::plugins::sha256_hex(bytes).unwrap(),
            size: bytes.len() as u64,
        }
    }

    #[test]
    fn a_setup_already_there_is_used_and_another_file_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FOLDER).join(update::SETUP_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"the setup").unwrap();
        assert_eq!(fetch(dir.path(), &setup(b"the setup")), Ok(file.clone()));
        let other = setup(b"another");
        assert!(start(&file, &other).unwrap_err().contains("SHA-256"));
        assert!(fetch(dir.path(), &other).is_err());
        assert!(!file.exists(), "what is not the setup does not stay");
        assert!(start(&file, &other).is_err(), "nothing there");
    }

    #[test]
    fn a_held_setup_cannot_be_changed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("s.exe");
        std::fs::write(&file, b"the setup").unwrap();
        let hold = held(&file, &setup(b"the setup")).unwrap();
        assert!(std::fs::write(&file, b"evil").is_err() && std::fs::remove_file(&file).is_err());
        drop(hold);
        assert!(std::fs::remove_file(&file).is_ok());
    }
}
