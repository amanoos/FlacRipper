//! Comparing our CRCs with the entries of a response.

use ctdb::{
    compare_disc, compare_track, compare_tracks, CompareError, DiscResult, Entry, Response,
    TrackResult,
};

fn entry(confidence: u32, crc32: Option<u32>, track_crcs: &[u32]) -> Entry {
    Entry {
        confidence,
        crc32,
        track_crcs: track_crcs.to_vec(),
    }
}

fn response(entries: Vec<Entry>, track_count: usize) -> Response {
    Response {
        track_count,
        entries,
    }
}

#[test]
fn a_track_crc_found_in_an_entry_matches_with_its_confidence() {
    let r = response(vec![entry(7, None, &[10, 20, 30])], 3);
    let out = compare_tracks(&r, &[10, 99, 30]).unwrap();
    assert_eq!(
        out,
        [
            TrackResult::Matched { confidence: 7 },
            TrackResult::NoMatch,
            TrackResult::Matched { confidence: 7 },
        ]
    );
}

#[test]
fn the_highest_confidence_among_entries_with_the_crc_is_reported() {
    let r = response(
        vec![
            entry(2, None, &[10, 20]),
            entry(9, None, &[10, 21]),
            entry(4, None, &[11, 20]),
        ],
        2,
    );
    let out = compare_tracks(&r, &[10, 20]).unwrap();
    assert_eq!(
        out,
        [
            TrackResult::Matched { confidence: 9 },
            TrackResult::Matched { confidence: 4 },
        ]
    );
}

#[test]
fn an_empty_response_means_the_disc_is_not_in_the_database() {
    let r = response(vec![], 2);
    assert_eq!(
        compare_tracks(&r, &[1, 2]).unwrap(),
        [
            TrackResult::DiscNotInDatabase,
            TrackResult::DiscNotInDatabase
        ]
    );
    assert_eq!(compare_disc(&r, 5), DiscResult::DiscNotInDatabase);
}

#[test]
fn a_zero_crc_counts_for_nothing_on_either_side() {
    let r = response(vec![entry(5, None, &[0, 8])], 2);
    let out = compare_tracks(&r, &[0, 8]).unwrap();
    assert_eq!(out[0], TrackResult::NoMatch);
    assert_eq!(out[1], TrackResult::Matched { confidence: 5 });
}

#[test]
fn a_wrong_number_of_our_crcs_is_an_error() {
    let r = response(vec![entry(5, None, &[1, 2, 3])], 3);
    assert_eq!(
        compare_tracks(&r, &[1, 2]),
        Err(CompareError::TrackCount {
            expected: 3,
            got: 2
        })
    );
}

#[test]
fn the_whole_disc_crc_matches_an_entry_crc32() {
    let r = response(
        vec![
            entry(9, Some(0x1105_8cde), &[1]),
            entry(1, Some(0x83ee_0755), &[2]),
            entry(3, None, &[3]),
        ],
        1,
    );
    assert_eq!(
        compare_disc(&r, 0x1105_8cde),
        DiscResult::Matched { confidence: 9 }
    );
    assert_eq!(compare_disc(&r, 0xdead_beef), DiscResult::NoMatch);
    assert_eq!(compare_disc(&r, 0), DiscResult::NoMatch);
}

#[test]
fn one_track_can_be_compared_on_its_own() {
    let r = response(
        vec![entry(7, None, &[10, 20, 30]), entry(2, None, &[10, 21, 31])],
        3,
    );
    assert_eq!(
        compare_track(&r, 1, 10).unwrap(),
        TrackResult::Matched { confidence: 7 }
    );
    assert_eq!(
        compare_track(&r, 2, 21).unwrap(),
        TrackResult::Matched { confidence: 2 }
    );
    assert_eq!(compare_track(&r, 3, 99).unwrap(), TrackResult::NoMatch);
    assert_eq!(compare_track(&r, 3, 0).unwrap(), TrackResult::NoMatch);
}

#[test]
fn a_single_track_compare_agrees_with_the_whole_disc_compare() {
    let r = response(
        vec![entry(5, None, &[1, 2, 3]), entry(8, None, &[1, 9, 3])],
        3,
    );
    let ours = [1, 2, 4];
    let all = compare_tracks(&r, &ours).unwrap();
    for (i, expected) in all.iter().enumerate() {
        assert_eq!(&compare_track(&r, i + 1, ours[i]).unwrap(), expected);
    }
    let empty = response(vec![], 3);
    assert_eq!(
        compare_track(&empty, 2, 5).unwrap(),
        TrackResult::DiscNotInDatabase
    );
}

#[test]
fn a_track_outside_the_disc_is_an_error() {
    let r = response(vec![entry(5, None, &[1, 2, 3])], 3);
    for track in [0usize, 4, 99] {
        assert_eq!(
            compare_track(&r, track, 1),
            Err(CompareError::TrackOutOfRange { track, count: 3 })
        );
    }
}

/// A real answer for a second disc (3 audio tracks, 46 entries, one with confidence 766),
/// saved by a live lookup. The database contents are public domain.
const SECOND_DISC: &str = include_str!("../../../tests/fixtures/ctdb/disc2-lookup.xml");

#[test]
fn a_real_answer_with_many_entries_gives_the_highest_confidence_for_a_shared_crc() {
    let r = ctdb::parse_response(SECOND_DISC, 3).unwrap();
    assert_eq!(r.entries.len(), 46);
    // Track 2 of a rip made at offset +6: many entries list this CRC, the best has confidence 766.
    assert_eq!(
        compare_track(&r, 2, 0x0a59_4d21).unwrap(),
        TrackResult::Matched { confidence: 766 }
    );
    // The same track ripped with no offset is not in the database.
    assert_eq!(
        compare_track(&r, 2, 0x69ab_ec22).unwrap(),
        TrackResult::NoMatch
    );
}
