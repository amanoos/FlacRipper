use workflow::{disc_state, DiscState, RunInput, TrackInput};

fn track(n: u8, status: &str) -> TrackInput {
    TrackInput {
        number: n,
        status: status.to_string(),
        flac_ok: true,
        database_match: false,
    }
}

fn run(tracks: Vec<TrackInput>) -> RunInput {
    RunInput {
        expected_tracks: 3,
        tracks,
        run_status: "completed".to_string(),
        offset_validated: true,
    }
}

fn three(a: &str, b: &str, c: &str) -> Vec<TrackInput> {
    vec![track(1, a), track(2, b), track(3, c)]
}

#[test]
fn all_secure_without_a_database_is_securely_extracted() {
    let r = run(three("secure", "secure", "secure"));
    assert_eq!(disc_state(&r), DiscState::SecurelyExtracted);
}

#[test]
fn retries_make_it_recovered() {
    let r = run(three("secure", "secure_after_retries", "secure"));
    assert_eq!(disc_state(&r), DiscState::Recovered);
}

#[test]
fn an_uncertain_or_incomplete_track_needs_attention() {
    for bad in ["uncertain", "incomplete"] {
        let r = run(three("secure", bad, "secure_after_retries"));
        assert_eq!(disc_state(&r), DiscState::NeedsAttention, "{bad}");
    }
}

#[test]
fn a_missing_track_a_failed_flac_or_a_stopped_run_needs_attention() {
    let r = run(vec![track(1, "secure"), track(2, "secure")]);
    assert_eq!(disc_state(&r), DiscState::NeedsAttention);

    let mut r = run(three("secure", "secure", "secure"));
    r.tracks[1].flac_ok = false;
    assert_eq!(disc_state(&r), DiscState::NeedsAttention);

    for stopped in ["cancelled", "output_failed"] {
        let mut r = run(three("secure", "secure", "secure"));
        r.run_status = stopped.to_string();
        assert_eq!(disc_state(&r), DiscState::NeedsAttention, "{stopped}");
    }
}

#[test]
fn no_track_at_all_is_failed() {
    assert_eq!(disc_state(&run(vec![])), DiscState::Failed);
}

#[test]
fn a_database_match_on_every_track_needs_a_validated_offset() {
    let mut r = run(three("secure", "secure", "secure"));
    for t in &mut r.tracks {
        t.database_match = true;
    }
    assert_eq!(disc_state(&r), DiscState::MatchesDatabase);

    r.offset_validated = false;
    assert_eq!(disc_state(&r), DiscState::SecurelyExtracted);
}

#[test]
fn a_match_on_only_some_tracks_is_not_enough() {
    let mut r = run(three("secure", "secure", "secure"));
    r.tracks[0].database_match = true;
    r.tracks[1].database_match = true;
    assert_eq!(disc_state(&r), DiscState::SecurelyExtracted);
}

#[test]
fn a_database_match_never_lifts_a_worse_state() {
    let mut r = run(three("secure", "secure_after_retries", "secure"));
    for t in &mut r.tracks {
        t.database_match = true;
    }
    assert_eq!(disc_state(&r), DiscState::Recovered);
    let mut r = run(three("secure", "uncertain", "secure"));
    for t in &mut r.tracks {
        t.database_match = true;
    }
    assert_eq!(disc_state(&r), DiscState::NeedsAttention);
}

#[test]
fn an_unknown_track_status_needs_attention() {
    let r = run(three("secure", "verified", "secure"));
    assert_eq!(disc_state(&r), DiscState::NeedsAttention);
}

#[test]
fn the_wording_never_claims_accuracy() {
    for s in [
        DiscState::SecurelyExtracted,
        DiscState::Recovered,
        DiscState::NeedsAttention,
        DiscState::MatchesDatabase,
        DiscState::Failed,
    ] {
        let text = format!("{} {}", s.key(), s.text()).to_lowercase();
        assert!(!text.contains("accurate"), "{text}");
        assert!(
            !text.contains("verified")
                || text.contains("not database verified")
                || text.contains("unverified"),
            "{text}"
        );
    }
    assert!(DiscState::MatchesDatabase
        .text()
        .contains("matches a database entry"));
}
