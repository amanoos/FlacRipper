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

/// The lead-out LBA of the disc in the drive, read from its TOC, so the tests work on any
/// disc and not only on the one whose size used to be typed in here.
fn leadout_of_the_disc_in_the_drive(t: &SptiTransport) -> u32 {
    let info = drive_discovery::probe_toc(t, &CancelToken::new());
    info.toc
        .value
        .and_then(|toc| toc.leadout_lba)
        .expect("the disc's TOC with a lead-out should be readable")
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

#[test]
#[ignore = "needs a drive with a clean audio CD (takes about 15 seconds)"]
fn the_cache_test_completes_and_keeps_its_raw_timings() {
    use drive_characterization::{choose_cache_regions, run_cache_test, CachePlan};

    let t = open();
    let plan = CachePlan {
        trials: 3,
        ..choose_cache_regions(leadout_of_the_disc_in_the_drive(&t), 200).expect("plan")
    };
    let fact = run_cache_test(
        &t,
        &CancelToken::new(),
        &plan,
        &ReadOptions::default(),
        Some("hardware test: clean reference disc"),
        &mut |_, _| {},
    );
    let result = fact
        .value
        .unwrap_or_else(|| panic!("cache test failed: {}", fact.source));
    for t in &result.trials {
        println!(
            "after flush {:.1} ms, immediate re-read {:.1} ms ({:.1}x)",
            t.cold_ms, t.rewarm_ms, t.speedup
        );
    }
    println!("verdict: {:?}; {}", result.verdict, fact.source);
    assert_eq!(result.trials.len(), 3);
    // A re-read that returns different audio is a finding the result already records (with the
    // LBA where it first differed), not a failure of this smoke test. It was seen once in about
    // 140 trials on the reference drive and not reproduced; print it so it is not overlooked.
    let mismatched: Vec<_> = result.trials.iter().filter(|t| !t.data_matched).collect();
    if !mismatched.is_empty() {
        println!(
            "WARNING: {} trial(s) re-read different audio: {:?}",
            mismatched.len(),
            result.notes
        );
    }
    assert!(result
        .trials
        .iter()
        .all(|t| t.cold_ms > 0.0 && t.rewarm_ms > 0.0));
}

#[test]
#[ignore = "needs a drive with a clean audio CD (takes about 30 seconds)"]
fn the_overlap_test_completes_and_reports_every_comparison() {
    use drive_characterization::{choose_overlap_positions, run_overlap_test, OverlapPlan};

    let t = open();
    let plan = OverlapPlan {
        positions: choose_overlap_positions(leadout_of_the_disc_in_the_drive(&t), 0)
            .expect("positions"),
        repeats: 3,
    };
    let fact = run_overlap_test(
        &t,
        &CancelToken::new(),
        &plan,
        &ReadOptions::default(),
        Some("hardware test: clean reference disc"),
        &mut |_, _| {},
    );
    let result = fact
        .value
        .unwrap_or_else(|| panic!("overlap test failed: {}", fact.source));
    println!("{}", fact.source);
    for c in result.comparisons.iter().filter(|c| !c.matched) {
        println!(
            "DISAGREED: {} at LBA {} first differing LBA {:?} shift {:?}",
            c.kind, c.position_lba, c.first_mismatch_lba, c.shift_frames
        );
    }
    assert_eq!(result.compared, 3 * 3 * 3);
    // A disagreement is a finding the result records, not a failure of this smoke test.
}
