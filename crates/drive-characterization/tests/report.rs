mod common;

use common::*;
use drive_characterization::{
    compact_utc, find_offset, format_utc, to_json, validate_report_json, Report, SCHEMA_VERSION,
};
use mmc_transport::{Reply, Sense};
use serde_json::{json, Value};

/// CONFIG plus a Drive Serial Number feature (0x0108) carrying 16 bytes of "serial".
fn config_with_serial() -> Vec<u8> {
    let mut d = CONFIG.to_vec();
    d.extend_from_slice(&[0x01, 0x08, 0x01, 0x10]);
    d.extend_from_slice(b"SERIALNUMBER0123");
    let declared = (d.len() - 4) as u32;
    d[..4].copy_from_slice(&declared.to_be_bytes());
    d
}

fn as_json(report: &Report) -> Value {
    serde_json::from_str(&to_json(report)).unwrap()
}

#[test]
fn the_report_carries_version_tool_system_and_media_label() {
    let report = healthy_report();
    assert_eq!(report.schema_version, SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, "1.2");
    assert_eq!(report.tool.name, "discovery");
    assert_eq!(report.system.windows_version.as_deref(), Some("10.0.26300"));
    assert_eq!(report.generated_utc, "2026-11-02T21:30:00Z");
    assert_eq!(report.media_label.as_deref(), Some("Synthetic test disc"));
}

#[test]
fn identity_and_windows_driver_stay_separate_in_the_json() {
    let json = as_json(&healthy_report());
    assert_eq!(json["drive"]["identity"]["value"]["revision"], "T001");
    assert_eq!(
        json["drive"]["windows_driver"]["value"]["version"],
        "10.0.26100.9711"
    );
    assert_eq!(json["drive"]["identity"]["evidence"], "advertised");
}

#[test]
fn every_behaviour_test_that_has_not_run_is_listed_with_a_reason() {
    let report = healthy_report();
    let ids: Vec<&str> = report.not_tested.iter().map(|n| n.id.as_str()).collect();
    for expected in [
        "read_offset",
        "audio_cache",
        "c2_reliability",
        "accurate_stream",
        "repeat_read_consistency",
        "boundary_overlap",
        "pregap_htoa",
        "lead_in_overread",
    ] {
        assert!(ids.contains(&expected), "{expected} missing from {ids:?}");
    }
    assert!(report.not_tested.iter().all(|n| !n.reason.is_empty()));
}

#[test]
fn a_clean_run_has_no_failures_and_no_redactions() {
    let report = healthy_report();
    assert!(report.command_failures.is_empty());
    assert!(report.redactions.is_empty());
}

#[test]
fn failed_commands_are_collected_with_their_sense() {
    let report = Report::build(input_with(
        vec![
            Reply::Data(vec![]),
            Reply::Data(CAPACITY.to_vec()),
            Reply::CheckCondition(illegal_request()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        healthy_disc_replies(),
    ));
    assert_eq!(report.command_failures.len(), 1);
    assert_eq!(report.command_failures[0].command, "GET CONFIGURATION");
    let json = as_json(&report);
    assert_eq!(
        json["command_failures"][0]["outcome"]["key_name"],
        "ILLEGAL REQUEST"
    );
}

#[test]
fn the_drive_serial_number_is_redacted_everywhere_and_the_redaction_is_listed() {
    let report = Report::build(input_with(
        vec![
            Reply::Data(vec![]),
            Reply::Data(CAPACITY.to_vec()),
            Reply::Data(config_with_serial()),
            Reply::Data(PAGE_2A.to_vec()),
        ],
        healthy_disc_replies(),
    ));

    let text = to_json(&report);
    assert!(!text.contains("SERIAL"), "plain serial leaked");
    assert!(!text.contains("53455249414c"), "hex serial leaked");
    assert_eq!(report.redactions.len(), 1);
    assert!(report.redactions[0].contains("serial number"));
    // The rest of the configuration survives.
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        json["capabilities"]["configuration"]["value"]["current_profile"],
        8
    );
}

#[test]
fn the_json_validates_against_the_schema_rules_and_ends_with_a_newline() {
    let text = to_json(&healthy_report());
    assert!(text.ends_with("}\n"));
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn unknown_facts_never_serialize_as_false() {
    let report = Report::build(input_with(
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(illegal_request()),
            Reply::CheckCondition(illegal_request()),
        ],
        vec![
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
            Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()),
        ],
    ));
    let json = as_json(&report);
    assert_eq!(validate_report_json(&json), Ok(()));
    let unknowns = count_unknowns(&json);
    assert!(
        unknowns >= 4,
        "expected several unknown facts, got {unknowns}"
    );
}

/// Walk the JSON; every fact whose evidence is "unknown" must carry no boolean value.
fn count_unknowns(v: &Value) -> usize {
    let mut n = 0;
    match v {
        Value::Object(map) => {
            if map.get("evidence") == Some(&json!("unknown")) {
                n += 1;
                let value = &map["value"];
                assert!(
                    !value.is_boolean(),
                    "unknown serialized as a boolean: {map:?}"
                );
            }
            n += map.values().map(count_unknowns).sum::<usize>();
        }
        Value::Array(items) => n += items.iter().map(count_unknowns).sum::<usize>(),
        _ => {}
    }
    n
}

fn errors_for(mutate: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut json = as_json(&healthy_report());
    mutate(&mut json);
    validate_report_json(&json).unwrap_err()
}

#[test]
fn the_validator_rejects_a_missing_or_unsupported_schema_version() {
    let errs = errors_for(|j| {
        j.as_object_mut().unwrap().remove("schema_version");
    });
    assert!(
        errs.iter().any(|e| e.contains("schema_version")),
        "{errs:?}"
    );

    let errs = errors_for(|j| j["schema_version"] = json!("2.0"));
    assert!(errs.iter().any(|e| e.contains("2.0")), "{errs:?}");
}

#[test]
fn the_validator_rejects_missing_sections() {
    for key in ["drive", "capabilities", "disc", "not_tested", "redactions"] {
        let errs = errors_for(|j| {
            j.as_object_mut().unwrap().remove(key);
        });
        assert!(errs.iter().any(|e| e.contains(key)), "{key}: {errs:?}");
    }
}

#[test]
fn the_validator_rejects_an_invalid_evidence_state() {
    let errs = errors_for(|j| j["drive"]["identity"]["evidence"] = json!("probably"));
    assert!(errs.iter().any(|e| e.contains("probably")), "{errs:?}");
}

#[test]
fn the_validator_rejects_an_unknown_fact_that_claims_a_boolean() {
    let errs = errors_for(|j| {
        j["capabilities"]["cd_capabilities"]["evidence"] = json!("unknown");
        j["capabilities"]["cd_capabilities"]["value"] = json!(false);
    });
    assert!(errs.iter().any(|e| e.contains("unknown")), "{errs:?}");
}

#[test]
fn the_validator_rejects_a_fact_without_a_source() {
    let errs = errors_for(|j| {
        j["drive"]["identity"]
            .as_object_mut()
            .unwrap()
            .remove("source");
    });
    assert!(errs.iter().any(|e| e.contains("source")), "{errs:?}");
}

#[test]
fn the_validator_rejects_raw_bytes_that_are_not_hex() {
    let errs = errors_for(|j| j["capabilities"]["configuration"]["value"]["raw"] = json!("xyz"));
    assert!(errs.iter().any(|e| e.contains("hex")), "{errs:?}");
}

#[test]
fn timestamps_format_as_utc() {
    assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(format_utc(1_000_000_000), "2001-09-09T01:46:40Z");
    assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(compact_utc(1_000_000_000), "20010909T014640Z");
}

#[test]
fn a_repeat_read_finding_appears_under_findings_and_leaves_the_not_tested_list() {
    let report = Report::build(input_with_repeat(repeat_fact(None)));
    let json = as_json(&report);

    let finding = &json["findings"]["repeat_read_consistency"];
    assert_eq!(finding["evidence"], "confirmed");
    assert_eq!(finding["value"]["identical"], true);
    assert_eq!(finding["value"]["passes"], 2);
    assert_eq!(finding["value"]["media_label"], "Synthetic test disc");
    let ids: Vec<&str> = report.not_tested.iter().map(|n| n.id.as_str()).collect();
    assert!(!ids.contains(&"repeat_read_consistency"), "{ids:?}");
    assert!(ids.contains(&"audio_cache"));
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn without_a_repeat_read_the_finding_is_null_and_the_test_stays_listed_as_not_run() {
    let report = healthy_report();
    let json = as_json(&report);
    assert!(json["findings"]["repeat_read_consistency"].is_null());
    assert!(report
        .not_tested
        .iter()
        .any(|n| n.id == "repeat_read_consistency"));
}

#[test]
fn a_failed_repeat_read_is_an_unknown_finding_with_a_reason_not_an_untested_one() {
    let failed = drive_discovery::Evidenced::new(
        None,
        drive_discovery::Evidence::Unknown,
        "repeat read could not be completed: pass 2 of 3 failed: example",
    );
    let report = Report::build(input_with_repeat(failed));
    let json = as_json(&report);
    assert_eq!(
        json["findings"]["repeat_read_consistency"]["evidence"],
        "unknown"
    );
    assert!(json["findings"]["repeat_read_consistency"]["value"].is_null());
    assert!(!report
        .not_tested
        .iter()
        .any(|n| n.id == "repeat_read_consistency"));
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn version_1_0_reports_without_findings_still_validate() {
    let mut json = as_json(&healthy_report());
    json["schema_version"] = json!("1.0");
    json.as_object_mut().unwrap().remove("findings");
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn version_1_1_requires_the_findings_section() {
    let errs = errors_for(|j| {
        j.as_object_mut().unwrap().remove("findings");
    });
    assert!(errs.iter().any(|e| e.contains("findings")), "{errs:?}");
}

#[test]
fn the_offset_lookup_is_database_evidence_and_never_validated() {
    let report = healthy_report();
    let json = as_json(&report);
    let finding = &json["findings"]["read_offset_lookup"];
    assert_eq!(finding["evidence"], "database");
    assert_eq!(finding["value"]["correction_samples"], 6);
    assert_eq!(finding["value"]["validated_for_physical_drive"], false);
    // The model's published value does not replace measuring this physical drive.
    let measured = report
        .not_tested
        .iter()
        .find(|n| n.id == "read_offset")
        .expect("read_offset stays listed as not measured");
    assert!(
        measured.reason.contains("not been measured"),
        "{}",
        measured.reason
    );
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn the_validator_rejects_a_validated_offset_that_rests_on_a_database_entry() {
    let errs = errors_for(|j| {
        j["findings"]["read_offset_lookup"]["value"]["validated_for_physical_drive"] = json!(true);
    });
    assert!(errs.iter().any(|e| e.contains("validated")), "{errs:?}");
}

#[test]
fn an_unreadable_identity_gives_an_unknown_offset_finding() {
    let mut input = healthy_input();
    input.read_offset = Some(find_offset(
        &drive_characterization::OffsetSnapshot::bundled(),
        None,
    ));
    let json = as_json(&Report::build(input));
    assert_eq!(
        json["findings"]["read_offset_lookup"]["evidence"],
        "unknown"
    );
    assert!(json["findings"]["read_offset_lookup"]["value"].is_null());
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn a_detected_cache_is_a_confirmed_finding_and_leaves_the_not_tested_list() {
    let report = Report::build(input_with_cache(cache_fact(true)));
    let json = as_json(&report);
    let finding = &json["findings"]["audio_cache"];
    assert_eq!(finding["evidence"], "confirmed");
    assert_eq!(finding["value"]["verdict"], "cache_detected");
    assert_eq!(finding["value"]["trials"].as_array().unwrap().len(), 3);
    assert!(!report.not_tested.iter().any(|n| n.id == "audio_cache"));
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn no_effect_observed_stays_unknown_but_keeps_the_raw_timings() {
    let report = Report::build(input_with_cache(cache_fact(false)));
    let json = as_json(&report);
    let finding = &json["findings"]["audio_cache"];
    assert_eq!(finding["evidence"], "unknown");
    assert_eq!(finding["value"]["verdict"], "no_effect_observed");
    assert!(finding["value"]["trials"][0]["cold_ms"].is_f64());
    assert_eq!(
        validate_report_json(&json),
        Ok(()),
        "a measurement object may accompany unknown"
    );
}

#[test]
fn an_unknown_fact_may_carry_a_measurement_object_but_never_a_scalar() {
    for scalar in [json!(false), json!(true), json!(0), json!("none")] {
        let errs = errors_for(|j| {
            j["capabilities"]["cd_capabilities"]["evidence"] = json!("unknown");
            j["capabilities"]["cd_capabilities"]["value"] = scalar.clone();
        });
        assert!(
            errs.iter().any(|e| e.contains("unknown")),
            "{scalar}: {errs:?}"
        );
    }
}

#[test]
fn without_a_cache_test_the_finding_is_null_and_the_test_is_listed_as_not_run() {
    let report = healthy_report();
    assert!(as_json(&report)["findings"]["audio_cache"].is_null());
    assert!(report.not_tested.iter().any(|n| n.id == "audio_cache"));
}

#[test]
fn c2_and_accurate_stream_findings_are_always_present_and_stay_unknown() {
    let json = as_json(&healthy_report());
    let c2 = &json["findings"]["c2_reliability"];
    assert_eq!(c2["evidence"], "unknown");
    assert_eq!(c2["value"]["reliability"], "unknown");
    assert_eq!(c2["value"]["advertised_consistent"], true);
    assert!(
        c2["value"]["probe"].is_null(),
        "no probe was run in this report"
    );
    let stream = &json["findings"]["accurate_stream"];
    assert_eq!(stream["evidence"], "unknown");
    assert_eq!(stream["value"]["conclusion"], "not demonstrated");
    assert_eq!(stream["value"]["advertised"], true);
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn the_c2_probe_outcome_is_recorded_and_a_rejection_is_disproven() {
    let mut input = healthy_input();
    input.c2_probe = Some(cd_extraction::C2Outcome::Delivered {
        sectors: 24,
        c2_error_bits_set: 0,
        bytes_per_sector: 2646,
    });
    let json = as_json(&Report::build(input));
    assert_eq!(
        json["findings"]["c2_reliability"]["value"]["probe"]["outcome"],
        "delivered"
    );
    assert_eq!(json["findings"]["c2_reliability"]["evidence"], "unknown");

    let mut input = healthy_input();
    input.c2_probe = Some(cd_extraction::C2Outcome::Rejected {
        key_name: "ILLEGAL REQUEST".into(),
        asc: 0x24,
        ascq: 0,
    });
    let json = as_json(&Report::build(input));
    assert_eq!(json["findings"]["c2_reliability"]["evidence"], "disproven");
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn c2_reliability_and_accurate_stream_stay_listed_as_not_tested_with_their_real_reasons() {
    let report = healthy_report();
    let reason = |id: &str| {
        report
            .not_tested
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("{id} should stay listed"))
            .reason
            .clone()
    };
    assert!(reason("c2_reliability").contains("known read errors"));
    assert!(reason("accurate_stream").contains("overlapping-read"));
}

#[test]
fn no_not_tested_reason_contains_a_line_break_or_runs_of_spaces() {
    for n in &healthy_report().not_tested {
        assert!(!n.reason.contains('\n'), "{}: {:?}", n.id, n.reason);
        assert!(!n.reason.contains("  "), "{}: {:?}", n.id, n.reason);
    }
}

fn overlap_fact(
    mismatched: u32,
) -> drive_discovery::Evidenced<Option<drive_characterization::OverlapTestResult>> {
    use drive_characterization::{OverlapComparison, OverlapTestResult};
    let comparisons: Vec<OverlapComparison> = (0..9u32)
        .map(|i| OverlapComparison {
            kind: ["overlap", "chunk_boundaries", "after_seek"][(i % 3) as usize].into(),
            position_lba: 1000,
            first_lba: 1000,
            sectors: 26,
            matched: i >= mismatched,
            first_mismatch_lba: (i < mismatched).then_some(1013),
            shift_frames: None,
        })
        .collect();
    drive_discovery::Evidenced::new(
        Some(OverlapTestResult {
            compared: 9,
            mismatched,
            comparisons,
            repeats: 1,
            media_label: Some("Synthetic test disc".into()),
            notes: vec![],
        }),
        drive_discovery::Evidence::Confirmed,
        format!("9 comparisons at 3 positions: {mismatched} disagreed"),
    )
}

#[test]
fn an_overlap_result_is_a_finding_and_feeds_the_accurate_stream_verdict() {
    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(0));
    let report = Report::build(input);
    let json = as_json(&report);
    assert_eq!(json["findings"]["boundary_overlap"]["value"]["compared"], 9);
    assert_eq!(
        json["findings"]["boundary_overlap"]["value"]["mismatched"],
        0
    );
    assert_eq!(json["findings"]["accurate_stream"]["evidence"], "unknown");
    assert_eq!(json["findings"]["accurate_stream"]["value"]["tested"], true);
    assert!(!report.not_tested.iter().any(|n| n.id == "boundary_overlap"));
    assert_eq!(validate_report_json(&json), Ok(()));

    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(2));
    let json = as_json(&Report::build(input));
    assert_eq!(json["findings"]["accurate_stream"]["evidence"], "disproven");
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn edge_probes_become_findings_and_leave_the_not_tested_list() {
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
    let report = Report::build(input);
    let json = as_json(&report);
    assert_eq!(json["findings"]["pregap_htoa"]["evidence"], "confirmed");
    assert_eq!(
        json["findings"]["pregap_htoa"]["value"]["read"]["lba"],
        -150
    );
    assert_eq!(
        json["findings"]["lead_out_overread"]["evidence"],
        "disproven"
    );
    let ids: Vec<&str> = report.not_tested.iter().map(|n| n.id.as_str()).collect();
    assert!(!ids.contains(&"pregap_htoa"), "{ids:?}");
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn without_edge_probes_the_findings_say_not_tested_and_the_tests_stay_listed() {
    let report = healthy_report();
    let json = as_json(&report);
    assert_eq!(json["findings"]["pregap_htoa"]["evidence"], "not_tested");
    assert_eq!(
        json["findings"]["lead_out_overread"]["evidence"],
        "not_tested"
    );
    let ids: Vec<&str> = report.not_tested.iter().map(|n| n.id.as_str()).collect();
    assert!(ids.contains(&"pregap_htoa") && ids.contains(&"boundary_overlap"));
}

#[test]
fn lead_in_overread_is_listed_as_never_attempted_with_the_reason() {
    let report = healthy_report();
    let entry = report
        .not_tested
        .iter()
        .find(|n| n.id == "lead_in_overread")
        .expect("lead_in_overread listed");
    assert!(entry.reason.contains("not attempted"), "{}", entry.reason);
    assert!(!report
        .not_tested
        .iter()
        .any(|n| n.id == "lead_in_out_overread"));
}

#[test]
fn the_report_records_whether_the_run_completed_or_was_cancelled() {
    let json = as_json(&healthy_report());
    assert_eq!(json["run_status"], "completed");
    let mut input = healthy_input();
    input.cancelled = true;
    assert_eq!(as_json(&Report::build(input))["run_status"], "cancelled");
}

#[test]
fn version_1_2_requires_a_valid_run_status() {
    let errs = errors_for(|j| {
        j.as_object_mut().unwrap().remove("run_status");
    });
    assert!(errs.iter().any(|e| e.contains("run_status")), "{errs:?}");
    let errs = errors_for(|j| j["run_status"] = json!("finished-ish"));
    assert!(errs.iter().any(|e| e.contains("finished-ish")), "{errs:?}");
}

#[test]
fn version_1_1_reports_without_run_status_still_validate() {
    let mut json = as_json(&healthy_report());
    json["schema_version"] = json!("1.1");
    json.as_object_mut().unwrap().remove("run_status");
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn a_completed_overlap_test_removes_accurate_stream_from_the_not_tested_list() {
    let mut input = healthy_input();
    input.overlap_test = Some(overlap_fact(0));
    let report = Report::build(input);
    assert!(
        !report.not_tested.iter().any(|n| n.id == "accurate_stream"),
        "{:?}",
        report.not_tested
    );
}

#[test]
fn an_overlap_test_that_gave_no_result_leaves_accurate_stream_not_tested() {
    let mut input = healthy_input();
    input.overlap_test = Some(drive_discovery::Evidenced::new(
        None,
        drive_discovery::Evidence::Unknown,
        "overlap test not run: example",
    ));
    let report = Report::build(input);
    assert!(report.not_tested.iter().any(|n| n.id == "accurate_stream"));
}

fn validated_report_json() -> Value {
    let mut data =
        include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin").to_vec();
    data[32..36].copy_from_slice(b"MDM2");
    let inquiry = drive_discovery::parse_inquiry(&data).unwrap();
    let mut input = healthy_input();
    input.read_offset = Some(drive_characterization::find_offset_validated(
        &drive_characterization::OffsetSnapshot::bundled(),
        &drive_characterization::ValidationSet::bundled(),
        Some(&inquiry),
    ));
    as_json(&Report::build(input))
}

#[test]
fn a_recorded_validation_shows_in_the_report_with_its_evidence() {
    let json = validated_report_json();
    let fact = &json["findings"]["read_offset_lookup"];
    assert_eq!(fact["evidence"], "confirmed");
    assert_eq!(fact["value"]["validated_for_physical_drive"], true);
    assert_eq!(
        fact["value"]["validation"]["record"],
        "docs/offset-validation.md"
    );
    assert_eq!(
        fact["value"]["validation"]["measurements"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // The offset has been measured, so it is no longer listed as not measured.
    assert!(!json["not_tested"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == "read_offset"));
    assert_eq!(validate_report_json(&json), Ok(()));
}

#[test]
fn the_validator_rejects_a_validated_offset_without_its_evidence() {
    let mut json = validated_report_json();
    json["findings"]["read_offset_lookup"]["value"]
        .as_object_mut()
        .unwrap()
        .remove("validation");
    let errs = validate_report_json(&json).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("validation")), "{errs:?}");

    let mut json = validated_report_json();
    json["findings"]["read_offset_lookup"]["value"]["validation"]["measurements"] = json!([]);
    let errs = validate_report_json(&json).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("measurements")), "{errs:?}");
}

#[test]
fn the_validator_rejects_a_validation_block_on_an_offset_that_is_not_validated() {
    let mut json = validated_report_json();
    json["findings"]["read_offset_lookup"]["value"]["validated_for_physical_drive"] = json!(false);
    json["findings"]["read_offset_lookup"]["evidence"] = json!("database");
    let errs = validate_report_json(&json).unwrap_err();
    assert!(errs.iter().any(|e| e.contains("validation")), "{errs:?}");
}

#[test]
fn the_markdown_says_who_accepted_the_validation_and_where_it_stops() {
    let text = drive_characterization::render_markdown(&Report::build({
        let mut data =
            include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin").to_vec();
        data[32..36].copy_from_slice(b"MDM2");
        let inquiry = drive_discovery::parse_inquiry(&data).unwrap();
        let mut input = healthy_input();
        input.read_offset = Some(drive_characterization::find_offset_validated(
            &drive_characterization::OffsetSnapshot::bundled(),
            &drive_characterization::ValidationSet::bundled(),
            Some(&inquiry),
        ));
        input
    }));
    assert!(
        text.contains("Validated for this physical drive: yes"),
        "{text}"
    );
    assert!(text.contains("docs/offset-validation.md"), "{text}");
    assert!(text.contains("Limits:"), "{text}");
    assert!(text.contains("OPx6wzVZgUlfhWkZcASkRoGgMzA-"), "{text}");
}
