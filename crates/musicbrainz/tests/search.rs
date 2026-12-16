//! The search by album name: building its URL, reading its answer, and reading the answer for one
//! release into a candidate. The answers are synthetic: invented data in the documented shape.

use metadata::parse_metadata;
use musicbrainz::{album_file, parse_release, parse_search, release_url, search_url};

const SEARCH: &str = r#"{
  "created": "2026-11-07T10:00:00.000Z", "count": 3, "offset": 0,
  "releases": [
    {
      "id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "score": 100, "title": "Test Disc Two",
      "artist-credit": [{"name": "Test Artist", "joinphrase": "", "artist": {"name": "Test Artist"}}],
      "date": "2024-11-04", "country": "XW", "barcode": "0123456789012",
      "label-info": [{"catalog-number": "TST-1", "label": {"name": "Test Label"}}],
      "release-group": {"id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"},
      "media": [{"format": "CD", "disc-count": 1, "track-count": 3}]
    },
    {
      "id": "cccccccc-cccc-4ccc-8ccc-cccccccccccc", "score": 90, "title": "Wrong Length",
      "artist-credit": [{"name": "Test Artist", "artist": {"name": "Test Artist"}}],
      "media": [{"format": "CD", "track-count": 12}]
    },
    {
      "id": "dddddddd-dddd-4ddd-8ddd-dddddddddddd", "score": 80, "title": "Box Set",
      "artist-credit": [{"name": "Test Artist", "artist": {"name": "Test Artist"}}],
      "media": [{"format": "CD", "track-count": 10}, {"format": "CD", "track-count": 3}]
    },
    {"id": "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee", "title": "No Artist", "media": [{"track-count": 3}]}
  ]
}"#;

const RELEASE: &str = r#"{
  "id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "title": "Test Disc Two",
  "artist-credit": [{"name": "Test Artist", "artist": {"name": "Test Artist"}}],
  "date": "2024-11", "country": "XW",
  "release-group": {"id": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"},
  "media": [
    {"format": "CD", "tracks": [
      {"title": "One", "recording": {"id": "10000000-0000-4000-8000-000000000001", "title": "One"}},
      {"title": "Two", "recording": {"id": "10000000-0000-4000-8000-000000000002", "title": "Two"}},
      {"title": "Three", "recording": {"id": "10000000-0000-4000-8000-000000000003", "title": "Three"}}
    ]}
  ]
}"#;

fn decoded(url: &str) -> String {
    let mut out = Vec::new();
    let bytes = url.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(&url[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn query_of(url: &str) -> String {
    decoded(
        url.split("query=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap(),
    )
}

#[test]
fn the_search_url_asks_for_the_words_as_a_pattern_and_the_track_count() {
    let url = search_url("Symphony No. 5", 4).unwrap();
    assert!(url.starts_with("https://musicbrainz.org/ws/2/release/?query="));
    assert!(url.contains("fmt=json"));
    assert_eq!(
        query_of(&url),
        "release:(Symphony AND No AND 5*) AND tracksmedium:4"
    );
}

#[test]
fn search_syntax_typed_by_the_person_cannot_change_the_query() {
    let url = search_url(r#"a" OR artist:* \ (b) ~ ^ ! {x}"#, 2).unwrap();
    assert_eq!(
        query_of(&url),
        "release:(a AND or AND artist AND b AND x*) AND tracksmedium:2"
    );
    assert!(!url.contains(' '));
}

#[test]
fn a_search_with_no_words_or_too_many_builds_no_url() {
    assert_eq!(search_url("   ", 3), None);
    assert_eq!(search_url("\" ( ) *", 3), None);
    assert_eq!(search_url(&"word ".repeat(40), 3), None);
    assert_eq!(search_url("album", 0), None);
}

#[test]
fn the_release_url_takes_only_an_id_shaped_like_one() {
    let url = release_url("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").unwrap();
    assert!(url
        .starts_with("https://musicbrainz.org/ws/2/release/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa?"));
    assert!(url.contains("inc=artist-credits+recordings+release-groups+labels"));
    assert_eq!(release_url("../discid/x"), None);
    assert_eq!(
        release_url("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa?x=1"),
        None
    );
    assert_eq!(release_url(""), None);
}

#[test]
fn hits_are_the_releases_with_a_medium_of_this_track_count() {
    let hits = parse_search(SEARCH, 3).unwrap();
    let ids: Vec<&str> = hits.iter().map(|h| h.release_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
        ]
    );
    assert_eq!(hits[0].index, 1);
    assert_eq!(hits[1].index, 2);
    assert_eq!(hits[0].title, "Test Disc Two");
    assert_eq!(hits[0].artist, "Test Artist");
    assert_eq!(hits[0].date.as_deref(), Some("2024-11-04"));
    assert_eq!(hits[0].labels, ["Test Label (TST-1)"]);
    assert_eq!(hits[0].track_count, 3);
    assert_eq!(hits[1].disc_total, 2);
}

#[test]
fn no_releases_is_an_empty_list_and_an_error_answer_is_an_error() {
    assert!(parse_search(r#"{"count":0,"releases":[]}"#, 3)
        .unwrap()
        .is_empty());
    assert!(parse_search(r#"{"error":"bad query"}"#, 3).is_err());
    assert!(parse_search("not json", 3).is_err());
}

#[test]
fn a_release_answer_becomes_an_approximate_candidate_with_the_disc_numbering() {
    let c = parse_release(RELEASE, &[1, 2, 3]).unwrap();
    assert!(c.approximate, "found by name, not by the disc's ID");
    assert_eq!(
        c.release_id.as_deref(),
        Some("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa")
    );
    assert_eq!(c.date.as_deref(), Some("2024"));
    let titles: Vec<&str> = c.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["One", "Two", "Three"]);
    parse_metadata(&album_file(&c), &[1, 2, 3]).unwrap();
}

#[test]
fn a_release_without_a_medium_of_the_right_length_is_refused() {
    assert!(parse_release(RELEASE, &[1, 2]).is_err());
}
