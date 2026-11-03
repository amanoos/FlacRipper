use crate::{DatabaseEntry, DiscIds, TrackChecksum};

/// What comparing one track with a database entry found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackResult {
    /// At least one submission has a checksum equal to ours. The confidences are the highest
    /// number of agreeing submissions behind a matching entry, for our v1 and our v2 checksum.
    /// At least one of them is present.
    Matched {
        v1_confidence: Option<u32>,
        v2_confidence: Option<u32>,
    },
    /// The disc is in the database but no submission has our checksum. This does not show the
    /// rip is wrong: the pressing may differ, or the alignment may.
    NoMatch,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompareError {
    #[error("the entry file holds no data for this disc")]
    DiscNotInEntry,
    #[error("track {track} is not on a disc of {tracks} audio tracks")]
    TrackOutOfRange { track: u8, tracks: u8 },
}

/// Compare the checksums of `track` (1-based) with every pressing in `entry` that has this
/// disc's IDs. An entry with confidence 0 has no submissions behind it and counts for nothing.
pub fn compare_track(
    entry: &DatabaseEntry,
    ids: &DiscIds,
    track: u8,
    ours: TrackChecksum,
) -> Result<TrackResult, CompareError> {
    if track == 0 || track > ids.track_count {
        return Err(CompareError::TrackOutOfRange {
            track,
            tracks: ids.track_count,
        });
    }
    let mut seen = false;
    let mut v1 = None::<u32>;
    let mut v2 = None::<u32>;
    for chunk in entry.chunks.iter().filter(|c| c.ids == *ids) {
        seen = true;
        let Some(theirs) = chunk.tracks.get(usize::from(track) - 1) else {
            continue;
        };
        let confidence = u32::from(theirs.confidence);
        if confidence == 0 {
            continue;
        }
        if theirs.checksum == ours.v1 {
            v1 = v1.max(Some(confidence));
        }
        if theirs.checksum == ours.v2 {
            v2 = v2.max(Some(confidence));
        }
    }
    if !seen {
        return Err(CompareError::DiscNotInEntry);
    }
    Ok(if v1.is_some() || v2.is_some() {
        TrackResult::Matched {
            v1_confidence: v1,
            v2_confidence: v2,
        }
    } else {
        TrackResult::NoMatch
    })
}
