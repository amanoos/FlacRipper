//! What reads at the edges of the disc show: the pregap before track 1 (where hidden-track
//! audio can sit) and the area past the lead-out (which a drive with a positive read offset
//! needs in order to reach the last samples). Both are plain read-only reads; a refusal is
//! an answer, recorded as such.

use cd_extraction::EdgeRead;
use drive_discovery::{Evidence, Evidenced, Toc};
use serde::Serialize;

/// How many sectors each edge probe asks for.
pub const EDGE_PROBE_SECTORS: u32 = 24;
/// The pregap probe starts two seconds before LBA 0.
pub const PREGAP_PROBE_LBA: i64 = -150;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EdgeReadRecord {
    pub lba: i64,
    pub sectors: u32,
    /// `delivered`, `rejected` or `failed`.
    pub outcome: String,
    pub all_zero: Option<bool>,
    pub detail: Option<String>,
}

impl EdgeReadRecord {
    fn from(lba: i64, read: &EdgeRead) -> Self {
        let mut record = Self {
            lba,
            sectors: EDGE_PROBE_SECTORS,
            outcome: String::new(),
            all_zero: None,
            detail: None,
        };
        match read {
            EdgeRead::Delivered { sectors, all_zero } => {
                record.outcome = "delivered".into();
                record.sectors = *sectors;
                record.all_zero = Some(*all_zero);
            }
            EdgeRead::Rejected {
                key_name,
                asc,
                ascq,
            } => {
                record.outcome = "rejected".into();
                record.detail = Some(format!("{key_name}, ASC/ASCQ {asc:02X}/{ascq:02X}"));
            }
            EdgeRead::Failed(reason) => {
                record.outcome = "failed".into();
                record.detail = Some(reason.clone());
            }
        }
        record
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PregapFinding {
    pub first_audio_track_lba: Option<u32>,
    /// The first audio track starts after LBA 0, so audio may be hidden before it.
    pub htoa_candidate: bool,
    pub read: Option<EdgeReadRecord>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeadOutFinding {
    pub leadout_lba: u32,
    pub read: Option<EdgeReadRecord>,
    pub notes: Vec<String>,
}

fn evidence_for(read: &EdgeRead) -> Evidence {
    match read {
        EdgeRead::Delivered { .. } => Evidence::Confirmed,
        EdgeRead::Rejected { .. } => Evidence::Disproven,
        EdgeRead::Failed(_) => Evidence::Unknown,
    }
}

/// The pregap before track 1 and whether the disc may hide audio there.
pub fn assess_pregap(toc: &Toc, probe: Option<&EdgeRead>) -> Evidenced<Option<PregapFinding>> {
    let Some(read) = probe else {
        return Evidenced::new(None, Evidence::NotTested, "the pregap probe was not run");
    };
    let first_audio = toc.audio_tracks().next().map(|t| t.lba_start);
    let htoa_candidate = first_audio.is_some_and(|lba| lba > 0);

    let mut notes = Vec::new();
    if let Some(lba) = first_audio.filter(|&l| l > 0) {
        notes.push(format!(
            "the first audio track starts at LBA {lba}, not 0, so the disc may hold hidden audio \
             before track 1"
        ));
    }
    match read {
        EdgeRead::Delivered { all_zero: true, .. } => notes.push(
            "the sectors before LBA 0 were readable and are silence, as expected for a standard \
             pregap"
                .to_string(),
        ),
        EdgeRead::Delivered { .. } => notes.push(
            "the sectors before LBA 0 contain audio: this disc may carry a hidden track before \
             track 1"
                .to_string(),
        ),
        EdgeRead::Rejected { .. } if htoa_candidate => notes.push(
            "the drive cannot read before LBA 0, so any hidden audio before track 1 cannot be \
             extracted with it"
                .to_string(),
        ),
        EdgeRead::Rejected { .. } => notes.push(
            "the drive refuses reads before LBA 0; this disc does not appear to hide audio \
             there"
                .to_string(),
        ),
        EdgeRead::Failed(reason) => {
            notes.push(format!("the pregap probe could not be completed: {reason}"))
        }
    }

    let source = match read {
        EdgeRead::Delivered { sectors, .. } => {
            format!("the drive returned {sectors} sectors from LBA {PREGAP_PROBE_LBA}")
        }
        EdgeRead::Rejected {
            key_name,
            asc,
            ascq,
        } => format!(
            "the drive rejected a read before LBA 0 ({key_name}, ASC/ASCQ {asc:02X}/{ascq:02X})"
        ),
        EdgeRead::Failed(reason) => format!("the pregap probe failed: {reason}"),
    };
    Evidenced::new(
        Some(PregapFinding {
            first_audio_track_lba: first_audio,
            htoa_candidate,
            read: Some(EdgeReadRecord::from(PREGAP_PROBE_LBA, read)),
            notes,
        }),
        evidence_for(read),
        source,
    )
}

/// Whether the drive can read past the lead-out.
pub fn assess_lead_out(toc: &Toc, probe: Option<&EdgeRead>) -> Evidenced<Option<LeadOutFinding>> {
    let Some(read) = probe else {
        return Evidenced::new(None, Evidence::NotTested, "the lead-out probe was not run");
    };
    let Some(leadout) = toc.leadout_lba else {
        return Evidenced::new(
            None,
            Evidence::Unknown,
            "the table of contents has no lead-out address, so reads past it cannot be placed",
        );
    };

    let mut notes = Vec::new();
    match read {
        EdgeRead::Delivered { .. } => notes.push(
            "reads past the lead-out are possible, which a drive with a positive read offset \
             needs in order to reach the last samples of the disc"
                .to_string(),
        ),
        EdgeRead::Rejected { .. } => notes.push(
            "the drive refuses reads past the lead-out, so with a positive read offset the last \
             samples of the last track cannot be reached"
                .to_string(),
        ),
        EdgeRead::Failed(reason) => notes.push(format!(
            "the lead-out probe could not be completed: {reason}"
        )),
    }
    let source = match read {
        EdgeRead::Delivered { sectors, .. } => {
            format!("the drive returned {sectors} sectors from LBA {leadout} (the lead-out)")
        }
        EdgeRead::Rejected {
            key_name,
            asc,
            ascq,
        } => format!(
            "the drive rejected a read at the lead-out ({key_name}, ASC/ASCQ {asc:02X}/{ascq:02X})"
        ),
        EdgeRead::Failed(reason) => format!("the lead-out probe failed: {reason}"),
    };
    Evidenced::new(
        Some(LeadOutFinding {
            leadout_lba: leadout,
            read: Some(EdgeReadRecord::from(i64::from(leadout), read)),
            notes,
        }),
        evidence_for(read),
        source,
    )
}
