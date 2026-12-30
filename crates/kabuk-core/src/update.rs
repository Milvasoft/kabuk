//! Whether a newer Kabuk is out, pure: the latest release of Kabuk's GitHub repository
//! (the Settings app's About page asks it over HTTPS and offers the release's page; the
//! setup there installs over the running copy).

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Kabuk's repository.
pub const REPOSITORY: &str = "https://github.com/Milvasoft/kabuk";
/// GitHub's answer about the newest release (drafts and pre-releases are left out).
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Milvasoft/kabuk/releases/latest";
/// What GitHub's API asks callers to say they accept.
pub const ACCEPT: (&str, &str) = ("Accept", "application/vnd.github+json");
const NOT_FOUND: u16 = 404;
const OK: u16 = 200;

/// What the check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The running version is the newest (or no release is out yet).
    Latest,
    /// A newer version, with the page to get it from.
    Newer { version: String, page: String },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UpdateError {
    #[error("GitHub answered {0}")]
    Status(u16),
    #[error("GitHub's answer is not a release")]
    Answer,
}

/// Reads GitHub's answer for the latest release against the running `current` version.
/// The page offered is the release's own when it is in Kabuk's repository, otherwise the
/// repository's releases.
pub fn read(current: &str, status: u16, body: &str) -> Result<Found, UpdateError> {
    if status == NOT_FOUND {
        return Ok(Found::Latest);
    }
    if status != OK {
        return Err(UpdateError::Status(status));
    }
    let v: Value = serde_json::from_str(body).map_err(|_| UpdateError::Answer)?;
    let tag = v["tag_name"].as_str().ok_or(UpdateError::Answer)?;
    if !crate::install::newer(current, tag) {
        return Ok(Found::Latest);
    }
    let own = format!("{REPOSITORY}/releases/");
    let page = v["html_url"]
        .as_str()
        .filter(|u| u.starts_with(&own))
        .map_or_else(|| format!("{REPOSITORY}/releases/latest"), str::to_string);
    Ok(Found::Newer {
        version: tag.trim().trim_start_matches(['v', 'V']).to_string(),
        page,
    })
}

/// Kabuk looks once a day (DECISIONS D118), and the first time this long after its start,
/// when the desk is up.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
pub const AFTER_START: Duration = Duration::from_secs(60);
/// When GitHub could not be reached.
pub const RETRY: Duration = Duration::from_secs(60 * 60);
/// A version put off is asked about again after this long.
pub const ASK_AGAIN: Duration = Duration::from_secs(3 * 24 * 60 * 60);
/// The longest wait set at once: timers stand still while the computer sleeps, so the
/// clock is looked at again this often.
const LONGEST_WAIT: Duration = Duration::from_secs(4 * 60 * 60);
/// The file in the state folder that keeps [`Memory`].
const MEMORY_FILE: &str = "update.json";

/// What Kabuk remembers of its own update checks; times are seconds since 1970.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The last time GitHub answered.
    pub checked: u64,
    /// The last time the user said "later" (or opened the release's page).
    pub put_off: u64,
    /// The version the user does not want to be asked about.
    pub skipped: String,
}

/// Whether `span` has passed from `since` to `now`; a `since` in the future (the clock was
/// set back) counts as long ago.
fn passed(since: u64, now: u64, span: Duration) -> bool {
    now.checked_sub(since).is_none_or(|s| s >= span.as_secs())
}

impl Memory {
    /// As kept in the state folder `dir`; nothing remembered when it cannot be read.
    pub fn read(dir: &Path) -> Memory {
        std::fs::read_to_string(dir.join(MEMORY_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        crate::fsutil::write_atomic(&dir.join(MEMORY_FILE), serde_json::to_string(self)?.as_bytes())
    }

    /// Whether it is time to look.
    pub fn due(&self, now: u64) -> bool {
        passed(self.checked, now, EVERY)
    }

    /// How long to wait before the clock is looked at again.
    pub fn next(&self, now: u64) -> Duration {
        if self.due(now) {
            return AFTER_START;
        }
        let left = EVERY.saturating_sub(Duration::from_secs(now.saturating_sub(self.checked)));
        left.clamp(AFTER_START, LONGEST_WAIT)
    }

    /// Whether the user is asked about `version` now.
    pub fn asks(&self, version: &str, now: u64) -> bool {
        self.skipped != version && passed(self.put_off, now, ASK_AGAIN)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a `v` prefix; an older or equal release (versions compared by
    //! [`crate::install::newer`]); no release yet; GitHub refusing; a broken answer; a
    //! page outside Kabuk's repository. The memory: none yet, a broken file, the clock set
    //! back, a version skipped and the one after it, one put off.
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 60 * 60;

    #[test]
    fn github_is_asked_once_a_day() {
        let checked = |ago: u64| Memory {
            checked: NOW - ago,
            ..Memory::default()
        };
        assert!(Memory::default().due(NOW), "never looked");
        assert_eq!(Memory::default().next(NOW), AFTER_START);
        assert!(!checked(23 * HOUR).due(NOW) && checked(24 * HOUR).due(NOW));
        assert_eq!(checked(23 * HOUR).next(NOW), Duration::from_secs(HOUR));
        assert_eq!(checked(0).next(NOW), LONGEST_WAIT, "the clock is looked at again");
        assert_eq!(checked(24 * HOUR - 1).next(NOW), AFTER_START, "never at once");
        let ahead = Memory {
            checked: NOW + HOUR,
            ..Memory::default()
        };
        assert!(ahead.due(NOW), "the clock was set back");
    }

    #[test]
    fn a_version_skipped_or_put_off_is_not_asked_about() {
        assert!(Memory::default().asks("1.0.30", NOW));
        let skipped = Memory {
            skipped: "1.0.30".into(),
            ..Memory::default()
        };
        assert!(!skipped.asks("1.0.30", NOW) && skipped.asks("1.0.31", NOW));
        let later = Memory {
            put_off: NOW,
            ..Memory::default()
        };
        assert!(!later.asks("1.0.30", NOW + 71 * HOUR) && later.asks("1.0.30", NOW + 72 * HOUR));
    }

    #[test]
    fn what_is_remembered_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Memory::read(dir.path()), Memory::default());
        let m = Memory {
            checked: NOW,
            put_off: 7,
            skipped: "1.0.30".into(),
        };
        m.write(dir.path()).unwrap();
        assert_eq!(Memory::read(dir.path()), m);
        std::fs::write(dir.path().join(MEMORY_FILE), "{oops").unwrap();
        assert_eq!(Memory::read(dir.path()), Memory::default());
    }

    fn release(tag: &str, url: &str) -> String {
        serde_json::json!({ "tag_name": tag, "html_url": url }).to_string()
    }

    #[test]
    fn a_newer_release_is_offered_with_its_page() {
        let page = "https://github.com/Milvasoft/kabuk/releases/tag/v0.2.0";
        assert_eq!(
            read("0.1.0", 200, &release("v0.2.0", page)),
            Ok(Found::Newer {
                version: "0.2.0".into(),
                page: page.into()
            })
        );
        // 0.10 is newer than 0.9, not older (numbers, not text).
        assert!(matches!(
            read("0.9.0", 200, &release("v0.10.0", page)),
            Ok(Found::Newer { .. })
        ));
    }

    #[test]
    fn the_same_or_an_older_release_is_not_offered() {
        let page = "https://github.com/Milvasoft/kabuk/releases/tag/v0.1.0";
        assert_eq!(read("0.1.0", 200, &release("v0.1.0", page)), Ok(Found::Latest));
        assert_eq!(read("0.2.0", 200, &release("v0.1.5", page)), Ok(Found::Latest));
    }

    #[test]
    fn no_release_yet_is_up_to_date_and_refusals_are_errors() {
        assert_eq!(read("0.1.0", 404, "{}"), Ok(Found::Latest));
        assert_eq!(read("0.1.0", 403, "{}"), Err(UpdateError::Status(403)));
        assert_eq!(read("0.1.0", 200, "<html>"), Err(UpdateError::Answer));
        assert_eq!(read("0.1.0", 200, "{}"), Err(UpdateError::Answer));
    }

    #[test]
    fn a_page_outside_kabuks_repository_is_never_offered() {
        let found = read("0.1.0", 200, &release("v0.2.0", "https://example.com/kabuk-setup.exe"));
        assert_eq!(
            found,
            Ok(Found::Newer {
                version: "0.2.0".into(),
                page: "https://github.com/Milvasoft/kabuk/releases/latest".into()
            })
        );
    }
}
