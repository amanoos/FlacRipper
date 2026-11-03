use cd_extraction::C2Outcome;
use drive_characterization::{
    assess_accurate_stream, assess_c2, OverlapComparison, OverlapTestResult,
};
use drive_discovery::{probe_capabilities, Capabilities, Evidence};
use mmc_transport::{CancelToken, FakeTransport, Reply};

const CONFIG: &[u8] =
    include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
const PAGE_2A: &[u8] = include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");
const CAPACITY: &[u8] = &[0x00, 0x00, 0xAF, 0xC7, 0x00, 0x00, 0x08, 0x00];

/// Index of the CD Read feature's flag byte in CONFIG (8 header + 12 + 12 + 4 descriptor header).
const CD_READ_FLAGS: usize = 36;
/// Index of byte 5 of the page 2A data (8-byte mode header, then the page).
const PAGE_BYTE_5: usize = 8 + 5;

fn caps_from(config: Option<Vec<u8>>, page: Option<Vec<u8>>) -> Capabilities {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::Data(CAPACITY.to_vec()));
    match config {
        Some(c) => fake.push(Reply::Data(c)),
        None => fake.push(Reply::Data(vec![1, 2, 3])), // unparseable
    }
    match page {
        Some(p) => fake.push(Reply::Data(p)),
        None => fake.push(Reply::Data(vec![1, 2, 3])),
    }
    probe_capabilities(&fake, &CancelToken::new())
}

fn healthy() -> Capabilities {
    caps_from(Some(CONFIG.to_vec()), Some(PAGE_2A.to_vec()))
}

fn delivered(bits: u64) -> C2Outcome {
    C2Outcome::Delivered {
        sectors: 24,
        c2_error_bits_set: bits,
        bytes_per_sector: 2646,
    }
}

// ---- C2 ---------------------------------------------------------------------------------

#[test]
fn clean_delivery_shows_c2_is_returned_but_reliability_stays_unknown() {
    let fact = assess_c2(&healthy(), Some(&delivered(0)));

    assert_eq!(fact.evidence, Evidence::Unknown);
    let a = fact.value.expect("assessment");
    assert_eq!(a.reliability, "unknown");
    assert_eq!(a.advertised_cd_read_feature, Some(true));
    assert_eq!(a.advertised_mode_page, Some(true));
    assert_eq!(a.advertised_consistent, Some(true));
    let probe = a.probe.expect("probe recorded");
    assert_eq!(probe.outcome, "delivered");
    assert_eq!(probe.c2_error_bits_set, Some(0));
    assert!(
        a.notes.iter().any(|n| n.contains("clean disc")),
        "{:?}",
        a.notes
    );
    assert!(
        a.recommendation.contains("sole basis"),
        "{}",
        a.recommendation
    );
}

#[test]
fn without_a_probe_the_assessment_says_so() {
    let fact = assess_c2(&healthy(), None);
    assert_eq!(fact.evidence, Evidence::Unknown);
    let a = fact.value.unwrap();
    assert!(a.probe.is_none());
    assert_eq!(a.reliability, "unknown");
}

#[test]
fn a_drive_that_rejects_the_c2_request_disproves_usable_c2() {
    let rejected = C2Outcome::Rejected {
        key_name: "ILLEGAL REQUEST".into(),
        asc: 0x24,
        ascq: 0,
    };
    let fact = assess_c2(&healthy(), Some(&rejected));
    assert_eq!(fact.evidence, Evidence::Disproven);
    let a = fact.value.unwrap();
    assert_eq!(a.probe.unwrap().outcome, "rejected");
    assert!(fact.source.contains("rejected"), "{}", fact.source);
}

#[test]
fn a_drive_that_ignores_the_c2_request_disproves_usable_c2() {
    let ignored = C2Outcome::Ignored {
        bytes_per_sector: 2352,
    };
    let fact = assess_c2(&healthy(), Some(&ignored));
    assert_eq!(fact.evidence, Evidence::Disproven);
    assert_eq!(fact.value.unwrap().probe.unwrap().outcome, "ignored");
}

#[test]
fn a_failed_probe_proves_nothing_either_way() {
    let fact = assess_c2(
        &healthy(),
        Some(&C2Outcome::Failed("command timed out".into())),
    );
    assert_eq!(fact.evidence, Evidence::Unknown);
    let probe = fact.value.unwrap().probe.unwrap();
    assert_eq!(probe.outcome, "failed");
    assert_eq!(probe.detail.as_deref(), Some("command timed out"));
}

#[test]
fn c2_bits_on_a_disc_believed_clean_are_reported_not_trusted() {
    let fact = assess_c2(&healthy(), Some(&delivered(17)));
    assert_eq!(fact.evidence, Evidence::Unknown);
    let a = fact.value.unwrap();
    assert_eq!(a.probe.as_ref().unwrap().c2_error_bits_set, Some(17));
    assert!(
        a.notes
            .iter()
            .any(|n| n.contains("17") && n.contains("do not trust")),
        "{:?}",
        a.notes
    );
}

#[test]
fn disagreeing_advertisements_are_called_out() {
    let mut config = CONFIG.to_vec();
    config[CD_READ_FLAGS] &= !0x02; // CD Read feature: C2 flags cleared
    let a = assess_c2(&caps_from(Some(config), Some(PAGE_2A.to_vec())), None)
        .value
        .unwrap();
    assert_eq!(a.advertised_cd_read_feature, Some(false));
    assert_eq!(a.advertised_mode_page, Some(true));
    assert_eq!(a.advertised_consistent, Some(false));
    assert!(
        a.notes.iter().any(|n| n.contains("disagree")),
        "{:?}",
        a.notes
    );
}

#[test]
fn unreadable_capabilities_leave_the_advertised_bits_unknown_not_false() {
    let a = assess_c2(&caps_from(None, None), None).value.unwrap();
    assert_eq!(a.advertised_cd_read_feature, None);
    assert_eq!(a.advertised_mode_page, None);
    assert_eq!(a.advertised_consistent, None);
}

#[test]
fn c2_reliability_is_never_confirmed_whatever_the_inputs() {
    let outcomes: Vec<Option<C2Outcome>> = vec![
        None,
        Some(delivered(0)),
        Some(delivered(5)),
        Some(C2Outcome::Failed("x".into())),
        Some(C2Outcome::Ignored {
            bytes_per_sector: 2352,
        }),
        Some(C2Outcome::Rejected {
            key_name: "k".into(),
            asc: 1,
            ascq: 2,
        }),
    ];
    let configs = [Some(CONFIG.to_vec()), None];
    let pages = [Some(PAGE_2A.to_vec()), None];
    for outcome in &outcomes {
        for config in &configs {
            for page in &pages {
                let fact = assess_c2(&caps_from(config.clone(), page.clone()), outcome.as_ref());
                assert_ne!(fact.evidence, Evidence::Confirmed);
                assert_eq!(fact.value.unwrap().reliability, "unknown");
            }
        }
    }
}

#[test]
fn the_c2_assessment_serializes_with_plain_fields() {
    let fact = assess_c2(&healthy(), Some(&delivered(0)));
    let json = serde_json::to_value(fact.value.unwrap()).unwrap();
    assert_eq!(json["reliability"], "unknown");
    assert_eq!(json["probe"]["outcome"], "delivered");
    assert_eq!(json["advertised_consistent"], true);
    assert!(json["notes"].is_array());
}

// ---- Accurate Stream --------------------------------------------------------------------

#[test]
fn accurate_stream_is_advertised_but_not_demonstrated() {
    let fact = assess_accurate_stream(&healthy(), None);
    assert_eq!(fact.evidence, Evidence::Unknown);
    let a = fact.value.unwrap();
    assert_eq!(a.advertised, Some(true));
    assert!(!a.tested);
    assert_eq!(a.conclusion, "not demonstrated");
    assert!(a.reason.contains("overlap"), "{}", a.reason);
}

#[test]
fn a_drive_that_does_not_advertise_it_is_recorded_as_such_without_a_verdict() {
    let mut page = PAGE_2A.to_vec();
    page[PAGE_BYTE_5] &= !0x02;
    let fact = assess_accurate_stream(&caps_from(Some(CONFIG.to_vec()), Some(page)), None);
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert_eq!(fact.value.unwrap().advertised, Some(false));
}

#[test]
fn an_unreadable_mode_page_leaves_the_advertisement_unknown() {
    let fact = assess_accurate_stream(&caps_from(Some(CONFIG.to_vec()), None), None);
    assert_eq!(fact.value.unwrap().advertised, None);
}

#[test]
fn accurate_stream_is_never_confirmed_without_a_test() {
    for page in [Some(PAGE_2A.to_vec()), None] {
        let fact = assess_accurate_stream(&caps_from(Some(CONFIG.to_vec()), page), None);
        assert_ne!(fact.evidence, Evidence::Confirmed);
        assert_eq!(fact.value.unwrap().conclusion, "not demonstrated");
    }
}

fn overlap_result(mismatched: u32) -> OverlapTestResult {
    let comparisons: Vec<OverlapComparison> = (0..9)
        .map(|i| OverlapComparison {
            kind: "after_seek".into(),
            position_lba: 1000 + i,
            first_lba: 1000 + i,
            sectors: 26,
            matched: i >= mismatched,
            first_mismatch_lba: (i < mismatched).then_some(1000 + i),
            shift_frames: None,
        })
        .collect();
    OverlapTestResult {
        compared: comparisons.len() as u32,
        mismatched,
        comparisons,
        repeats: 3,
        media_label: None,
        notes: vec![],
    }
}

#[test]
fn agreement_at_every_tested_boundary_is_consistent_with_an_accurate_stream_but_not_proof() {
    let fact = assess_accurate_stream(&healthy(), Some(&overlap_result(0)));
    assert_eq!(
        fact.evidence,
        Evidence::Unknown,
        "agreement cannot prove it"
    );
    let a = fact.value.unwrap();
    assert!(a.tested);
    assert!(a.conclusion.contains("no disagreement"), "{}", a.conclusion);
    assert!(a.conclusion.contains("9 comparisons"), "{}", a.conclusion);
    assert!(a.reason.contains("does not prove"), "{}", a.reason);
}

#[test]
fn a_single_disagreement_disproves_a_sample_exact_stream() {
    let fact = assess_accurate_stream(&healthy(), Some(&overlap_result(1)));
    assert_eq!(fact.evidence, Evidence::Disproven);
    let a = fact.value.unwrap();
    assert!(a.tested);
    assert!(a.conclusion.contains("disproven"), "{}", a.conclusion);
    assert!(a.conclusion.contains("1 of 9"), "{}", a.conclusion);
    // The drive still advertises it; that claim is recorded, not hidden.
    assert_eq!(a.advertised, Some(true));
}

#[test]
fn accurate_stream_is_never_confirmed_even_with_a_perfect_overlap_result() {
    for mismatched in [0, 1, 9] {
        let fact = assess_accurate_stream(&healthy(), Some(&overlap_result(mismatched)));
        assert_ne!(
            fact.evidence,
            Evidence::Confirmed,
            "{mismatched} mismatches"
        );
    }
}
