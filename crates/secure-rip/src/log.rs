//! The rip log: what a secure read did, in a form people and tools can check.
//!
//! The log records how every sector was verified and says plainly what the status does and does
//! not mean. It never claims the audio is "verified" or "accurate": that needs an independent
//! database, which this module does not use.

use cd_extraction::PcmChecksums;
use drive_characterization::{SystemInfo, ToolInfo};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrackInfo {
    pub number: u8,
    pub first_lba: u32,
    pub sectors: u32,
    pub last_lba: u32,
    /// From the TOC control bits; recorded, never applied.
    pub pre_emphasis: Option<bool>,
}

/// The sample offset applied to the output. Only a measurement could make it validated, and this
/// module does not measure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffsetApplied {
    pub samples: i32,
    pub source: String,
    pub validated_for_physical_drive: bool,
    pub note: String,
}

impl OffsetApplied {
    pub fn none() -> Self {
        Self {
            samples: 0,
            source: "none".to_string(),
            validated_for_physical_drive: false,
            note: "no offset applied: the audio is in the drive's native alignment".to_string(),
        }
    }

    pub fn user_supplied(samples: i32) -> Self {
        Self {
            samples,
            source: "user-supplied".to_string(),
            validated_for_physical_drive: false,
            note: "given on the command line; not measured on this drive".to_string(),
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

#[derive(Debug, Clone, Serialize)]
pub struct RipLog {
    pub schema_version: String,
    /// `completed`, `cancelled`, or `output_failed`.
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
    /// Attach the FLAC record; the log becomes schema 1.1.
    pub fn with_flac(mut self, flac: FlacRecord) -> Self {
        self.schema_version = SCHEMA_VERSION_FLAC.to_string();
        self.flac = Some(flac);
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
            schema_version: SCHEMA_VERSION.to_string(),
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
