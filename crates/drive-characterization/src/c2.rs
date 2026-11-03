//! What can honestly be said about C2 error pointers.
//!
//! The drive may *advertise* C2 support and may *deliver* C2 data when asked, but whether those
//! pointers are reliable can only be shown against media with known errors. Without that the
//! reliability is `unknown`, and C2 must never be the only basis for calling a rip secure.

use cd_extraction::C2Outcome;
use drive_discovery::{Capabilities, Evidence, Evidenced};
use serde::Serialize;

/// The result of asking the drive for C2 data, in report form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct C2ProbeRecord {
    /// `delivered`, `ignored`, `rejected` or `failed`.
    pub outcome: String,
    pub sectors: Option<u32>,
    pub bytes_per_sector: Option<usize>,
    pub c2_error_bits_set: Option<u64>,
    pub detail: Option<String>,
}

impl C2ProbeRecord {
    fn from_outcome(outcome: &C2Outcome) -> Self {
        let mut record = Self {
            outcome: String::new(),
            sectors: None,
            bytes_per_sector: None,
            c2_error_bits_set: None,
            detail: None,
        };
        match outcome {
            C2Outcome::Delivered {
                sectors,
                c2_error_bits_set,
                bytes_per_sector,
            } => {
                record.outcome = "delivered".into();
                record.sectors = Some(*sectors);
                record.bytes_per_sector = Some(*bytes_per_sector);
                record.c2_error_bits_set = Some(*c2_error_bits_set);
            }
            C2Outcome::Ignored { bytes_per_sector } => {
                record.outcome = "ignored".into();
                record.bytes_per_sector = Some(*bytes_per_sector);
            }
            C2Outcome::Rejected {
                key_name,
                asc,
                ascq,
            } => {
                record.outcome = "rejected".into();
                record.detail = Some(format!("{key_name}, ASC/ASCQ {asc:02X}/{ascq:02X}"));
            }
            C2Outcome::Failed(reason) => {
                record.outcome = "failed".into();
                record.detail = Some(reason.clone());
            }
        }
        record
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct C2Assessment {
    /// C2 flag in the GET CONFIGURATION CD Read feature. `None` if that could not be read.
    pub advertised_cd_read_feature: Option<bool>,
    /// C2 pointers bit in MODE SENSE page 0x2A. `None` if that could not be read.
    pub advertised_mode_page: Option<bool>,
    /// Whether the two advertisements agree; `None` if either is unknown.
    pub advertised_consistent: Option<bool>,
    pub probe: Option<C2ProbeRecord>,
    /// Always `"unknown"`: no controlled comparison against known-bad media has been made.
    pub reliability: String,
    pub notes: Vec<String>,
    pub recommendation: String,
}

/// Assess C2 support from what the drive advertises and what a probe read returned.
pub fn assess_c2(
    caps: &Capabilities,
    probe: Option<&C2Outcome>,
) -> Evidenced<Option<C2Assessment>> {
    let feature = caps
        .configuration
        .value
        .as_ref()
        .and_then(|c| c.cd_read())
        .map(|r| r.c2_flags);
    let page = caps
        .cd_capabilities
        .value
        .as_ref()
        .map(|c| c.c2_pointers_supported);
    let consistent = feature.zip(page).map(|(a, b)| a == b);

    let mut notes = vec![
        "A clean disc produces no real C2 errors, so nothing here shows that the drive flags \
         errors correctly."
            .to_string(),
    ];
    if consistent == Some(false) {
        notes.push("the CD Read feature and mode page 0x2A disagree about C2 support".to_string());
    }
    let record = probe.map(C2ProbeRecord::from_outcome);
    if let Some(C2Outcome::Delivered {
        c2_error_bits_set, ..
    }) = probe
    {
        if *c2_error_bits_set > 0 {
            notes.push(format!(
                "the drive flagged {c2_error_bits_set} C2 error bit(s) on a disc believed to be \
                 clean; do not trust C2 pointers from this drive until that is explained"
            ));
        }
    }
    if let Some(C2Outcome::Failed(reason)) = probe {
        notes.push(format!("the C2 probe could not be completed: {reason}"));
    }

    let (evidence, source) = match probe {
        Some(C2Outcome::Rejected {
            key_name,
            asc,
            ascq,
        }) => (
            Evidence::Disproven,
            format!(
                "the drive rejected a READ CD that requested C2 error pointers \
                 ({key_name}, ASC/ASCQ {asc:02X}/{ascq:02X})"
            ),
        ),
        Some(C2Outcome::Ignored { .. }) => (
            Evidence::Disproven,
            "the drive ignored the request for C2 error pointers and returned plain audio"
                .to_string(),
        ),
        _ => (
            Evidence::Unknown,
            "C2 reliability has not been validated: that needs a disc with known read errors"
                .to_string(),
        ),
    };

    Evidenced::new(
        Some(C2Assessment {
            advertised_cd_read_feature: feature,
            advertised_mode_page: page,
            advertised_consistent: consistent,
            probe: record,
            reliability: "unknown".to_string(),
            notes,
            recommendation: "C2 pointers must never be the sole basis for deciding a rip is \
                             secure; combine them with repeat-read comparison and an \
                             independent database."
                .to_string(),
        }),
        evidence,
        source,
    )
}
