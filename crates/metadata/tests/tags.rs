//! The Vorbis comments a track gets from the album metadata.

use metadata::{content_tags, parse_metadata, Album};

fn album(extra: &str) -> Album {
    let text = format!(
        r#"{{"title":"His Definitive Greatest Hits","artist":"B. B. King",{extra}
        "tracks":[
          {{"number":1,"title":"The Thrill Is Gone"}},
          {{"number":2,"title":"Paying = The Cost","artist":"B. B. King & Friends",
            "musicbrainz_recording_id":"11111111-2222-3333-4444-555555555555"}}
        ]}}"#
    );
    parse_metadata(&text, &[1, 2]).unwrap()
}

fn keys(tags: &[(String, String)]) -> Vec<&str> {
    tags.iter().map(|(k, _)| k.as_str()).collect()
}

fn value<'a>(tags: &'a [(String, String)], key: &str) -> &'a str {
    &tags.iter().find(|(k, _)| k == key).unwrap().1
}

#[test]
fn a_minimal_album_gives_only_the_tags_it_has_the_facts_for() {
    let tags = content_tags(&album(""), 1).unwrap();
    assert_eq!(
        keys(&tags),
        [
            "TITLE",
            "ARTIST",
            "ALBUM",
            "ALBUMARTIST",
            "TRACKNUMBER",
            "TRACKTOTAL",
            "DISCNUMBER",
            "DISCTOTAL"
        ]
    );
    assert_eq!(value(&tags, "TITLE"), "The Thrill Is Gone");
    assert_eq!(value(&tags, "ARTIST"), "B. B. King");
    assert_eq!(value(&tags, "ALBUM"), "His Definitive Greatest Hits");
    assert_eq!(value(&tags, "ALBUMARTIST"), "B. B. King");
    assert_eq!(value(&tags, "TRACKNUMBER"), "1");
    assert_eq!(value(&tags, "TRACKTOTAL"), "2");
    assert_eq!(value(&tags, "DISCNUMBER"), "1");
    assert_eq!(value(&tags, "DISCTOTAL"), "1");
}

#[test]
fn every_optional_fact_that_is_set_becomes_its_own_tag() {
    let a = album(
        r#""date":"1999-05-04","genre":"Blues","disc":2,"disc_total":3,
        "musicbrainz_release_id":"0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e10",
        "musicbrainz_release_group_id":"7f1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d","#,
    );
    let tags = content_tags(&a, 2).unwrap();
    assert_eq!(
        keys(&tags),
        [
            "TITLE",
            "ARTIST",
            "ALBUM",
            "ALBUMARTIST",
            "TRACKNUMBER",
            "TRACKTOTAL",
            "DISCNUMBER",
            "DISCTOTAL",
            "DATE",
            "GENRE",
            "MUSICBRAINZ_ALBUMID",
            "MUSICBRAINZ_RELEASEGROUPID",
            "MUSICBRAINZ_TRACKID"
        ]
    );
    assert_eq!(value(&tags, "DATE"), "1999-05-04");
    assert_eq!(value(&tags, "GENRE"), "Blues");
    assert_eq!(value(&tags, "DISCNUMBER"), "2");
    assert_eq!(value(&tags, "DISCTOTAL"), "3");
    assert_eq!(
        value(&tags, "MUSICBRAINZ_ALBUMID"),
        "0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e10"
    );
    assert_eq!(
        value(&tags, "MUSICBRAINZ_TRACKID"),
        "11111111-2222-3333-4444-555555555555"
    );
}

#[test]
fn the_track_artist_and_the_album_artist_are_kept_apart() {
    let tags = content_tags(&album(""), 2).unwrap();
    assert_eq!(value(&tags, "ARTIST"), "B. B. King & Friends");
    assert_eq!(value(&tags, "ALBUMARTIST"), "B. B. King");
}

#[test]
fn text_is_written_exactly_as_typed_even_with_an_equals_sign() {
    let tags = content_tags(&album(""), 2).unwrap();
    assert_eq!(value(&tags, "TITLE"), "Paying = The Cost");
}

#[test]
fn a_track_the_album_does_not_have_gives_nothing() {
    assert!(content_tags(&album(""), 9).is_none());
}

#[test]
fn every_key_is_a_valid_vorbis_field_name() {
    let a = album(
        r#""date":"1999","genre":"Blues",
        "musicbrainz_release_id":"0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e10","#,
    );
    for track in [1, 2] {
        for (key, _) in content_tags(&a, track).unwrap() {
            assert!(
                !key.is_empty() && key.bytes().all(|b| (0x20..=0x7d).contains(&b) && b != b'='),
                "{key}"
            );
        }
    }
}
