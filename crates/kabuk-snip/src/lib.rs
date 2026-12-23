//! Screen capture's logic (PLAN M24, DECISIONS D113), pure: nothing here knows Windows.
//! Pictures are BGRA rows, top first; places on them are whole pixels.

pub mod code;
pub mod color;
pub mod frames;
pub mod hand;
pub mod marks;
pub mod name;
pub mod neat;
pub mod picture;
pub mod qr;
pub mod recording;
pub mod select;
pub mod stitch;
pub mod tighten;
pub mod tone;
pub mod typed;
pub mod words;
