//! CTDB (the CUETools database), offline: disc identifier, CRC32 values of ripped audio,
//! response parsing and comparison. Nothing here touches the network.
//!
//! A match with the database means other people's rips of the same disc produced the same CRC.
//! A miss proves nothing either way. Nothing in this crate calls audio "accurate" or "verified"
//! except a result that is tied to a matched CRC.

mod compare;
mod crc;
mod id;
mod metadata;
mod response;

pub use compare::{
    compare_disc, compare_track, compare_tracks, CompareError, DiscResult, TrackResult,
};
pub use crc::{combine_crc32, crc32, Crc32, DiscCrc, TrackCrc, DISC_SKIP_FRAMES};
pub use id::{
    ctdb_id, ctdb_id_from_starts, lookup_url, lookup_url_from_starts, metadata_url,
    metadata_url_from_starts, IdError,
};
pub use metadata::{parse_metadata_answer, Metadata, Named};
pub use response::{parse_response, Entry, Response, ResponseError, MAX_RESPONSE_BYTES};
