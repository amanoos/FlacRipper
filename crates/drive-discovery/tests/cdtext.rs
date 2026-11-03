mod common;

use common::cd_text_response;
use drive_discovery::{parse_cd_text, ParseError};

const TITLE: u8 = 0x80;
const PERFORMER: u8 = 0x81;

#[test]
fn album_and_track_titles_and_performers_are_assembled_across_packs() {
    let data = cd_text_response(&[
        (TITLE, 0, &["Test Album", "First Song", "Second Song"]),
        (PERFORMER, 0, &["The Band", "The Band", "Guest"]),
    ]);
    let text = parse_cd_text(&data).unwrap();
    assert_eq!(text.album_title.as_deref(), Some("Test Album"));
    assert_eq!(text.album_artist.as_deref(), Some("The Band"));
    assert_eq!(text.tracks.len(), 2);
    assert_eq!(text.tracks[0].number, 1);
    assert_eq!(text.tracks[0].title.as_deref(), Some("First Song"));
    assert_eq!(text.tracks[1].title.as_deref(), Some("Second Song"));
    assert_eq!(text.tracks[1].performer.as_deref(), Some("Guest"));
    assert!(!text.is_empty());
}

#[test]
fn a_tab_means_same_as_the_previous_string() {
    let data = cd_text_response(&[
        (TITLE, 0, &["Album", "One", "Two"]),
        (PERFORMER, 0, &["The Band", "\t", "Guest"]),
    ]);
    let text = parse_cd_text(&data).unwrap();
    assert_eq!(text.tracks[0].performer.as_deref(), Some("The Band"));
    assert_eq!(text.tracks[1].performer.as_deref(), Some("Guest"));
}

#[test]
fn only_the_first_language_block_is_used() {
    let data = cd_text_response(&[
        (TITLE, 0, &["English Album", "Song"]),
        (TITLE, 1, &["Album Allemand", "Chanson"]),
    ]);
    let text = parse_cd_text(&data).unwrap();
    assert_eq!(text.album_title.as_deref(), Some("English Album"));
    assert_eq!(text.tracks[0].title.as_deref(), Some("Song"));
}

#[test]
fn header_only_response_means_no_cd_text() {
    let text = parse_cd_text(&[0x00, 0x02, 0x00, 0x00]).unwrap();
    assert!(text.is_empty());
    assert!(text.album_title.is_none());
    assert!(text.tracks.is_empty());
}

#[test]
fn partial_pack_is_an_error() {
    let data = cd_text_response(&[(TITLE, 0, &["Album", "Song"])]);
    assert!(matches!(
        parse_cd_text(&data[..data.len() - 5]),
        Err(ParseError::Truncated { .. })
    ));
    assert_eq!(
        parse_cd_text(&[0, 2]),
        Err(ParseError::Truncated { need: 4, got: 2 })
    );
}

#[test]
fn double_byte_text_is_reported_as_unsupported_not_garbled() {
    let mut data = cd_text_response(&[(TITLE, 0, &["Album"])]);
    data[4 + 3] |= 0x80; // double-byte character flag
    assert!(matches!(
        parse_cd_text(&data),
        Err(ParseError::Unexpected(_))
    ));
}

#[test]
fn no_prefix_or_garbage_panics() {
    let data = cd_text_response(&[(TITLE, 0, &["Album", "One", "Two"])]);
    for len in 0..=data.len() {
        let _ = parse_cd_text(&data[..len]);
    }
    let _ = parse_cd_text(&[0xFF; 80]);
}
