//! Text expansion (PLAN M25, DECISIONS D115): an abbreviation typed in any program is
//! erased and longer text put in its place. Everything that needs no Windows is here, as
//! pure functions: what was typed and which snippet it ends with ([`typed`]), what a
//! snippet's text becomes ([`text`]), the keys that put it there ([`plan`]), and reading
//! an installed espanso's snippets ([`espanso`]).
//!
//! What is typed is kept only in memory, never longer than the longest trigger needs, and
//! is never logged.

pub mod espanso;
pub mod plan;
pub mod text;
pub mod typed;
