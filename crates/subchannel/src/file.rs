//! The scan file: what a scan found, written once as JSON and read by `rip`, `cue` and
//! `subchannel-check`. It is validated on reading, so a hand-edited or damaged file cannot claim
//! more than a scan could have read.

use serde::{Deserialize, Serialize};

use crate::q::{is_valid_isrc, is_valid_mcn};
use crate::scan::{DiscLayout, Found, Pregap, Scan};

pub const SCAN_SCHEMA_VERSION: &str = "1.0";
const EVIDENCE: &str = "advertised_by_disc_crc_checked";
const MEANING: &str =
    "What the disc advertises in its Q sub-channel, read with the CRC checked and \
not compared with any database. A value is used only when at least two frames agreed; \"absent\" \
means none was seen in the sectors read.";

/// Who made the scan and with what, supplied by the caller.
#[derive(Debug, Clone)]
pub struct ScanSource {
    pub tool_name: String,
    pub tool_version: String,
    pub generated_utc: String,
    pub drive_vendor: String,
    pub drive_product: String,
    pub drive_revision: String,
    /// `sub_only` or `with_user_data`: how the sub-channel was asked for.
    pub layout: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRecord {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriveRecord {
    pub vendor: String,
    pub product: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscTrackRecord {
    pub number: u8,
    pub start_lba: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscRecord {
    pub leadout_lba: u32,
    pub tracks: Vec<DiscTrackRecord>,
}

/// `absent`, `present` or `unreliable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoundRecord {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

/// `none`, `starts` or `unknown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PregapRecord {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lba: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackRecord {
    pub number: u8,
    pub pregap: PregapRecord,
    pub isrc: FoundRecord,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanFile {
    pub schema_version: String,
    pub tool: ToolRecord,
    pub generated_utc: String,
    pub drive: DriveRecord,
    pub layout: String,
    pub reads: u32,
    pub disc: DiscRecord,
    pub mcn: FoundRecord,
    pub tracks: Vec<TrackRecord>,
    pub meaning: String,
}

fn found_record(f: &Found<String>) -> FoundRecord {
    match f {
        Found::Absent => FoundRecord {
            state: "absent".into(),
            value: None,
            frames: None,
            reason: None,
            evidence: None,
        },
        Found::Present { value, frames } => FoundRecord {
            state: "present".into(),
            value: Some(value.clone()),
            frames: Some(*frames),
            reason: None,
            evidence: Some(EVIDENCE.into()),
        },
        Found::Unreliable(why) => FoundRecord {
            state: "unreliable".into(),
            value: None,
            frames: None,
            reason: Some(why.clone()),
            evidence: None,
        },
    }
}

fn pregap_record(p: &Pregap) -> PregapRecord {
    match p {
        Pregap::None => PregapRecord {
            state: "none".into(),
            lba: None,
            reason: None,
        },
        Pregap::Starts(lba) => PregapRecord {
            state: "starts".into(),
            lba: Some(*lba),
            reason: None,
        },
        Pregap::Unknown(why) => PregapRecord {
            state: "unknown".into(),
            lba: None,
            reason: Some(why.clone()),
        },
    }
}

impl ScanFile {
    pub fn new(scan: &Scan, layout: &DiscLayout, source: &ScanSource) -> Self {
        Self {
            schema_version: SCAN_SCHEMA_VERSION.into(),
            tool: ToolRecord {
                name: source.tool_name.clone(),
                version: source.tool_version.clone(),
            },
            generated_utc: source.generated_utc.clone(),
            drive: DriveRecord {
                vendor: source.drive_vendor.clone(),
                product: source.drive_product.clone(),
                revision: source.drive_revision.clone(),
            },
            layout: source.layout.clone(),
            reads: scan.reads,
            disc: DiscRecord {
                leadout_lba: layout.leadout,
                tracks: layout
                    .tracks
                    .iter()
                    .map(|t| DiscTrackRecord {
                        number: t.number,
                        start_lba: t.lba,
                    })
                    .collect(),
            },
            mcn: found_record(&scan.mcn),
            tracks: scan
                .tracks
                .iter()
                .map(|t| TrackRecord {
                    number: t.number,
                    pregap: pregap_record(&t.pregap),
                    isrc: found_record(&t.isrc),
                })
                .collect(),
            meaning: MEANING.into(),
        }
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }

    fn track(&self, number: u8) -> Option<&TrackRecord> {
        self.tracks.iter().find(|t| t.number == number)
    }

    /// The track's ISRC, only if the scan found it well-formed and agreed by several frames.
    pub fn isrc(&self, number: u8) -> Option<&str> {
        let f = &self.track(number)?.isrc;
        (f.state == "present")
            .then_some(f.value.as_deref())
            .flatten()
    }

    /// The disc's catalogue number, under the same condition.
    pub fn mcn(&self) -> Option<&str> {
        (self.mcn.state == "present")
            .then_some(self.mcn.value.as_deref())
            .flatten()
    }

    /// Where the pre-gap before this track starts, if the scan found one to the sector.
    pub fn pregap_start(&self, number: u8) -> Option<u32> {
        let p = &self.track(number)?.pregap;
        (p.state == "starts").then_some(p.lba).flatten()
    }

    /// The scan must be of this disc: the same audio track starts and the same lead-out.
    pub fn matches_disc(&self, tracks: &[(u8, u32)], leadout: u32) -> Result<(), String> {
        let ours: Vec<(u8, u32)> = self
            .disc
            .tracks
            .iter()
            .map(|t| (t.number, t.start_lba))
            .collect();
        if ours != tracks || self.disc.leadout_lba != leadout {
            return Err(
                "the scan is of a different disc: its track starts or lead-out do not match this \
                 disc's table of contents"
                    .to_string(),
            );
        }
        Ok(())
    }

    /// What a scan could have read; anything else is an error.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCAN_SCHEMA_VERSION {
            return Err(format!(
                "schema_version must be \"{SCAN_SCHEMA_VERSION}\", not {:?}",
                self.schema_version
            ));
        }
        if !matches!(self.layout.as_str(), "sub_only" | "with_user_data") {
            return Err("layout must be sub_only or with_user_data".into());
        }
        if self.meaning.trim().is_empty() {
            return Err("meaning must say what the values are".into());
        }
        let numbers: Vec<u8> = self.disc.tracks.iter().map(|t| t.number).collect();
        let recorded: Vec<u8> = self.tracks.iter().map(|t| t.number).collect();
        if numbers.is_empty() || numbers != recorded {
            return Err("the tracks must be the disc's audio tracks, in order".into());
        }
        let starts: Vec<u32> = self.disc.tracks.iter().map(|t| t.start_lba).collect();
        if starts.windows(2).any(|w| w[0] >= w[1])
            || self.disc.leadout_lba <= *starts.last().unwrap_or(&0)
        {
            return Err("the track starts must ascend and end before the lead-out".into());
        }
        check_found(&self.mcn, "catalogue number", is_valid_mcn)?;
        for (i, t) in self.tracks.iter().enumerate() {
            check_found(
                &t.isrc,
                &format!("ISRC of track {}", t.number),
                is_valid_isrc,
            )?;
            let p = &t.pregap;
            match p.state.as_str() {
                "none" if p.lba.is_none() && p.reason.is_none() => {}
                "starts" => {
                    let lba = p.lba.ok_or_else(|| {
                        format!(
                            "the pre-gap of track {} has state starts but no lba",
                            t.number
                        )
                    })?;
                    let start = starts[i];
                    let floor = if i == 0 { 0 } else { starts[i - 1] + 1 };
                    if lba >= start || lba < floor {
                        return Err(format!(
                            "the pre-gap of track {} starts at {lba}, which is not between the \
                             previous track's start and this track's start",
                            t.number
                        ));
                    }
                }
                "unknown" if has_text(&p.reason) && p.lba.is_none() => {}
                other => {
                    return Err(format!(
                        "the pre-gap of track {} has an unusable state {other:?}",
                        t.number
                    ))
                }
            }
        }
        Ok(())
    }
}

fn has_text(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|t| !t.trim().is_empty())
}

fn check_found(f: &FoundRecord, what: &str, valid: fn(&str) -> bool) -> Result<(), String> {
    match f.state.as_str() {
        "absent" => {
            if f.value.is_some() || f.frames.is_some() || f.reason.is_some() {
                return Err(format!("an absent {what} must not carry a value"));
            }
        }
        "present" => {
            let value = f.value.as_deref().unwrap_or("");
            if !valid(value) {
                return Err(format!("the {what} {value:?} is not well-formed"));
            }
            if f.frames.is_none_or(|n| n < 2) {
                return Err(format!(
                    "the {what} must be backed by at least 2 frames (frames field)"
                ));
            }
            if f.evidence.as_deref() != Some(EVIDENCE) {
                return Err(format!("the {what} must carry the evidence {EVIDENCE}"));
            }
        }
        "unreliable" => {
            if !has_text(&f.reason) || f.value.is_some() {
                return Err(format!("an unreliable {what} needs a reason and no value"));
            }
        }
        other => return Err(format!("the {what} has an unusable state {other:?}")),
    }
    Ok(())
}

/// Read a scan file and validate it.
pub fn parse_scan_file(text: &str) -> Result<ScanFile, String> {
    let file: ScanFile = serde_json::from_str(text).map_err(|e| format!("not a scan file: {e}"))?;
    file.validate()?;
    Ok(file)
}
