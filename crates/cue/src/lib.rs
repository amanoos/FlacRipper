//! CUE sheets for the FLAC files this tool writes: a model, a renderer, and a small reader.
//!
//! The sheet states only what the tool knows. It never contains `INDEX 00`, `ISRC` or `CATALOG`
//! (the tool does not read the sub-channel), and it makes no claim about the quality of the
//! audio. The reader exists so the output can be proved by reading it back, and so a sheet from
//! another ripper can be inspected.

mod model;
mod parse;
mod render;

pub use model::{Sheet, SheetTrack};
pub use parse::{parse, ParseError, ParsedSheet, ParsedTrack};
pub use render::{msf, render};
