//! Accurate Stream: whether the drive delivers a continuous, sample-exact stream across reads.
//!
//! The drive's advertisement (MODE SENSE page 0x2A) is recorded, but it is not a demonstration.
//! Overlapping reads that must agree sample for sample can *disprove* the claim: one
//! disagreement is a counter-example. They cannot prove it, because any number of agreements
//! leaves untested positions, so agreement leaves the evidence `Unknown`.

use drive_discovery::{Capabilities, Evidence, Evidenced};
use serde::Serialize;

use crate::overlap::OverlapTestResult;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccurateStreamAssessment {
    /// The mode page bit; `None` if the page could not be read.
    pub advertised: Option<bool>,
    pub advertised_source: String,
    /// Whether the overlapping-read test was run.
    pub tested: bool,
    pub conclusion: String,
    pub reason: String,
}

pub fn assess_accurate_stream(
    caps: &Capabilities,
    overlap: Option<&OverlapTestResult>,
) -> Evidenced<Option<AccurateStreamAssessment>> {
    let advertised = caps
        .cd_capabilities
        .value
        .as_ref()
        .map(|c| c.cdda_stream_accurate);
    let advertised_source = "MODE SENSE(10) page 0x2A, \"CD-DA stream is accurate\"".to_string();

    let (tested, conclusion, reason, evidence, source) = match overlap {
        None => (
            false,
            "not demonstrated".to_string(),
            "The drive's claim is recorded but not tested. Demonstrating an accurate stream \
             needs the overlapping-read test (reads that overlap at command boundaries must \
             agree sample for sample), which has not run."
                .to_string(),
            Evidence::Unknown,
            "an advertisement is not a demonstration; no test of stream accuracy has run"
                .to_string(),
        ),
        Some(r) if r.mismatched > 0 => (
            true,
            format!(
                "disproven at the tested positions: {} of {} comparisons disagreed",
                r.mismatched, r.compared
            ),
            "Reads of the same sectors returned different audio, so the stream is not \
             sample-exact across these reads, whatever the drive advertises."
                .to_string(),
            Evidence::Disproven,
            format!(
                "overlapping reads disagreed in {} of {} comparisons",
                r.mismatched, r.compared
            ),
        ),
        Some(r) => (
            true,
            format!(
                "no disagreement found in {} comparisons; not proof",
                r.compared
            ),
            "Agreement at the tested boundaries does not prove the stream is accurate \
             everywhere; only a counter-example can settle the question, and none was found."
                .to_string(),
            Evidence::Unknown,
            format!(
                "{} overlapping comparisons agreed, which does not prove an accurate stream",
                r.compared
            ),
        ),
    };

    Evidenced::new(
        Some(AccurateStreamAssessment {
            advertised,
            advertised_source,
            tested,
            conclusion,
            reason,
        }),
        evidence,
        source,
    )
}
