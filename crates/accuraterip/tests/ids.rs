//! Disc IDs against published vectors (the `cdtoc` crate documents these TOCs and IDs) and edge
//! cases.

use accuraterip::{DiscIds, IdError};
use drive_discovery::{Toc, TocTrack};

/// A TOC in the notation `cdtoc` uses: `count+offset+offset+...+leadout`, hexadecimal, offsets
/// counted from the start of the disc including the 150-sector lead-in gap. Returns the track
/// start LBAs and the lead-out LBA.
fn parse(notation: &str) -> (Vec<u32>, u32) {
    let parts: Vec<u32> = notation
        .split('+')
        .map(|p| u32::from_str_radix(p, 16).unwrap())
        .collect();
    let count = parts[0] as usize;
    assert_eq!(parts.len(), count + 2, "{notation}");
    let lba = |v: u32| v - 150;
    (
        parts[1..=count].iter().map(|&v| lba(v)).collect(),
        lba(parts[count + 1]),
    )
}

/// The notation's count is the number of audio tracks; any offsets beyond it, before the final
/// lead-out, belong to data tracks.
fn ids_of(notation: &str) -> DiscIds {
    let first = u32::from_str_radix(notation.split('+').next().unwrap(), 16).unwrap() as usize;
    let all: Vec<u32> = notation
        .split('+')
        .skip(1)
        .map(|p| u32::from_str_radix(p, 16).unwrap() - 150)
        .collect();
    let (offsets, leadout) = all.split_at(all.len() - 1);
    let (audio, data) = offsets.split_at(first);
    DiscIds::from_tracks(audio, data, leadout[0]).unwrap()
}

const VECTORS: [(&str, &str); 4] = [
    (
        "D+96+3B5D+78E3+B441+EC83+134F4+17225+1A801+1EA5C+23B5B+27CEF+2B58B+2F974+35D56+514C8",
        "013-001802ed-00f8ee31-b611560e",
    ),
    (
        "4+96+2D2B+6256+B327+D84A",
        "004-0002189a-00087f33-1f02e004",
    ),
    (
        "10+B6+5352+62AC+99D6+E218+12AC0+135E7+142E9+178B0+19D22+1B0D0+1E7FA+22882+247DB+27074+2A1BD+2C0FB",
        "016-0018be61-012232a8-d6096410",
    ),
    (
        "15+247E+2BEC+4AF4+7368+9704+B794+E271+110D0+12B7A+145C1+16CAF+195CF+1B40F+1F04A+21380+2362D+2589D+2793D+2A760+2DA32+300E1+32B46",
        "021-0022250d-020afc1b-100a5515",
    ),
];

#[test]
fn the_published_vectors_give_the_published_ids() {
    for (notation, expected) in VECTORS {
        assert_eq!(ids_of(notation).to_string(), expected, "{notation}");
    }
}

#[test]
fn the_file_name_and_path_follow_the_last_three_digits_of_id1() {
    let ids = ids_of("4+96+2D2B+6256+B327+D84A");
    assert_eq!(ids.file_name(), "dBAR-004-0002189a-00087f33-1f02e004.bin");
    assert_eq!(
        ids.relative_path(),
        "a/9/8/dBAR-004-0002189a-00087f33-1f02e004.bin"
    );
}

#[test]
fn a_first_track_at_lba_zero_counts_as_one_in_id2() {
    // id2 uses max(offset, 1) * position; with a single track at 0 and a lead-out at L:
    // id2 = 1*1 + L*2, id1 = 0 + L.
    let ids = DiscIds::from_starts(&[0], 1000).unwrap();
    assert_eq!(ids.id1, 1000);
    assert_eq!(ids.id2, 1 + 1000 * 2);
    assert_eq!(ids.track_count, 1);
}

#[test]
fn sums_wrap_instead_of_overflowing() {
    let starts: Vec<u32> = (0..99).map(|i| 4_000_000_000 + i).collect();
    // Must not panic in a debug build.
    let _ = DiscIds::from_starts(&starts, 4_100_000_000).unwrap();
}

#[test]
fn bad_input_is_refused_with_a_reason() {
    assert_eq!(DiscIds::from_starts(&[], 100), Err(IdError::NoTracks));
    let too_many: Vec<u32> = (0..100).collect();
    assert_eq!(
        DiscIds::from_starts(&too_many, 1000),
        Err(IdError::TooManyTracks(100))
    );
    assert_eq!(
        DiscIds::from_starts(&[0, 500, 400], 1000),
        Err(IdError::NotAscending)
    );
    assert_eq!(
        DiscIds::from_starts(&[0, 500], 500),
        Err(IdError::LeadoutTooEarly)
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
fn ids_come_from_a_toc_the_same_way() {
    let (starts, leadout) = parse("4+96+2D2B+6256+B327+D84A");
    let t = toc(
        starts
            .iter()
            .enumerate()
            .map(|(i, &s)| track(i as u8 + 1, s, true))
            .collect(),
        Some(leadout),
        true,
    );
    assert_eq!(
        DiscIds::from_toc(&t).unwrap().to_string(),
        "004-0002189a-00087f33-1f02e004"
    );
}

#[test]
fn a_toc_with_a_data_track_a_missing_leadout_or_missing_entries_is_refused() {
    let audio = |n, lba| track(n, lba, true);
    // A data track before an audio track is refused; one after the audio is an enhanced CD.
    let data_first = toc(
        vec![audio(1, 0), track(2, 5000, false), audio(3, 6000)],
        Some(9000),
        true,
    );
    assert_eq!(DiscIds::from_toc(&data_first), Err(IdError::DataTrack(2)));

    let no_leadout = toc(vec![audio(1, 0), audio(2, 5000)], None, true);
    assert_eq!(DiscIds::from_toc(&no_leadout), Err(IdError::NoLeadout));

    let incomplete = toc(vec![audio(1, 0), audio(2, 5000)], Some(9000), false);
    assert_eq!(DiscIds::from_toc(&incomplete), Err(IdError::IncompleteToc));

    // A disc whose first track is not number 1 is not an ordinary audio CD.
    let odd = toc(vec![audio(2, 0), audio(3, 5000)], Some(9000), true);
    assert_eq!(DiscIds::from_toc(&odd), Err(IdError::FirstTrackNotOne(2)));
}

#[test]
fn a_trailing_data_track_is_left_out_of_id1_id2_and_the_count_but_not_the_cddb_id() {
    // The first published vector is an enhanced CD: 13 audio tracks, a data track, a lead-out.
    let n = "D+96+3B5D+78E3+B441+EC83+134F4+17225+1A801+1EA5C+23B5B+27CEF+2B58B+2F974+35D56+514C8";
    let all: Vec<u32> = n
        .split('+')
        .skip(1)
        .map(|p| u32::from_str_radix(p, 16).unwrap() - 150)
        .collect();
    let (audio, data) = (&all[..13], &all[13..14]);
    let ids = DiscIds::from_tracks(audio, data, all[14]).unwrap();
    assert_eq!(ids.to_string(), "013-001802ed-00f8ee31-b611560e");

    let tracks: Vec<TocTrack> = audio
        .iter()
        .enumerate()
        .map(|(i, &l)| track(i as u8 + 1, l, true))
        .chain([track(14, data[0], false)])
        .collect();
    let t = toc(tracks, Some(all[14]), true);
    assert_eq!(DiscIds::from_toc(&t).unwrap(), ids);
}
