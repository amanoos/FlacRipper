//! CRC32 against published check values, chunking, and combination.

use ctdb::{combine_crc32, crc32, Crc32, DiscCrc, TrackCrc};

/// Deterministic bytes without a random-number crate.
fn bytes(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 11) as u8
        })
        .collect()
}

#[test]
fn the_standard_check_value_is_reproduced() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}

#[test]
fn an_empty_input_and_a_single_byte_have_their_known_values() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"a"), 0xe8b7_be43);
}

#[test]
fn any_chunking_gives_the_same_value_as_one_pass() {
    let data = bytes(10_007, 7);
    let whole = crc32(&data);
    for chunk in [1usize, 2, 3, 4, 7, 588, 2352, 4096, 10_007] {
        let mut stream = Crc32::new();
        for part in data.chunks(chunk) {
            stream.update(part);
        }
        assert_eq!(stream.len(), data.len() as u64, "chunk {chunk}");
        assert_eq!(stream.finish(), whole, "chunk {chunk}");
    }
}

#[test]
fn combining_two_crcs_equals_the_crc_of_the_joined_data() {
    let data = bytes(5_000, 99);
    for split in [0usize, 1, 4, 100, 2_499, 4_999, 5_000] {
        let (a, b) = data.split_at(split);
        let joined = combine_crc32(crc32(a), crc32(b), b.len() as u64);
        assert_eq!(joined, crc32(&data), "split {split}");
    }
}

#[test]
fn combining_works_for_a_long_second_part() {
    // A 3.4 MB second part, about 20 seconds of CD audio.
    let a = bytes(1_234, 3);
    let b = bytes(3_400_000, 5);
    let mut joined = a.clone();
    joined.extend_from_slice(&b);
    assert_eq!(
        combine_crc32(crc32(&a), crc32(&b), b.len() as u64),
        crc32(&joined)
    );
}

#[test]
fn many_parts_combine_in_order() {
    let parts: Vec<Vec<u8>> = (1..=6).map(|i| bytes(i * 1_111, i as u32 + 40)).collect();
    let all: Vec<u8> = parts.iter().flatten().copied().collect();
    let mut running = crc32(&parts[0]);
    for p in &parts[1..] {
        running = combine_crc32(running, crc32(p), p.len() as u64);
    }
    assert_eq!(running, crc32(&all));
}

#[test]
fn the_disc_crc_leaves_out_the_first_and_last_5880_frames() {
    let data = bytes(4 * 30_000, 11);
    let skip = 5_880 * 4;
    let expected = crc32(&data[skip..data.len() - skip]);
    for chunk in [1usize, 3, 4, 588, 2352, 70_001, 120_000] {
        let mut disc = DiscCrc::new();
        for part in data.chunks(chunk) {
            disc.update(part);
        }
        assert_eq!(disc.finish(), expected, "chunk {chunk}");
    }
}

#[test]
fn the_disc_crc_of_several_tracks_is_the_crc_of_the_joined_audio() {
    let a = bytes(4 * 12_000, 21);
    let b = bytes(4 * 9_000, 22);
    let mut joined = a.clone();
    joined.extend_from_slice(&b);
    let skip = 5_880 * 4;
    let mut disc = DiscCrc::new();
    disc.update(&a);
    disc.update(&b);
    assert_eq!(disc.finish(), crc32(&joined[skip..joined.len() - skip]));
    assert_eq!(disc.frames(), 21_000);
}

#[test]
fn a_disc_too_short_to_have_anything_left_gives_the_empty_crc() {
    for frames in [0usize, 1, 5_880, 11_759, 11_760] {
        let mut disc = DiscCrc::new();
        disc.update(&bytes(4 * frames, 5));
        assert_eq!(disc.finish(), 0, "{frames} frames");
    }
    let mut disc = DiscCrc::new();
    disc.update(&bytes(4 * 11_761, 5));
    assert_ne!(disc.finish(), 0);
}

#[test]
fn a_track_crc_leaves_out_frames_only_at_the_ends_of_the_disc() {
    let data = bytes(4 * 30_000, 31);
    let skip = 5_880 * 4;
    let cases = [
        (false, false, crc32(&data)),
        (true, false, crc32(&data[skip..])),
        (false, true, crc32(&data[..data.len() - skip])),
        (true, true, crc32(&data[skip..data.len() - skip])),
    ];
    for (first, last, expected) in cases {
        for chunk in [1usize, 3, 588, 2352, 99_999] {
            let mut crc = TrackCrc::new(first, last);
            for part in data.chunks(chunk) {
                crc.update(part);
            }
            assert_eq!(
                crc.finish(),
                expected,
                "first {first} last {last} chunk {chunk}"
            );
            assert_eq!(crc.frames(), 30_000);
        }
    }
}

#[test]
fn the_disc_crc_is_the_track_crc_of_a_track_that_is_both_first_and_last() {
    let data = bytes(4 * 20_000, 32);
    let mut disc = DiscCrc::new();
    disc.update(&data);
    let mut track = TrackCrc::new(true, true);
    track.update(&data);
    assert_eq!(disc.finish(), track.finish());
}

#[test]
fn the_scope_names_what_was_left_out() {
    assert_eq!(
        TrackCrc::new(false, false).scope(),
        "all frames of the track"
    );
    assert_eq!(
        TrackCrc::new(true, false).scope(),
        "without the first 5880 frames of the disc"
    );
    assert_eq!(
        TrackCrc::new(false, true).scope(),
        "without the last 5880 frames of the disc"
    );
    assert_eq!(
        TrackCrc::new(true, true).scope(),
        "without the first and last 5880 frames of the disc"
    );
}

#[test]
fn a_track_too_short_to_have_anything_left_gives_the_empty_crc() {
    for (first, last) in [(true, false), (false, true)] {
        let mut crc = TrackCrc::new(first, last);
        crc.update(&bytes(4 * 5_880, 3));
        assert_eq!(crc.finish(), 0);
    }
    let mut plain = TrackCrc::new(false, false);
    plain.update(&bytes(4 * 100, 3));
    assert_ne!(plain.finish(), 0);
}
