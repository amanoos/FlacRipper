//! The MusicBrainz disc ID and the lookup URL.
//!
//! The expected IDs were computed by a separate implementation of the documented algorithm
//! (SHA-1 over the first and last track and 100 offsets, base64 with `+/=` as `._-`).

use drive_discovery::{Toc, TocTrack};
use musicbrainz::{
    cdtoc_page, lookup_url, lookup_url_fuzzy, musicbrainz_id, musicbrainz_id_from_starts, IdError,
};

#[test]
fn ids_equal_an_independent_computation() {
    let bbking = [
        0, 24515, 36075, 59372, 75125, 87292, 126082, 148122, 165402, 184380, 208327, 233170,
        248287, 265275, 285865, 297862,
    ];
    assert_eq!(
        musicbrainz_id_from_starts(&bbking, 314_920).unwrap(),
        "FgQnHA2IwovEXzN9zOKeB3nwPXw-"
    );
    assert_eq!(
        musicbrainz_id_from_starts(&[0, 43435, 65367, 121400, 150602, 179057, 203862], 267_415)
            .unwrap(),
        "EWoe2qds71arZoStfSJoiy.iWho-"
    );
    assert_eq!(
        musicbrainz_id_from_starts(&[33, 119_773, 171_105], 217_340).unwrap(),
        "TpR_G7JiCujOrukJb2G0ZszWBbE-"
    );
    assert_eq!(
        musicbrainz_id_from_starts(&[0], 20_000).unwrap(),
        "S1R8m7NkNZAi9vPRtZeFFFutF28-"
    );
    let ninety_nine: Vec<u32> = (0..99).map(|i| i * 1000).collect();
    assert_eq!(
        musicbrainz_id_from_starts(&ninety_nine, 120_000).unwrap(),
        "EuhEKbCzE.g3nCizGZniDh_hmlw-"
    );
}

#[test]
fn every_id_is_28_characters_ending_in_a_dash() {
    for (starts, lead) in [(vec![0u32], 5000u32), (vec![0, 100, 200], 300)] {
        let id = musicbrainz_id_from_starts(&starts, lead).unwrap();
        assert_eq!(id.len(), 28, "{id}");
        assert!(id.ends_with('-'));
        assert!(id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')));
    }
}

#[test]
fn bad_layouts_are_refused_with_a_reason() {
    assert_eq!(musicbrainz_id_from_starts(&[], 100), Err(IdError::NoTracks));
    assert_eq!(
        musicbrainz_id_from_starts(&[0, 5000, 5000], 9000),
        Err(IdError::NotAscending)
    );
    assert_eq!(
        musicbrainz_id_from_starts(&[0, 5000], 5000),
        Err(IdError::LeadoutTooEarly)
    );
    let too_many: Vec<u32> = (0..100).map(|i| i * 1000).collect();
    assert_eq!(
        musicbrainz_id_from_starts(&too_many, 200_000),
        Err(IdError::TooManyTracks(100))
    );
}

fn track(number: u8, lba: u32, audio: bool) -> TocTrack {
    TocTrack {
        number,
        adr: 1,
        control: if audio { 0 } else { 4 },
        lba_start: lba,
        length_sectors: None,
        is_audio: audio,
        pre_emphasis: false,
        copy_permitted: false,
        four_channel: false,
    }
}

fn toc(tracks: Vec<TocTrack>, leadout: Option<u32>, complete: bool) -> Toc {
    Toc {
        first_track: tracks.first().map_or(1, |t| t.number),
        last_track: tracks.last().map_or(1, |t| t.number),
        tracks,
        leadout_lba: leadout,
        complete,
        raw: vec![],
    }
}

#[test]
fn a_toc_gives_the_same_id_and_refuses_what_it_cannot_describe() {
    let ok = toc(
        vec![
            track(1, 33, true),
            track(2, 119_773, true),
            track(3, 171_105, true),
        ],
        Some(217_340),
        true,
    );
    assert_eq!(musicbrainz_id(&ok).unwrap(), "TpR_G7JiCujOrukJb2G0ZszWBbE-");
    assert_eq!(
        musicbrainz_id(&toc(vec![track(1, 0, true)], Some(9), false)),
        Err(IdError::IncompleteToc)
    );
    assert_eq!(
        musicbrainz_id(&toc(vec![track(1, 0, true)], None, true)),
        Err(IdError::NoLeadout)
    );
    // A disc with a data track: its ID is not attempted, because the rule for the lead-out has no
    // test vector.
    let enhanced = toc(
        vec![track(1, 0, true), track(2, 5000, false)],
        Some(9000),
        true,
    );
    assert_eq!(musicbrainz_id(&enhanced), Err(IdError::DataTrack(2)));
}

#[test]
fn the_url_asks_for_the_disc_and_nothing_else() {
    let id = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
    assert_eq!(
        lookup_url(id),
        "https://musicbrainz.org/ws/2/discid/TpR_G7JiCujOrukJb2G0ZszWBbE-?fmt=json&cdstubs=no&inc=artist-credits+recordings+release-groups+discids+labels"
    );
    assert_eq!(
        cdtoc_page(id),
        "https://musicbrainz.org/cdtoc/TpR_G7JiCujOrukJb2G0ZszWBbE-"
    );
}

#[test]
fn a_fuzzy_url_adds_the_track_offsets_in_the_documented_order() {
    let id = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
    let ok = toc(
        vec![
            track(1, 33, true),
            track(2, 119_773, true),
            track(3, 171_105, true),
        ],
        Some(217_340),
        true,
    );
    let url = lookup_url_fuzzy(id, &ok).unwrap();
    // first track, track count, lead-out, then each track's offset (sector + 150).
    assert!(url.ends_with("&toc=1+3+217490+183+119923+171255"), "{url}");
    assert!(url.starts_with(&lookup_url(id)));
}
