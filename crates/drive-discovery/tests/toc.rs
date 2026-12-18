mod common;

use drive_discovery::{format_length, lba_to_msf, parse_toc, ParseError};

// Synthetic responses built from the MMC layouts (not captured from a real disc).
const AUDIO: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");
const MIXED: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_mixed_mode.bin");

#[test]
fn audio_only_disc_lists_tracks_with_start_and_length() {
    let toc = parse_toc(AUDIO).unwrap();
    assert_eq!((toc.first_track, toc.last_track), (1, 3));
    let starts: Vec<u32> = toc.tracks.iter().map(|t| t.lba_start).collect();
    assert_eq!(starts, vec![0, 15000, 30000]);
    let lengths: Vec<Option<u32>> = toc.tracks.iter().map(|t| t.length_sectors).collect();
    assert_eq!(lengths, vec![Some(15000), Some(15000), Some(15000)]);
    assert_eq!(toc.leadout_lba, Some(45000));
    assert!(toc.tracks.iter().all(|t| t.is_audio));
    assert!(!toc.is_mixed_mode());
    assert_eq!(toc.audio_tracks().count(), 3);
    assert!(toc.complete);
}

#[test]
fn pre_emphasis_and_copy_permitted_flags_come_from_the_control_nibble() {
    let mut data = AUDIO.to_vec();
    data[4 + 8 + 1] = 0x11; // track 2: ADR 1, control 0001 = pre-emphasis
    data[4 + 16 + 1] = 0x12; // track 3: control 0010 = copy permitted
    let toc = parse_toc(&data).unwrap();
    assert!(!toc.tracks[0].pre_emphasis);
    assert!(toc.tracks[1].pre_emphasis);
    assert!(!toc.tracks[1].copy_permitted);
    assert!(toc.tracks[2].copy_permitted);
    assert!(toc.tracks.iter().all(|t| t.is_audio));
}

#[test]
fn mixed_mode_disc_marks_the_data_track() {
    let toc = parse_toc(MIXED).unwrap();
    assert!(toc.is_mixed_mode());
    assert!(toc.tracks[0].is_audio);
    assert!(!toc.tracks[1].is_audio);
    assert_eq!(toc.audio_tracks().count(), 1);
    assert_eq!(toc.tracks[1].lba_start, 20000);
    assert_eq!(toc.tracks[1].length_sectors, Some(20000));
}

/// An enhanced CD: the audio is in the first session, the data track in the second, and between
/// them lie the first session's lead-out and the second session's lead-in. The drive cannot read
/// that gap (READ CD answers ILLEGAL REQUEST, "illegal mode for this track"), so the last audio
/// track must end 11400 sectors before the data track, not at it. Starts are from a real disc: a
/// track sized to the data track made the rip read 11400 unreadable sectors, eight times each.
#[test]
fn an_audio_track_before_a_data_track_ends_before_the_session_gap() {
    let data = common::toc_response(&[(0, 0), (0, 213_015), (4, 246_019)], 260_000);
    let toc = parse_toc(&data).unwrap();
    assert_eq!(
        toc.tracks[0].length_sectors,
        Some(213_015),
        "audio then audio"
    );
    assert_eq!(
        toc.tracks[1].length_sectors,
        Some(246_019 - 11_400 - 213_015)
    );
    assert_eq!(toc.tracks[1].length_sectors, Some(21_604));
    assert_eq!(
        toc.tracks[2].length_sectors,
        Some(260_000 - 246_019),
        "the data track keeps the plain distance to the lead-out"
    );
    // The starts and the lead-out are what the disc IDs use; they stay as the drive said.
    assert_eq!(toc.tracks[2].lba_start, 246_019);
    assert_eq!(toc.leadout_lba, Some(260_000));
}

#[test]
fn an_audio_track_shorter_than_the_session_gap_keeps_the_plain_distance() {
    // Not a real disc shape; the correction must never make a length zero or wrap around.
    let data = common::toc_response(&[(0, 0), (4, 5_000)], 9_000);
    let toc = parse_toc(&data).unwrap();
    assert_eq!(toc.tracks[0].length_sectors, Some(5_000));
}

#[test]
fn ninety_nine_tracks_parse_in_a_804_byte_response() {
    let tracks: Vec<(u8, u32)> = (0..99).map(|i| (0, i * 1000)).collect();
    let data = common::toc_response(&tracks, 99_000);
    assert_eq!(data.len(), 804);
    let toc = parse_toc(&data).unwrap();
    assert_eq!(toc.tracks.len(), 99);
    assert_eq!(toc.tracks[98].number, 99);
    assert_eq!(toc.tracks[98].length_sectors, Some(1000));
    assert_eq!(toc.leadout_lba, Some(99_000));
}

#[test]
fn missing_leadout_leaves_the_last_length_unknown() {
    let toc = parse_toc(&AUDIO[..28]).unwrap();
    assert_eq!(toc.tracks.len(), 3);
    assert_eq!(toc.leadout_lba, None);
    assert_eq!(toc.tracks[2].length_sectors, None);
    assert_eq!(toc.tracks[1].length_sectors, Some(15000));
    assert!(!toc.complete);
}

#[test]
fn short_or_empty_responses_are_errors_not_panics() {
    assert_eq!(
        parse_toc(&AUDIO[..2]),
        Err(ParseError::Truncated { need: 4, got: 2 })
    );
    assert!(matches!(
        parse_toc(&AUDIO[..10]),
        Err(ParseError::Truncated { .. })
    ));
    assert!(matches!(
        parse_toc(&AUDIO[..4]),
        Err(ParseError::Unexpected(_))
    ));
    assert!(parse_toc(&[]).is_err());
}

#[test]
fn no_prefix_or_garbage_panics() {
    for len in 0..=AUDIO.len() {
        let _ = parse_toc(&AUDIO[..len]);
    }
    for garbage in [[0xFFu8; 64].as_slice(), [0u8; 64].as_slice()] {
        let _ = parse_toc(garbage);
    }
}

#[test]
fn msf_adds_the_two_second_lead_in_offset() {
    assert_eq!(lba_to_msf(0), (0, 2, 0));
    assert_eq!(lba_to_msf(15000), (3, 22, 0));
    assert_eq!(lba_to_msf(74), (0, 2, 74));
    assert_eq!(lba_to_msf(75), (0, 3, 0));
}

#[test]
fn lengths_format_as_minutes_seconds_and_frames() {
    assert_eq!(format_length(15000), "03:20.00");
    assert_eq!(format_length(0), "00:00.00");
    assert_eq!(format_length(76), "00:01.01");
}

#[test]
fn serializes_with_hex_raw_bytes() {
    let json = serde_json::to_value(parse_toc(AUDIO).unwrap()).unwrap();
    assert_eq!(json["tracks"][0]["is_audio"], true);
    assert!(json["raw"].as_str().unwrap().starts_with("0022"));
}
