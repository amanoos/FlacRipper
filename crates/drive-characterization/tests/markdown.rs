mod common;

use common::*;
use drive_characterization::{render_markdown, Report};
use mmc_transport::{Reply, Sense};

#[test]
fn healthy_report_matches_the_golden_file() {
    assert_golden("report_healthy.md", &render_markdown(&healthy_report()));
}

#[test]
fn degraded_report_matches_the_golden_file() {
    let report = Report::build(input_with(
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
        ],
    ));
    assert_golden("report_degraded.md", &render_markdown(&report));
}

#[test]
fn firmware_revision_and_windows_driver_are_never_conflated() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("firmware revision (SCSI INQUIRY)"), "{md}");
    assert!(md.contains("Windows driver"), "{md}");
    assert!(md.contains("separate from the firmware revision"), "{md}");
}

#[test]
fn no_capability_is_called_confirmed_when_nothing_was_tested() {
    let md = render_markdown(&healthy_report()).to_lowercase();
    assert!(!md.contains("confirmed"), "{md}");
    assert!(md.contains("no behaviour test has run"), "{md}");
}

#[test]
fn the_untested_list_is_part_of_the_report() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("## Not tested"), "{md}");
    for id in [
        "audio_cache",
        "c2_reliability",
        "accurate_stream",
        "read_offset",
    ] {
        assert!(md.contains(id), "{id} missing: {md}");
    }
}

#[test]
fn failed_commands_and_unknown_facts_show_their_reasons() {
    let report = Report::build(input_with(
        vec![
            Reply::Data(vec![]),
            Reply::Data(CAPACITY.to_vec()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        healthy_disc_replies(),
    ));
    let md = render_markdown(&report);
    assert!(
        md.contains("unknown (GET CONFIGURATION failed: ILLEGAL REQUEST"),
        "{md}"
    );
    assert!(md.contains("## Commands that failed"), "{md}");
}

fn degraded_report() -> Report {
    Report::build(input_with(
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
        ],
    ))
}

#[test]
fn the_summary_names_what_could_not_be_read_instead_of_claiming_it_was() {
    let md = render_markdown(&degraded_report());
    assert!(
        md.contains("Could not be read: advertised features, table of contents"),
        "{md}"
    );
    assert!(
        md.contains("Read from the drive or Windows: drive identity, Windows driver, CD capabilities, media state"),
        "{md}"
    );
    assert!(!md.contains("table of contents were read"), "{md}");
}

#[test]
fn a_fully_readable_drive_lists_everything_as_read_and_nothing_as_unreadable() {
    let md = render_markdown(&healthy_report());
    assert!(
        md.contains("Read from the drive or Windows: drive identity, Windows driver, advertised features, CD capabilities, media state, table of contents"),
        "{md}"
    );
    assert!(!md.contains("Could not be read"), "{md}");
}

#[test]
fn identical_repeat_reads_are_described_with_their_limits() {
    let report = Report::build(input_with_repeat(repeat_fact(None)));
    let md = render_markdown(&report);
    assert!(md.contains("## Repeat-read consistency"), "{md}");
    assert!(md.contains("identical across 2 passes"), "{md}");
    assert!(md.contains("cache"), "{md}");
    assert_golden("report_with_repeat_read.md", &md);
}

#[test]
fn differing_repeat_reads_name_the_sectors() {
    let report = Report::build(input_with_repeat(repeat_fact(Some(30))));
    let md = render_markdown(&report);
    assert!(
        md.contains("1 sector(s) differ from the first pass"),
        "{md}"
    );
    assert!(md.contains("LBA 30"), "{md}");
}

#[test]
fn a_report_without_a_repeat_read_has_no_such_section() {
    let md = render_markdown(&healthy_report());
    assert!(!md.contains("## Repeat-read consistency"), "{md}");
}

#[test]
fn the_offset_section_states_it_is_a_database_value_for_the_model() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("## Read offset (database lookup)"), "{md}");
    assert!(md.contains("Correction offset: +6 samples"), "{md}");
    assert!(md.contains("6 submission(s), 100% agree"), "{md}");
    assert!(md.contains("Validated for this physical drive: no"), "{md}");
    assert!(md.contains("not been measured"), "{md}");
}

#[test]
fn a_detected_cache_matches_its_golden_file_and_lists_every_trial() {
    let md = render_markdown(&Report::build(input_with_cache(cache_fact(true))));
    assert!(md.contains("## Audio cache"), "{md}");
    assert!(
        md.contains("cache detected (confidence: high, 3 of 3 trials"),
        "{md}"
    );
    assert!(
        md.contains("| 3 | 120.0 | 6.0 | 20.0x | yes | yes |"),
        "{md}"
    );
    assert_golden("report_with_cache_detected.md", &md);
}

#[test]
fn no_effect_is_described_as_not_proving_the_absence_of_a_cache() {
    let md = render_markdown(&Report::build(input_with_cache(cache_fact(false))));
    assert!(md.contains("no speed-up observed"), "{md}");
    assert!(md.contains("does not prove"), "{md}");
    assert!(md.contains("Evidence: unknown"), "{md}");
}

#[test]
fn a_report_without_a_cache_test_has_no_audio_cache_section() {
    assert!(!render_markdown(&healthy_report()).contains("## Audio cache"));
}

#[test]
fn the_c2_section_separates_what_is_advertised_from_what_is_unknown() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("## C2 error pointers"), "{md}");
    assert!(
        md.contains("Advertised by the CD Read feature: yes"),
        "{md}"
    );
    assert!(md.contains("Advertised by mode page 0x2A: yes"), "{md}");
    assert!(md.contains("Reliability: unknown"), "{md}");
    assert!(md.contains("sole basis"), "{md}");
}

#[test]
fn the_accurate_stream_section_says_not_demonstrated() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("## Accurate Stream"), "{md}");
    assert!(md.contains("Advertised by the drive: yes"), "{md}");
    assert!(md.contains("Conclusion: not demonstrated"), "{md}");
    assert!(md.contains("overlapping-read"), "{md}");
}

#[test]
fn an_overlap_result_has_its_own_section_with_the_counts() {
    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(0));
    let md = render_markdown(&Report::build(input));
    assert!(md.contains("## Boundary and overlap reads"), "{md}");
    assert!(md.contains("9 comparisons: 0 disagreed"), "{md}");
    assert!(md.contains("does not prove"), "{md}");
    assert!(md.contains("Tested: yes"), "{md}");
}

#[test]
fn disagreements_are_listed_with_their_kind_location_and_shift() {
    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(2));
    let md = render_markdown(&Report::build(input));
    assert!(md.contains("9 comparisons: 2 disagreed"), "{md}");
    assert!(
        md.contains("| overlap | 1000 | 1013 | shifted by 3 frame(s) |"),
        "{md}"
    );
    assert!(
        md.contains("Conclusion: disproven at the tested positions"),
        "{md}"
    );
}

#[test]
fn a_report_without_an_overlap_test_has_no_such_section() {
    assert!(!render_markdown(&healthy_report()).contains("## Boundary and overlap reads"));
}

#[test]
fn the_edge_sections_say_not_run_when_the_probes_did_not_run() {
    let md = render_markdown(&healthy_report());
    assert!(md.contains("## Pregap and hidden track one audio"), "{md}");
    assert!(md.contains("## Lead-out overread"), "{md}");
    assert!(
        md.contains("not run (the pregap probe was not run)"),
        "{md}"
    );
    assert!(
        md.contains("not run (the lead-out probe was not run)"),
        "{md}"
    );
}

#[test]
fn edge_probe_results_are_described_with_what_they_mean() {
    let mut input = healthy_input();
    input.pregap_probe = Some(cd_extraction::EdgeRead::Delivered {
        sectors: 24,
        all_zero: true,
    });
    input.lead_out_probe = Some(cd_extraction::EdgeRead::Rejected {
        key_name: "ILLEGAL REQUEST".into(),
        asc: 0x21,
        ascq: 0,
    });
    let md = render_markdown(&Report::build(input));
    assert!(
        md.contains("- Read at LBA -150: delivered (24 sectors, silence)"),
        "{md}"
    );
    assert!(md.contains("- Hidden track one audio possible: no"), "{md}");
    assert!(
        md.contains("- Read at LBA 45000: rejected (ILLEGAL REQUEST, ASC/ASCQ 21/00)"),
        "{md}"
    );
    assert!(md.contains("positive read offset"), "{md}");
}

#[test]
fn a_cancelled_run_is_labelled_partial_in_the_header() {
    let mut input = healthy_input();
    input.cancelled = true;
    let md = render_markdown(&Report::build(input));
    assert!(
        md.contains("- **Run:** cancelled before it finished; this report is partial"),
        "{md}"
    );
}

#[test]
fn a_completed_run_says_completed() {
    assert!(render_markdown(&healthy_report()).contains("- **Run:** completed"));
}

#[test]
fn the_assessment_names_the_behaviour_tests_that_were_attempted() {
    let mut input = healthy_input();
    input.repeat_read = Some(repeat_fact(None));
    input.overlap_test = Some(overlap_fact(0));
    let text = render_markdown(&Report::build(input));
    assert!(!text.contains("no behaviour test has run"), "{text}");
    let line = text
        .lines()
        .find(|l| l.starts_with("- Assessment:"))
        .expect("assessment line");
    assert!(line.contains("repeat-read consistency"), "{line}");
    assert!(line.contains("boundary overlap"), "{line}");
    assert!(!line.contains("audio cache"), "{line}");
}
