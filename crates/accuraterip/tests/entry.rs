//! Database entry files: parsing (including damaged files) and per-track comparison.

use accuraterip::{
    compare_track, CompareError, DatabaseEntry, DiscIds, EntryError, TrackChecksum, TrackResult,
};

fn ids() -> DiscIds {
    DiscIds::from_starts(&[0, 3000, 4000], 7000).unwrap()
}

/// One chunk as the database stores it: a 13-byte header (track count, id1, id2, cddb id) and
/// 9 bytes per track (confidence, checksum, second checksum), all little-endian.
fn chunk(ids: &DiscIds, tracks: &[(u8, u32, u32)]) -> Vec<u8> {
    let mut out = vec![ids.track_count];
    out.extend(ids.id1.to_le_bytes());
    out.extend(ids.id2.to_le_bytes());
    out.extend(ids.cddb.to_le_bytes());
    for &(confidence, crc, crc450) in tracks {
        out.push(confidence);
        out.extend(crc.to_le_bytes());
        out.extend(crc450.to_le_bytes());
    }
    out
}

fn ours(v1: u32, v2: u32) -> TrackChecksum {
    TrackChecksum { v1, v2 }
}

#[test]
fn a_chunk_is_parsed_into_its_ids_and_track_entries() {
    let d = ids();
    let bytes = chunk(&d, &[(5, 0xAABB_CCDD, 1), (7, 0x1122_3344, 2), (9, 5, 6)]);
    let entry = DatabaseEntry::parse(&bytes).unwrap();
    assert_eq!(entry.chunks.len(), 1);
    let c = &entry.chunks[0];
    assert_eq!(c.ids, d);
    assert_eq!(c.tracks.len(), 3);
    assert_eq!(
        (
            c.tracks[1].confidence,
            c.tracks[1].checksum,
            c.tracks[1].frame_450
        ),
        (7, 0x1122_3344, 2)
    );
}

#[test]
fn several_chunks_are_all_read() {
    let d = ids();
    let mut bytes = chunk(&d, &[(1, 1, 0), (1, 2, 0), (1, 3, 0)]);
    bytes.extend(chunk(&d, &[(4, 4, 0), (4, 5, 0), (4, 6, 0)]));
    assert_eq!(DatabaseEntry::parse(&bytes).unwrap().chunks.len(), 2);
}

#[test]
fn an_empty_file_a_zero_track_chunk_and_a_truncated_file_are_errors() {
    assert_eq!(DatabaseEntry::parse(&[]), Err(EntryError::Empty));
    assert_eq!(
        DatabaseEntry::parse(&[0; 13]),
        Err(EntryError::ZeroTracks { at: 0 })
    );
    let d = ids();
    let whole = chunk(&d, &[(5, 1, 2), (6, 3, 4), (7, 5, 6)]);
    for cut in 1..whole.len() {
        let err = DatabaseEntry::parse(&whole[..cut]).unwrap_err();
        assert!(
            matches!(err, EntryError::Truncated { .. }),
            "cut at {cut}: {err:?}"
        );
    }
    // Garbage after a good chunk is also a truncated chunk.
    let mut more = whole.clone();
    more.extend([1, 2, 3]);
    assert!(matches!(
        DatabaseEntry::parse(&more),
        Err(EntryError::Truncated { at }) if at == whole.len()
    ));
}

#[test]
fn a_matching_v1_checksum_reports_its_confidence() {
    let d = ids();
    let entry =
        DatabaseEntry::parse(&chunk(&d, &[(3, 111, 0), (12, 222, 0), (1, 333, 0)])).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 2, ours(222, 999)),
        Ok(TrackResult::Matched {
            v1_confidence: Some(12),
            v2_confidence: None
        })
    );
}

#[test]
fn a_matching_v2_checksum_reports_its_confidence() {
    let d = ids();
    let entry =
        DatabaseEntry::parse(&chunk(&d, &[(3, 111, 0), (12, 222, 0), (1, 333, 0)])).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 3, ours(999, 333)),
        Ok(TrackResult::Matched {
            v1_confidence: None,
            v2_confidence: Some(1)
        })
    );
}

#[test]
fn both_versions_can_match_and_the_highest_confidence_across_chunks_wins() {
    let d = ids();
    let mut bytes = chunk(&d, &[(2, 50, 0), (2, 60, 0), (2, 70, 0)]);
    bytes.extend(chunk(&d, &[(9, 50, 0), (1, 61, 0), (1, 71, 0)]));
    let entry = DatabaseEntry::parse(&bytes).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 1, ours(50, 50)),
        Ok(TrackResult::Matched {
            v1_confidence: Some(9),
            v2_confidence: Some(9)
        })
    );
}

#[test]
fn a_checksum_that_no_entry_has_is_no_match_not_an_error() {
    let d = ids();
    let entry = DatabaseEntry::parse(&chunk(&d, &[(3, 1, 0), (3, 2, 0), (3, 3, 0)])).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 1, ours(10, 20)),
        Ok(TrackResult::NoMatch)
    );
}

#[test]
fn an_entry_with_confidence_zero_is_not_evidence() {
    let d = ids();
    let entry = DatabaseEntry::parse(&chunk(&d, &[(0, 7, 0), (3, 2, 0), (3, 3, 0)])).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 1, ours(7, 7)),
        Ok(TrackResult::NoMatch)
    );
}

#[test]
fn an_entry_for_a_different_disc_is_refused() {
    let d = ids();
    let other = DiscIds::from_starts(&[0, 3100, 4000], 7000).unwrap();
    let entry = DatabaseEntry::parse(&chunk(&other, &[(3, 1, 0), (3, 2, 0), (3, 3, 0)])).unwrap();
    assert_eq!(
        compare_track(&entry, &d, 1, ours(1, 1)),
        Err(CompareError::DiscNotInEntry)
    );
}

#[test]
fn a_track_number_outside_the_disc_is_an_error() {
    let d = ids();
    let entry = DatabaseEntry::parse(&chunk(&d, &[(3, 1, 0), (3, 2, 0), (3, 3, 0)])).unwrap();
    for track in [0u8, 4] {
        assert_eq!(
            compare_track(&entry, &d, track, ours(1, 1)),
            Err(CompareError::TrackOutOfRange { track, tracks: 3 })
        );
    }
}
