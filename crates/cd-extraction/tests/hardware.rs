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

#[test]
#[ignore = "needs a drive with an audio CD"]
fn cancelling_a_long_read_returns_promptly_and_reports_what_was_read() {
    use cd_extraction::ReadError;
    use std::time::{Duration, Instant};

    let t = open();
    let cancel = CancelToken::new();
    let canceller = cancel.clone();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        let at = Instant::now();
        canceller.cancel();
        at
    });

    let mut delivered = 0usize;
    let cancelled_at = Instant::now();
    let failure = read_range(
        &t,
        &cancel,
        0,
        40_000, // far more than can be read in 400 ms
        &ReadOptions::default(),
        &mut |chunk| {
            delivered += chunk.len();
            Ok(())
        },
        &mut |_, _| {},
    )
    .expect_err("the read must be cancelled");
    let returned = Instant::now();
    let cancel_requested = handle.join().unwrap();
    let latency = returned.duration_since(cancel_requested);

    assert!(matches!(failure.error, ReadError::Cancelled { .. }));
    assert!(
        latency < Duration::from_secs(2),
        "cancel took {latency:?} to take effect"
    );
    assert!(failure.partial.sectors < 40_000);
    // The summary describes exactly the bytes the sink received.
    assert_eq!(failure.partial.bytes, delivered as u64);
    println!(
        "cancelled after {} sectors; read started {:?} before cancel, cancel took {latency:?} to take effect",
        failure.partial.sectors,
        cancel_requested.duration_since(cancelled_at)
    );
}

#[test]
#[ignore = "needs a drive with an audio CD"]
fn the_c2_probe_completes_and_reports_how_the_drive_answered() {
    use cd_extraction::{probe_c2, C2Outcome};

    let outcome = probe_c2(&open(), &CancelToken::new(), 200);
    println!("C2 probe outcome: {outcome:?}");
    assert!(
        !matches!(outcome, C2Outcome::Failed(_)),
        "the probe should get a definite answer from the drive: {outcome:?}"
    );
}

#[test]
#[ignore = "needs a drive with an audio CD"]
fn the_edge_probes_get_a_definite_answer_from_the_drive() {
    use cd_extraction::{probe_edge_read, EdgeRead};

    let t = open();
    let c = CancelToken::new();
    let pregap = probe_edge_read(&t, &c, -150, 24);
    let lead_out = probe_edge_read(&t, &c, 267_415, 24);
    println!("pregap (LBA -150): {pregap:?}");
    println!("lead-out (LBA 267415): {lead_out:?}");
    // Delivering the data or refusing it are both answers; a timeout or odd response is not.
    for (name, outcome) in [("pregap", &pregap), ("lead-out", &lead_out)] {
        assert!(
            !matches!(outcome, EdgeRead::Failed(_)),
            "{name} probe got no definite answer: {outcome:?}"
        );
    }
}
