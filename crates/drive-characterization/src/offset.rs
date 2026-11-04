//! Read-offset lookup from a dated list of published AccurateRip correction offsets.
//!
//! A value found here is `Database` evidence about the drive *model*. It is never marked
//! validated for the physical drive: only a measurement on that drive could do that.

use cd_extraction::{DatabaseConvention, SampleOffset};
use drive_discovery::{Evidence, Evidenced, Inquiry};
use serde::{Deserialize, Serialize};

use crate::validation::{OffsetValidation, ValidationSet};

const SUPPORTED_FORMAT: u32 = 1;
const BUNDLED: &str = include_str!("../data/offsets-seed.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffsetEntry {
    /// `vendor - product`, as AccurateRip lists drives.
    pub drive: String,
    /// AccurateRip's "Correction Offset": positive makes the drive read later.
    pub correction_samples: i32,
    pub submissions: u32,
    pub agreement_percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffsetSnapshot {
    pub format: u32,
    pub source: String,
    pub snapshot_date: String,
    pub entries: Vec<OffsetEntry>,
    /// Drives the list marks `[Purged]`: they were found not to have a constant offset.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purged: Vec<String>,
    /// Drives the list gives conflicting offsets for. No offset is used for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambiguous: Vec<String>,
}

fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl OffsetSnapshot {
    /// The list shipped with the tool: only the reference drive's entry. See
    /// `docs/offset-convention.md` for why it is not the full AccurateRip list.
    pub fn bundled() -> Self {
        Self::from_json(BUNDLED).expect("the bundled offset list is valid")
    }

    /// Parse and check an offset list (for example one the user supplies).
    pub fn from_json(text: &str) -> Result<Self, String> {
        let snapshot: Self = serde_json::from_str(text)
            .map_err(|e| format!("the offset list is not valid JSON: {e}"))?;
        if snapshot.format != SUPPORTED_FORMAT {
            return Err(format!(
                "unsupported offset list format {} (expected {SUPPORTED_FORMAT})",
                snapshot.format
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for entry in &snapshot.entries {
            if !entry.drive.contains(" - ") {
                return Err(format!(
                    "entry {:?} is not in the form \"vendor - product\"",
                    entry.drive
                ));
            }
            if entry.agreement_percent > 100 {
                return Err(format!(
                    "entry {:?}: agreement_percent {} is not a percentage",
                    entry.drive, entry.agreement_percent
                ));
            }
            if !seen.insert(normalize(&entry.drive)) {
                return Err(format!("duplicate entry for {:?}", entry.drive));
            }
        }
        for (name, list) in [
            ("purged", &snapshot.purged),
            ("ambiguous", &snapshot.ambiguous),
        ] {
            for drive in list {
                if seen.contains(&normalize(drive)) {
                    return Err(format!(
                        "{drive:?} is in the {name} list and also has an entry"
                    ));
                }
            }
        }
        Ok(snapshot)
    }

    /// Exact match on `vendor - product`, ignoring case and runs of whitespace.
    pub fn lookup(&self, vendor: &str, product: &str) -> Option<&OffsetEntry> {
        let wanted = normalize(&format!("{vendor} - {product}"));
        self.entries.iter().find(|e| normalize(&e.drive) == wanted)
    }

    fn listed_in(list: &[String], vendor: &str, product: &str) -> bool {
        let wanted = normalize(&format!("{vendor} - {product}"));
        list.iter().any(|d| normalize(d) == wanted)
    }
}

/// What the list says about this drive model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffsetFinding {
    pub correction_samples: i32,
    pub submissions: u32,
    pub agreement_percent: u8,
    pub drive_entry: String,
    pub snapshot_date: String,
    pub convention: String,
    /// False for a database value: it describes the model, not this physical drive. True only
    /// when a recorded validation (see [`find_offset_validated`]) covers this drive.
    pub validated_for_physical_drive: bool,
    pub note: String,
    /// The recorded validation and its evidence, present exactly when the offset is validated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<OffsetValidation>,
}

impl OffsetFinding {
    /// The value in the project's internal convention (`docs/offset-convention.md`).
    pub fn sample_offset(&self) -> SampleOffset {
        SampleOffset::from_database(self.correction_samples, DatabaseConvention::AccurateRip)
    }
}

/// Look up the drive's offset. A missing entry or unreadable identity is `Unknown`, never zero.
pub fn find_offset(
    snapshot: &OffsetSnapshot,
    inquiry: Option<&Inquiry>,
) -> Evidenced<Option<OffsetFinding>> {
    let Some(inquiry) = inquiry else {
        return Evidenced::new(
            None,
            Evidence::Unknown,
            "the drive identity could not be read, so no offset lookup was possible",
        );
    };
    match snapshot.lookup(&inquiry.vendor, &inquiry.product) {
        Some(entry) => Evidenced::new(
            Some(OffsetFinding {
                correction_samples: entry.correction_samples,
                submissions: entry.submissions,
                agreement_percent: entry.agreement_percent,
                drive_entry: entry.drive.clone(),
                snapshot_date: snapshot.snapshot_date.clone(),
                convention: "AccurateRip correction offset in samples: positive makes the drive \
                             read later (docs/offset-convention.md)"
                    .to_string(),
                validated_for_physical_drive: false,
                note: "This is the value published for the drive model. It has not been \
                       measured on this physical drive, so it is not validated."
                    .to_string(),
                validation: None,
            }),
            Evidence::Database,
            format!("{}; snapshot {}", snapshot.source, snapshot.snapshot_date),
        ),
        None if OffsetSnapshot::listed_in(&snapshot.purged, &inquiry.vendor, &inquiry.product) => {
            Evidenced::new(
                None,
                Evidence::Unknown,
                format!(
                    "\"{} - {}\" is marked [Purged] in the offset list (snapshot {}): it was                      found to have no constant offset, so none can be used until it is measured",
                    inquiry.vendor, inquiry.product, snapshot.snapshot_date
                ),
            )
        }
        None if OffsetSnapshot::listed_in(&snapshot.ambiguous, &inquiry.vendor, &inquiry.product) => {
            Evidenced::new(
                None,
                Evidence::Unknown,
                format!(
                    "the offset list (snapshot {}) has conflicting offsets for \"{} - {}\", so                      none is used until the offset is measured",
                    snapshot.snapshot_date, inquiry.vendor, inquiry.product
                ),
            )
        }
        None => Evidenced::new(
            None,
            Evidence::Unknown,
            format!(
                "no entry for \"{} - {}\" in the offset list (snapshot {}, {} entries); the \
                 drive's offset is unknown until it is measured",
                inquiry.vendor,
                inquiry.product,
                snapshot.snapshot_date,
                snapshot.entries.len()
            ),
        ),
    }
}

/// Like [`find_offset`], but a database offset is reported as validated (evidence `confirmed`)
/// when a recorded validation covers exactly this drive model, firmware revision and offset
/// value. Otherwise the result is the database lookup, unchanged.
pub fn find_offset_validated(
    snapshot: &OffsetSnapshot,
    validations: &ValidationSet,
    inquiry: Option<&Inquiry>,
) -> Evidenced<Option<OffsetFinding>> {
    let found = find_offset(snapshot, inquiry);
    let (Some(inquiry), Some(finding)) = (inquiry, found.value.as_ref()) else {
        return found;
    };
    let Some(v) = validations.lookup(
        &inquiry.vendor,
        &inquiry.product,
        &inquiry.revision,
        finding.correction_samples,
    ) else {
        return found;
    };
    let mut finding = finding.clone();
    finding.validated_for_physical_drive = true;
    finding.note = format!(
        "Measured on this physical drive and accepted by the {} on {}: audio ripped at this          offset matched {} database entr{} while the same audio ripped with no offset did not.          Limits: {} See {}.",
        v.decided_by,
        v.decided_on,
        v.measurements.len(),
        if v.measurements.len() == 1 { "y" } else { "ies" },
        v.limits,
        v.record
    );
    finding.validation = Some(v.clone());
    let source = format!(
        "{}; validated by a recorded measurement ({}, decided by {} on {})",
        found.source, v.record, v.decided_by, v.decided_on
    );
    Evidenced::new(Some(finding), Evidence::Confirmed, source)
}
