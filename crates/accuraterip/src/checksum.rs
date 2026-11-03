/// Frames (stereo samples) in one CD sector.
const FRAMES_PER_SECTOR: u32 = 588;
/// AccurateRip ignores this many sectors at the start of the disc's first track and at the end
/// of its last track, because drives cannot all read across the disc edges.
const SKIPPED_SECTORS: u32 = 5;
const SKIPPED_FRAMES: u32 = SKIPPED_SECTORS * FRAMES_PER_SECTOR;

/// Where a track sits on the disc; the first and last track are checksummed differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackPosition {
    pub is_first: bool,
    pub is_last: bool,
}

impl TrackPosition {
    /// Position of `track` (1-based) on a disc of `audio_tracks` audio tracks.
    pub fn of(track: u8, audio_tracks: u8) -> Self {
        TrackPosition {
            is_first: track == 1,
            is_last: track == audio_tracks,
        }
    }
}

/// The two checksums AccurateRip stores for a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackChecksum {
    pub v1: u32,
    pub v2: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChecksumError {
    #[error("the track has {got} frames but {expected} were expected")]
    LengthMismatch { expected: u32, got: u64 },
    #[error("{0} byte(s) at the end do not make a whole 4-byte frame")]
    PartialFrame(usize),
}

/// Computes both checksums while the audio goes by, so a track is never read a second time.
///
/// Each frame is the little-endian 32-bit value of its left sample (low half) and right sample
/// (high half), counted from position 1. v1 adds `frame * position` in 32-bit arithmetic; v2
/// adds the low and the high half of the 64-bit product. Frames before position 2940 count only
/// outside the disc's first track; frames after `total - 2940` only outside its last.
pub struct ChecksumStream {
    from: u64,
    to: u64,
    total: u32,
    seen: u64,
    v1: u32,
    v2: u32,
    /// Bytes of a frame that arrived split across `update` calls.
    pending: [u8; 4],
    pending_len: usize,
}

impl ChecksumStream {
    pub fn new(position: TrackPosition, total_frames: u32) -> Self {
        let from = if position.is_first {
            u64::from(SKIPPED_FRAMES)
        } else {
            0
        };
        // A last track shorter than the skip counts nothing.
        let to = if position.is_last {
            u64::from(total_frames.saturating_sub(SKIPPED_FRAMES))
        } else {
            u64::from(total_frames)
        };
        ChecksumStream {
            from,
            to,
            total: total_frames,
            seen: 0,
            v1: 0,
            v2: 0,
            pending: [0; 4],
            pending_len: 0,
        }
    }

    fn frame(&mut self, value: u32) {
        self.seen += 1;
        let position = self.seen;
        if position >= self.from && position <= self.to {
            let product = u64::from(value).wrapping_mul(position);
            self.v1 = self.v1.wrapping_add(product as u32);
            self.v2 = self
                .v2
                .wrapping_add((product >> 32) as u32)
                .wrapping_add(product as u32);
        }
    }

    pub fn update(&mut self, mut bytes: &[u8]) {
        if self.pending_len > 0 {
            let take = (4 - self.pending_len).min(bytes.len());
            self.pending[self.pending_len..self.pending_len + take].copy_from_slice(&bytes[..take]);
            self.pending_len += take;
            bytes = &bytes[take..];
            if self.pending_len < 4 {
                return;
            }
            self.pending_len = 0;
            self.frame(u32::from_le_bytes(self.pending));
        }
        let (frames, rest) = bytes.as_chunks::<4>();
        for f in frames {
            self.frame(u32::from_le_bytes(*f));
        }
        self.pending[..rest.len()].copy_from_slice(rest);
        self.pending_len = rest.len();
    }

    pub fn finish(self) -> Result<TrackChecksum, ChecksumError> {
        if self.pending_len > 0 {
            return Err(ChecksumError::PartialFrame(self.pending_len));
        }
        if self.seen != u64::from(self.total) {
            return Err(ChecksumError::LengthMismatch {
                expected: self.total,
                got: self.seen,
            });
        }
        Ok(TrackChecksum {
            v1: self.v1,
            v2: self.v2,
        })
    }
}

/// Both checksums of a whole track held in memory.
pub fn checksum(position: TrackPosition, pcm: &[u8]) -> Result<TrackChecksum, ChecksumError> {
    let frames = u32::try_from(pcm.len() / 4).unwrap_or(u32::MAX);
    let mut stream = ChecksumStream::new(position, frames);
    stream.update(pcm);
    stream.finish()
}
