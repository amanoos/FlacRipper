//! AccurateRip v1 and v2 track checksums: hand-computed values for the rules (1-based position,
//! first track skips the first 5 sectors, last track the last 5, v2 folds the 64-bit product).

use accuraterip::{checksum, ChecksumError, ChecksumStream, TrackChecksum, TrackPosition};

const MIDDLE: TrackPosition = TrackPosition {
    is_first: false,
    is_last: false,
};
const FIRST: TrackPosition = TrackPosition {
    is_first: true,
    is_last: false,
};
const LAST: TrackPosition = TrackPosition {
    is_first: false,
    is_last: true,
};
const ONLY: TrackPosition = TrackPosition {
    is_first: true,
    is_last: true,
};

/// PCM made of `frames` stereo frames that all hold the 32-bit value `value`.
fn constant(frames: usize, value: u32) -> Vec<u8> {
    value.to_le_bytes().repeat(frames)
}

fn both(v: u32) -> TrackChecksum {
    TrackChecksum { v1: v, v2: v }
}

#[test]
fn a_middle_track_sums_every_frame_times_its_position() {
    let mut pcm = Vec::new();
    for v in [1u32, 2, 3] {
        pcm.extend_from_slice(&v.to_le_bytes());
    }
    // 1*1 + 2*2 + 3*3 = 14, and nothing overflows so v2 is the same.
    assert_eq!(checksum(MIDDLE, &pcm).unwrap(), both(14));
}

#[test]
fn a_frame_is_the_little_endian_32_bit_value_of_left_then_right() {
    // Left 0x0001, right 0x0002 -> bytes 01 00 02 00 -> value 0x0002_0001.
    let pcm = [0x01, 0x00, 0x02, 0x00];
    assert_eq!(checksum(MIDDLE, &pcm).unwrap(), both(0x0002_0001));
}

#[test]
fn v1_wraps_and_v2_folds_the_high_half_back_in() {
    let mut pcm = Vec::new();
    pcm.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    pcm.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    // Frame 1: product 0xFFFF_FFFF -> v1 += 0xFFFF_FFFF, v2 += 0 + 0xFFFF_FFFF.
    // Frame 2: product 0x1_FFFF_FFFE -> v1 += 0xFFFF_FFFE, v2 += 1 + 0xFFFF_FFFE.
    let got = checksum(MIDDLE, &pcm).unwrap();
    assert_eq!(got.v1, 0xFFFF_FFFDu32);
    assert_eq!(got.v2, 0xFFFF_FFFEu32);
}

#[test]
fn the_first_track_skips_everything_before_frame_2940() {
    // 3000 frames of 1: positions 2940..=3000 count, sum = 61 * (2940 + 3000) / 2.
    assert_eq!(checksum(FIRST, &constant(3000, 1)).unwrap(), both(181_170));
}

#[test]
fn the_last_track_ignores_its_final_2940_frames() {
    // 3000 frames of 1: positions 1..=60 count, sum = 60 * 61 / 2.
    assert_eq!(checksum(LAST, &constant(3000, 1)).unwrap(), both(1_830));
}

#[test]
fn a_one_track_disc_applies_both_rules() {
    // 6000 frames of 1: positions 2940..=3060 count, sum = 121 * 3000.
    assert_eq!(checksum(ONLY, &constant(6000, 1)).unwrap(), both(363_000));
}

#[test]
fn a_first_or_last_track_shorter_than_the_skip_counts_nothing() {
    assert_eq!(checksum(LAST, &constant(2000, 7)).unwrap(), both(0));
    assert_eq!(checksum(FIRST, &constant(2000, 7)).unwrap(), both(0));
}

#[test]
fn the_boundaries_are_inclusive() {
    // First track, 2940 frames: only position 2940 counts.
    let mut pcm = constant(2939, 5);
    pcm.extend_from_slice(&9u32.to_le_bytes());
    assert_eq!(checksum(FIRST, &pcm).unwrap(), both(9 * 2940));
    // Last track, 2941 frames: only position 1 counts.
    let mut pcm = 4u32.to_le_bytes().to_vec();
    pcm.extend(constant(2940, 8));
    assert_eq!(checksum(LAST, &pcm).unwrap(), both(4));
}

/// A repeatable pseudo-random buffer.
fn noise(frames: usize) -> Vec<u8> {
    let mut x: u32 = 0x9E37_79B9;
    (0..frames * 4)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

#[test]
fn streaming_in_any_chunk_size_gives_the_same_answer_as_one_pass() {
    let pcm = noise(9000);
    for position in [MIDDLE, FIRST, LAST, ONLY] {
        let whole = checksum(position, &pcm).unwrap();
        for chunk in [1usize, 2, 3, 4, 5, 7, 588, 2352, 4097, 100_000] {
            let mut s = ChecksumStream::new(position, 9000);
            for piece in pcm.chunks(chunk) {
                s.update(piece);
            }
            assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
        }
    }
}

#[test]
fn a_length_that_differs_from_the_expected_frame_count_is_an_error() {
    let mut s = ChecksumStream::new(MIDDLE, 10);
    s.update(&constant(9, 1));
    assert_eq!(
        s.finish(),
        Err(ChecksumError::LengthMismatch {
            expected: 10,
            got: 9
        })
    );
    let mut s = ChecksumStream::new(MIDDLE, 10);
    s.update(&constant(11, 1));
    assert_eq!(
        s.finish(),
        Err(ChecksumError::LengthMismatch {
            expected: 10,
            got: 11
        })
    );
}

#[test]
fn bytes_that_do_not_make_a_whole_frame_are_an_error() {
    assert_eq!(
        checksum(MIDDLE, &[1, 2, 3, 4, 5]),
        Err(ChecksumError::PartialFrame(1))
    );
}
