use drive_discovery::{Capabilities, CommandRecord, DiscInfo, DriveInfo, Evidence, Evidenced};
use serde::Serialize;

use cd_extraction::{C2Outcome, EdgeRead};

use crate::c2::{assess_c2, C2Assessment};
use crate::cache::CacheTestResult;
use crate::edges::{assess_lead_out, assess_pregap, LeadOutFinding, PregapFinding};
use crate::offset::OffsetFinding;
use crate::overlap::OverlapTestResult;
use crate::repeat::RepeatReadResult;
use crate::stream::{assess_accurate_stream, AccurateStreamAssessment};

/// Bump the major number for a breaking change to the JSON layout, the minor for additions.
pub const SCHEMA_VERSION: &str = "1.2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolInfo {
    pub name: String,
    pub version: String,
    pub rustc: String,
    pub git_commit: Option<String>,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemInfo {
    pub windows_version: Option<String>,
    pub architecture: String,
    pub elevated: bool,
}

/// A behaviour test that has not produced a result, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotTested {
    pub id: String,
    pub reason: String,
}

/// Everything the report is built from. The caller supplies the clock and environment so the
/// same input always gives the same report.
pub struct ReportInput {
    pub tool: ToolInfo,
    pub system: SystemInfo,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub generated_utc: String,
    /// Free text describing the disc used, supplied by the person running the tests.
    pub media_label: Option<String>,
    pub drive: DriveInfo,
    pub capabilities: Capabilities,
    pub disc: DiscInfo,
    /// Result of the repeat-read test, if it was run.
    pub repeat_read: Option<Evidenced<Option<RepeatReadResult>>>,
    /// Result of the offset lookup, if it was attempted.
    pub read_offset: Option<Evidenced<Option<OffsetFinding>>>,
    /// Result of the audio cache test, if it was run.
    pub cache_test: Option<Evidenced<Option<CacheTestResult>>>,
    /// What a probe read asking for C2 error pointers returned, if one was run.
    pub c2_probe: Option<C2Outcome>,
    /// Result of the overlap test, if it was run.
    pub overlap_test: Option<Evidenced<Option<OverlapTestResult>>>,
    /// A read before LBA 0, if the edge probes were run.
    pub pregap_probe: Option<EdgeRead>,
    /// A read at the lead-out, if the edge probes were run.
    pub lead_out_probe: Option<EdgeRead>,
    /// True if the run was stopped by the user before it finished.
    pub cancelled: bool,
}

/// Results of behaviour tests. A test that has not run is `null` here and listed in `not_tested`.
#[derive(Debug, Clone, Serialize)]
pub struct Findings {
    pub repeat_read_consistency: Option<Evidenced<Option<RepeatReadResult>>>,
    /// The published offset for this drive model. Not a measurement of this physical drive.
    pub read_offset_lookup: Option<Evidenced<Option<OffsetFinding>>>,
    /// Whether the drive serves repeated reads from a cache, as measured by timing.
    pub audio_cache: Option<Evidenced<Option<CacheTestResult>>>,
    /// What is known about C2 error pointers. Reliability is never confirmed without known-bad media.
    pub c2_reliability: Evidenced<Option<C2Assessment>>,
    /// The drive's Accurate Stream claim and why it is not yet demonstrated.
    pub accurate_stream: Evidenced<Option<AccurateStreamAssessment>>,
    /// Whether reads that overlap or follow a seek agree sample for sample.
    pub boundary_overlap: Option<Evidenced<Option<OverlapTestResult>>>,
    /// Whether the pregap before track 1 can be read, and whether audio may be hidden there.
    pub pregap_htoa: Evidenced<Option<PregapFinding>>,
    /// Whether the drive can read past the lead-out.
    pub lead_out_overread: Evidenced<Option<LeadOutFinding>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub schema_version: String,
    /// `completed`, or `cancelled` if the run was stopped before it finished (added in 1.2).
    pub run_status: String,
    pub tool: ToolInfo,
    pub generated_utc: String,
    pub system: SystemInfo,
    pub media_label: Option<String>,
    pub drive: DriveInfo,
    pub capabilities: Capabilities,
    pub disc: DiscInfo,
    pub findings: Findings,
    /// Every command that failed, repeated here so failures are easy to find.
    pub command_failures: Vec<CommandRecord>,
    pub not_tested: Vec<NotTested>,
    /// Data removed from the report on purpose.
    pub redactions: Vec<String>,
}

impl Report {
    pub fn build(mut input: ReportInput) -> Self {
        let mut redactions = Vec::new();
        if let Some(config) = input.capabilities.configuration.value.as_mut() {
            if config.redact_serial_number() {
                redactions.push(
                    "drive serial number (GET CONFIGURATION feature 0x0108) zeroed in the \
                     feature data and in the raw bytes"
                        .to_string(),
                );
            }
        }

        let command_failures = input
            .capabilities
            .command_log
            .iter()
            .chain(input.disc.command_log.iter())
            .filter(|r| r.is_failure())
            .cloned()
            .collect();

        let c2_reliability = assess_c2(&input.capabilities, input.c2_probe.as_ref());
        let accurate_stream = assess_accurate_stream(
            &input.capabilities,
            input.overlap_test.as_ref().and_then(|f| f.value.as_ref()),
        );
        let pregap_htoa = match input.disc.toc.value.as_ref() {
            Some(toc) => assess_pregap(toc, input.pregap_probe.as_ref()),
            None => toc_unknown::<PregapFinding>("pregap probe"),
        };
        let lead_out_overread = match input.disc.toc.value.as_ref() {
            Some(toc) => assess_lead_out(toc, input.lead_out_probe.as_ref()),
            None => toc_unknown::<LeadOutFinding>("lead-out probe"),
        };
        let mut not_tested = default_not_tested();
        if input.repeat_read.is_some() {
            not_tested.retain(|n| n.id != "repeat_read_consistency");
        }
        if input.cache_test.is_some() {
            not_tested.retain(|n| n.id != "audio_cache");
        }
        if input.overlap_test.is_some() {
            not_tested.retain(|n| n.id != "boundary_overlap");
        }
        // The stream verdict is reported under findings once the overlap test produced a result.
        if input
            .overlap_test
            .as_ref()
            .is_some_and(|f| f.value.is_some())
        {
            not_tested.retain(|n| n.id != "accurate_stream");
        }
        if input.pregap_probe.is_some() {
            not_tested.retain(|n| n.id != "pregap_htoa");
        }
        // A recorded validation is a measurement of the offset on this drive.
        if input
            .read_offset
            .as_ref()
            .and_then(|f| f.value.as_ref())
            .is_some_and(|f| f.validated_for_physical_drive)
        {
            not_tested.retain(|n| n.id != "read_offset");
        }

        Self {
            schema_version: SCHEMA_VERSION.to_string(),
            run_status: if input.cancelled {
                "cancelled"
            } else {
                "completed"
            }
            .to_string(),
            tool: input.tool,
            generated_utc: input.generated_utc,
            system: input.system,
            media_label: input.media_label,
            drive: input.drive,
            capabilities: input.capabilities,
            disc: input.disc,
            command_failures,
            findings: Findings {
                repeat_read_consistency: input.repeat_read,
                read_offset_lookup: input.read_offset,
                audio_cache: input.cache_test,
                c2_reliability,
                accurate_stream,
                boundary_overlap: input.overlap_test,
                pregap_htoa,
                lead_out_overread,
            },
            not_tested,
            redactions,
        }
    }
}

/// A finding that could not be placed because the table of contents is unknown.
fn toc_unknown<T>(what: &str) -> Evidenced<Option<T>> {
    Evidenced::new(
        None,
        Evidence::Unknown,
        format!("the table of contents is unknown, so the {what} could not be placed"),
    )
}

/// Behaviour tests this version of the tool does not run. Each is removed from here when the
/// test that covers it exists.
fn default_not_tested() -> Vec<NotTested> {
    const NOT_RUN: &str = "not run by this version of the tool";
    const C2: &str =
        "C2 reliability needs a disc with known read errors; this report only records \
                      what the drive advertises and whether it returns C2 data";
    const LEAD_IN: &str = "lead-in overread is not attempted: audio before the pregap cannot be \
                           addressed with READ CD; reads past the lead-out are reported under \
                           findings.lead_out_overread";
    const STREAM: &str = "stream accuracy needs the overlapping-read test, which has not run";
    const OFFSET: &str = "the offset of this physical drive has not been measured; the offset \
                          lookup only reports the value published for the drive model";
    [
        ("read_offset", OFFSET),
        ("audio_cache", NOT_RUN),
        ("c2_reliability", C2),
        ("accurate_stream", STREAM),
        ("repeat_read_consistency", NOT_RUN),
        ("boundary_overlap", NOT_RUN),
        ("pregap_htoa", NOT_RUN),
        ("lead_in_overread", LEAD_IN),
    ]
    .into_iter()
    .map(|(id, reason)| NotTested {
        id: id.to_string(),
        reason: reason.to_string(),
    })
    .collect()
}

/// Pretty-printed JSON with a trailing newline.
pub fn to_json(report: &Report) -> String {
    let mut text = serde_json::to_string_pretty(report).expect("report serializes to JSON");
    text.push('\n');
    text
}
