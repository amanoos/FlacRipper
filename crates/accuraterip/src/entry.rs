use crate::DiscIds;

/// Why a database entry file could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EntryError {
    #[error("the entry file is empty")]
    Empty,
    #[error("the chunk at byte {at} says it has no tracks")]
    ZeroTracks { at: usize },
    #[error("the entry file is cut short or has extra bytes in the chunk at byte {at}")]
    Truncated { at: usize },
}

/// One submitted result for one track: how many submissions agree (`confidence`) and the
/// checksum they produced. AccurateRip stores either the v1 or the v2 checksum here, depending
/// on the submitting software, so a track matches if our v1 or our v2 equals it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackEntry {
    pub confidence: u8,
    pub checksum: u32,
    /// A second checksum of a short stretch of the track, used by other software to estimate
    /// offsets. It is read and kept, and not used here.
    pub frame_450: u32,
}

/// The entries for one pressing of the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub ids: DiscIds,
    pub tracks: Vec<TrackEntry>,
}

/// A parsed database file: one chunk per known pressing of the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseEntry {
    pub chunks: Vec<Chunk>,
}

const HEADER_BYTES: usize = 13;
const TRACK_BYTES: usize = 9;

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

impl DatabaseEntry {
    /// Parse the file as the database serves it: back-to-back chunks, each a 13-byte header
    /// (track count, id1, id2, CDDB id) followed by 9 bytes per track (confidence, checksum,
    /// second checksum), integers little-endian. The layout is from third-party descriptions,
    /// so anything that does not fit it exactly is an error.
    pub fn parse(bytes: &[u8]) -> Result<Self, EntryError> {
        if bytes.is_empty() {
            return Err(EntryError::Empty);
        }
        let mut chunks = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let header = bytes
                .get(at..at + HEADER_BYTES)
                .ok_or(EntryError::Truncated { at })?;
            let count = usize::from(header[0]);
            if count == 0 {
                return Err(EntryError::ZeroTracks { at });
            }
            let body = bytes
                .get(at + HEADER_BYTES..at + HEADER_BYTES + count * TRACK_BYTES)
                .ok_or(EntryError::Truncated { at })?;
            chunks.push(Chunk {
                ids: DiscIds {
                    track_count: header[0],
                    id1: le32(&header[1..5]),
                    id2: le32(&header[5..9]),
                    cddb: le32(&header[9..13]),
                },
                tracks: body
                    .chunks(TRACK_BYTES)
                    .map(|t| TrackEntry {
                        confidence: t[0],
                        checksum: le32(&t[1..5]),
                        frame_450: le32(&t[5..9]),
                    })
                    .collect(),
            });
            at += HEADER_BYTES + count * TRACK_BYTES;
        }
        Ok(DatabaseEntry { chunks })
    }
}
