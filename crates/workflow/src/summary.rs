//! The disc summary: what one `auto` run did, as a validated JSON file and a text twin.

use serde::{Deserialize, Serialize};

use crate::state::{disc_state, RunInput, TrackInput};

pub const SUMMARY_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolEntry {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackEntry {
    pub number: u8,
    pub status: String,
    pub flac_ok: bool,
    pub database_match: bool,
    pub file: String,
}

impl TrackEntry {
    /// The words for the FLAC file check. A track whose output is still `*.pcm.partial` was
    /// stopped before it reached the encoder, so the check never ran: that is not a failure.
    pub fn flac_check_text(&self) -> &'static str {
        if self.flac_ok {
            "passed"
        } else if self.file.ends_with(".pcm.partial") {
            "not run (the track did not finish)"
        } else {
            "FAILED"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepEntry {
    pub name: String,
    /// `done`, `skipped`, `needs_choice` or `failed`.
    pub outcome: String,
    pub detail: String,
    pub files: Vec<String>,
}

/// A network request that was made: the host and why, never the full address or the contact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestEntry {
    pub host: String,
    pub purpose: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryInput {
    pub tool_name: String,
    pub tool_version: String,
    pub generated_utc: String,
    pub drive: String,
    pub offset_validated: bool,
    pub audio_tracks_expected: usize,
    pub run_status: String,
    pub tracks: Vec<TrackEntry>,
    pub steps: Vec<StepEntry>,
    pub requests: Vec<RequestEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscSummary {
    pub schema_version: String,
    pub tool: ToolEntry,
    pub generated_utc: String,
    pub drive: String,
    pub state: String,
    pub state_text: String,
    pub offset_validated: bool,
    pub audio_tracks_expected: usize,
    pub run_status: String,
    pub tracks: Vec<TrackEntry>,
    pub steps: Vec<StepEntry>,
    pub requests: Vec<RequestEntry>,
    pub note: String,
}

const NOTE: &str = "A missing database match does not mean the rip is defective: pressings, \
                    offsets and database coverage differ. Secure means every sector was read at \
                    least twice with the cache flushed and the reads matched; it is not a quality \
                    claim about the disc or the audio.";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SummaryError {
    #[error("not a valid summary file: {0}")]
    Json(String),
    #[error("{0}")]
    Invalid(String),
}

fn run_input(
    expected: usize,
    tracks: &[TrackEntry],
    run_status: &str,
    offset_validated: bool,
) -> RunInput {
    RunInput {
        expected_tracks: expected,
        tracks: tracks
            .iter()
            .map(|t| TrackInput {
                number: t.number,
                status: t.status.clone(),
                flac_ok: t.flac_ok,
                database_match: t.database_match,
            })
            .collect(),
        run_status: run_status.to_string(),
        offset_validated,
    }
}

impl DiscSummary {
    pub fn build(input: SummaryInput) -> DiscSummary {
        let state = disc_state(&run_input(
            input.audio_tracks_expected,
            &input.tracks,
            &input.run_status,
            input.offset_validated,
        ));
        DiscSummary {
            schema_version: SUMMARY_SCHEMA_VERSION.to_string(),
            tool: ToolEntry {
                name: input.tool_name,
                version: input.tool_version,
            },
            generated_utc: input.generated_utc,
            drive: input.drive,
            state: state.key().to_string(),
            state_text: state.text().to_string(),
            offset_validated: input.offset_validated,
            audio_tracks_expected: input.audio_tracks_expected,
            run_status: input.run_status,
            tracks: input.tracks,
            steps: input.steps,
            requests: input.requests,
            note: NOTE.to_string(),
        }
    }

    /// A sentence for a run that was stopped, by the user or by its time limit; `None` for any
    /// other run.
    pub fn run_text(&self) -> Option<&'static str> {
        match self.run_status.as_str() {
            "cancelled" => Some(
                "Cancelled by you. The rip stopped before it finished; unfinished files are marked partial.",
            ),
            "timed_out" => Some(
                "At least one track took too long and was given up on; the rip went on with the next track where it could. Unfinished files are marked partial.",
            ),
            _ => None,
        }
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a summary always serializes");
        text.push('\n');
        text
    }

    pub fn to_markdown(&self) -> String {
        let run_line = self
            .run_text()
            .map(|r| format!("{r}\n\n"))
            .unwrap_or_default();
        let mut t = format!(
            "# Disc summary\n\n**{}**\n\n{}{}\n\nDrive: {} · tool: {} {} · {}\n\n",
            self.state_text,
            run_line,
            self.note,
            self.drive,
            self.tool.name,
            self.tool.version,
            self.generated_utc
        );
        t.push_str(&format!(
            "Drive offset validated: {}.\n\n## Steps\n\n",
            if self.offset_validated { "yes" } else { "no" }
        ));
        for s in &self.steps {
            t.push_str(&format!("- **{}**: {}. {}\n", s.name, s.outcome, s.detail));
            for f in &s.files {
                t.push_str(&format!("  - {f}\n"));
            }
        }
        t.push_str("\n## Network requests\n\n");
        if self.requests.is_empty() {
            t.push_str("None.\n");
        }
        for r in &self.requests {
            t.push_str(&format!("- {}: {}\n", r.host, r.purpose));
        }
        t.push_str("\n## Tracks\n\n");
        for k in &self.tracks {
            t.push_str(&format!(
                "- {}: {}, FLAC check {}, database match {} ({})\n",
                k.number,
                k.status,
                k.flac_check_text(),
                if k.database_match { "yes" } else { "no" },
                k.file
            ));
        }
        t
    }
}

fn invalid<T>(message: impl Into<String>) -> Result<T, SummaryError> {
    Err(SummaryError::Invalid(message.into()))
}

fn plain_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Read and check a summary file.
pub fn parse_summary(text: &str) -> Result<DiscSummary, SummaryError> {
    let s: DiscSummary =
        serde_json::from_str(text).map_err(|e| SummaryError::Json(e.to_string()))?;
    if s.schema_version != SUMMARY_SCHEMA_VERSION {
        return invalid(format!("unknown schema version {}", s.schema_version));
    }
    if s.generated_utc.trim().is_empty() || s.drive.trim().is_empty() || s.note.trim().is_empty() {
        return invalid("generated_utc, drive and note need text");
    }
    if !["completed", "cancelled", "timed_out", "output_failed"].contains(&s.run_status.as_str()) {
        return invalid(format!("unknown run status {}", s.run_status));
    }
    let mut last = 0u8;
    for t in &s.tracks {
        if t.number <= last {
            return invalid("track numbers must be in increasing order");
        }
        last = t.number;
        if !["secure", "secure_after_retries", "uncertain", "incomplete"]
            .contains(&t.status.as_str())
        {
            return invalid(format!(
                "track {} has unknown status {}",
                t.number, t.status
            ));
        }
    }
    for st in &s.steps {
        if !["done", "skipped", "needs_choice", "failed"].contains(&st.outcome.as_str()) {
            return invalid(format!(
                "step {} has unknown outcome {}",
                st.name, st.outcome
            ));
        }
    }
    for r in &s.requests {
        if !plain_host(&r.host) {
            return invalid(format!(
                "request host {:?} is not a plain host name (no address, contact or spaces)",
                r.host
            ));
        }
    }
    let state = disc_state(&run_input(
        s.audio_tracks_expected,
        &s.tracks,
        &s.run_status,
        s.offset_validated,
    ));
    if s.state != state.key() {
        return invalid(format!(
            "state {} does not follow from the tracks (they give {})",
            s.state,
            state.key()
        ));
    }
    if s.state_text != state.text() {
        return invalid("state_text is not the text of the state");
    }
    Ok(s)
}
