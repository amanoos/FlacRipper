//! Reading a MusicBrainz disc-ID answer into candidates, and writing the album file.
//!
//! The fixture is synthetic: invented data in the documented shape of the web service, not a
//! recorded answer. The first approved live lookup will add a real one.

use metadata::parse_metadata;
use musicbrainz::{album_file, parse_answer, parse_answer_fuzzy, AnswerError};

const DISC: &str = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
const FIXTURE: &str = include_str!("fixtures/synthetic-answer.json");

#[test]
fn only_releases_with_this_disc_and_this_track_count_are_candidates() {
    let found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    let ids: Vec<&str> = found
        .iter()
        .map(|c| c.release_id.as_deref().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "11111111-1111-4111-8111-111111111111",
            "33333333-3333-4333-8333-333333333333"
        ]
    );
    assert_eq!(found[0].index, 1);
    assert_eq!(found[1].index, 2);
}

#[test]
fn a_candidate_carries_the_release_the_group_and_the_recordings() {
    let found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    let c = &found[0];
    assert_eq!(c.title, "Test Disc Two");
    assert_eq!(c.artist, "Test Artist");
    assert_eq!(c.date.as_deref(), Some("2024-11-04"));
    assert_eq!(c.country.as_deref(), Some("XW"));
    assert_eq!(c.labels, ["Test Label (TST-1)"]);
    assert_eq!(c.format.as_deref(), Some("CD"));
    assert_eq!(
        c.release_group_id.as_deref(),
        Some("22222222-2222-4222-8222-222222222222")
    );
    assert_eq!((c.disc, c.disc_total), (1, 1));
    assert_eq!(c.tracks.len(), 3);
    assert_eq!(
        c.tracks[0].recording_id.as_deref(),
        Some("d0000001-0000-4000-8000-000000000001")
    );
}

#[test]
fn artist_credits_keep_their_join_phrases() {
    let found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    assert_eq!(found[0].tracks[1].title, "Two: Café ♥");
    assert_eq!(found[0].tracks[1].artist, "Test Artist feat. Guest Artist");
    // A credit given only on the recording is used when the track has none.
    assert_eq!(found[0].tracks[2].artist, "Test Artist");
}

#[test]
fn a_partial_date_becomes_the_year_and_a_second_disc_is_numbered() {
    let found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    let deluxe = &found[1];
    assert_eq!(deluxe.date.as_deref(), Some("2025"));
    assert_eq!((deluxe.disc, deluxe.disc_total), (2, 2));
    assert_eq!(deluxe.tracks[1].title, "Two: Café ♥");
}

#[test]
fn a_candidate_without_a_release_id_gives_a_file_without_one() {
    let mut found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    found[0].release_id = None;
    found[0].release_group_id = None;
    let text = album_file(&found[0]);
    assert!(!text.contains("musicbrainz_release_id"), "{text}");
    let album = parse_metadata(&text, &[1, 2, 3]).unwrap();
    assert_eq!(album.musicbrainz_release_id, None);
}

#[test]
fn the_album_file_is_in_the_existing_format_and_reads_back() {
    let found = parse_answer(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    let text = album_file(&found[0]);
    let album = parse_metadata(&text, &[1, 2, 3]).unwrap();
    assert_eq!(album.title, "Test Disc Two");
    assert_eq!(album.artist, "Test Artist");
    assert_eq!(album.date.as_deref(), Some("2024-11-04"));
    assert_eq!(album.genre, None);
    assert_eq!(
        album.musicbrainz_release_id.as_deref(),
        Some("11111111-1111-4111-8111-111111111111")
    );
    assert_eq!(album.tracks[1].title, "Two: Café ♥");
    assert_eq!(album.tracks[1].artist, "Test Artist feat. Guest Artist");
    // Same as the album artist, so the file leaves it out and the reader fills it in again.
    assert_eq!(album.tracks[0].artist, "Test Artist");
    let track_one = text.find("\"number\": 1").unwrap();
    let track_two = text.find("\"number\": 2").unwrap();
    assert!(text[track_one..track_two].contains("\"artist\": null"));
    // The second disc of the deluxe release says so.
    let deluxe = parse_metadata(&album_file(&found[1]), &[1, 2, 3]).unwrap();
    assert_eq!((deluxe.disc, deluxe.disc_total), (2, 2));
    assert_eq!(deluxe.date.as_deref(), Some("2025"));
}

#[test]
fn an_answer_without_releases_is_an_empty_list() {
    let found = parse_answer(r#"{"id": "x", "releases": []}"#, DISC, &[1, 2, 3]).unwrap();
    assert!(found.is_empty());
    let none = parse_answer(r#"{"id": "x"}"#, DISC, &[1, 2, 3]).unwrap();
    assert!(none.is_empty());
}

#[test]
fn a_service_error_and_garbage_are_reported_as_such() {
    assert_eq!(
        parse_answer(r#"{"error": "Not found"}"#, DISC, &[1]),
        Err(AnswerError::Service("Not found".to_string()))
    );
    assert!(matches!(
        parse_answer("<html>oops</html>", DISC, &[1]),
        Err(AnswerError::NotJson(_))
    ));
    assert!(matches!(
        parse_answer("[1, 2]", DISC, &[1]),
        Err(AnswerError::Shape(_))
    ));
}

#[test]
fn a_release_without_a_title_or_artist_is_skipped_not_guessed() {
    let text = r#"{"releases": [{"id": "55555555-5555-4555-8555-555555555555",
        "media": [{"position": 1, "discs": [{"id": "TpR_G7JiCujOrukJb2G0ZszWBbE-"}],
        "tracks": [{"position": 1, "title": "Only"}]}]}]}"#;
    let found = parse_answer(text, DISC, &[1]).unwrap();
    assert!(found.is_empty());
}

const NO_DISC_LISTS: &str = r#"{"releases": [{"id": "99999999-9999-4999-8999-999999999999",
    "title": "Plain", "artist-credit": [{"name": "Plain Artist", "joinphrase": ""}],
    "media": [{"position": 1, "tracks": [{"position": 1, "title": "A"}, {"position": 2, "title": "B"}]},
              {"position": 2, "tracks": [{"position": 1, "title": "C"}, {"position": 2, "title": "D"}, {"position": 3, "title": "E"}]}]}]}"#;

#[test]
fn an_answer_without_disc_lists_uses_the_medium_with_the_right_track_count() {
    // The disc-ID service returns only releases that carry the disc; when the media do not say
    // which disc they carry, the medium with the right number of tracks is the one.
    let found = parse_answer(NO_DISC_LISTS, DISC, &[1, 2, 3]).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tracks[0].title, "C");
    assert_eq!((found[0].disc, found[0].disc_total), (2, 2));
    assert!(!found[0].approximate);
}

const APPROXIMATE: &str = r#"{"releases": [{"id": "66666666-6666-4666-8666-666666666666",
    "title": "Near Match", "artist-credit": [{"name": "Near Artist", "joinphrase": ""}],
    "media": [{"position": 1, "discs": [{"id": "SomeOtherDiscIdSomeOtherDiscI-"}],
    "tracks": [{"position": 1, "title": "A"}, {"position": 2, "title": "B"}, {"position": 3, "title": "C"}]}]}]}"#;

#[test]
fn an_approximate_release_is_a_candidate_only_in_a_fuzzy_lookup_and_is_marked() {
    assert!(parse_answer(APPROXIMATE, DISC, &[1, 2, 3])
        .unwrap()
        .is_empty());
    let fuzzy = parse_answer_fuzzy(APPROXIMATE, DISC, &[1, 2, 3]).unwrap();
    assert_eq!(fuzzy.len(), 1);
    assert!(fuzzy[0].approximate);
    assert_eq!(fuzzy[0].title, "Near Match");
}

#[test]
fn a_fuzzy_lookup_does_not_mark_an_exact_match_as_approximate() {
    let found = parse_answer_fuzzy(FIXTURE, DISC, &[1, 2, 3]).unwrap();
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|c| !c.approximate));
    // The two-medium release still points at the medium that carries the disc ID.
    assert_eq!((found[1].disc, found[1].disc_total), (2, 2));
}

const REAL: &str = include_str!("fixtures/real-answer-second-test-disc.json");

#[test]
fn the_first_real_answer_gives_three_candidates_and_usable_files() {
    // Recorded from musicbrainz.org on 2026-11-04 for the second test disc.
    let found = parse_answer(REAL, DISC, &[1, 2, 3]).unwrap();
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|c| !c.approximate));
    // The box set carries this disc as its tenth medium.
    assert_eq!((found[0].disc, found[0].disc_total), (10, 10));
    assert_eq!((found[1].disc, found[1].disc_total), (1, 1));
    for c in &found {
        assert_eq!(c.tracks.len(), 3);
        assert!(c.labels.iter().any(|l| l.contains("Deutsche Grammophon")));
        parse_metadata(&album_file(c), &[1, 2, 3]).unwrap();
    }
}
