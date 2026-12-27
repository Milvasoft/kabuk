//! Text expansion on the bar thread (DECISIONS D115): while `[expansion]` is on, its thread
//! ([`crate::expand`]) watches what is typed; it starts afresh when the settings or the
//! language change. Off, nothing of it runs and the keyboard hook tells nobody of a key.

use kabuk_core::config::Expansion;
use kabuk_i18n::Lang;

use super::Shared;
use crate::expand::ExpansionThread;

#[derive(Default)]
pub(super) struct ExpansionState {
    thread: Option<ExpansionThread>,
    /// The settings the thread was last started with, or stopped for.
    applied: Option<(Expansion, Lang)>,
}

/// Whether there is anything to watch for.
fn wanted(e: &Expansion) -> bool {
    e.enabled && (e.import_espanso || !e.snippets.is_empty())
}

impl Shared {
    /// Starts, restarts or stops the watching (at the start and on every change). Not in a
    /// Kabuk that takes no shortcuts (a test's): the keys are not its own.
    pub(super) fn apply_expansion(&mut self) {
        let now = (self.config().expansion.clone(), self.i18n.lang());
        if self.expansion.applied.as_ref() == Some(&now) {
            return;
        }
        // The old one goes first: both tell the hook where the keys go.
        self.expansion.thread = None;
        if self.shortcuts && wanted(&now.0) {
            self.expansion.thread = ExpansionThread::start(now.0.clone(), now.1)
                .map_err(|e| tracing::warn!(error = %e, "text expansion not started"))
                .ok();
        }
        self.expansion.applied = Some(now);
    }
}

#[cfg(test)]
mod tests {
    //! Off as it comes; on with nothing to watch for; with only one of the two sources.
    use super::*;
    use kabuk_core::config::Snippet;

    #[test]
    fn nothing_runs_without_something_to_watch_for() {
        let e = |enabled, import_espanso, own: usize| Expansion {
            enabled,
            import_espanso,
            snippets: vec![Snippet::default(); own],
            ..Expansion::default()
        };
        assert!(!wanted(&Expansion::default()));
        assert!(!wanted(&e(false, true, 1)));
        assert!(!wanted(&e(true, false, 0)));
        assert!(wanted(&e(true, true, 0)));
        assert!(wanted(&e(true, false, 1)));
    }
}
