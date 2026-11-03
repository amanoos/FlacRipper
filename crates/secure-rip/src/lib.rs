//! Secure reading of CD audio: every sector is read more than once with the drive's cache
//! defeated, the reads are compared, and sectors that do not agree are retried and reported.
//! This crate decides and reports; it never calls a read "verified" from a database.

pub mod classify;
pub mod compare;
pub mod engine;
pub mod flush;

pub use classify::{classify, Counts, TrackStatus};
pub use compare::{digest, Digest, Observed, SectorOutcome, SectorReads, SECTOR_BYTES};
pub use engine::{
    secure_read, LbaRange, Progress, ReadProblem, RetryPolicy, SectorIssue, SecureReadError,
    SecureReadResult, Stop, ValueSeen,
};
pub use flush::{choose_flush_region, FlushRegion, FLUSH_SECTORS};
