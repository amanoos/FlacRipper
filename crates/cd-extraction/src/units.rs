use std::fmt;

/// Bytes in one stereo frame: 16-bit left + 16-bit right.
pub const BYTES_PER_FRAME: usize = 4;
/// Stereo frames in one CDDA sector.
pub const FRAMES_PER_SECTOR: u32 = 588;
/// User-data bytes in one CDDA sector.
pub const BYTES_PER_SECTOR: usize = 2352;

const SECTORS_PER_SECOND: u32 = 75;
/// MSF addresses count from 2 seconds before LBA 0.
const MSF_LEAD_IN_SECTORS: u32 = 150;

/// Minutes, seconds, frames (sectors) as printed on a disc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Msf {
    pub minutes: u32,
    pub seconds: u32,
    pub frames: u32,
}

impl fmt::Display for Msf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}",
            self.minutes, self.seconds, self.frames
        )
    }
}

pub fn lba_to_msf(lba: u32) -> Msf {
    let total = lba + MSF_LEAD_IN_SECTORS;
    Msf {
        minutes: total / (SECTORS_PER_SECOND * 60),
        seconds: total / SECTORS_PER_SECOND % 60,
        frames: total % SECTORS_PER_SECOND,
    }
}

/// `None` for a malformed MSF or one that falls before LBA 0 (inside the lead-in).
pub fn msf_to_lba(msf: Msf) -> Option<u32> {
    if msf.seconds >= 60 || msf.frames >= SECTORS_PER_SECOND {
        return None;
    }
    let total = msf
        .minutes
        .checked_mul(60)?
        .checked_add(msf.seconds)?
        .checked_mul(SECTORS_PER_SECOND)?
        .checked_add(msf.frames)?;
    total.checked_sub(MSF_LEAD_IN_SECTORS)
}

/// First frame of a sector. Negative LBAs address the lead-in.
pub fn lba_to_frame(lba: i64) -> i64 {
    lba * i64::from(FRAMES_PER_SECTOR)
}

/// The sector containing `frame` (floor division, so negative frames land in the lead-in).
pub fn frame_to_lba(frame: i64) -> i64 {
    frame.div_euclid(i64::from(FRAMES_PER_SECTOR))
}

pub fn frames_to_bytes(frames: u64) -> u64 {
    frames * BYTES_PER_FRAME as u64
}
