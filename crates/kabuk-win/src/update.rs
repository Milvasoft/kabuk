//! Kabuk's latest release asked of GitHub (DECISIONS D39, D118; how the answer is read is
//! [`kabuk_core::update`]): blocking, for a worker thread.

use std::time::Duration;

use kabuk_core::update::{self, Found};

/// How long GitHub may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// GitHub's answer read from this file instead, for trying the question by hand.
const ANSWER_ENV: &str = "KABUK_RELEASE_ANSWER";
const OK: u16 = 200;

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
