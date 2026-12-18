//! The secure-read engine.
//!
//! Pass 1 reads the range and keeps only a digest per sector. A flush read then pushes the range
//! out of the drive's cache, and pass 2 reads it again; a sector whose two reads match is
//! accepted and written. A sector that does not match is read again one sector at a time, each
//! time after a flush, until one value has been read often enough and more often than any other,
//! or the read limit is reached. Nothing here uses C2 data or a database.

use std::cell::Cell;
use std::io;

use cd_extraction::{read_range, PcmChecksums, PcmHasher, ReadError, ReadOptions};
use mmc_transport::{CancelToken, Transport};
use thiserror::Error;

use crate::classify::{classify, Counts, TrackStatus};
use crate::compare::{digest, Digest, SectorOutcome, SectorReads, SECTOR_BYTES};
use crate::flush::{choose_flush_region, FlushRegion};

/// Read problems kept in full in the result; the total is always counted.
const MAX_RECORDED_PROBLEMS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LbaRange {
    pub first: u32,
    pub sectors: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Reads of one value needed to accept a sector (it must also lead every other value).
    pub min_matches: u32,
    /// Reads of one sector before giving up, counting the two regular passes.
    pub max_reads: u32,
    /// Sectors per READ CD.
    pub chunk_sectors: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            min_matches: 2,
            max_reads: 8,
            chunk_sectors: 26,
        }
    }
}

/// What can end a read before its range is done: the person cancelling, and the time running out.
#[derive(Clone, Copy)]
pub struct RunControl<'a> {
    pub cancel: &'a CancelToken,
    /// Says whether the time allowed for the range has run out. Asked between reads, so a read
    /// already in progress finishes first (a drive gives up on a command in at most the
    /// transport's own time-out); then the run stops with [`Stop::TimedOut`].
    pub expired: &'a dyn Fn() -> bool,
}

impl<'a> RunControl<'a> {
    /// No time limit: only a cancel ends the run early.
    pub fn untimed(cancel: &'a CancelToken) -> Self {
        Self {
            cancel,
            expired: &|| false,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SecureReadError {
    #[error("nothing to read: the range is empty")]
    EmptyRange,
    #[error("invalid retry policy: {0}")]
    InvalidPolicy(&'static str),
    #[error("the disc has no room for a cache-flush read away from this range")]
    NoFlushRegion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Pass 1 or 2 has handled `done` of `total` sectors.
    Pass { pass: u8, done: u32, total: u32 },
    /// A questionable sector is being read again.
    Retrying { lba: u32 },
}

/// How many times each distinct value of a sector was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueSeen {
    pub digest: Digest,
    pub count: u32,
}

/// A sector that was not simply verified by its first two reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectorIssue {
    pub lba: u32,
    pub outcome: SectorOutcome,
    pub reads: u32,
    pub failed_reads: u32,
    pub values: Vec<ValueSeen>,
    /// No bytes were ever read for the chosen value, so silence was written in its place.
    pub written_as_silence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadProblem {
    pub lba: u32,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    /// The time allowed for the range ran out. The sectors written so far stay valid, the rest
    /// were not read, and the run goes no further. Unlike a cancel it ends this read only.
    TimedOut,
    /// The output sink refused bytes; nothing further was read.
    OutputFailed(String),
}

#[derive(Debug, Clone)]
pub struct SecureReadResult {
    pub range: LbaRange,
    pub policy: RetryPolicy,
    pub counts: Counts,
    pub issues: Vec<SectorIssue>,
    /// The first [`MAX_RECORDED_PROBLEMS`] failed reads (chunk or sector).
    pub read_problems: Vec<ReadProblem>,
    pub read_problem_total: u32,
    pub flush_region: FlushRegion,
    pub flush_reads: u32,
    /// Flush reads that failed part-way; the head still moved away, but the flush is incomplete.
    pub flush_failures: u32,
    /// Checksums of exactly the bytes handed to the sink.
    pub checksums: PcmChecksums,
    pub bytes_written: u64,
    pub stopped: Option<Stop>,
}

impl SecureReadResult {
    pub fn status(&self) -> TrackStatus {
        classify(&self.counts, self.stopped.is_some())
    }
}

enum BlockError {
    Cancelled,
    Failed(String),
}

struct Engine<'a, T: Transport + ?Sized> {
    transport: &'a T,
    cancel: &'a CancelToken,
    /// True once the time allowed has run out; asked between reads, never during one.
    expired: &'a dyn Fn() -> bool,
    timed_out: Cell<bool>,
    opts: ReadOptions,
    policy: RetryPolicy,
    flush: FlushRegion,
    flush_reads: u32,
    flush_failures: u32,
    problems: Vec<ReadProblem>,
    problem_total: u32,
}

impl<T: Transport + ?Sized> Engine<'_, T> {
    /// Has the time allowed run out? Remembered, so that the stop is named for what it was.
    fn out_of_time(&self) -> bool {
        if !self.timed_out.get() && (self.expired)() {
            self.timed_out.set(true);
        }
        self.timed_out.get()
    }

    /// Why a read that returned `false` or a cancelled block stopped.
    fn stop(&self) -> Stop {
        if self.timed_out.get() && !self.cancel.is_cancelled() {
            Stop::TimedOut
        } else {
            Stop::Cancelled
        }
    }

    fn read_block(&self, lba: u32, count: u32) -> Result<Vec<u8>, BlockError> {
        let mut buf = Vec::with_capacity(count as usize * SECTOR_BYTES);
        read_range(
            self.transport,
            self.cancel,
            lba,
            count,
            &self.opts,
            &mut |bytes| {
                buf.extend_from_slice(bytes);
                Ok(())
            },
            &mut |_, _| {},
        )
        .map(|_| buf)
        .map_err(|failure| match failure.error {
            ReadError::Cancelled { .. } => BlockError::Cancelled,
            other => BlockError::Failed(other.to_string()),
        })
    }

    fn note_problem(&mut self, lba: u32, message: String) {
        self.problem_total += 1;
        if self.problems.len() < MAX_RECORDED_PROBLEMS {
            self.problems.push(ReadProblem { lba, message });
        }
    }

    /// Read the flush region and throw the data away. `false` means the run was cancelled or ran
    /// out of time (see [`Engine::stop`]).
    fn flush_cache(&mut self) -> bool {
        if self.out_of_time() {
            return false;
        }
        self.flush_reads += 1;
        let outcome = read_range(
            self.transport,
            self.cancel,
            self.flush.lba,
            self.flush.sectors,
            &self.opts,
            &mut |_| Ok(()),
            &mut |_, _| {},
        );
        match outcome {
            Ok(_) => true,
            Err(f) if matches!(f.error, ReadError::Cancelled { .. }) => false,
            Err(f) => {
                self.flush_failures += 1;
                self.note_problem(self.flush.lba, format!("cache-flush read: {}", f.error));
                true
            }
        }
    }

    /// Read a questionable sector again, after a flush, until it is decided or out of reads.
    /// `false` means the run was cancelled or ran out of time.
    fn retry_sector(
        &mut self,
        lba: u32,
        reads: &mut SectorReads,
        progress: &mut dyn FnMut(Progress),
    ) -> bool {
        while reads.accepted(self.policy.min_matches).is_none()
            && reads.total_reads() < self.policy.max_reads
        {
            if self.out_of_time() {
                return false;
            }
            progress(Progress::Retrying { lba });
            if !self.flush_cache() {
                return false;
            }
            match self.read_block(lba, 1) {
                Ok(bytes) => reads.record(&bytes),
                Err(BlockError::Cancelled) => return false,
                Err(BlockError::Failed(message)) => {
                    reads.record_failure();
                    self.note_problem(lba, message);
                }
            }
        }
        true
    }
}

fn issue_for(lba: u32, reads: &SectorReads, outcome: SectorOutcome, silence: bool) -> SectorIssue {
    SectorIssue {
        lba,
        outcome,
        reads: reads.total_reads(),
        failed_reads: reads.failed_reads(),
        values: reads
            .observed()
            .iter()
            .map(|o| ValueSeen {
                digest: o.digest,
                count: o.count,
            })
            .collect(),
        written_as_silence: silence,
    }
}

/// Read `range` securely and hand the audio, in order, to `sink`.
///
/// The sink receives exactly one chunk per call; whatever it has received stays valid if the run
/// is cancelled. An unreadable sector is written as silence and listed, never counted as verified.
///
/// `control` carries the cancel token and the time check; see [`RunControl`].
pub fn secure_read<T: Transport + ?Sized>(
    transport: &T,
    control: RunControl<'_>,
    range: LbaRange,
    leadout_lba: u32,
    policy: &RetryPolicy,
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    progress: &mut dyn FnMut(Progress),
) -> Result<SecureReadResult, SecureReadError> {
    if range.sectors == 0 {
        return Err(SecureReadError::EmptyRange);
    }
    if policy.min_matches < 2 {
        return Err(SecureReadError::InvalidPolicy(
            "at least 2 matching reads are needed",
        ));
    }
    if policy.max_reads < policy.min_matches {
        return Err(SecureReadError::InvalidPolicy(
            "the read limit is below the matches needed",
        ));
    }
    if policy.chunk_sectors == 0 {
        return Err(SecureReadError::InvalidPolicy("chunk size is zero"));
    }
    let flush = choose_flush_region(range.first, range.sectors, leadout_lba)
        .ok_or(SecureReadError::NoFlushRegion)?;

    let mut engine = Engine {
        transport,
        cancel: control.cancel,
        expired: control.expired,
        timed_out: Cell::new(false),
        opts: ReadOptions {
            chunk_sectors: policy.chunk_sectors,
            ..ReadOptions::default()
        },
        policy: *policy,
        flush,
        flush_reads: 0,
        flush_failures: 0,
        problems: Vec::new(),
        problem_total: 0,
    };
    let mut counts = Counts {
        expected: range.sectors,
        ..Counts::default()
    };
    let mut issues = Vec::new();
    let mut hasher = PcmHasher::new();
    let mut bytes_written = 0u64;
    let mut stopped = None;

    'run: {
        // Pass 1: digests only.
        let mut first: Vec<Option<Digest>> = Vec::with_capacity(range.sectors as usize);
        let mut done = 0;
        while done < range.sectors {
            if engine.out_of_time() {
                stopped = Some(engine.stop());
                break 'run;
            }
            let count = policy.chunk_sectors.min(range.sectors - done);
            match engine.read_block(range.first + done, count) {
                Ok(bytes) => first.extend(
                    bytes
                        .as_chunks::<SECTOR_BYTES>()
                        .0
                        .iter()
                        .map(|s| Some(digest(s))),
                ),
                Err(BlockError::Cancelled) => {
                    stopped = Some(engine.stop());
                    break 'run;
                }
                Err(BlockError::Failed(message)) => {
                    engine.note_problem(range.first + done, message);
                    first.extend((0..count).map(|_| None));
                }
            }
            done += count;
            progress(Progress::Pass {
                pass: 1,
                done,
                total: range.sectors,
            });
        }

        // Push the range out of the cache before the second read of any of it.
        if !engine.flush_cache() {
            stopped = Some(engine.stop());
            break 'run;
        }

        // Pass 2: read again, compare, retry what does not match, and write in order.
        let mut done = 0;
        while done < range.sectors {
            if engine.out_of_time() {
                stopped = Some(engine.stop());
                break 'run;
            }
            let count = policy.chunk_sectors.min(range.sectors - done);
            let block = match engine.read_block(range.first + done, count) {
                Ok(bytes) => Some(bytes),
                Err(BlockError::Cancelled) => {
                    stopped = Some(engine.stop());
                    break 'run;
                }
                Err(BlockError::Failed(message)) => {
                    engine.note_problem(range.first + done, message);
                    None
                }
            };
            let mut out = Vec::with_capacity(count as usize * SECTOR_BYTES);
            for i in 0..count {
                let lba = range.first + done + i;
                let mut reads = SectorReads::new();
                match first[(done + i) as usize] {
                    Some(d) => reads.record_digest_only(d),
                    None => reads.record_failure(),
                }
                match &block {
                    Some(bytes) => {
                        let at = i as usize * SECTOR_BYTES;
                        reads.record(&bytes[at..at + SECTOR_BYTES]);
                    }
                    None => reads.record_failure(),
                }
                if !engine.retry_sector(lba, &mut reads, progress) {
                    stopped = Some(engine.stop());
                    break 'run;
                }

                let outcome = reads.outcome(policy.min_matches);
                let chosen = reads
                    .chosen(policy.min_matches)
                    .and_then(|o| o.data.clone());
                let silence = chosen.is_none();
                match outcome {
                    SectorOutcome::Verified if reads.total_reads() == 2 => {
                        counts.verified_clean += 1
                    }
                    SectorOutcome::Verified => {
                        counts.verified_after_retries += 1;
                        issues.push(issue_for(lba, &reads, outcome, silence));
                    }
                    other => {
                        match other {
                            SectorOutcome::Inconsistent => counts.inconsistent += 1,
                            SectorOutcome::Unconfirmed => counts.unconfirmed += 1,
                            _ => counts.unreadable += 1,
                        }
                        issues.push(issue_for(lba, &reads, outcome, silence));
                    }
                }
                match chosen {
                    Some(bytes) => out.extend_from_slice(&bytes),
                    None => out.resize(out.len() + SECTOR_BYTES, 0),
                }
            }
            if let Err(e) = sink(&out) {
                stopped = Some(Stop::OutputFailed(e.to_string()));
                break 'run;
            }
            hasher.update(&out);
            bytes_written += out.len() as u64;
            done += count;
            progress(Progress::Pass {
                pass: 2,
                done,
                total: range.sectors,
            });
        }
    }

    Ok(SecureReadResult {
        range,
        policy: *policy,
        counts,
        issues,
        read_problems: engine.problems,
        read_problem_total: engine.problem_total,
        flush_region: engine.flush,
        flush_reads: engine.flush_reads,
        flush_failures: engine.flush_failures,
        checksums: hasher.finish(),
        bytes_written,
        stopped,
    })
}
