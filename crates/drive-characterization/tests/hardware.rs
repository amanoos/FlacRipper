//! Tests against a real drive with a clean audio CD in it. Run with:
//!   cargo test -p drive-characterization --features hardware -- --ignored --test-threads=1 --nocapture
//! The drive letter comes from FLAC_DRIVE (default G).
#![cfg(all(windows, feature = "hardware"))]

use cd_extraction::ReadOptions;
use drive_characterization::run_repeat_read;
use drive_discovery::Evidence;
use mmc_transport::{CancelToken, SptiTransport};

fn open() -> SptiTransport {
    let letter = std::env::var("FLAC_DRIVE")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('G');
    SptiTransport::open(letter).expect("open optical drive via SPTI")
}

#[test]
#[ignore = "needs a drive with a clean audio CD"]
fn three_passes_over_the_first_500_sectors_of_a_clean_disc_are_identical() {
    let t = open();
    let mut teed = 0usize;
    let fact = run_repeat_read(
        &t,
        &CancelToken::new(),
        0,
        500,
        3,
        &ReadOptions::default(),
        Some("hardware test: clean reference disc"),
        &mut |chunk| {
            teed += chunk.len();
            Ok(())
        },
        &mut |_, _, _| {},
    );

    let result = fact
        .value
        .unwrap_or_else(|| panic!("repeat read failed: {}", fact.source));
    println!(
        "identical={} mismatches={} sha256={}",
        result.identical, result.mismatched_sector_count, result.pass_sha256[0]
    );
    assert_eq!(fact.evidence, Evidence::Confirmed);
    assert_eq!(teed, 500 * 2352, "the tee receives pass 1 only");
    assert!(
        result.identical,
        "a clean disc should read identically: {:?}",
        result.mismatch_ranges
    );
}
