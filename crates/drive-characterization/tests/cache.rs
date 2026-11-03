use std::time::Duration;

use cd_extraction::{ReadOptions, BYTES_PER_SECTOR};
use drive_characterization::{
    assess_cache, choose_cache_regions, run_cache_test, CachePlan, CacheTrial, CacheVerdict,
};
use drive_discovery::Evidence;
use mmc_transport::{CancelToken, Cdb, FakeTransport, Reply, Sense, TransportError};

const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");

fn trial(cold_ms: f64, rewarm_ms: f64) -> CacheTrial {
    CacheTrial {
        cold_ms,
        rewarm_ms,
        data_matched: true,
    }
}

// ---- the decision, from timings alone ---------------------------------------------------

#[test]
fn a_large_speedup_on_every_trial_means_a_cache_was_detected_with_high_confidence() {
    let a = assess_cache(&[trial(120.0, 6.0); 5]);
    assert_eq!(a.verdict, CacheVerdict::CacheDetected);
    assert_eq!((a.cached_trials, a.trials), (5, 5));
    assert_eq!(a.confidence, "high");
    assert_eq!(a.median_speedup, Some(20.0));
}

#[test]
fn three_of_five_trials_is_a_detection_but_only_with_medium_confidence() {
    let mut trials = vec![trial(120.0, 6.0); 3];
    trials.extend([trial(100.0, 98.0); 2]);
    let a = assess_cache(&trials);
    assert_eq!(a.verdict, CacheVerdict::CacheDetected);
    assert_eq!(a.confidence, "medium");
}

#[test]
fn two_of_five_is_inconclusive() {
    let mut trials = vec![trial(120.0, 6.0); 2];
    trials.extend([trial(100.0, 98.0); 3]);
    let a = assess_cache(&trials);
    assert_eq!(a.verdict, CacheVerdict::Inconclusive);
    assert_eq!(a.cached_trials, 2);
}

#[test]
fn no_speedup_at_all_is_no_effect_observed_not_no_cache() {
    let a = assess_cache(&[trial(100.0, 98.0); 5]);
    assert_eq!(a.verdict, CacheVerdict::NoEffectObserved);
    assert_eq!(a.cached_trials, 0);
}

#[test]
fn a_rewarm_that_is_slower_never_counts() {
    let a = assess_cache(&[trial(50.0, 90.0); 5]);
    assert_eq!(a.verdict, CacheVerdict::NoEffectObserved);
}

#[test]
fn a_tiny_absolute_difference_is_noise_even_when_the_ratio_is_large() {
    let a = assess_cache(&[trial(4.0, 1.0); 5]);
    assert_eq!(a.verdict, CacheVerdict::NoEffectObserved);
}

#[test]
fn too_few_trials_cannot_decide_anything() {
    let a = assess_cache(&[trial(120.0, 6.0); 2]);
    assert_eq!(a.verdict, CacheVerdict::Inconclusive);
    assert_eq!(assess_cache(&[]).verdict, CacheVerdict::Inconclusive);
}

#[test]
fn a_speedup_that_seek_time_alone_can_explain_is_not_counted_as_a_cache() {
    // Measured on the reference DUD1N with the first version of this test: re-reads took
    // 110-230 ms (disc speed, not buffer speed) and were only 2.5x-3.8x faster than reads that
    // included a long seek. That is not a cache.
    let measured = [
        trial(564.2, 229.7),
        trial(564.9, 229.7),
        trial(613.6, 163.1),
        trial(350.9, 120.7),
        trial(337.4, 110.1),
    ];
    let a = assess_cache(&measured);
    assert_eq!(a.verdict, CacheVerdict::NoEffectObserved);
    assert_eq!(a.cached_trials, 0);
}

#[test]
fn a_gain_under_twenty_milliseconds_is_not_counted_even_at_a_high_ratio() {
    // 20 ms down to 2 ms is 10x, but the 18 ms gain is under the 20 ms margin.
    let a = assess_cache(&[trial(20.0, 2.0); 5]);
    assert_eq!(a.verdict, CacheVerdict::NoEffectObserved);
}

// ---- choosing where to read -------------------------------------------------------------

#[test]
fn the_flush_region_sits_just_after_the_target_so_head_travel_stays_comparable() {
    let plan = choose_cache_regions(267_415, 200).unwrap();
    assert_eq!(plan.target_lba, 200);
    assert_eq!(plan.target_sectors, 52);
    assert_eq!(plan.flush_sectors, 2_500);
    assert_eq!(plan.flush_lba, 200 + 52 + 200);
    assert!(plan.flush_lba + plan.flush_sectors <= 267_415);
    assert_eq!(plan.trials, 5);
}

#[test]
fn a_target_near_the_end_flushes_just_before_it() {
    let plan = choose_cache_regions(267_415, 267_000).unwrap();
    assert_eq!(plan.flush_lba, 267_000 - 200 - 2_500);
    assert!(plan.flush_lba + plan.flush_sectors <= plan.target_lba);
    assert!(plan.target_lba + plan.target_sectors <= 267_415);
}

#[test]
fn the_flush_never_overlaps_the_target() {
    for target in [0, 200, 100_000, 264_000, 267_000] {
        let plan = choose_cache_regions(267_415, target).unwrap();
        let flush_end = plan.flush_lba + plan.flush_sectors;
        let target_end = plan.target_lba + plan.target_sectors;
        assert!(
            flush_end <= plan.target_lba || plan.flush_lba >= target_end,
            "target {target}"
        );
        assert!(flush_end <= 267_415);
    }
}

#[test]
fn a_disc_too_short_for_the_target_and_a_flush_region_is_refused() {
    let err = choose_cache_regions(2_000, 100).unwrap_err();
    assert!(err.contains("too short"), "{err}");
}

// ---- running it against a simulated drive ------------------------------------------------

fn audio(first_lba: u32, count: u32) -> Vec<u8> {
    (first_lba..first_lba + count)
        .flat_map(|lba| vec![(lba % 251) as u8; BYTES_PER_SECTOR])
        .collect()
}

fn small_plan() -> CachePlan {
    CachePlan {
        target_lba: 100,
        target_sectors: 52,
        flush_lba: 5_000,
        flush_sectors: 52,
        trials: 3,
    }
}

/// Queue one read of `sectors` sectors as 26-sector replies, each answering after `delay`.
fn push_read(fake: &FakeTransport, lba: u32, sectors: u32, delay: Duration, tweak: bool) {
    let mut data = audio(lba, sectors);
    if tweak {
        data[3] ^= 0xFF;
    }
    for chunk in data.chunks(26 * BYTES_PER_SECTOR) {
        if delay.is_zero() {
            fake.push(Reply::Data(chunk.to_vec()));
        } else {
            fake.push(Reply::Slow {
                delay,
                data: chunk.to_vec(),
            });
        }
    }
}

/// One trial: prime the target, re-read it at once (`warm`), flush, re-read it (`cold`).
fn push_trial(
    fake: &FakeTransport,
    plan: &CachePlan,
    warm: Duration,
    cold: Duration,
    tweak_warm: bool,
) {
    let (t, ts) = (plan.target_lba, plan.target_sectors);
    push_read(fake, t, ts, Duration::ZERO, false);
    push_read(fake, t, ts, warm, tweak_warm);
    push_read(
        fake,
        plan.flush_lba,
        plan.flush_sectors,
        Duration::ZERO,
        false,
    );
    push_read(fake, t, ts, cold, false);
}

/// A drive whose immediate re-read is fast but whose re-read after a flush is slow.
fn caching_drive(plan: &CachePlan) -> FakeTransport {
    let fake = FakeTransport::new();
    for _ in 0..plan.trials {
        push_trial(
            &fake,
            plan,
            Duration::ZERO,
            // Two chunks of 150 ms: wide enough that a scheduling hiccup of tens of
            // milliseconds on a busy test machine cannot flip the 4x / 20 ms decision.
            Duration::from_millis(150),
            false,
        );
    }
    fake
}

fn run(
    fake: &FakeTransport,
    plan: &CachePlan,
    cancel: &CancelToken,
) -> drive_discovery::Evidenced<Option<drive_characterization::CacheTestResult>> {
    run_cache_test(
        fake,
        cancel,
        plan,
        &ReadOptions::default(),
        Some("clean reference disc"),
        &mut |_, _| {},
    )
}

#[test]
fn each_trial_primes_re_reads_flushes_and_re_reads_again() {
    let plan = small_plan();
    let fake = caching_drive(&plan);
    run(&fake, &plan, &CancelToken::new());

    let lbas: Vec<u32> = fake
        .executed_cdbs()
        .iter()
        .map(|cdb| u32::from_be_bytes(cdb.as_bytes()[2..6].try_into().unwrap()))
        .collect();
    // prime (2 commands), immediate re-read (2), flush (2), re-read after the flush (2).
    assert_eq!(&lbas[..8], &[100, 126, 100, 126, 5_000, 5_026, 100, 126]);
    assert_eq!(lbas.len(), 3 * 8);
    assert!(fake
        .executed_cdbs()
        .iter()
        .all(|c| c.opcode() == Cdb::read_cd(0, 1, false).opcode()));
}

#[test]
fn a_simulated_caching_drive_is_detected_and_reported_as_confirmed() {
    let plan = small_plan();
    let fact = run(&caching_drive(&plan), &plan, &CancelToken::new());

    assert_eq!(fact.evidence, Evidence::Confirmed);
    let result = fact.value.unwrap();
    assert_eq!(result.verdict, CacheVerdict::CacheDetected);
    assert_eq!(result.cached_trials, 3);
    assert_eq!(result.trials.len(), 3);
    assert!(result.trials.iter().all(|t| t.cold_ms > t.rewarm_ms));
    assert!(result.trials.iter().all(|t| t.data_matched));
    assert_eq!(result.media_label.as_deref(), Some("clean reference disc"));
    assert!(result.median_speedup.unwrap() > 4.0);
}

#[test]
fn a_drive_with_no_speedup_stays_unknown_and_keeps_its_timings() {
    let plan = small_plan();
    let fake = FakeTransport::new();
    for _ in 0..plan.trials {
        push_trial(
            &fake,
            &plan,
            Duration::from_millis(20),
            Duration::from_millis(20),
            false,
        );
    }
    let fact = run(&fake, &plan, &CancelToken::new());

    assert_eq!(fact.evidence, Evidence::Unknown);
    let result = fact.value.expect("the measurements are kept");
    assert_eq!(result.verdict, CacheVerdict::NoEffectObserved);
    assert_eq!(result.cached_trials, 0);
    assert!(fact.source.contains("does not prove"), "{}", fact.source);
    assert!(result
        .trials
        .iter()
        .all(|t| t.cold_ms > 0.0 && t.rewarm_ms > 0.0));
}

#[test]
fn a_re_read_that_returns_different_audio_is_flagged() {
    let plan = small_plan();
    let fake = FakeTransport::new();
    for _ in 0..plan.trials {
        push_trial(&fake, &plan, Duration::ZERO, Duration::ZERO, true);
    }
    let result = run(&fake, &plan, &CancelToken::new()).value.unwrap();
    assert!(result.trials.iter().all(|t| !t.data_matched));
    assert!(
        result.notes.iter().any(|n| n.contains("differ")),
        "{:?}",
        result.notes
    );
}

#[test]
fn a_read_error_makes_the_whole_test_unknown_and_says_where() {
    let plan = small_plan();
    let fake = FakeTransport::new();
    push_read(
        &fake,
        plan.target_lba,
        plan.target_sectors,
        Duration::ZERO,
        false,
    );
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));
    let fact = run(&fake, &plan, &CancelToken::new());

    assert!(fact.value.is_none());
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("trial 1"), "{}", fact.source);
    assert!(fact.source.contains("MEDIUM ERROR"), "{}", fact.source);
}

#[test]
fn a_timeout_makes_the_test_unknown() {
    let plan = small_plan();
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    let fact = run(&fake, &plan, &CancelToken::new());
    assert!(fact.value.is_none());
    assert!(fact.source.contains("timed out"), "{}", fact.source);
}

#[test]
fn cancelling_makes_the_test_unknown() {
    let token = CancelToken::new();
    token.cancel();
    let fact = run(&FakeTransport::new(), &small_plan(), &token);
    assert!(fact.value.is_none());
    assert!(fact.source.contains("cancelled"), "{}", fact.source);
}

#[test]
fn fewer_than_three_trials_is_refused_up_front() {
    let plan = CachePlan {
        trials: 2,
        ..small_plan()
    };
    let fact = run(&FakeTransport::new(), &plan, &CancelToken::new());
    assert!(fact.value.is_none());
    assert!(fact.source.contains("at least 3"), "{}", fact.source);
}

#[test]
fn the_result_serializes_with_raw_timings_and_a_plain_verdict() {
    let plan = small_plan();
    let fact = run(&caching_drive(&plan), &plan, &CancelToken::new());
    let json = serde_json::to_value(fact.value.unwrap()).unwrap();
    assert_eq!(json["verdict"], "cache_detected");
    assert!(json["trials"][0]["cold_ms"].is_f64());
    assert_eq!(json["target_lba"], 100);
    assert!(json["notes"].is_array());
}

#[test]
fn a_mismatch_records_the_first_differing_lba_in_the_trial_and_the_notes() {
    let plan = small_plan();
    let fake = FakeTransport::new();
    for _ in 0..plan.trials {
        push_trial(&fake, &plan, Duration::ZERO, Duration::ZERO, true);
    }
    let result = run(&fake, &plan, &CancelToken::new()).value.unwrap();
    // The fake flips one byte in the first sector of the target (LBA 100).
    assert!(result
        .trials
        .iter()
        .all(|t| t.first_mismatch_lba == Some(100)));
    assert!(
        result.notes.iter().any(|n| n.contains("LBA 100")),
        "{:?}",
        result.notes
    );
}

#[test]
fn matching_trials_record_no_mismatch_location() {
    let plan = small_plan();
    let result = run(&caching_drive(&plan), &plan, &CancelToken::new())
        .value
        .unwrap();
    assert!(result.trials.iter().all(|t| t.first_mismatch_lba.is_none()));
}
