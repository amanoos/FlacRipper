use cd_extraction::PcmHasher;

fn hash(chunks: &[&[u8]]) -> (u32, String) {
    let mut h = PcmHasher::new();
    for c in chunks {
        h.update(c);
    }
    let sums = h.finish();
    (sums.crc32, sums.sha256_hex())
}

#[test]
fn crc32_matches_the_standard_check_value() {
    // The CRC-32 (IEEE) check value for the ASCII string "123456789".
    assert_eq!(hash(&[b"123456789"]).0, 0xCBF4_3926);
}

#[test]
fn sha256_matches_published_test_vectors() {
    assert_eq!(
        hash(&[b"abc"]).1,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hash(&[b""]).1,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn splitting_the_input_into_chunks_does_not_change_the_result() {
    let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    let whole = hash(&[&data]);
    for split in [1, 7, 2352, 4999, 9999] {
        let (a, b) = data.split_at(split);
        assert_eq!(hash(&[a, b]), whole, "split at {split}");
    }
}

#[test]
fn no_input_hashes_the_empty_string() {
    let sums = PcmHasher::new().finish();
    assert_eq!(sums.crc32, 0);
    assert_eq!(
        sums.sha256_hex(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}
