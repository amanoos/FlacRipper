//! The MusicBrainz disc ID: SHA-1 over the first and last track number (two upper-case hex
//! digits each) and 100 offsets (eight upper-case hex digits each), then base64 with `+`, `/`
//! and `=` written as `.`, `_` and `-`.
//!
//! Slot 0 holds the lead-out and slots 1 to 99 the tracks' starts, all as sector + 150; slots
//! that no track uses hold zero.

use drive_discovery::Toc;
use sha1::{Digest, Sha1};

/// Why a disc ID cannot be computed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("the disc has no tracks")]
    NoTracks,
    #[error("{0} tracks is more than the 99 a CD can hold")]
    TooManyTracks(usize),
    #[error("the track start addresses are not in ascending order")]
    NotAscending,
    #[error("the lead-out does not come after the last track")]
    LeadoutTooEarly,
    #[error("the drive did not report a lead-out, so the disc ID cannot be computed")]
    NoLeadout,
    #[error("the table of contents is incomplete")]
    IncompleteToc,
    #[error(
        "track {0} is a data track; this tool does not compute the MusicBrainz ID of such discs"
    )]
    DataTrack(u8),
    #[error("the first track is number {0}, not 1")]
    FirstTrackNotOne(u8),
}

/// The ID of a disc whose tracks are all audio and start at the given sectors, numbered from 1.
pub fn musicbrainz_id_from_starts(starts: &[u32], leadout: u32) -> Result<String, IdError> {
    if starts.is_empty() {
        return Err(IdError::NoTracks);
    }
    if starts.len() > 99 {
        return Err(IdError::TooManyTracks(starts.len()));
    }
    if starts.windows(2).any(|w| w[0] >= w[1]) {
        return Err(IdError::NotAscending);
    }
    if leadout <= starts[starts.len() - 1] {
        return Err(IdError::LeadoutTooEarly);
    }
    let mut text = format!("{:02X}{:02X}", 1, starts.len());
    let mut offsets = [0u32; 100];
    offsets[0] = leadout + 150;
    for (i, start) in starts.iter().enumerate() {
        offsets[i + 1] = start + 150;
    }
    for offset in offsets {
        text.push_str(&format!("{offset:08X}"));
    }
    Ok(base64_musicbrainz(&Sha1::digest(text.as_bytes())))
}

/// The ID of the disc described by a table of contents.
///
/// Refused: an incomplete table, a missing lead-out, a first track other than 1, and any data
/// track (the rule for the lead-out of such discs has no test vector here).
pub fn musicbrainz_id(toc: &Toc) -> Result<String, IdError> {
    if !toc.complete {
        return Err(IdError::IncompleteToc);
    }
    let leadout = toc.leadout_lba.ok_or(IdError::NoLeadout)?;
    if let Some(data) = toc.tracks.iter().find(|t| !t.is_audio) {
        return Err(IdError::DataTrack(data.number));
    }
    match toc.tracks.first() {
        None => return Err(IdError::NoTracks),
        Some(first) if first.number != 1 => return Err(IdError::FirstTrackNotOne(first.number)),
        Some(_) => {}
    }
    let starts: Vec<u32> = toc.tracks.iter().map(|t| t.lba_start).collect();
    musicbrainz_id_from_starts(&starts, leadout)
}

fn base64_musicbrainz(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('-');
            }
        }
    }
    out
}
