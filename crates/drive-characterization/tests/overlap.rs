use cd_extraction::{ReadOptions, BYTES_PER_SECTOR};
use drive_characterization::{
    choose_overlap_positions, run_overlap_test, OverlapPlan, OverlapPosition,
};
use drive_discovery::Evidence;
use mmc_transport::{CancelToken, FakeTransport, Reply, Sense, TransportError};

const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");

/// Deterministic audio: sector `n` is filled with a pattern that differs from its neighbours,
/// and within a sector every frame differs, so a shift of a few frames is visible.
fn audio(first_lba: u32, count: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(count as usize * BYTES_PER_SECTOR);
    for lba in first_lba..first_lba + count {
        for i in 0..BYTES_PER_SECTOR {
            out.push(((lba as usize * 31 + i * 7 + i / 251) % 256) as u8);
        }
    }
    out
}

fn plan(repeats: u32, positions: &[(u32, u32)]) -> OverlapPlan {
    OverlapPlan {
        positions: positions
            .iter()
            .map(|&(lba, seek_lba)| OverlapPosition { lba, seek_lba })
            .collect(),
        repeats,
    }
}

/// Queue a read of `count` sectors at `lba`, split into replies of `chunk` sectors, after
/// letting `tweak` alter the audio.
fn push_read(
    fake: &FakeTransport,
    lba: u32,
    count: u32,
    chunk: u32,
    tweak: impl FnOnce(&mut Vec<u8>),
) {
    let mut data = audio(lba, count);
    tweak(&mut data);
    for part in data.chunks(chunk as usize * BYTES_PER_SECTOR) {
        fake.push(Reply::Data(part.to_vec()));
    }
}

/// Queue the replies for one (position, repeat): overlap, chunk boundaries, after a seek.
fn push_repeat(fake: &FakeTransport, p: u32, seek: u32) {
    push_read(fake, p, 26, 26, |_| {});
    push_read(fake, p + 13, 26, 26, |_| {});
    push_read(fake, p, 52, 26, |_| {});
    push_read(fake, p, 52, 13, |_| {});
    push_read(fake, p, 26, 26, |_| {});
    push_read(fake, seek, 26, 26, |_| {});
    push_read(fake, p, 26, 26, |_| {});
}

fn run(
    fake: &FakeTransport,
    plan: &OverlapPlan,
    cancel: &CancelToken,
) -> drive_discovery::Evidenced<Option<drive_characterization::OverlapTestResult>> {
    run_overlap_test(
        fake,
        cancel,
        plan,
        &ReadOptions::default(),
        Some("clean reference disc"),
        &mut |_, _| {},
    )
}

fn lbas(fake: &FakeTransport) -> Vec<u32> {
    fake.executed_cdbs()
        .iter()
        .map(|c| u32::from_be_bytes(c.as_bytes()[2..6].try_into().unwrap()))
        .collect()
}

#[test]
fn one_repeat_reads_in_the_documented_order() {
    let fake = FakeTransport::new();
    push_repeat(&fake, 1000, 21_000);
    run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new());
    assert_eq!(
        lbas(&fake),
        vec![
            1000, 1013, // overlap: two reads offset by 13 sectors
            1000, 1026, // 52 sectors as two commands of 26...
            1000, 1013, 1026, 1039, // ...and as four commands of 13
            1000, 21_000, 1000, // before and after a seek away
        ]
    );
}

#[test]
fn a_consistent_drive_agrees_everywhere_and_the_count_is_exact() {
    let positions = [(1000, 21_000), (50_000, 70_000)];
    let fake = FakeTransport::new();
    for _ in 0..2 {
        for &(p, s) in &positions {
            push_repeat(&fake, p, s);
        }
    }
    let fact = run(&fake, &plan(2, &positions), &CancelToken::new());

    assert_eq!(fact.evidence, Evidence::Confirmed);
    let r = fact.value.unwrap();
    assert_eq!(r.compared, 3 * 2 * 2);
    assert_eq!(r.mismatched, 0);
    assert!(r.comparisons.iter().all(|c| c.matched));
    assert_eq!(r.media_label.as_deref(), Some("clean reference disc"));
    let kinds: std::collections::BTreeSet<_> =
        r.comparisons.iter().map(|c| c.kind.as_str()).collect();
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        vec!["after_seek", "chunk_boundaries", "overlap"]
    );
}

#[test]
fn a_difference_in_the_overlapping_sectors_is_located() {
    let fake = FakeTransport::new();
    push_read(&fake, 1000, 26, 26, |_| {});
    // The second read's first sector is LBA 1013, which the first read also covered.
    push_read(&fake, 1013, 26, 26, |d| d[3] ^= 0xFF);
    push_read(&fake, 1000, 52, 26, |_| {});
    push_read(&fake, 1000, 52, 13, |_| {});
    push_read(&fake, 1000, 26, 26, |_| {});
    push_read(&fake, 21_000, 26, 26, |_| {});
    push_read(&fake, 1000, 26, 26, |_| {});

    let r = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new())
        .value
        .unwrap();
    assert_eq!(r.mismatched, 1);
    let bad = r.comparisons.iter().find(|c| !c.matched).unwrap();
    assert_eq!(bad.kind, "overlap");
    assert_eq!(bad.first_mismatch_lba, Some(1013));
}

#[test]
fn a_difference_at_a_command_boundary_is_located_to_its_sector() {
    let fake = FakeTransport::new();
    push_read(&fake, 1000, 26, 26, |_| {});
    push_read(&fake, 1013, 26, 26, |_| {});
    push_read(&fake, 1000, 52, 26, |_| {});
    // In the 4 x 13 read, damage the first sector of the third command (LBA 1026).
    push_read(&fake, 1000, 52, 13, |d| {
        d[26 * BYTES_PER_SECTOR + 9] ^= 0xFF
    });
    push_read(&fake, 1000, 26, 26, |_| {});
    push_read(&fake, 21_000, 26, 26, |_| {});
    push_read(&fake, 1000, 26, 26, |_| {});

    let r = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new())
        .value
        .unwrap();
    let bad = r.comparisons.iter().find(|c| !c.matched).unwrap();
    assert_eq!(bad.kind, "chunk_boundaries");
    assert_eq!(bad.first_mismatch_lba, Some(1026));
}

#[test]
fn audio_that_is_merely_shifted_by_a_few_samples_is_reported_with_the_shift() {
    let fake = FakeTransport::new();
    push_read(&fake, 1000, 26, 26, |_| {});
    push_read(&fake, 1013, 26, 26, |_| {});
    push_read(&fake, 1000, 52, 26, |_| {});
    push_read(&fake, 1000, 52, 13, |_| {});
    push_read(&fake, 1000, 26, 26, |_| {});
    push_read(&fake, 21_000, 26, 26, |_| {});
    // After the seek the drive returns the same audio three frames (12 bytes) late.
    push_read(&fake, 1000, 26, 26, |d| {
        d.rotate_left(12);
        let n = d.len();
        for b in &mut d[n - 12..] {
            *b = 0xAA;
        }
    });

    let r = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new())
        .value
        .unwrap();
    let bad = r.comparisons.iter().find(|c| !c.matched).unwrap();
    assert_eq!(bad.kind, "after_seek");
    assert_eq!(bad.shift_frames, Some(3));
    assert!(
        r.notes.iter().any(|n| n.contains("shifted")),
        "{:?}",
        r.notes
    );
}

#[test]
fn a_read_error_makes_the_whole_test_unknown_and_says_which_comparison() {
    let fake = FakeTransport::new();
    push_read(&fake, 1000, 26, 26, |_| {});
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));
    let fact = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new());
    assert!(fact.value.is_none());
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("overlap"), "{}", fact.source);
    assert!(fact.source.contains("MEDIUM ERROR"), "{}", fact.source);
}

#[test]
fn a_timeout_makes_the_test_unknown() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    let fact = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new());
    assert!(fact.value.is_none());
    assert!(fact.source.contains("timed out"), "{}", fact.source);
}

#[test]
fn cancelling_makes_the_test_unknown() {
    let token = CancelToken::new();
    token.cancel();
    let fact = run(&FakeTransport::new(), &plan(1, &[(1000, 21_000)]), &token);
    assert!(fact.value.is_none());
    assert!(fact.source.contains("cancelled"), "{}", fact.source);
}

#[test]
fn an_empty_plan_is_refused() {
    let fact = run(&FakeTransport::new(), &plan(1, &[]), &CancelToken::new());
    assert!(fact.value.is_none());
    assert!(fact.source.contains("no positions"), "{}", fact.source);
    let fact = run(
        &FakeTransport::new(),
        &plan(0, &[(1000, 21_000)]),
        &CancelToken::new(),
    );
    assert!(fact.value.is_none());
}

#[test]
fn positions_are_spread_across_the_disc_with_a_distant_seek_target() {
    let positions = choose_overlap_positions(267_415, 0).unwrap();
    assert_eq!(positions.len(), 3);
    assert_eq!(positions[0].lba, 200);
    assert!(positions.windows(2).all(|w| w[0].lba < w[1].lba));
    for p in &positions {
        assert!(p.lba + 52 <= 267_415);
        assert!(p.seek_lba + 26 <= 267_415);
        assert!(p.seek_lba.abs_diff(p.lba) >= 10_000, "{p:?}");
    }
}

#[test]
fn a_disc_too_short_for_a_distant_seek_is_refused() {
    let err = choose_overlap_positions(5_000, 0).unwrap_err();
    assert!(err.contains("too short"), "{err}");
}

#[test]
fn the_result_serializes_with_each_comparison() {
    let fake = FakeTransport::new();
    push_repeat(&fake, 1000, 21_000);
    let r = run(&fake, &plan(1, &[(1000, 21_000)]), &CancelToken::new())
        .value
        .unwrap();
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["compared"], 3);
    assert_eq!(json["mismatched"], 0);
    assert_eq!(json["comparisons"][0]["kind"], "overlap");
    assert_eq!(json["comparisons"][0]["matched"], true);
    assert!(json["comparisons"][0]["first_mismatch_lba"].is_null());
}
