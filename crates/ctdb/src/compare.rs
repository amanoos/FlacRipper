use crate::response::Response;

/// What the database says about one track's CRC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackResult {
    /// Some entry lists this CRC for this track; `confidence` is the highest among them.
    Matched { confidence: u32 },
    /// The disc has entries, but none lists this CRC for this track.
    NoMatch,
    /// The database answered with no entries for this disc.
    DiscNotInDatabase,
}

/// What the database says about the whole disc's CRC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscResult {
    Matched { confidence: u32 },
    NoMatch,
    DiscNotInDatabase,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompareError {
    #[error("{got} track CRCs were given but the response is for a disc of {expected} tracks")]
    TrackCount { expected: usize, got: usize },
    #[error("track {track} is not on this disc of {count} audio tracks")]
    TrackOutOfRange { track: usize, count: usize },
}

/// Compare our CRC of one audio track (`track` counts from 1) with the entries. Same rules as
/// [`compare_tracks`]; this is what a rip log needs, because it holds a single track.
pub fn compare_track(
    response: &Response,
    track: usize,
    ours: u32,
) -> Result<TrackResult, CompareError> {
    if track == 0 || track > response.track_count {
        return Err(CompareError::TrackOutOfRange {
            track,
            count: response.track_count,
        });
    }
    if response.entries.is_empty() {
        return Ok(TrackResult::DiscNotInDatabase);
    }
    let best = response
        .entries
        .iter()
        .filter(|e| ours != 0 && e.track_crcs.get(track - 1) == Some(&ours))
        .map(|e| e.confidence)
        .max();
    Ok(
        best.map_or(TrackResult::NoMatch, |confidence| TrackResult::Matched {
            confidence,
        }),
    )
}

/// Compare our CRC of every audio track (track 1 first) with the entries. A zero CRC counts for
/// nothing on either side. A match means other rips of the disc produced the same CRC; a miss
/// proves nothing.
pub fn compare_tracks(response: &Response, ours: &[u32]) -> Result<Vec<TrackResult>, CompareError> {
    if ours.len() != response.track_count {
        return Err(CompareError::TrackCount {
            expected: response.track_count,
            got: ours.len(),
        });
    }
    if response.entries.is_empty() {
        return Ok(vec![TrackResult::DiscNotInDatabase; ours.len()]);
    }
    Ok(ours
        .iter()
        .enumerate()
        .map(|(i, &crc)| {
            let best = response
                .entries
                .iter()
                .filter(|e| crc != 0 && e.track_crcs.get(i) == Some(&crc))
                .map(|e| e.confidence)
                .max();
            best.map_or(TrackResult::NoMatch, |confidence| TrackResult::Matched {
                confidence,
            })
        })
        .collect())
}

/// Compare our CRC of the whole disc's audio with the entries' `crc32` values.
pub fn compare_disc(response: &Response, ours: u32) -> DiscResult {
    if response.entries.is_empty() {
        return DiscResult::DiscNotInDatabase;
    }
    let best = response
        .entries
        .iter()
        .filter(|e| ours != 0 && e.crc32 == Some(ours))
        .map(|e| e.confidence)
        .max();
    best.map_or(DiscResult::NoMatch, |confidence| DiscResult::Matched {
        confidence,
    })
}
