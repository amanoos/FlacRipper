use cd_extraction::{ReadOptions, BYTES_PER_SECTOR};
use drive_characterization::run_repeat_read;
use drive_discovery::Evidence;
use mmc_transport::{CancelToken, FakeTransport, Reply, Sense, TransportError};

const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");

/// Deterministic fake audio: every byte of sector `n` is `n % 251`.
fn audio(first_lba: u32, count: u32) -> Vec<u8> {
    (first_lba..first_lba + count)
        .flat_map(|lba| vec![(lba % 251) as u8; BYTES_PER_SECTOR])
        .collect()
}

/// Queue one pass of replies, 26 sectors per READ CD, after letting `tweak` alter the audio.
fn push_pass(fake: &FakeTransport, first: u32, count: u32, tweak: impl FnOnce(&mut Vec<u8>)) {
    let mut data = audio(first, count);
    tweak(&mut data);
    for chunk in data.chunks(26 * BYTES_PER_SECTOR) {
        fake.push(Reply::Data(chunk.to_vec()));
    }
}

fn flip_byte(data: &mut [u8], first_lba: u32, lba: u32) {
    data[(lba - first_lba) as usize * BYTES_PER_SECTOR + 5] ^= 0xFF;
}

struct Outcome {
    fact: drive_discovery::Evidenced<Option<drive_characterization::RepeatReadResult>>,
    teed: Vec<u8>,
    progress: Vec<(u32, u32, u32)>,
}

fn run(fake: &FakeTransport, cancel: &CancelToken, first: u32, count: u32, passes: u32) -> Outcome {
    let mut teed = Vec::new();
    let mut progress = Vec::new();
    let fact = run_repeat_read(
        fake,
        cancel,
        first,
        count,
        passes,
        &ReadOptions::default(),
        Some("clean reference disc"),
        &mut |chunk: &[u8]| {
            teed.extend_from_slice(chunk);
            Ok(())
        },
        &mut |pass, done, total| progress.push((pass, done, total)),
    );
    Outcome {
        fact,
        teed,
        progress,
    }
}

#[test]
fn identical_passes_are_a_measured_result_with_equal_hashes() {
    let fake = FakeTransport::new();
    for _ in 0..3 {
        push_pass(&fake, 100, 60, |_| {});
    }
    let o = run(&fake, &CancelToken::new(), 100, 60, 3);

    assert_eq!(o.fact.evidence, Evidence::Confirmed);
    let r = o.fact.value.unwrap();
    assert!(r.identical);
    assert_eq!((r.first_lba, r.sectors, r.passes), (100, 60, 3));
    assert_eq!(r.mismatched_sector_count, 0);
    assert!(r.mismatched_lbas.is_empty() && r.mismatch_ranges.is_empty());
    assert_eq!(r.pass_sha256.len(), 3);
    assert!(r.pass_sha256.iter().all(|h| h == &r.pass_sha256[0]));
    assert_eq!(r.media_label.as_deref(), Some("clean reference disc"));
    assert_eq!(fake.executed_cdbs().len(), 9);
}

#[test]
fn only_the_first_pass_is_passed_to_the_tee() {
    let fake = FakeTransport::new();
    for _ in 0..3 {
        push_pass(&fake, 100, 60, |_| {});
    }
    let o = run(&fake, &CancelToken::new(), 100, 60, 3);
    assert_eq!(o.teed, audio(100, 60));
}

#[test]
fn a_single_flipped_byte_is_located_to_its_sector() {
    let fake = FakeTransport::new();
    push_pass(&fake, 100, 60, |_| {});
    push_pass(&fake, 100, 60, |d| flip_byte(d, 100, 126));
    push_pass(&fake, 100, 60, |_| {});
    let o = run(&fake, &CancelToken::new(), 100, 60, 3);

    let r = o.fact.value.unwrap();
    assert!(!r.identical);
    assert_eq!(r.mismatched_sector_count, 1);
    assert_eq!(r.mismatched_lbas, vec![126]);
    assert_eq!(r.mismatch_ranges, vec![[126, 126]]);
    assert_ne!(r.pass_sha256[0], r.pass_sha256[1]);
    assert_eq!(r.pass_sha256[0], r.pass_sha256[2]);
    assert_eq!(o.fact.evidence, Evidence::Confirmed);
}

#[test]
fn mismatching_sectors_are_grouped_into_ranges() {
    let fake = FakeTransport::new();
    push_pass(&fake, 100, 60, |_| {});
    push_pass(&fake, 100, 60, |d| {
        for lba in [110, 111, 112, 140] {
            flip_byte(d, 100, lba);
        }
    });
    let r = run(&fake, &CancelToken::new(), 100, 60, 2)
        .fact
        .value
        .unwrap();
    assert_eq!(r.mismatched_sector_count, 4);
    assert_eq!(r.mismatch_ranges, vec![[110, 112], [140, 140]]);
}

#[test]
fn a_difference_in_any_later_pass_counts() {
    let fake = FakeTransport::new();
    push_pass(&fake, 0, 52, |_| {});
    push_pass(&fake, 0, 52, |_| {});
    push_pass(&fake, 0, 52, |d| flip_byte(d, 0, 51));
    let r = run(&fake, &CancelToken::new(), 0, 52, 3)
        .fact
        .value
        .unwrap();
    assert_eq!(r.mismatched_lbas, vec![51]);
}

#[test]
fn long_mismatch_lists_are_capped_but_the_count_stays_exact() {
    let fake = FakeTransport::new();
    push_pass(&fake, 0, 400, |_| {});
    push_pass(&fake, 0, 400, |d| {
        for lba in 50..400 {
            flip_byte(d, 0, lba);
        }
    });
    let r = run(&fake, &CancelToken::new(), 0, 400, 2)
        .fact
        .value
        .unwrap();
    assert_eq!(r.mismatched_sector_count, 350);
    assert_eq!(r.mismatched_lbas.len(), 200);
    assert_eq!(r.mismatched_lbas[0], 50);
    assert!(r.lists_truncated);
    assert_eq!(r.mismatch_ranges, vec![[50, 399]]);
}

#[test]
fn a_read_error_in_a_later_pass_makes_the_result_unknown_and_says_where() {
    let fake = FakeTransport::new();
    push_pass(&fake, 100, 60, |_| {});
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));
    let o = run(&fake, &CancelToken::new(), 100, 60, 3);

    assert!(o.fact.value.is_none());
    assert_eq!(o.fact.evidence, Evidence::Unknown);
    assert!(o.fact.source.contains("pass 2"), "{}", o.fact.source);
    assert!(o.fact.source.contains("LBA 100"), "{}", o.fact.source);
    assert!(o.fact.source.contains("MEDIUM ERROR"), "{}", o.fact.source);
}

#[test]
fn a_short_read_is_a_failure_not_a_difference() {
    let fake = FakeTransport::new();
    push_pass(&fake, 0, 26, |_| {});
    fake.push(Reply::Data(vec![0; 25 * BYTES_PER_SECTOR]));
    let o = run(&fake, &CancelToken::new(), 0, 26, 2);
    assert!(o.fact.value.is_none());
    assert!(o.fact.source.contains("short read"), "{}", o.fact.source);
}

#[test]
fn a_timeout_makes_the_result_unknown() {
    let fake = FakeTransport::new();
    push_pass(&fake, 0, 26, |_| {});
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    let o = run(&fake, &CancelToken::new(), 0, 26, 2);
    assert_eq!(o.fact.evidence, Evidence::Unknown);
    assert!(o.fact.source.contains("timed out"), "{}", o.fact.source);
}

#[test]
fn cancelling_makes_the_result_unknown() {
    let token = CancelToken::new();
    token.cancel();
    let o = run(&FakeTransport::new(), &token, 0, 26, 2);
    assert_eq!(o.fact.evidence, Evidence::Unknown);
    assert!(o.fact.source.contains("cancelled"), "{}", o.fact.source);
}

#[test]
fn fewer_than_two_passes_cannot_show_consistency() {
    let o = run(&FakeTransport::new(), &CancelToken::new(), 0, 26, 1);
    assert!(o.fact.value.is_none());
    assert_eq!(o.fact.evidence, Evidence::Unknown);
    assert!(o.fact.source.contains("at least 2"), "{}", o.fact.source);
}

#[test]
fn progress_reports_the_pass_number_and_sectors_done() {
    let fake = FakeTransport::new();
    for _ in 0..2 {
        push_pass(&fake, 0, 52, |_| {});
    }
    let o = run(&fake, &CancelToken::new(), 0, 52, 2);
    assert_eq!(o.progress.first(), Some(&(1, 26, 52)));
    assert_eq!(o.progress.last(), Some(&(2, 52, 52)));
}

#[test]
fn the_result_states_its_own_limits_and_serializes_cleanly() {
    let fake = FakeTransport::new();
    for _ in 0..2 {
        push_pass(&fake, 0, 26, |_| {});
    }
    let o = run(&fake, &CancelToken::new(), 0, 26, 2);
    let r = o.fact.value.unwrap();
    assert!(r.caveat.contains("cache"), "{}", r.caveat);
    assert!(r.caveat.contains("not prove"), "{}", r.caveat);

    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["identical"], true);
    assert_eq!(json["passes"], 2);
    assert!(json["pass_sha256"][0].as_str().unwrap().len() == 64);
    assert_eq!(json["media_label"], "clean reference disc");
}
