//! Single-pass CDDA reads: READ CD in chunks, streamed to a sink, hashed as they go.
//! This is a plain read primitive, not secure ripping; no offset is applied here.

use std::io;

use mmc_transport::{CancelToken, Cdb, Command, CommandFailure, Transport, TransportError};
use thiserror::Error;

use crate::checksum::{PcmChecksums, PcmHasher};
use crate::units::BYTES_PER_SECTOR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOptions {
    /// Sectors per READ CD. 26 sectors (61,152 bytes) stays under the 64 KiB limit that common
    /// SATA/USB bridges apply to a single transfer.
    pub chunk_sectors: u32,
    pub timeout_ms: u32,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            chunk_sectors: 26,
            timeout_ms: 15_000,
        }
    }
}

/// What was read, with checksums of exactly those bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadSummary {
    pub first_lba: u32,
    pub sectors: u32,
    pub bytes: u64,
    pub checksums: PcmChecksums,
}

impl ReadSummary {
    /// The scope the checksums apply to, so they are never quoted without it.
    pub fn scope(&self) -> String {
        if self.sectors == 0 {
            return "raw PCM, empty range".to_string();
        }
        format!(
            "raw PCM, LBA {}..{}, no offset correction",
            self.first_lba,
            self.first_lba + self.sectors - 1
        )
    }
}

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("read failed at LBA {lba}: {source}")]
    Transport {
        lba: u32,
        #[source]
        source: TransportError,
    },
    #[error("READ CD failed at LBA {lba}: {}", describe_failure(.failure))]
    CommandFailed { lba: u32, failure: CommandFailure },
    #[error("short read at LBA {lba}: expected {expected} bytes, got {got}")]
    ShortRead {
        lba: u32,
        expected: usize,
        got: usize,
    },
    #[error("could not write audio: {0}")]
    Sink(#[source] io::Error),
    #[error("cancelled after {sectors_read} sector(s)")]
    Cancelled { sectors_read: u32 },
}

/// A read that stopped early, with a summary of exactly what had been delivered to the sink
/// before it stopped.
#[derive(Debug, Error)]
#[error("{error}")]
pub struct ReadFailure {
    #[source]
    pub error: ReadError,
    pub partial: ReadSummary,
}

fn describe_failure(failure: &CommandFailure) -> String {
    match &failure.sense {
        Some(s) => format!("{}, ASC/ASCQ {:02X}/{:02X}", s.key_name(), s.asc, s.ascq),
        None => format!(
            "SCSI status {:#04x} without sense data",
            failure.scsi_status
        ),
    }
}

/// Read `sectors` sectors starting at `first_lba`, passing each chunk to `sink` and reporting
/// `(sectors_done, sectors_total)` to `progress`. Stops at the first problem; chunks already
/// handed to `sink` stay delivered and are described by [`ReadFailure::partial`].
pub fn read_range<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    first_lba: u32,
    sectors: u32,
    opts: &ReadOptions,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<ReadSummary, ReadFailure> {
    let mut hasher = PcmHasher::new();
    let mut done = 0u32;
    let outcome = read_chunks(
        transport,
        cancel,
        first_lba,
        sectors,
        opts,
        sink,
        progress,
        &mut hasher,
        &mut done,
    );
    let summary = ReadSummary {
        first_lba,
        sectors: done,
        bytes: u64::from(done) * BYTES_PER_SECTOR as u64,
        checksums: hasher.finish(),
    };
    match outcome {
        Ok(()) => Ok(summary),
        Err(error) => Err(ReadFailure {
            error,
            partial: summary,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn read_chunks<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    first_lba: u32,
    sectors: u32,
    opts: &ReadOptions,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    progress: &mut dyn FnMut(u32, u32),
    hasher: &mut PcmHasher,
    done: &mut u32,
) -> Result<(), ReadError> {
    let chunk = opts.chunk_sectors.max(1);
    while *done < sectors {
        if cancel.is_cancelled() {
            return Err(ReadError::Cancelled {
                sectors_read: *done,
            });
        }
        let count = chunk.min(sectors - *done);
        let lba = first_lba + *done;
        let expected = count as usize * BYTES_PER_SECTOR;
        let cmd = Command::new(Cdb::read_cd(lba, count, false), expected, opts.timeout_ms);

        let response = transport.execute(&cmd, cancel).map_err(|e| match e {
            TransportError::Cancelled => ReadError::Cancelled {
                sectors_read: *done,
            },
            source => ReadError::Transport { lba, source },
        })?;
        let data = response
            .into_data()
            .map_err(|failure| ReadError::CommandFailed { lba, failure })?;
        if data.len() != expected {
            return Err(ReadError::ShortRead {
                lba,
                expected,
                got: data.len(),
            });
        }

        // Only bytes the sink accepted count as read, so the checksums match the output.
        sink(&data).map_err(ReadError::Sink)?;
        hasher.update(&data);
        *done += count;
        progress(*done, sectors);
    }
    Ok(())
}
