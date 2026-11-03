//! Accurate Stream: whether the drive delivers a continuous, sample-exact stream across reads.
//!
//! The drive's advertisement (MODE SENSE page 0x2A) is recorded, but it is not a demonstration.
//! Showing it needs reads that overlap at command boundaries to agree sample for sample.

use drive_discovery::{Capabilities, Evidence, Evidenced};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccurateStreamAssessment {
    /// The mode page bit; `None` if the page could not be read.
    pub advertised: Option<bool>,
    pub advertised_source: String,
    pub tested: bool,
    pub conclusion: String,
    pub reason: String,
}

pub fn assess_accurate_stream(caps: &Capabilities) -> Evidenced<Option<AccurateStreamAssessment>> {
    let advertised = caps
        .cd_capabilities
        .value
        .as_ref()
        .map(|c| c.cdda_stream_accurate);
    Evidenced::new(
        Some(AccurateStreamAssessment {
            advertised,
            advertised_source: "MODE SENSE(10) page 0x2A, \"CD-DA stream is accurate\"".to_string(),
            tested: false,
            conclusion: "not demonstrated".to_string(),
            reason: "The drive's claim is recorded but not tested. Demonstrating an accurate \
                     stream needs the overlapping-read test (reads that overlap at command \
                     boundaries must agree sample for sample), which has not run."
                .to_string(),
        }),
        Evidence::Unknown,
        "an advertisement is not a demonstration; no test of stream accuracy has run",
    )
}
