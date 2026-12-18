//! The disc's result state (PRD 11.6), derived from the per-track rip results by fixed rules.

/// What the rip of one track came out as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInput {
    pub number: u8,
    /// The rip log's track status: `secure`, `secure_after_retries`, `uncertain`, `incomplete`.
    pub status: String,
    /// The FLAC file passed its decode-back check.
    pub flac_ok: bool,
    /// A saved database answer (AccurateRip or CTDB) matched this track.
    pub database_match: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunInput {
    /// How many audio tracks the disc has.
    pub expected_tracks: usize,
    pub tracks: Vec<TrackInput>,
    /// The rip log's run status: `completed`, `cancelled`, `timed_out`, `output_failed`.
    pub run_status: String,
    /// The drive's read offset is validated (an owner-accepted measurement, not a database).
    pub offset_validated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscState {
    NeedsAttention,
    Recovered,
    SecurelyExtracted,
    MatchesDatabase,
    Failed,
}

impl DiscState {
    pub const ALL: [DiscState; 5] = [
        DiscState::SecurelyExtracted,
        DiscState::Recovered,
        DiscState::NeedsAttention,
        DiscState::MatchesDatabase,
        DiscState::Failed,
    ];

    /// The name used in the summary file.
    pub fn key(self) -> &'static str {
        match self {
            DiscState::NeedsAttention => "needs_attention",
            DiscState::Recovered => "recovered_unverified",
            DiscState::SecurelyExtracted => "securely_extracted_not_database_verified",
            DiscState::MatchesDatabase => "matches_database_entry",
            DiscState::Failed => "failed",
        }
    }

    /// The words shown to people. None of them says the audio is "accurate".
    pub fn text(self) -> &'static str {
        match self {
            DiscState::NeedsAttention => "Needs attention",
            DiscState::Recovered => "Recovered, unverified",
            DiscState::SecurelyExtracted => "Securely extracted, not database verified",
            DiscState::MatchesDatabase => {
                "Securely extracted; every track matches a database entry"
            }
            DiscState::Failed => "Failed",
        }
    }
}

const KNOWN: [&str; 4] = ["secure", "secure_after_retries", "uncertain", "incomplete"];

/// The disc's state. A database match never lifts a worse state, and counts only with a
/// validated offset and on every track.
pub fn disc_state(run: &RunInput) -> DiscState {
    if run.tracks.is_empty() {
        return DiscState::Failed;
    }
    let stopped = run.run_status != "completed";
    let missing = run.tracks.len() < run.expected_tracks;
    let bad = run.tracks.iter().any(|t| {
        !t.flac_ok
            || !KNOWN.contains(&t.status.as_str())
            || t.status == "uncertain"
            || t.status == "incomplete"
    });
    if stopped || missing || bad {
        return DiscState::NeedsAttention;
    }
    if run
        .tracks
        .iter()
        .any(|t| t.status == "secure_after_retries")
    {
        return DiscState::Recovered;
    }
    if run.offset_validated && run.tracks.iter().all(|t| t.database_match) {
        return DiscState::MatchesDatabase;
    }
    DiscState::SecurelyExtracted
}
