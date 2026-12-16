//! The CTDB disc ID and lookup URL against the ID in a real EAC log, values computed by an
//! independent script, and refusals.

use ctdb::{
    ctdb_id, ctdb_id_from_starts, lookup_url, lookup_url_from_starts, metadata_url_from_starts,
    IdError,
};
use drive_discovery::{Toc, TocTrack};

/// Track start LBAs and lead-out of B. B. King, *His Definitive Greatest Hits* CD01, as the EAC
/// log lists them ("Start sector"); the log's CTDB line gives the ID for this TOC.
const BB_KING_STARTS: [u32; 16] = [
    0, 24515, 36075, 59372, 75125, 87292, 126082, 148122, 165402, 184380, 208327, 233170, 248287,
    265275, 285865, 297862,
];
const BB_KING_LEADOUT: u32 = 314_920;
const BB_KING_ID: &str = "UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-";

#[test]
fn the_id_in_a_real_eac_log_is_reproduced() {
    assert_eq!(
        ctdb_id_from_starts(&BB_KING_STARTS, BB_KING_LEADOUT).unwrap(),
        BB_KING_ID
    );
}

#[test]
fn ids_of_other_layouts_equal_an_independent_computation() {
    // Expected values from a separate script (SHA-1 and base64 from Python's standard library).
    assert_eq!(
        ctdb_id_from_starts(&[0], 20_000).unwrap(),
        "7HnATWWJjhDukMv_yIpooUp.wwI-"
    );
    // Addresses count from the first track, so a disc whose first track starts at 150 differs
    // from one that starts at 0 only by the offsets between tracks.
    assert_eq!(
        ctdb_id_from_starts(&[150, 20_000, 40_000], 60_000).unwrap(),
        "6yvqPWwLADuWRo.i_CLJNiKZ9Io-"
    );
    assert_eq!(
        ctdb_id_from_starts(&[0, 24_515, 36_075], 59_372).unwrap(),
        "njlyWRe.wh8Gk56z0SFvGAEqjeA-"
    );
}

#[test]
fn the_lookup_url_lists_the_track_starts_and_the_lead_out() {
    let url = lookup_url_from_starts(&[0, 24_515, 36_075], 59_372, false).unwrap();
    assert_eq!(
        url,
        "https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=0:24515:36075:59372"
    );
    let fuzzy = lookup_url_from_starts(&[0, 24_515, 36_075], 59_372, true).unwrap();
    assert!(fuzzy.contains("fuzzy=1"), "{fuzzy}");
}

#[test]
fn the_metadata_url_asks_for_names_only() {
    let url = metadata_url_from_starts(&[33, 119_773, 171_105], 217_340).unwrap();
    assert_eq!(
        url,
        "https://db.cue.tools/lookup2.php?version=3&ctdb=0&fuzzy=0&metadata=default&toc=33:119773:171105:217340"
    );
    assert!(metadata_url_from_starts(&[], 10).is_err());
}

#[test]
fn the_url_for_the_real_disc_ends_with_every_start_and_the_lead_out() {
    let url = lookup_url_from_starts(&BB_KING_STARTS, BB_KING_LEADOUT, false).unwrap();
    assert!(
        url.ends_with("toc=0:24515:36075:59372:75125:87292:126082:148122:165402:184380:208327:233170:248287:265275:285865:297862:314920"),
        "{url}"
    );
}

#[test]
fn bad_layouts_are_refused_with_a_reason() {
    assert_eq!(ctdb_id_from_starts(&[], 100), Err(IdError::NoTracks));
    assert_eq!(
        ctdb_id_from_starts(&[0, 5000, 5000], 9000),
        Err(IdError::NotAscending)
    );
    assert_eq!(
        ctdb_id_from_starts(&[0, 5000], 5000),
        Err(IdError::LeadoutTooEarly)
    );
    let too_many: Vec<u32> = (0..100).map(|i| i * 1000).collect();
    assert_eq!(
        ctdb_id_from_starts(&too_many, 200_000),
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
fn a_toc_gives_the_same_id_as_its_start_addresses() {
    let tracks: Vec<TocTrack> = BB_KING_STARTS
        .iter()
        .enumerate()
        .map(|(i, &lba)| track(i as u8 + 1, lba, true))
        .collect();
    let t = toc(tracks, Some(BB_KING_LEADOUT), true);
    assert_eq!(ctdb_id(&t).unwrap(), BB_KING_ID);
    assert_eq!(
        lookup_url(&t, false).unwrap(),
        lookup_url_from_starts(&BB_KING_STARTS, BB_KING_LEADOUT, false).unwrap()
    );
}

#[test]
fn an_incomplete_toc_a_missing_lead_out_and_data_tracks_are_refused() {
    let audio = || vec![track(1, 0, true), track(2, 5000, true)];
    assert_eq!(
        ctdb_id(&toc(audio(), Some(9000), false)),
        Err(IdError::IncompleteToc)
    );
    assert_eq!(ctdb_id(&toc(audio(), None, true)), Err(IdError::NoLeadout));
    // An enhanced CD (data track after the audio): the layout of its ID is not confirmed.
    let mut enhanced = audio();
    enhanced.push(track(3, 7000, false));
    assert_eq!(
        ctdb_id(&toc(enhanced, Some(9000), true)),
        Err(IdError::DataTrack(3))
    );
    // Data first.
    let data_first = vec![track(1, 0, false), track(2, 5000, true)];
    assert_eq!(
        ctdb_id(&toc(data_first, Some(9000), true)),
        Err(IdError::DataTrack(1))
    );
}
