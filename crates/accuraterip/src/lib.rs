//! AccurateRip, offline: disc identifiers, track checksums, database-entry parsing and
//! comparison. Nothing here touches the network.
//!
//! A match with the database means other people's rips of the same pressing produced the same
//! checksum. A miss proves nothing either way. Nothing in this crate calls audio "accurate" or
//! "verified" except a result that is tied to a matched checksum.

mod checksum;
mod compare;
mod entry;
mod ids;

pub use checksum::{checksum, ChecksumError, ChecksumStream, TrackChecksum, TrackPosition};
pub use compare::{compare_track, CompareError, TrackResult};
pub use entry::{Chunk, DatabaseEntry, EntryError, TrackEntry};
pub use ids::{DiscIds, IdError};
