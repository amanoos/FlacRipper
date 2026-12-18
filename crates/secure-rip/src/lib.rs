//! Secure reading of CD audio: every sector is read more than once with the drive's cache
//! defeated, the reads are compared, and sectors that do not agree are retried and reported.
//! This crate decides and reports; it never calls a read "verified" from a database.

pub mod classify;
pub mod compare;
pub mod engine;
pub mod flush;
pub mod log;
pub mod markdown;
pub mod validate;

pub use classify::{classify, Counts, TrackStatus};
pub use compare::{digest, Digest, Observed, SectorOutcome, SectorReads, SECTOR_BYTES};
pub use engine::{
    secure_read, LbaRange, Progress, ReadProblem, RetryPolicy, RunControl, SectorIssue,
    SecureReadError, SecureReadResult, Stop, ValueSeen,
};
pub use flush::{choose_flush_region, FlushRegion, FLUSH_SECTORS};
pub use log::{
    accuraterip_meaning, ctdb_meaning, flac_check_meaning, status_meaning, to_json,
    AccurateRipChecksum, AccurateRipDisc, AccurateRipRecord, CoverRecord, CtdbRecord, CueRecord,
    FlacRecord, MetadataAlbumRecord, MetadataRecord, MetadataTrackRecord, OffsetApplied,
    OutputFile, OutputInfo, RipLog, RipLogInput, SubchannelRecord, TrackInfo, SCHEMA_VERSION,
    SCHEMA_VERSION_ACCURATERIP, SCHEMA_VERSION_COVER, SCHEMA_VERSION_CTDB, SCHEMA_VERSION_CUE,
    SCHEMA_VERSION_FLAC, SCHEMA_VERSION_METADATA, SCHEMA_VERSION_OFFSET_VALIDATION,
    SCHEMA_VERSION_SUBCHANNEL,
};
pub use markdown::render_rip_markdown;
pub use validate::validate_rip_log_json;
