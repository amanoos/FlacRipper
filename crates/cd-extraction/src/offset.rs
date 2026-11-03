//! The read-offset contract.
//!
//! With offset `o`, the drive's audio appears `o` frames late: true frame `j` is found at raw
//! position `j + o`, so `raw[r] == true[r - o]`. A positive offset therefore needs data past
//! the end of the readable area (lead-out) to reach the last frames of a disc, and a negative
//! offset needs data before the start (lead-in) to reach the first frames.
//!
//! Frames outside the readable area are reported as [`Unavailable`]; they are never invented.

use std::fmt;
use std::ops::Range;

use thiserror::Error;

use crate::units::{frame_to_lba, BYTES_PER_FRAME, BYTES_PER_SECTOR, FRAMES_PER_SECTOR};

/// A drive read offset in stereo frames, in this project's single internal convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SampleOffset(pub i32);

/// How an external source writes offsets. Every external value goes through
/// [`SampleOffset::from_database`]; nothing else converts signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseConvention {
    /// AccurateRip's published offsets: positive means the drive's audio appears late.
    /// Identical to the internal convention.
    AccurateRip,
    /// A source that states the opposite sign.
    Negated,
}

impl SampleOffset {
    pub fn from_database(value: i32, convention: DatabaseConvention) -> Self {
        match convention {
            DatabaseConvention::AccurateRip => Self(value),
            DatabaseConvention::Negated => Self(value.saturating_neg()),
        }
    }

    pub fn to_database(self, convention: DatabaseConvention) -> i32 {
        match convention {
            DatabaseConvention::AccurateRip => self.0,
            DatabaseConvention::Negated => self.0.saturating_neg(),
        }
    }
}

impl fmt::Display for SampleOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0 {
            write!(f, "0")
        } else {
            write!(f, "{:+}", self.0)
        }
    }
}

/// Part of a requested range lies outside what the drive can return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "{frames_before} frame(s) lie before and {frames_after} after the readable area; \
     they cannot be read at this offset"
)]
pub struct Unavailable {
    pub frames_before: u64,
    pub frames_after: u64,
}

/// Which whole sectors to read, and which frames to keep from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadPlan {
    pub first_lba: i64,
    pub sector_count: u32,
    /// Frames to drop from the start of the first sector.
    pub skip_frames: u32,
    /// Frames of true audio the window holds.
    pub frames: u32,
}

impl ReadPlan {
    /// The corrected audio inside the raw bytes of the planned sectors, or `None` if `raw` is
    /// shorter than the planned sectors.
    pub fn window<'a>(&self, raw: &'a [u8]) -> Option<&'a [u8]> {
        if raw.len() < self.sector_count as usize * BYTES_PER_SECTOR {
            return None;
        }
        let start = self.skip_frames as usize * BYTES_PER_FRAME;
        raw.get(start..start + self.frames as usize * BYTES_PER_FRAME)
    }
}

/// Plan the read of `frames` true frames starting at `true_start` (counted from LBA 0).
///
/// `readable` is the range of raw frame positions the drive can return, for example
/// `0..leadout_lba * 588` when lead-in and lead-out cannot be read.
pub fn plan_read(
    true_start: i64,
    frames: u32,
    offset: SampleOffset,
    readable: Range<i64>,
) -> Result<ReadPlan, Unavailable> {
    let raw_start = true_start.saturating_add(i64::from(offset.0));
    if frames == 0 {
        return Ok(ReadPlan {
            first_lba: frame_to_lba(raw_start),
            sector_count: 0,
            skip_frames: 0,
            frames: 0,
        });
    }
    let len = i64::from(frames);
    let raw_end = raw_start.saturating_add(len);

    let before = (readable.start - raw_start).clamp(0, len);
    let after = (raw_end - readable.end).clamp(0, len);
    if before > 0 || after > 0 {
        return Err(Unavailable {
            frames_before: before as u64,
            frames_after: after as u64,
        });
    }

    let sector = i64::from(FRAMES_PER_SECTOR);
    let first_lba = frame_to_lba(raw_start);
    let last_lba = frame_to_lba(raw_end - 1);
    Ok(ReadPlan {
        first_lba,
        sector_count: (last_lba - first_lba + 1) as u32,
        skip_frames: raw_start.rem_euclid(sector) as u32,
        frames,
    })
}
