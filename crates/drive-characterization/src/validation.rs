//! Recorded offset validations.
//!
//! A database offset describes a drive *model* and is never validated by itself. A validation
//! is a measurement on a physical drive that the owner has accepted: audio ripped at the offset
//! matched what other people's rips of the same discs produced, while the same audio ripped with
//! no offset did not. It is bound to the drive model, its firmware revision and the offset
//! value, and carries its evidence, so nothing else can be reported as validated.

use serde::{Deserialize, Serialize};

const SUPPORTED_FORMAT: u32 = 1;
const BUNDLED: &str = include_str!("../data/offset-validations.json");

/// One accepted match against a database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationMeasurement {
    /// Which database the rip was compared with, for example `CTDB`.
    pub database: String,
    /// The database's identifier for the disc.
    pub disc_id: String,
    pub track: u8,
    /// The CRC32 of the track ripped at the offset (eight lowercase hexadecimal digits).
    pub crc32_at_offset: String,
    /// Submissions behind the entry that matched.
    pub confidence: u32,
    /// Whether the same track ripped with no offset also matched. Must be false: a control that
    /// matched would not show the offset matters.
    pub matched_at_zero: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffsetValidation {
    pub vendor: String,
    pub product: String,
    /// The firmware revision from SCSI INQUIRY; another revision is not covered.
    pub firmware_revision: String,
    /// The offset in AccurateRip's correction convention (positive reads later), which is also
    /// the project's internal convention.
    pub correction_samples: i32,
    pub decided_by: String,
    pub decided_on: String,
    /// The document that explains the measurement.
    pub record: String,
    /// What the evidence does not cover, in words.
    pub limits: String,
    pub measurements: Vec<ValidationMeasurement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationSet {
    pub format: u32,
    pub validations: Vec<OffsetValidation>,
}

fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn is_hex8(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl ValidationSet {
    /// The validations shipped with the tool (see `docs/offset-validation.md`).
    pub fn bundled() -> Self {
        Self::from_json(BUNDLED).expect("the bundled offset validations are valid")
    }

    /// No validation at all: every offset stays a database value.
    pub fn empty() -> Self {
        ValidationSet {
            format: SUPPORTED_FORMAT,
            validations: Vec::new(),
        }
    }

    /// Parse and check a record.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let set: Self = serde_json::from_str(text)
            .map_err(|e| format!("the offset validation record is not valid JSON: {e}"))?;
        if set.format != SUPPORTED_FORMAT {
            return Err(format!(
                "unsupported offset validation format {} (expected {SUPPORTED_FORMAT})",
                set.format
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for v in &set.validations {
            let name = format!("{} - {} ({})", v.vendor, v.product, v.firmware_revision);
            if v.vendor.trim().is_empty()
                || v.product.trim().is_empty()
                || v.firmware_revision.trim().is_empty()
                || v.decided_by.trim().is_empty()
                || v.record.trim().is_empty()
                || v.limits.trim().is_empty()
            {
                return Err(format!("validation for {name} has an empty field"));
            }
            if v.measurements.is_empty() {
                return Err(format!("validation for {name} has no measurements"));
            }
            for e in &v.measurements {
                if e.database.trim().is_empty() || e.disc_id.trim().is_empty() {
                    return Err(format!(
                        "validation for {name}: a measurement names no disc"
                    ));
                }
                if e.confidence == 0 {
                    return Err(format!(
                        "validation for {name}: a measurement with confidence 0 is not a match"
                    ));
                }
                if !is_hex8(&e.crc32_at_offset) {
                    return Err(format!(
                        "validation for {name}: crc32 {:?} is not eight hexadecimal digits",
                        e.crc32_at_offset
                    ));
                }
                if e.matched_at_zero {
                    return Err(format!(
                        "validation for {name}: the track also matched at offset 0, so it does \
                         not show the offset"
                    ));
                }
            }
            let key = (
                normalize(&format!("{} - {}", v.vendor, v.product)),
                normalize(&v.firmware_revision),
                v.correction_samples,
            );
            if !seen.insert(key) {
                return Err(format!("duplicate validation for {name}"));
            }
        }
        Ok(set)
    }

    /// The validation for exactly this model, firmware revision and offset, if one is recorded.
    /// Names ignore case and runs of white space; nothing else is relaxed.
    pub fn lookup(
        &self,
        vendor: &str,
        product: &str,
        firmware_revision: &str,
        correction_samples: i32,
    ) -> Option<&OffsetValidation> {
        let model = normalize(&format!("{vendor} - {product}"));
        let revision = normalize(firmware_revision);
        self.validations.iter().find(|v| {
            normalize(&format!("{} - {}", v.vendor, v.product)) == model
                && normalize(&v.firmware_revision) == revision
                && v.correction_samples == correction_samples
        })
    }
}
