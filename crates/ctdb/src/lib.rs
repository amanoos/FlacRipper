//! CTDB (the CUETools database), offline: disc identifier, CRC32 values of ripped audio,
//! response parsing and comparison. Nothing here touches the network.
//!
//! A match with the database means other people's rips of the same disc produced the same CRC.
//! A miss proves nothing either way. Nothing in this crate calls audio "accurate" or "verified"
//! except a result that is tied to a matched CRC.

mod crc;

pub use crc::{combine_crc32, crc32, Crc32};
