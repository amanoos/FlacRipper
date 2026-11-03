//! Tests against a real drive with an audio CD in it. Run with:
//!   cargo test -p cd-extraction --features hardware -- --ignored --test-threads=1
//! The drive letter comes from FLAC_DRIVE (default G).
#![cfg(all(windows, feature = "hardware"))]

use cd_extraction::{read_range, ReadOptions, BYTES_PER_SECTOR};
use mmc_transport::{CancelToken, SptiTransport};

fn open() -> SptiTransport {
    let letter = std::env::var("FLAC_DRIVE")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('G');
    SptiTransport::open(letter).expect("open optical drive via SPTI")
}

#[test]
#[ignore = "needs a drive with an audio CD"]
fn first_200_sectors_read_with_the_exact_length_and_stable_checksums() {
    let t = open();
    let cancel = CancelToken::new();
    let mut pcm = Vec::new();
    let summary = read_range(
        &t,
        &cancel,
        0,
        200,
        &ReadOptions::default(),
        &mut |chunk| {
            pcm.extend_from_slice(chunk);
            Ok(())
        },
        &mut |_, _| {},
    )
    .expect("READ CD of the first 200 sectors");

    assert_eq!(pcm.len(), 200 * BYTES_PER_SECTOR);
    assert_eq!(summary.bytes, pcm.len() as u64);

    // The checksums describe exactly the bytes delivered to the sink.
    let mut h = cd_extraction::PcmHasher::new();
    h.update(&pcm);
    assert_eq!(summary.checksums, h.finish());
    println!(
        "first 200 sectors: crc32 {:08X}, sha256 {}",
        summary.checksums.crc32,
        summary.checksums.sha256_hex()
    );
}
