//! The address of a release, as pasted from a browser, down to the one thing that may be used.

use musicbrainz::{release_id_from_address, release_url, AddressError};

const ID: &str = "a0bb2d20-1b46-490f-8a17-d823603fa36a";

#[test]
fn every_accepted_form_gives_the_same_id() {
    for text in [
        ID,
        "A0BB2D20-1B46-490F-8A17-D823603FA36A",
        "  a0bb2d20-1b46-490f-8a17-d823603fa36a \r\n",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a/",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a/disc-ids",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a/cover-art",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a?tport=8000",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a#tracklist",
        "https://MusicBrainz.org/release/A0BB2D20-1B46-490F-8A17-D823603FA36A",
        "\thttps://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a  ",
    ] {
        assert_eq!(release_id_from_address(text).as_deref(), Ok(ID), "{text:?}");
        assert!(release_url(ID).unwrap().contains(ID));
    }
}

#[test]
fn a_release_group_and_another_host_have_their_own_reasons() {
    let group = "https://musicbrainz.org/release-group/a0bb2d20-1b46-490f-8a17-d823603fa36a";
    assert_eq!(
        release_id_from_address(group),
        Err(AddressError::ReleaseGroup)
    );
    for text in [
        "https://example.com/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://beta.musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org.evil.example/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://evil.example/musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org@evil.example/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://user:pass@musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org:8443/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
    ] {
        assert_eq!(
            release_id_from_address(text),
            Err(AddressError::OtherHost),
            "{text}"
        );
    }
}

#[test]
fn everything_else_is_refused() {
    let two = format!("https://musicbrainz.org/release/{ID}/{ID}");
    let encoded = format!("https://musicbrainz.org/release/{ID}/%2e%2e%2fadmin");
    let control = format!("https://musicbrainz.org/release/{ID}\n/disc-ids");
    let inner_space = format!("https://musicbrainz.org/release/{ID} x");
    let long = format!("https://musicbrainz.org/release/{ID}?{}", "a".repeat(400));
    for text in [
        "",
        "   ",
        "hello",
        "http://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "ftp://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org/",
        "https://musicbrainz.org/release",
        "https://musicbrainz.org/release/",
        "https://musicbrainz.org/release/not-an-id",
        "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17",
        "https://musicbrainz.org/release//a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org/artist/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "https://musicbrainz.org/cdtoc/TpR_G7JiCujOrukJb2G0ZszWBbE-",
        "https://musicbrainz.org/ws/2/release/a0bb2d20-1b46-490f-8a17-d823603fa36a",
        "a0bb2d20-1b46-490f-8a17-d823603fa36",
        "a0bb2d20-1b46-490f-8a17-d823603fa36ab",
        "a0bb2d201b46490f8a17d823603fa36a0000",
        "zzzzzzzz-1b46-490f-8a17-d823603fa36a",
        &two,
        &encoded,
        &control,
        &inner_space,
        &long,
    ] {
        assert!(release_id_from_address(text).is_err(), "{text:?}");
    }
}

#[test]
fn the_reasons_say_what_is_accepted_and_never_repeat_the_text() {
    let secret = "https://evil.example/release/SECRET-TEXT";
    let message = release_id_from_address(secret).unwrap_err().to_string();
    assert!(!message.contains("SECRET"), "{message}");
    assert!(message.contains("musicbrainz.org"), "{message}");
    let nothing = release_id_from_address("hello").unwrap_err().to_string();
    assert!(
        nothing.contains("https://musicbrainz.org/release/"),
        "{nothing}"
    );
    let group = AddressError::ReleaseGroup.to_string();
    assert!(group.contains("one release"), "{group}");
}

#[test]
fn a_release_with_no_disc_of_the_right_length_says_both_lengths() {
    let release = r#"{"id":"a0bb2d20-1b46-490f-8a17-d823603fa36a","title":"T",
        "artist-credit":[{"name":"A","artist":{"name":"A"}}],
        "media":[{"tracks":[{"title":"1"},{"title":"2"}]},{"tracks":[{"title":"1"},{"title":"2"},{"title":"3"},{"title":"4"}]}]}"#;
    let message = musicbrainz::parse_release(release, &[1, 2, 3])
        .unwrap_err()
        .to_string();
    assert!(message.contains("3 tracks"), "{message}");
    assert!(message.contains("2 and 4"), "{message}");
}
