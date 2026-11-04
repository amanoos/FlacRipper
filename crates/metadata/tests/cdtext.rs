//! The disc's own CD-Text as a metadata source, and the template for a metadata file.

use drive_discovery::{CdText, CdTextTrack};
use metadata::{album_from_cdtext, parse_metadata, template_json};

fn track(number: u8, title: Option<&str>, performer: Option<&str>) -> CdTextTrack {
    CdTextTrack {
        number,
        title: title.map(str::to_string),
        performer: performer.map(str::to_string),
    }
}

fn cd_text(title: Option<&str>, artist: Option<&str>, tracks: Vec<CdTextTrack>) -> CdText {
    CdText {
        album_title: title.map(str::to_string),
        album_artist: artist.map(str::to_string),
        tracks,
        raw: vec![],
    }
}

fn complete() -> CdText {
    cd_text(
        Some("Album"),
        Some("Band"),
        vec![
            track(1, Some("One"), Some("Band")),
            track(2, Some("Two"), Some("Guest")),
            track(3, Some("Three"), None),
        ],
    )
}

#[test]
fn complete_cd_text_gives_the_album_with_per_track_artists() {
    let a = album_from_cdtext(&complete(), &[1, 2, 3]).unwrap();
    assert_eq!((a.title.as_str(), a.artist.as_str()), ("Album", "Band"));
    assert_eq!((a.disc, a.disc_total), (1, 1));
    assert_eq!(a.date, None);
    let titles: Vec<&str> = a.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["One", "Two", "Three"]);
    // A performer on the track is that track's artist; without one the album artist is used.
    let artists: Vec<&str> = a.tracks.iter().map(|t| t.artist.as_str()).collect();
    assert_eq!(artists, ["Band", "Guest", "Band"]);
}

#[test]
fn cd_text_for_tracks_the_disc_does_not_rip_is_ignored() {
    // Track 3 is a data track here: only tracks 1 and 2 are audio.
    let a = album_from_cdtext(&complete(), &[1, 2]).unwrap();
    assert_eq!(a.tracks.len(), 2);
}

#[test]
fn missing_pieces_are_refused_with_the_way_out() {
    let no_title_track = cd_text(
        Some("Album"),
        Some("Band"),
        vec![track(1, Some("One"), None), track(2, None, None)],
    );
    let e = album_from_cdtext(&no_title_track, &[1, 2])
        .unwrap_err()
        .to_string();
    assert!(e.contains("track 2"), "{e}");
    assert!(e.contains("metadata-template"), "{e}");

    let e = album_from_cdtext(
        &cd_text(None, Some("Band"), vec![track(1, Some("One"), None)]),
        &[1],
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("album title"), "{e}");

    let e = album_from_cdtext(
        &cd_text(Some("Album"), None, vec![track(1, Some("One"), None)]),
        &[1],
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("album artist"), "{e}");

    let e = album_from_cdtext(&cd_text(None, None, vec![]), &[1])
        .unwrap_err()
        .to_string();
    assert!(e.contains("no CD-Text"), "{e}");
}

#[test]
fn cd_text_goes_through_the_same_text_checks_as_a_file() {
    let bad = cd_text(
        Some("Al\u{7}bum"),
        Some("Band"),
        vec![track(1, Some("One"), None)],
    );
    assert!(album_from_cdtext(&bad, &[1])
        .unwrap_err()
        .to_string()
        .contains("control"));
    assert!(album_from_cdtext(&complete(), &[]).is_err());
}

#[test]
fn the_template_lists_every_audio_track_and_needs_filling_in() {
    let text = template_json(&[1, 3], None);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let numbers: Vec<u64> = value["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["number"].as_u64().unwrap())
        .collect();
    assert_eq!(numbers, [1, 3]);
    // Every field the tool knows is there, so editing is filling in blanks.
    for key in ["title", "artist", "date", "genre", "disc", "disc_total"] {
        assert!(value.get(key).is_some(), "{key}");
    }
    // Unfilled, it is refused with the first thing missing.
    let e = parse_metadata(&text, &[1, 3]).unwrap_err().to_string();
    assert!(e.contains("must have some text"), "{e}");
}

#[test]
fn a_template_prefilled_from_cd_text_is_the_same_album_as_the_cd_text() {
    let cd = complete();
    let text = template_json(&[1, 2, 3], Some(&cd));
    let from_file = parse_metadata(&text, &[1, 2, 3]).unwrap();
    assert_eq!(from_file, album_from_cdtext(&cd, &[1, 2, 3]).unwrap());
}

#[test]
fn a_template_from_partial_cd_text_prefills_only_what_the_disc_has() {
    let cd = cd_text(Some("Album"), None, vec![track(1, Some("One"), None)]);
    let text = template_json(&[1, 2], Some(&cd));
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["title"], "Album");
    assert_eq!(v["artist"], "");
    assert_eq!(v["tracks"][0]["title"], "One");
    assert_eq!(v["tracks"][1]["title"], "");
}
