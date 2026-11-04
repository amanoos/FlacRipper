//! The metadata file: parsing, defaults and every refusal.

use metadata::{parse_metadata, sha256_hex, MetadataError};

fn full() -> String {
    r#"{
      "title": "His Definitive Greatest Hits",
      "artist": "B. B. King",
      "date": "1999-05-04",
      "genre": "Blues",
      "disc": 1,
      "disc_total": 2,
      "musicbrainz_release_id": "0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e10",
      "musicbrainz_release_group_id": "7F1B2C3D-4E5F-6A7B-8C9D-0E1F2A3B4C5D",
      "tracks": [
        {"number": 2, "title": "Paying The Cost To Be The Boss", "artist": "B. B. King & Friends",
         "musicbrainz_recording_id": "11111111-2222-3333-4444-555555555555"},
        {"number": 1, "title": "The Thrill Is Gone"}
      ]
    }"#
    .to_string()
}

fn err(text: &str, audio: &[u8]) -> String {
    parse_metadata(text, audio).unwrap_err().to_string()
}

#[test]
fn a_full_file_is_read_with_its_defaults_and_tracks_in_order() {
    let a = parse_metadata(&full(), &[1, 2]).unwrap();
    assert_eq!(a.title, "His Definitive Greatest Hits");
    assert_eq!(a.artist, "B. B. King");
    assert_eq!(a.date.as_deref(), Some("1999-05-04"));
    assert_eq!(a.genre.as_deref(), Some("Blues"));
    assert_eq!((a.disc, a.disc_total), (1, 2));
    // Identifiers are kept in lower case.
    assert_eq!(
        a.musicbrainz_release_group_id.as_deref(),
        Some("7f1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d")
    );
    let numbers: Vec<u8> = a.tracks.iter().map(|t| t.number).collect();
    assert_eq!(numbers, [1, 2]);
    // A track without an artist takes the album artist; one with its own keeps it.
    assert_eq!(a.tracks[0].artist, "B. B. King");
    assert_eq!(a.tracks[1].artist, "B. B. King & Friends");
    assert_eq!(
        a.tracks[1].musicbrainz_recording_id.as_deref(),
        Some("11111111-2222-3333-4444-555555555555")
    );
}

#[test]
fn a_minimal_file_needs_only_the_album_title_artist_and_the_tracks() {
    let text = r#"{"title":"T","artist":"A","tracks":[{"number":1,"title":"One"}]}"#;
    let a = parse_metadata(text, &[1]).unwrap();
    assert_eq!((a.date, a.genre), (None, None));
    assert_eq!((a.disc, a.disc_total), (1, 1));
    assert!(a.musicbrainz_release_id.is_none());
}

#[test]
fn unicode_is_kept_exactly_as_typed() {
    // Built at run time so the source stays free of direction-changing characters.
    let rlo = '\u{202e}';
    let title = format!("Caf\u{e9} \u{2665} \u{65e5}\u{672c}\u{8a9e} {rlo}");
    let text = format!(
        r#"{{"title":"{title}","artist":"Sigur Rós","tracks":[{{"number":1,"title":"Hoppípolla"}}]}}"#
    );
    let a = parse_metadata(&text, &[1]).unwrap();
    assert_eq!(a.title, title);
    assert_eq!(a.artist, "Sigur R\u{f3}s");
    assert_eq!(a.tracks[0].title, "Hopp\u{ed}polla");
}

#[test]
fn a_field_the_tool_does_not_know_is_an_error_not_a_dropped_tag() {
    let top = full().replace("\"genre\"", "\"gnere\"");
    assert!(
        err(&top, &[1, 2]).contains("gnere"),
        "{}",
        err(&top, &[1, 2])
    );
    let track = full().replace(
        "\"title\": \"The Thrill Is Gone\"",
        "\"title\": \"X\", \"composer\": \"Y\"",
    );
    assert!(err(&track, &[1, 2]).contains("composer"));
}

#[test]
fn every_audio_track_must_appear_exactly_once() {
    // Track 3 is missing.
    assert!(err(&full(), &[1, 2, 3]).contains("track 3"));
    // Track 2 is a data track (not in the audio list).
    assert!(err(&full(), &[1]).contains("track 2"));
    // A duplicate number.
    let dup = full().replace("\"number\": 2", "\"number\": 1");
    assert!(
        err(&dup, &[1, 2]).contains("twice"),
        "{}",
        err(&dup, &[1, 2])
    );
    // No tracks listed at all.
    let none = r#"{"title":"T","artist":"A","tracks":[]}"#;
    assert!(err(none, &[1]).contains("track 1"));
    // No audio tracks on the disc.
    assert!(err(&full(), &[]).contains("no audio"));
}

#[test]
fn titles_and_artists_must_have_text() {
    for bad in [
        r#"{"title":"","artist":"A","tracks":[{"number":1,"title":"x"}]}"#,
        r#"{"title":"T","artist":"   ","tracks":[{"number":1,"title":"x"}]}"#,
        r#"{"title":"T","artist":"A","tracks":[{"number":1,"title":""}]}"#,
        r#"{"title":"T","artist":"A","tracks":[{"number":1,"title":"x","artist":" "}]}"#,
    ] {
        assert!(parse_metadata(bad, &[1]).is_err(), "{bad}");
    }
}

#[test]
fn control_characters_and_over_long_text_are_refused() {
    for bad in ["a\\u0000b", "line\\nbreak", "tab\\there", "bell\\u0007"] {
        let text =
            format!(r#"{{"title":"{bad}","artist":"A","tracks":[{{"number":1,"title":"x"}}]}}"#);
        assert!(
            err(&text, &[1]).contains("control"),
            "{bad}: {}",
            err(&text, &[1])
        );
    }
    let long = "x".repeat(4097);
    let text =
        format!(r#"{{"title":"{long}","artist":"A","tracks":[{{"number":1,"title":"x"}}]}}"#);
    assert!(err(&text, &[1]).contains("4096"));
    let ok = "x".repeat(4096);
    let text = format!(r#"{{"title":"{ok}","artist":"A","tracks":[{{"number":1,"title":"x"}}]}}"#);
    assert!(parse_metadata(&text, &[1]).is_ok());
}

#[test]
fn dates_are_a_year_or_a_full_date() {
    for good in ["1999", "1999-05-04", "2024-12-31"] {
        let text = format!(
            r#"{{"title":"T","artist":"A","date":"{good}","tracks":[{{"number":1,"title":"x"}}]}}"#
        );
        assert!(parse_metadata(&text, &[1]).is_ok(), "{good}");
    }
    for bad in [
        "99",
        "May 1999",
        "1999-13-01",
        "1999-02-32",
        "1999-5-4",
        "0000",
        "1999-00-10",
    ] {
        let text = format!(
            r#"{{"title":"T","artist":"A","date":"{bad}","tracks":[{{"number":1,"title":"x"}}]}}"#
        );
        assert!(err(&text, &[1]).contains("date"), "{bad}");
    }
}

#[test]
fn disc_numbers_must_make_sense() {
    let make = |disc: &str| {
        format!(r#"{{"title":"T","artist":"A",{disc}"tracks":[{{"number":1,"title":"x"}}]}}"#)
    };
    assert!(parse_metadata(&make(r#""disc":2,"disc_total":3,"#), &[1]).is_ok());
    for bad in [
        r#""disc":3,"disc_total":2,"#,
        r#""disc":0,"disc_total":2,"#,
        r#""disc":1,"disc_total":0,"#,
        r#""disc":2,"#,
        r#""disc_total":2,"#,
    ] {
        assert!(parse_metadata(&make(bad), &[1]).is_err(), "{bad}");
    }
}

#[test]
fn musicbrainz_identifiers_must_be_uuids() {
    for bad in [
        "",
        "not-a-uuid",
        "0d5a8c3e6c1b4b8e9a521f3c2b7d4e10",
        "0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e1g",
    ] {
        let text = format!(
            r#"{{"title":"T","artist":"A","musicbrainz_release_id":"{bad}","tracks":[{{"number":1,"title":"x"}}]}}"#
        );
        assert!(err(&text, &[1]).contains("musicbrainz_release_id"), "{bad}");
    }
}

#[test]
fn text_that_is_not_json_or_has_the_wrong_shape_is_refused() {
    assert!(matches!(
        parse_metadata("not json", &[1]),
        Err(MetadataError::Json(_))
    ));
    assert!(parse_metadata("[1,2]", &[1]).is_err());
    assert!(parse_metadata(r#"{"artist":"A","tracks":[]}"#, &[1]).is_err());
    assert!(parse_metadata(
        r#"{"title":"T","artist":"A","tracks":[{"number":300,"title":"x"}]}"#,
        &[1]
    )
    .is_err());
}

#[test]
fn the_sha256_of_the_file_is_the_standard_one() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
