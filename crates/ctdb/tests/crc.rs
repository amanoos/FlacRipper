//! CRC32 against published check values, chunking, and combination.

use ctdb::{combine_crc32, crc32, Crc32};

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
