//! Reading the names in a CTDB answer. The fixture is the answer to one real lookup (2026-12-16)
//! of a three-track violin concerto disc; the other cases are hand-built in its shape.

use ctdb::{parse_metadata_answer, Named, ResponseError};

const FIXTURE: &str = include_str!("fixtures/metadata-answer.xml");

fn wrap(body: &str) -> String {
    format!(r#"<ctdb xmlns="http://db.cuetools.net/ns/mmd-1.0#"><entry />{body}</ctdb>"#)
}

#[test]
fn the_real_answer_gives_three_albums_with_their_tracks() {
    let found = parse_metadata_answer(FIXTURE).unwrap();
    assert_eq!(found.len(), 3);
    let first = &found[0];
    assert_eq!(first.source, "musicbrainz");
    assert_eq!(first.id, "ad96923b-54ba-353a-9c22-7703743dbfaf");
    assert_eq!(first.album, "Violin Concerto");
    assert!(first.artist.starts_with("Beethoven;"), "{}", first.artist);
    assert_eq!(first.barcode.as_deref(), Some("028941381828"));
    assert_eq!((first.disc, first.disc_total), (1, 1));
    assert_eq!(first.year.as_deref(), Some("1980"));
    assert_eq!(first.date.as_deref(), Some("1985-01-14"));
    assert_eq!(first.country.as_deref(), Some("DE"));
    assert_eq!(
        first.labels,
        [Named {
            name: "Deutsche Grammophon".into(),
            other: "413 818-2".into()
        }]
    );
    assert_eq!(first.tracks.len(), 3);
    assert_eq!(first.tracks[0].other, "Ludwig van Beethoven");
    assert!(first.tracks[1].name.ends_with("II. Larghetto"));
    assert_eq!((found[2].disc, found[2].disc_total), (10, 10));
}

#[test]
fn escaped_text_is_read_back() {
    let found = parse_metadata_answer(&wrap(
        r#"<metadata source="discogs" id="7" album="A &amp; B &lt;&#x2665;&#33;&gt;" artist='O&apos;Neill "&quot;'><track name="x > y" /></metadata>"#,
    ))
    .unwrap();
    assert_eq!(found[0].album, "A & B <\u{2665}!>");
    assert_eq!(found[0].artist, "O'Neill \"\"");
    assert_eq!(found[0].tracks[0].name, "x > y");
    assert_eq!(found[0].tracks[0].other, "");
}

#[test]
fn missing_attributes_are_left_empty_and_a_self_closed_element_has_no_tracks() {
    let found = parse_metadata_answer(&wrap(r#"<metadata source="freedb" />"#)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].album, "");
    assert_eq!((found[0].disc, found[0].disc_total), (1, 1));
    assert_eq!(found[0].year, None);
    assert!(found[0].tracks.is_empty());
}

#[test]
fn an_answer_with_no_names_is_an_empty_list() {
    assert!(parse_metadata_answer(&wrap("")).unwrap().is_empty());
}

#[test]
fn what_is_not_a_whole_ctdb_answer_is_an_error() {
    assert_eq!(
        parse_metadata_answer("Invalid type"),
        Err(ResponseError::NotCtdb)
    );
    let cut = &FIXTURE[..FIXTURE.len() / 2];
    assert!(parse_metadata_answer(cut).is_err());
    let open = wrap(r#"<metadata album="x"><track name="y" />"#);
    assert_eq!(parse_metadata_answer(&open), Err(ResponseError::Truncated));
}
