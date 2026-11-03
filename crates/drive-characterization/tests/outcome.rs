mod common;

use common::*;
use drive_characterization::{judge, Report};
use drive_discovery::{Evidence, Evidenced};
use mmc_transport::{Reply, Sense};

const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");

fn no_media() -> Sense {
    Sense::parse(NO_MEDIA).unwrap()
}

#[test]
fn a_clean_run_exits_zero_with_nothing_to_explain() {
    let verdict = judge(&healthy_report());
    assert_eq!(verdict.exit_code, 0);
    assert!(verdict.reasons.is_empty(), "{:?}", verdict.reasons);
}

#[test]
fn a_failed_command_is_a_finding_and_exits_one() {
    let report = Report::build(input_with(
        vec![
            Reply::Data(vec![]),
            Reply::Data(CAPACITY.to_vec()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        healthy_disc_replies(),
    ));
    let verdict = judge(&report);
    assert_eq!(verdict.exit_code, 1);
    assert!(
        verdict
            .reasons
            .iter()
            .any(|r| r.contains("GET CONFIGURATION")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn an_empty_tray_exits_three_with_no_readable_disc() {
    let report = Report::build(input_with(
        vec![
            Reply::CheckCondition(no_media()),
            Reply::Data(PAGE_2A.to_vec()),
            Reply::Data(CONFIG.to_vec()),
        ],
        vec![
            Reply::CheckCondition(no_media()),
            Reply::CheckCondition(no_media()),
        ],
    ));
    let verdict = judge(&report);
    assert_eq!(verdict.exit_code, 3);
    assert!(
        verdict
            .reasons
            .iter()
            .any(|r| r.contains("no readable disc")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn an_unreadable_disc_exits_three_even_though_media_is_present() {
    let report = Report::build(input_with(
        healthy_capability_replies(),
        vec![
            Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()),
            Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()),
        ],
    ));
    let verdict = judge(&report);
    assert_eq!(verdict.exit_code, 3);
    assert!(
        verdict
            .reasons
            .iter()
            .any(|r| r.contains("table of contents")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn a_repeat_read_that_differs_is_a_finding() {
    let mut input = healthy_input();
    input.repeat_read = Some(repeat_fact(Some(30)));
    let verdict = judge(&Report::build(input));
    assert_eq!(verdict.exit_code, 1);
    assert!(
        verdict.reasons.iter().any(|r| r.contains("repeat read")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn identical_repeat_reads_do_not_change_the_exit_code() {
    let mut input = healthy_input();
    input.repeat_read = Some(repeat_fact(None));
    assert_eq!(judge(&Report::build(input)).exit_code, 0);
}

#[test]
fn a_requested_test_that_could_not_finish_is_a_finding() {
    let mut input = healthy_input();
    input.repeat_read = Some(Evidenced::new(
        None,
        Evidence::Unknown,
        "repeat read could not be completed: pass 2 of 3 failed: example",
    ));
    let verdict = judge(&Report::build(input));
    assert_eq!(verdict.exit_code, 1);
    assert!(
        verdict
            .reasons
            .iter()
            .any(|r| r.contains("could not be completed")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn overlapping_reads_that_disagree_are_a_finding() {
    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(2));
    let verdict = judge(&Report::build(input));
    assert_eq!(verdict.exit_code, 1);
    assert!(
        verdict.reasons.iter().any(|r| r.contains("2 of 9")),
        "{:?}",
        verdict.reasons
    );
}

#[test]
fn a_cache_test_with_no_effect_is_a_result_not_a_failure() {
    let mut input = healthy_input();
    input.cache_test = Some(cache_fact(false));
    assert_eq!(judge(&Report::build(input)).exit_code, 0);
}

#[test]
fn a_cache_test_that_could_not_run_is_a_finding() {
    let mut input = healthy_input();
    input.cache_test = Some(Evidenced::new(
        None,
        Evidence::Unknown,
        "the cache test could not be completed: trial 1 failed while flushing: example",
    ));
    assert_eq!(judge(&Report::build(input)).exit_code, 1);
}

#[test]
fn a_drive_that_refuses_edge_reads_is_normal_and_exits_zero() {
    let mut input = healthy_input();
    input.pregap_probe = Some(cd_extraction::EdgeRead::Rejected {
        key_name: "ILLEGAL REQUEST".into(),
        asc: 0x21,
        ascq: 0,
    });
    input.lead_out_probe = input.pregap_probe.clone();
    assert_eq!(judge(&Report::build(input)).exit_code, 0);
}

#[test]
fn cancellation_wins_over_everything_and_marks_the_report_partial() {
    let mut input = healthy_input();
    input.cancelled = true;
    let report = Report::build(input);
    assert_eq!(report.run_status, "cancelled");
    let verdict = judge(&report);
    assert_eq!(verdict.exit_code, 130);
    assert!(
        verdict.reasons.iter().any(|r| r.contains("cancelled")),
        "{:?}",
        verdict.reasons
    );

    // Even with an empty tray and a failed command, a cancelled run is still 130.
    let mut input = input_with(
        vec![Reply::CheckCondition(no_media())],
        vec![Reply::CheckCondition(no_media())],
    );
    input.cancelled = true;
    assert_eq!(judge(&Report::build(input)).exit_code, 130);
}

#[test]
fn an_uncancelled_report_says_completed() {
    assert_eq!(healthy_report().run_status, "completed");
}

#[test]
fn a_missing_disc_outranks_other_findings() {
    let report = Report::build(input_with(
        vec![
            Reply::CheckCondition(no_media()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        vec![
            Reply::CheckCondition(no_media()),
            Reply::CheckCondition(no_media()),
        ],
    ));
    assert_eq!(judge(&report).exit_code, 3);
}
