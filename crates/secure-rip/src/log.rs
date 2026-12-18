//! The rip log: what a secure read did, in a form people and tools can check.
//!
//! The log records how every sector was verified and says plainly what the status does and does
//! not mean. It never claims the audio is "verified" or "accurate": that needs an independent
//! database, which this module does not use.

use cd_extraction::PcmChecksums;
use drive_characterization::{OffsetValidation, SystemInfo, ToolInfo};
use drive_discovery::{DriveInfo, Evidence, Evidenced};
use serde::Serialize;

use crate::classify::TrackStatus;
use crate::compare::{Digest, SectorOutcome};
use crate::engine::{SecureReadResult, Stop};
use crate::flush::FLUSH_SECTORS;

/// Bump the major number for a breaking change to the JSON layout, the minor for additions.
pub const SCHEMA_VERSION: &str = "1.0";
/// Logs that carry a `flac` block; logs without one stay at [`SCHEMA_VERSION`].
pub const SCHEMA_VERSION_FLAC: &str = "1.1";
/// Logs that carry an `accuraterip` block.
pub const SCHEMA_VERSION_ACCURATERIP: &str = "1.2";
/// Logs that carry a `ctdb` block.
pub const SCHEMA_VERSION_CTDB: &str = "1.3";
/// Logs whose offset is validated for the drive and carry the record behind that claim.
pub const SCHEMA_VERSION_OFFSET_VALIDATION: &str = "1.4";
/// Logs that carry a `metadata` block.
pub const SCHEMA_VERSION_METADATA: &str = "1.5";
/// Logs that carry a `cue` block.
pub const SCHEMA_VERSION_CUE: &str = "1.6";
/// Logs that carry a `cover` block.
pub const SCHEMA_VERSION_COVER: &str = "1.7";
/// Logs that carry a `subchannel` block.
pub const SCHEMA_VERSION_SUBCHANNEL: &str = "1.8";

/// Every schema version, oldest first. A log never moves to an older one.
const SCHEMA_ORDER: [&str; 9] = [
    SCHEMA_VERSION,
    SCHEMA_VERSION_FLAC,
    SCHEMA_VERSION_ACCURATERIP,
    SCHEMA_VERSION_CTDB,
    SCHEMA_VERSION_OFFSET_VALIDATION,
    SCHEMA_VERSION_METADATA,
    SCHEMA_VERSION_CUE,
    SCHEMA_VERSION_COVER,
    SCHEMA_VERSION_SUBCHANNEL,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrackInfo {
    pub number: u8,
    pub first_lba: u32,
    pub sectors: u32,
    pub last_lba: u32,
    /// From the TOC control bits; recorded, never applied.
    pub pre_emphasis: Option<bool>,
}

/// The sample offset applied to the output. This module does not measure: an offset is validated
/// only when it equals one that a recorded measurement has validated for this drive, and the
/// record then travels with the log in `validation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffsetApplied {
    pub samples: i32,
    pub source: String,
    pub validated_for_physical_drive: bool,
    pub note: String,
    /// The recorded validation behind `validated_for_physical_drive`; present exactly then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<OffsetValidation>,
}

impl OffsetApplied {
    pub fn none() -> Self {
        Self {
            samples: 0,
            source: "none".to_string(),
            validated_for_physical_drive: false,
            note: "no offset applied: the audio is in the drive's native alignment".to_string(),
            validation: None,
        }
    }

    pub fn user_supplied(samples: i32) -> Self {
        Self {
            samples,
            source: "user-supplied".to_string(),
            validated_for_physical_drive: false,
            note: "given on the command line; not measured on this drive".to_string(),
            validation: None,
        }
    }

    /// An offset given on the command line that equals the offset a recorded measurement has
    /// validated for this drive model and firmware revision.
    pub fn validated(samples: i32, validation: &OffsetValidation) -> Self {
        Self {
            samples,
            source: "user-supplied".to_string(),
            validated_for_physical_drive: true,
            note: format!(
                "given on the command line; it equals the offset validated for this drive \
                 model and firmware revision by a recorded measurement accepted by the {} on {} \
                 (see {}). The evidence has limits, listed in the record.",
                validation.decided_by, validation.decided_on, validation.record
            ),
            validation: Some(validation.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputInfo {
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
    pub crc32: String,
    /// What the checksums cover, so they are never quoted without it.
    pub scope: String,
}

impl OutputInfo {
    pub fn new(file: impl Into<String>, bytes: u64, sums: &PcmChecksums, scope: String) -> Self {
        Self {
            file: file.into(),
            bytes,
            sha256: sums.sha256_hex(),
            crc32: format!("{:08x}", sums.crc32),
            scope,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettingsRecord {
    /// The raw sectors read: the track, widened by the offset if one was applied.
    pub read_first_lba: u32,
    pub read_sectors: u32,
    pub min_matches: u32,
    pub max_reads_per_sector: u32,
    pub chunk_sectors: u32,
    pub flush_lba: u32,
    pub flush_sectors: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CountsRecord {
    pub expected: u32,
    pub verified_clean: u32,
    pub verified_after_retries: u32,
    pub inconsistent: u32,
    pub unconfirmed: u32,
    pub unreadable: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValueRecord {
    pub digest: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IssueRecord {
    pub lba: u32,
    pub outcome: String,
    pub reads: u32,
    pub failed_reads: u32,
    pub values: Vec<ValueRecord>,
    pub written_as_silence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProblemRecord {
    pub lba: u32,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResultRecord {
    pub status: String,
    /// What the status means and does not mean, in words.
    pub status_meaning: String,
    pub counts: CountsRecord,
    /// Every sector that was not verified by its first two reads, lowest LBA first.
    pub issues: Vec<IssueRecord>,
    pub read_problems: Vec<ProblemRecord>,
    pub read_problem_total: u32,
    pub flush_reads: u32,
    pub flush_failures: u32,
}

/// What the decode-back check of a FLAC file proves, in words. Always says what it is not.
pub fn flac_check_meaning() -> &'static str {
    "the FLAC file was decoded again and the audio compared with the PCM that was read from the \
     disc. It shows the FLAC holds exactly that PCM. It does not show the PCM matches the \
     disc as pressed or any database."
}

/// The FLAC file made from the PCM, and the result of decoding it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlacRecord {
    /// The finished `.flac`, or the `.flac.partial` left behind by a failed check.
    pub file: String,
    pub bytes: u64,
    pub level: u8,
    pub encoder: String,
    /// The library that decoded the file; absent when decoding failed before one was chosen.
    pub decoder: Option<String>,
    /// SHA-256 of the PCM that was encoded; always the same as `output.sha256`.
    pub source_sha256: String,
    /// SHA-256 of the audio obtained by decoding the file; absent when decoding failed.
    pub decoded_sha256: Option<String>,
    /// `passed` (the hashes and lengths are equal) or `failed`.
    pub decode_back: String,
    /// False when the PCM was deleted after the check passed.
    pub pcm_kept: bool,
    pub error: Option<String>,
    pub meaning: String,
}

/// What an AccurateRip result means, in words. Always says what a miss does not mean.
pub fn accuraterip_meaning() -> &'static str {
    "AccurateRip compares a checksum of this track with checksums submitted by other people who \
     ripped the same pressing. A match shows they produced the same audio, which is independent \
     evidence that this rip, at this offset, is right. No match, or a disc that is not in the \
     database, shows nothing either way: the pressing or the alignment may differ. It is not a \
     check of this tool's own reads."
}

/// The disc identifiers AccurateRip derives from the table of contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccurateRipDisc {
    pub track_count: u8,
    /// Eight lowercase hexadecimal digits each.
    pub id1: String,
    pub id2: String,
    pub cddb: String,
    /// The database file name for this disc.
    pub file_name: String,
}

/// This track's two AccurateRip checksums, eight lowercase hexadecimal digits each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccurateRipChecksum {
    pub v1: String,
    pub v2: String,
}

/// The AccurateRip comparison for the ripped track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccurateRipRecord {
    /// Absent only when the IDs could not be computed (`not_computed`).
    pub disc: Option<AccurateRipDisc>,
    /// Absent when the checksum could not be computed (`not_computed`).
    pub checksum: Option<AccurateRipChecksum>,
    /// `not_looked_up`, `not_computed`, `matched_v1`, `matched_v2`, `matched_v1_and_v2`,
    /// `no_match` or `disc_not_in_database`.
    pub result: String,
    /// Highest number of agreeing submissions behind a matching entry.
    pub v1_confidence: Option<u32>,
    pub v2_confidence: Option<u32>,
    /// `none` when no database entry was consulted, otherwise where it came from (`file`).
    pub entry_source: String,
    /// Why nothing could be computed, when `result` is `not_computed`.
    pub reason: Option<String>,
    /// The sample offset applied to this output; a checksum only matches at the right one.
    pub offset_samples: i32,
    pub meaning: String,
}

/// What a CTDB result means, in words. Always says what a miss does not mean.
pub fn ctdb_meaning() -> &'static str {
    "CTDB (the CUETools database) compares a CRC32 of this track with CRC32 values submitted by \
     other people who ripped the same disc. A match shows they produced the same audio, which is \
     independent evidence that this rip, at this offset, is right. No match, or a disc that is \
     not in the database, shows nothing either way: the pressing or the alignment may differ. It \
     is not a check of this tool's own reads."
}

/// The CTDB comparison for the ripped track.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CtdbRecord {
    /// The CTDB disc ID. Absent only when it could not be computed (`not_computed`).
    pub toc_id: Option<String>,
    /// The lookup URL for this disc (the only thing a lookup sends).
    pub lookup_url: Option<String>,
    /// This track's CRC32 as CTDB takes it, eight lowercase hexadecimal digits. The first and
    /// last track of the disc are taken without 5880 frames at the disc's end, see `crc32_scope`.
    pub crc32: Option<String>,
    /// What `crc32` covers, in words. Present exactly when `crc32` is.
    pub crc32_scope: Option<String>,
    /// `not_looked_up`, `not_computed`, `matched`, `no_match` or `disc_not_in_database`.
    pub result: String,
    /// Highest number of submissions behind a matching entry.
    pub confidence: Option<u32>,
    /// `none` when no response was consulted, otherwise `file` or `downloaded`.
    pub response_source: String,
    /// Why nothing could be computed, when `result` is `not_computed`.
    pub reason: Option<String>,
    /// The sample offset applied to this output; a CRC only matches at the right one.
    pub offset_samples: i32,
    pub meaning: String,
}

/// The album the tags and names came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataAlbumRecord {
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub disc: u32,
    pub disc_total: u32,
    pub musicbrainz_release_id: Option<String>,
    pub musicbrainz_release_group_id: Option<String>,
}

/// This track's own metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataTrackRecord {
    pub number: u8,
    pub title: String,
    pub artist: String,
    pub musicbrainz_recording_id: Option<String>,
}

/// Where this track's tags and file name came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MetadataRecord {
    /// `file` (a metadata file the user wrote) or `cd-text` (the disc's own CD-Text).
    pub source: String,
    /// `user_supplied` for a file, `advertised` for CD-Text (the disc says so; nobody checked).
    pub evidence: String,
    /// The metadata file as given on the command line; only for `file`.
    pub file: Option<String>,
    /// SHA-256 of that file's text; only for `file`.
    pub file_sha256: Option<String>,
    /// `album` (artist/year - album/NN - title.flac) or `flat` (trackNN.flac).
    pub layout: String,
    pub album: MetadataAlbumRecord,
    pub track: MetadataTrackRecord,
}

/// The CUE sheet written for the album this track belongs to.
/// The cover picture stored in this track's FLAC file. A picture is decoration: nothing here is
/// evidence about the rip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CoverRecord {
    /// The picture file as the user gave it.
    pub file: String,
    /// SHA-256 of the picture's bytes.
    pub sha256: String,
    /// `image/jpeg` or `image/png`.
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// True: the FLAC file was read back and holds exactly these bytes as its front cover.
    pub embedded: bool,
    /// Always `user_supplied_file`: the log cannot know where the file came from.
    pub source: String,
    pub note: String,
}

/// What a sub-channel scan gave this track and the disc, as the disc advertises it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubchannelRecord {
    /// The scan file as given to `--subchannel`.
    pub file: String,
    /// SHA-256 of the scan file's bytes.
    pub sha256: String,
    /// Where the pre-gap before this track starts, if the scan found one to the sector.
    pub pregap_start_lba: Option<u32>,
    /// The pre-gap's length in sectors (the track's start minus `pregap_start_lba`).
    pub pregap_sectors: Option<u32>,
    /// This track's ISRC as used for the FLAC tag: only one that the scan found well-formed,
    /// agreed by several frames and not shared with another track.
    pub isrc: Option<String>,
    /// The disc's catalogue number, under the same conditions.
    pub mcn: Option<String>,
    /// Always `advertised_by_disc_crc_checked`.
    pub evidence: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CueRecord {
    /// The sheet, relative to the output folder with `/` between the parts.
    pub file: String,
    /// SHA-256 of the sheet's bytes.
    pub sha256: String,
    /// The number of audio tracks it lists.
    pub tracks: u32,
    /// Always false: the table of contents has no index 00, so the sheet has none.
    pub index_00: bool,
    /// Always false: ISRCs come from the sub-channel, which this tool does not read.
    pub isrc: bool,
    /// Always false: the catalogue number comes from the sub-channel too.
    pub catalog: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RipLog {
    pub schema_version: String,
    /// `completed`, `cancelled`, `timed_out`, or `output_failed`.
    pub run_status: String,
    pub stop_reason: Option<String>,
    pub tool: ToolInfo,
    pub generated_utc: String,
    pub system: SystemInfo,
    pub media_label: Option<String>,
    pub drive: DriveInfo,
    pub track: TrackInfo,
    pub offset: OffsetApplied,
    pub settings: SettingsRecord,
    pub result: ResultRecord,
    pub output: OutputInfo,
    /// Present only when a FLAC file was made (schema 1.1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flac: Option<FlacRecord>,
    /// Present only when AccurateRip IDs and checksums were handled (schema 1.2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accuraterip: Option<AccurateRipRecord>,
    /// Present only when the CTDB CRC32 and lookup were handled (schema 1.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctdb: Option<CtdbRecord>,
    /// Present only when the tags and file name came from album metadata (schema 1.5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<MetadataRecord>,
    /// Present only for the last track of a run that wrote a CUE sheet (schema 1.6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue: Option<CueRecord>,
    /// Present only when a cover picture was stored in the FLAC file (schema 1.7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<CoverRecord>,
    /// Present only when a sub-channel scan was used for this run (schema 1.8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subchannel: Option<SubchannelRecord>,
    /// Database checks (AccurateRip and the like) are not part of this module.
    pub external_verification: Evidenced<Option<String>>,
    pub notes: Vec<String>,
}

/// The file the audio was written to, as written (after any offset trimming).
pub struct OutputFile {
    pub file: String,
    pub bytes: u64,
    pub checksums: PcmChecksums,
}

pub struct RipLogInput<'a> {
    pub tool: ToolInfo,
    pub system: SystemInfo,
    pub generated_utc: String,
    pub media_label: Option<String>,
    pub drive: DriveInfo,
    pub track: TrackInfo,
    pub offset: OffsetApplied,
    pub output: OutputFile,
    pub result: &'a SecureReadResult,
}

fn hex(d: &Digest) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

fn outcome_name(o: SectorOutcome) -> &'static str {
    match o {
        SectorOutcome::Verified => "verified",
        SectorOutcome::Inconsistent => "inconsistent",
        SectorOutcome::Unconfirmed => "unconfirmed",
        SectorOutcome::Unreadable => "unreadable",
    }
}

/// What the status means. Always says what it is not.
pub fn status_meaning(status: TrackStatus) -> &'static str {
    match status {
        TrackStatus::Secure => {
            "secure: every sector was read at least twice, with the drive's cache flushed between \
             the reads, and the reads matched. This is not a database check, it does not use C2 \
             data, and it does not show the audio is correct."
        }
        TrackStatus::SecureAfterRetries => {
            "secure after retries: every sector was confirmed by matching reads, but some needed \
             extra reads (listed under issues). This is not a database check and does not show \
             the audio is correct."
        }
        TrackStatus::Uncertain => {
            "uncertain: for some sectors the reads disagree and no value won. The most frequent \
             value was written and the sectors are listed under issues."
        }
        TrackStatus::Incomplete => {
            "incomplete: some sectors could not be read or confirmed, or the run did not finish. \
             Unreadable sectors were written as silence and are listed under issues."
        }
    }
}

impl RipLog {
    /// Move the log to schema `to` unless it is already at that version or a later one.
    fn raise_schema(&mut self, to: &str) {
        let rank = |v: &str| SCHEMA_ORDER.iter().position(|s| *s == v);
        if rank(&self.schema_version) < rank(to) {
            self.schema_version = to.to_string();
        }
    }

    /// What the databases said about this track, in a short phrase for the tags of the finished
    /// file. A checksum that was computed but never looked up is not a consultation, and a miss
    /// is reported as nothing found: it shows nothing either way.
    pub fn database_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(a) = &self.accuraterip {
            match a.result.as_str() {
                "matched_v1" | "matched_v2" | "matched_v1_and_v2" => {
                    let mut found = Vec::new();
                    if let Some(c) = a.v1_confidence {
                        found.push(format!("v1 checksum, confidence {c}"));
                    }
                    if let Some(c) = a.v2_confidence {
                        found.push(format!("v2 checksum, confidence {c}"));
                    }
                    parts.push(format!("AccurateRip matched ({})", found.join("; ")));
                }
                "no_match" => parts.push("AccurateRip consulted, no match".to_string()),
                "disc_not_in_database" => {
                    parts.push("AccurateRip consulted, disc not in the database".to_string())
                }
                _ => {}
            }
        }
        if let Some(c) = &self.ctdb {
            match c.result.as_str() {
                "matched" => parts.push(format!(
                    "CTDB matched (confidence {})",
                    c.confidence.unwrap_or(0)
                )),
                "no_match" => parts.push("CTDB consulted, no match".to_string()),
                "disc_not_in_database" => {
                    parts.push("CTDB consulted, disc not in the database".to_string())
                }
                _ => {}
            }
        }
        if parts.is_empty() {
            "no database was consulted".to_string()
        } else {
            parts.join("; ")
        }
    }

    /// Attach the FLAC record; the log becomes at least schema 1.1.
    pub fn with_flac(mut self, flac: FlacRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_FLAC);
        self.flac = Some(flac);
        self
    }

    /// Attach the AccurateRip record; the log becomes schema 1.2. A match is the only thing that
    /// changes `external_verification`, and it is recorded as `database` evidence (a third-party
    /// reference agrees), never as `confirmed`, which is reserved for tests on the drive itself.
    ///
    /// Call this before [`RipLog::with_ctdb`]: it sets `external_verification` from this record
    /// alone.
    pub fn with_accuraterip(mut self, record: AccurateRipRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_ACCURATERIP);
        self.external_verification = match record.result.as_str() {
            "matched_v1" | "matched_v2" | "matched_v1_and_v2" => {
                let mut parts = Vec::new();
                if let Some(c) = record.v1_confidence {
                    parts.push(format!("v1 checksum, confidence {c}"));
                }
                if let Some(c) = record.v2_confidence {
                    parts.push(format!("v2 checksum, confidence {c}"));
                }
                Evidenced::new(
                    Some(format!("matches the AccurateRip entry ({})", parts.join("; "))),
                    Evidence::Database,
                    "AccurateRip database entry for this disc, compared offline",
                )
            }
            "no_match" | "disc_not_in_database" => Evidenced::new(
                None,
                Evidence::Unknown,
                "an AccurateRip entry was consulted but gave no match; this shows nothing either way",
            ),
            _ => Evidenced::new(
                None,
                Evidence::NotTested,
                "no database check (AccurateRip, CTDB) was made for this track",
            ),
        };
        self.accuraterip = Some(record);
        self
    }

    /// Attach the CUE sheet record; the log becomes at least schema 1.6.
    pub fn with_cue(mut self, record: CueRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_CUE);
        self.cue = Some(record);
        self
    }

    /// Attach the sub-channel record; the log becomes at least schema 1.8.
    pub fn with_subchannel(mut self, record: SubchannelRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_SUBCHANNEL);
        self.subchannel = Some(record);
        self
    }

    /// Attach the cover picture record; the log becomes at least schema 1.7.
    pub fn with_cover(mut self, record: CoverRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_COVER);
        self.cover = Some(record);
        self
    }

    /// Attach the metadata record; the log becomes at least schema 1.5.
    pub fn with_metadata(mut self, record: MetadataRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_METADATA);
        self.metadata = Some(record);
        self
    }

    /// Attach the CTDB record; the log becomes schema 1.3. Like AccurateRip, a match is recorded
    /// as `database` evidence, never `confirmed`. A match is added to any existing database
    /// evidence; a miss never removes it.
    pub fn with_ctdb(mut self, record: CtdbRecord) -> Self {
        self.raise_schema(SCHEMA_VERSION_CTDB);
        let current = &self.external_verification;
        self.external_verification = match record.result.as_str() {
            "matched" => {
                let text = format!(
                    "matches the CTDB entry (CRC32, confidence {})",
                    record.confidence.unwrap_or(0)
                );
                match (&current.value, current.evidence) {
                    (Some(earlier), Evidence::Database) => Evidenced::new(
                        Some(format!("{earlier}; {text}")),
                        Evidence::Database,
                        format!("{}; CTDB entry for this disc", current.source),
                    ),
                    _ => Evidenced::new(
                        Some(text),
                        Evidence::Database,
                        "CTDB database entry for this disc, compared offline",
                    ),
                }
            }
            "no_match" | "disc_not_in_database" if current.evidence == Evidence::NotTested => {
                Evidenced::new(
                    None,
                    Evidence::Unknown,
                    "a CTDB response was consulted but gave no match; this shows nothing either way",
                )
            }
            _ => current.clone(),
        };
        self.ctdb = Some(record);
        self
    }

    pub fn build(input: RipLogInput<'_>) -> Self {
        let r = input.result;
        let offset_samples = input.offset.samples;
        let track_first_lba = input.track.first_lba;
        let status = r.status();
        let (run_status, stop_reason) = match &r.stopped {
            None => ("completed", None),
            Some(Stop::Cancelled) => ("cancelled", Some("cancelled by the user".to_string())),
            Some(Stop::TimedOut) => (
                "timed_out",
                Some("gave up: the time allowed for this track ran out".to_string()),
            ),
            Some(Stop::OutputFailed(why)) => (
                "output_failed",
                Some(format!("the output file could not be written: {why}")),
            ),
        };

        let mut issues: Vec<IssueRecord> = r
            .issues
            .iter()
            .map(|i| IssueRecord {
                lba: i.lba,
                outcome: outcome_name(i.outcome).to_string(),
                reads: i.reads,
                failed_reads: i.failed_reads,
                values: i
                    .values
                    .iter()
                    .map(|v| ValueRecord {
                        digest: hex(&v.digest),
                        count: v.count,
                    })
                    .collect(),
                written_as_silence: i.written_as_silence,
            })
            .collect();
        issues.sort_by_key(|i| i.lba);

        let mut notes = Vec::new();
        if r.flush_failures > 0 {
            notes.push(format!(
                "{} cache-flush read(s) failed part-way; the head still moved away from the \
                 range, but the flush was incomplete for those reads",
                r.flush_failures
            ));
        }
        if r.counts.unreadable + r.counts.unconfirmed > 0 {
            notes.push(
                "sectors written as silence are not audio from the disc; see issues".to_string(),
            );
        }
        if r.read_problem_total as usize > r.read_problems.len() {
            notes.push(format!(
                "{} read problems occurred; the first {} are listed",
                r.read_problem_total,
                r.read_problems.len()
            ));
        }
        if run_status != "completed" {
            notes.push("the run did not finish; the output file is partial".to_string());
        }

        Self {
            schema_version: if input.offset.validation.is_some() {
                SCHEMA_VERSION_OFFSET_VALIDATION
            } else {
                SCHEMA_VERSION
            }
            .to_string(),
            run_status: run_status.to_string(),
            stop_reason,
            tool: input.tool,
            generated_utc: input.generated_utc,
            system: input.system,
            media_label: input.media_label,
            drive: input.drive,
            track: input.track,
            offset: input.offset,
            settings: SettingsRecord {
                read_first_lba: r.range.first,
                read_sectors: r.range.sectors,
                min_matches: r.policy.min_matches,
                max_reads_per_sector: r.policy.max_reads,
                chunk_sectors: r.policy.chunk_sectors,
                flush_lba: r.flush_region.lba,
                flush_sectors: FLUSH_SECTORS,
            },
            result: ResultRecord {
                status: status.as_str().to_string(),
                status_meaning: status_meaning(status).to_string(),
                counts: CountsRecord {
                    expected: r.counts.expected,
                    verified_clean: r.counts.verified_clean,
                    verified_after_retries: r.counts.verified_after_retries,
                    inconsistent: r.counts.inconsistent,
                    unconfirmed: r.counts.unconfirmed,
                    unreadable: r.counts.unreadable,
                },
                issues,
                read_problems: r
                    .read_problems
                    .iter()
                    .map(|p| ProblemRecord {
                        lba: p.lba,
                        message: p.message.clone(),
                    })
                    .collect(),
                read_problem_total: r.read_problem_total,
                flush_reads: r.flush_reads,
                flush_failures: r.flush_failures,
            },
            output: OutputInfo::new(
                input.output.file,
                input.output.bytes,
                &input.output.checksums,
                format!(
                    "raw PCM as written, {} sector(s) of track audio from LBA {}, offset {}",
                    input.output.bytes / crate::compare::SECTOR_BYTES as u64,
                    track_first_lba,
                    if offset_samples == 0 {
                        "not applied".to_string()
                    } else {
                        format!("{offset_samples} samples")
                    }
                ),
            ),
            flac: None,
            accuraterip: None,
            ctdb: None,
            metadata: None,
            cue: None,
            cover: None,
            subchannel: None,
            external_verification: Evidenced::new(
                None,
                Evidence::NotTested,
                "no database check (AccurateRip, CTDB) is part of this module",
            ),
            notes,
        }
    }
}

/// Pretty-printed JSON with a trailing newline.
pub fn to_json(log: &RipLog) -> String {
    let mut text = serde_json::to_string_pretty(log).expect("rip log serializes to JSON");
    text.push('\n');
    text
}
