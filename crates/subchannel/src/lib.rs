//! The Q sub-channel of an audio CD: decoding a frame, and the checks on the ISRC and the media
//! catalogue number it can carry.
//!
//! Everything here works on byte slices; nothing talks to a drive. What a frame says is what the
//! disc advertises, with its CRC checked; it is never compared with a database.

mod file;
mod q;
mod reader;
mod scan;

pub use file::{
    parse_scan_file, DiscRecord, DriveRecord, FoundRecord, PregapRecord, ScanFile, ScanSource,
    ToolRecord, TrackRecord, SCAN_SCHEMA_VERSION,
};
pub use q::{
    abs_lba, decode_q, is_valid_isrc, is_valid_mcn, QData, QError, QFrame, QTrack, RAW_PW_BYTES,
};
pub use reader::{
    probe, DriveQ, Layout, ProbeReport, ProbeSample, QSource, ReadError, PROBE_SECTORS,
};
pub use scan::{
    scan_disc, DiscLayout, Found, Limits, Pregap, Scan, ScanError, TrackScan, TrackStart,
};
