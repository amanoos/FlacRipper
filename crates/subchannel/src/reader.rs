//! Reading Q frames from a drive with READ CD, and probing what the drive can return.
//!
//! The same opcode that reads audio is used, asking for the raw P-W sub-channel either alone
//! (96 bytes per sector) or after the 2352 audio bytes. Nothing is written to the drive.

use mmc_transport::{CancelToken, Cdb, Command, Transport, TransportError};
use thiserror::Error;

use crate::q::{decode_q, QError, QFrame, RAW_PW_BYTES};

const AUDIO_BYTES: usize = 2352;
const TIMEOUT_MS: u32 = 10_000;
/// Sectors read by each way of asking in the probe.
pub const PROBE_SECTORS: u32 = 16;

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("the command did not reach the drive or was cancelled: {0}")]
    Transport(String),
    #[error("the drive refused the sub-channel read at LBA {lba}: {detail}")]
    Refused { lba: u32, detail: String },
    #[error("the drive returned {got} bytes at LBA {lba}, expected {expected}")]
    Short {
        lba: u32,
        expected: usize,
        got: usize,
    },
}

/// A way to get the Q frames of consecutive sectors; the real one asks a drive, tests supply a
/// model of a disc.
pub trait QSource {
    /// One entry per sector from `lba`: the decoded frame, or why this sector's Q is unusable.
    fn read_q(&mut self, lba: u32, count: u32) -> Result<Vec<Result<QFrame, QError>>, ReadError>;
}

/// How the sub-channel is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// 96 bytes per sector, sub-channel only.
    SubOnly,
    /// 2352 audio bytes, then 96 sub-channel bytes, per sector.
    WithUserData,
}

pub struct DriveQ<'a, T: Transport + ?Sized> {
    transport: &'a T,
    cancel: &'a CancelToken,
    layout: Layout,
}

impl<'a, T: Transport + ?Sized> DriveQ<'a, T> {
    pub fn new(transport: &'a T, cancel: &'a CancelToken, layout: Layout) -> Self {
        Self {
            transport,
            cancel,
            layout,
        }
    }
}

impl<T: Transport + ?Sized> QSource for DriveQ<'_, T> {
    fn read_q(&mut self, lba: u32, count: u32) -> Result<Vec<Result<QFrame, QError>>, ReadError> {
        let with_user = self.layout == Layout::WithUserData;
        let per_sector = RAW_PW_BYTES + if with_user { AUDIO_BYTES } else { 0 };
        let expected = per_sector * count as usize;
        let cmd = Command::new(
            Cdb::read_cd_sub(lba, count, with_user),
            expected,
            TIMEOUT_MS,
        );
        let response = self
            .transport
            .execute(&cmd, self.cancel)
            .map_err(|e: TransportError| ReadError::Transport(e.to_string()))?;
        let data = response.into_data().map_err(|f| ReadError::Refused {
            lba,
            detail: match &f.sense {
                Some(s) => format!(
                    "SCSI sense key {:#x}, ASC {:#04x}/{:#04x}",
                    s.key, s.asc, s.ascq
                ),
                None => format!("SCSI status {:#04x}", f.scsi_status),
            },
        })?;
        if data.len() != expected {
            return Err(ReadError::Short {
                lba,
                expected,
                got: data.len(),
            });
        }
        Ok(data
            .chunks_exact(per_sector)
            .map(|sector| decode_q(&sector[per_sector - RAW_PW_BYTES..]))
            .collect())
    }
}

/// What one way of asking returned for the probe's sectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeSample {
    pub sectors: usize,
    /// Sectors whose Q passed its CRC.
    pub good: usize,
    /// Sectors whose Q did not decode (bad CRC or an unreadable field).
    pub bad: usize,
    /// The first frame that decoded, if any.
    pub first: Option<QFrame>,
}

/// What the drive did when asked each way, at one LBA. A way that failed carries the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeReport {
    pub lba: u32,
    pub sub_only: Result<ProbeSample, String>,
    pub with_user_data: Result<ProbeSample, String>,
}

impl ProbeReport {
    /// Whether asking for the sub-channel alone gave frames that pass their CRC.
    pub fn sub_only_usable(&self) -> bool {
        self.sub_only.as_ref().is_ok_and(|s| s.good > 0)
    }

    /// Whether asking with the audio bytes gave frames that pass their CRC.
    pub fn with_user_data_usable(&self) -> bool {
        self.with_user_data.as_ref().is_ok_and(|s| s.good > 0)
    }
}

fn sample<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    layout: Layout,
    lba: u32,
) -> Result<ProbeSample, String> {
    let frames = DriveQ::new(transport, cancel, layout)
        .read_q(lba, PROBE_SECTORS)
        .map_err(|e| e.to_string())?;
    let good = frames.iter().filter(|f| f.is_ok()).count();
    Ok(ProbeSample {
        sectors: frames.len(),
        good,
        bad: frames.len() - good,
        first: frames.into_iter().find_map(Result::ok),
    })
}

/// Ask the drive for the Q frames of `PROBE_SECTORS` sectors from `lba`, each way in turn, and
/// say what came back. Both ways are always tried so that both results are on record.
pub fn probe<T: Transport + ?Sized>(transport: &T, cancel: &CancelToken, lba: u32) -> ProbeReport {
    ProbeReport {
        lba,
        sub_only: sample(transport, cancel, Layout::SubOnly, lba),
        with_user_data: sample(transport, cancel, Layout::WithUserData, lba),
    }
}
