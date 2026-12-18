use workflow::{
    parse_summary, DiscState, DiscSummary, RequestEntry, StepEntry, SummaryInput, TrackEntry,
};

fn input() -> SummaryInput {
    SummaryInput {
        tool_name: "discovery".into(),
        tool_version: "0.1.0".into(),
        generated_utc: "2026-11-04T10:00:00Z".into(),
        drive: "hp HLDS DVDROM DUD1N MDM2".into(),
        offset_validated: true,
        audio_tracks_expected: 2,
        run_status: "completed".into(),
        tracks: vec![
            TrackEntry {
                number: 1,
                status: "secure".into(),
                flac_ok: true,
                database_match: false,
                file: "01 - A.flac".into(),
            },
            TrackEntry {
                number: 2,
                status: "secure".into(),
                flac_ok: true,
                database_match: false,
                file: "02 - B.flac".into(),
            },
        ],
        steps: vec![StepEntry {
            name: "rip".into(),
            outcome: "done".into(),
            detail: "2 tracks".into(),
            files: vec!["01 - A.flac".into()],
        }],
        requests: vec![RequestEntry {
            host: "musicbrainz.org".into(),
            purpose: "disc lookup".into(),
        }],
    }
}

#[test]
fn a_summary_round_trips_and_computes_its_state() {
    let s = DiscSummary::build(input());
    assert_eq!(s.state, DiscState::SecurelyExtracted.key());
    let back = parse_summary(&s.to_json()).unwrap();
    assert_eq!(back, s);
}

#[test]
fn the_markdown_says_a_missing_match_is_not_a_defect() {
    let md = DiscSummary::build(input()).to_markdown();
    assert!(md.contains("does not mean the rip is defective"), "{md}");
    assert!(md.contains("musicbrainz.org"));
    assert!(md.contains("01 - A.flac"));
}

fn cancelled_input() -> SummaryInput {
    let mut i = input();
    i.run_status = "cancelled".into();
    i.tracks = vec![TrackEntry {
        number: 1,
        status: "incomplete".into(),
        flac_ok: false,
        database_match: false,
        file: "track01.pcm.partial".into(),
    }];
    i
}

#[test]
fn a_cancelled_track_that_never_reached_the_encoder_says_not_run_and_not_failed() {
    let s = DiscSummary::build(cancelled_input());
    assert_eq!(
        s.tracks[0].flac_check_text(),
        "not run (the track did not finish)"
    );
    let md = s.to_markdown();
    assert!(
        md.contains("FLAC check not run (the track did not finish)"),
        "{md}"
    );
    assert!(!md.contains("FAILED"), "{md}");
}

#[test]
fn a_real_flac_failure_still_says_failed_and_a_pass_says_passed() {
    let mut i = cancelled_input();
    i.tracks[0].file = "track01.pcm".into();
    let s = DiscSummary::build(i);
    assert_eq!(s.tracks[0].flac_check_text(), "FAILED");
    assert!(s.to_markdown().contains("FLAC check FAILED"));
    let ok = DiscSummary::build(input());
    assert_eq!(ok.tracks[0].flac_check_text(), "passed");
}

#[test]
fn the_run_text_names_a_cancelled_run_and_is_absent_otherwise() {
    let s = DiscSummary::build(cancelled_input());
    assert_eq!(
        s.run_text(),
        Some("Cancelled by you. The rip stopped before it finished; unfinished files are marked partial.")
    );
    assert!(s.to_markdown().contains("Cancelled by you."));
    assert_eq!(DiscSummary::build(input()).run_text(), None);
}

#[test]
fn a_run_with_a_track_given_up_on_for_time_is_a_valid_summary_that_needs_attention() {
    let mut i = cancelled_input();
    i.run_status = "timed_out".into();
    let s = DiscSummary::build(i);
    assert_eq!(s.state, DiscState::NeedsAttention.key());
    assert_eq!(
        s.tracks[0].flac_check_text(),
        "not run (the track did not finish)",
        "a track given up on was not cancelled by anyone"
    );
    let text = s.run_text().expect("a timed-out run says so");
    assert!(
        text.contains("took too long") && !text.contains("Cancelled"),
        "{text}"
    );
    assert_eq!(parse_summary(&s.to_json()).unwrap(), s);
}

fn json_with(edit: impl Fn(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&DiscSummary::build(input()).to_json()).unwrap();
    edit(&mut v);
    v.to_string()
}

#[test]
fn the_validator_rejects_what_does_not_add_up() {
    let bad = [
        json_with(|v| v["schema_version"] = "2.0".into()),
        json_with(|v| v["extra"] = 1.into()),
        json_with(|v| v["state"] = "matches_database_entry".into()),
        json_with(|v| v["state_text"] = "all good".into()),
        json_with(|v| v["tracks"][0]["status"] = "verified".into()),
        json_with(|v| v["tracks"][1]["number"] = 1.into()),
        json_with(|v| v["requests"][0]["host"] = "me@example.com".into()),
        json_with(|v| v["requests"][0]["host"] = "https://musicbrainz.org/ws".into()),
        json_with(|v| v["steps"][0]["outcome"] = "great".into()),
        json_with(|v| v["generated_utc"] = "".into()),
    ];
    for (i, text) in bad.iter().enumerate() {
        assert!(
            parse_summary(text).is_err(),
            "case {i} was accepted: {text}"
        );
    }
}

#[test]
fn a_database_match_state_is_accepted_only_when_the_tracks_back_it() {
    let mut i = input();
    for t in &mut i.tracks {
        t.database_match = true;
    }
    let s = DiscSummary::build(i);
    assert_eq!(s.state, "matches_database_entry");
    assert!(parse_summary(&s.to_json()).is_ok());
    let forged = s
        .to_json()
        .replace("\"offset_validated\": true", "\"offset_validated\": false");
    assert!(parse_summary(&forged).is_err());
}
