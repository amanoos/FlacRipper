//! The rip log: contents, validation and Markdown rendering.

use cd_extraction::PcmHasher;
use drive_characterization::{SystemInfo, ToolInfo};
use drive_discovery::{parse_inquiry, DriveInfo};
use mmc_transport::{BusType, WindowsDeviceInfo};
use secure_rip::{
    accuraterip_meaning, ctdb_meaning, digest, flac_check_meaning, render_rip_markdown, to_json,
    validate_rip_log_json, AccurateRipChecksum, AccurateRipDisc, AccurateRipRecord, Counts,
    CoverRecord, CtdbRecord, CueRecord, FlacRecord, LbaRange, MetadataAlbumRecord, MetadataRecord,
    MetadataTrackRecord, OffsetApplied, OutputFile, RetryPolicy, RipLog, RipLogInput, SectorIssue,
    SectorOutcome, SecureReadResult, Stop, SubchannelRecord, TrackInfo, ValueSeen, FLUSH_SECTORS,
};
use serde_json::Value;

const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

fn drive() -> DriveInfo {
    DriveInfo::from_parts(
        'G',
        Ok(parse_inquiry(INQUIRY).unwrap()),
        Ok(WindowsDeviceInfo {
            letter: 'G',
            instance_id: Some("SCSI\\CDROM&VEN_TEST\\0".into()),
            friendly_name: Some("Test drive".into()),
            bus_type: BusType::Sata,
            driver_version: Some("10.0.26100.9711".into()),
            driver_provider: Some("Microsoft".into()),
            driver_date: Some("2006-06-21".into()),
        }),
    )
}

fn sums(fill: u8) -> cd_extraction::PcmChecksums {
    let mut h = PcmHasher::new();
    h.update(&[fill; 64]);
    h.finish()
}

fn clean_result() -> SecureReadResult {
    SecureReadResult {
        range: LbaRange {
            first: 43435,
            sectors: 100,
        },
        policy: RetryPolicy::default(),
        counts: Counts {
            expected: 100,
            verified_clean: 100,
            ..Counts::default()
        },
        issues: vec![],
        read_problems: vec![],
        read_problem_total: 0,
        flush_region: secure_rip::choose_flush_region(43435, 100, 267415).unwrap(),
        flush_reads: 1,
        flush_failures: 0,
        checksums: sums(1),
        bytes_written: 100 * 2352,
        stopped: None,
    }
}

fn degraded_result() -> SecureReadResult {
    let good = digest(&[1u8; 2352]);
    let bad = digest(&[2u8; 2352]);
    SecureReadResult {
        counts: Counts {
            expected: 100,
            verified_clean: 96,
            verified_after_retries: 1,
            inconsistent: 1,
            unconfirmed: 1,
            unreadable: 1,
        },
        issues: vec![
            SectorIssue {
                lba: 43500,
                outcome: SectorOutcome::Unreadable,
                reads: 8,
                failed_reads: 8,
                values: vec![],
                written_as_silence: true,
            },
            SectorIssue {
                lba: 43450,
                outcome: SectorOutcome::Verified,
                reads: 3,
                failed_reads: 0,
                values: vec![
                    ValueSeen {
                        digest: good,
                        count: 2,
                    },
                    ValueSeen {
                        digest: bad,
                        count: 1,
                    },
                ],
                written_as_silence: false,
            },
            SectorIssue {
                lba: 43460,
                outcome: SectorOutcome::Inconsistent,
                reads: 8,
                failed_reads: 0,
                values: vec![
                    ValueSeen {
                        digest: good,
                        count: 4,
                    },
                    ValueSeen {
                        digest: bad,
                        count: 4,
                    },
                ],
                written_as_silence: false,
            },
            SectorIssue {
                lba: 43470,
                outcome: SectorOutcome::Unconfirmed,
                reads: 8,
                failed_reads: 7,
                values: vec![ValueSeen {
                    digest: good,
                    count: 1,
                }],
                written_as_silence: true,
            },
        ],
        read_problems: vec![secure_rip::ReadProblem {
            lba: 43500,
            message: "READ CD failed at LBA 43500: MEDIUM ERROR, ASC/ASCQ 11/00".into(),
        }],
        read_problem_total: 9,
        flush_failures: 1,
        flush_reads: 12,
        ..clean_result()
    }
}

fn log_for(result: &SecureReadResult, offset: OffsetApplied) -> RipLog {
    log_on(drive(), result, offset)
}

fn log_on(drive: DriveInfo, result: &SecureReadResult, offset: OffsetApplied) -> RipLog {
    RipLog::build(RipLogInput {
        tool: ToolInfo {
            name: "discovery".into(),
            version: "0.1.0".into(),
            rustc: "rustc 1.99.1".into(),
            git_commit: Some("abc1234".into()),
            target: "x86_64-pc-windows-msvc".into(),
        },
        system: SystemInfo {
            windows_version: Some("10.0.26300".into()),
            architecture: "x86_64".into(),
            elevated: false,
        },
        generated_utc: "2026-11-03T12:00:00Z".into(),
        media_label: Some("Synthetic test disc".into()),
        drive,
        track: TrackInfo {
            number: 2,
            first_lba: 43435,
            sectors: 100,
            last_lba: 43534,
            pre_emphasis: Some(false),
        },
        offset,
        output: OutputFile {
            file: "track02.pcm".into(),
            bytes: result.bytes_written,
            checksums: result.checksums.clone(),
        },
        result,
    })
}

fn json_of(log: &RipLog) -> Value {
    serde_json::from_str(&to_json(log)).unwrap()
}

fn assert_golden(name: &str, actual: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden file {}", path.display()));
    assert_eq!(
        expected.replace("\r\n", "\n"),
        actual,
        "differs from {name}; rerun with UPDATE_GOLDEN=1 to accept"
    );
}

#[test]
fn a_clean_rip_logs_secure_with_the_limits_of_that_claim() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    assert_eq!(log.run_status, "completed");
    assert_eq!(log.result.status, "secure");
    assert!(log.result.status_meaning.contains("not a database check"));
    assert!(log.result.issues.is_empty());
    assert_eq!(log.output.bytes, 100 * 2352);
    assert_eq!(log.output.sha256, sums(1).sha256_hex());
    assert_eq!(log.output.crc32.len(), 8);
    assert_eq!(log.settings.flush_sectors, FLUSH_SECTORS);
    assert_eq!(log.external_verification.evidence.as_str(), "not_tested");
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
}

#[test]
fn a_degraded_rip_lists_every_problem_sector_sorted_by_lba() {
    let log = log_for(&degraded_result(), OffsetApplied::none());
    assert_eq!(log.result.status, "incomplete");
    let lbas: Vec<u32> = log.result.issues.iter().map(|i| i.lba).collect();
    assert_eq!(lbas, vec![43450, 43460, 43470, 43500]);
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
    assert!(log.notes.iter().any(|n| n.contains("flush")));
    assert!(log.notes.iter().any(|n| n.contains("silence")));
    assert!(log.notes.iter().any(|n| n.contains("9 read problems")));
}

#[test]
fn a_cancelled_run_is_marked_partial_and_still_validates() {
    let mut result = clean_result();
    result.stopped = Some(Stop::Cancelled);
    result.counts = Counts {
        expected: 100,
        verified_clean: 40,
        ..Counts::default()
    };
    result.bytes_written = 40 * 2352;
    let log = log_for(&result, OffsetApplied::none());
    assert_eq!(log.run_status, "cancelled");
    assert_eq!(log.result.status, "incomplete");
    assert!(log.notes.iter().any(|n| n.contains("partial")));
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
}

#[test]
fn a_track_given_up_on_for_time_is_marked_partial_says_why_and_still_validates() {
    let mut result = clean_result();
    result.stopped = Some(Stop::TimedOut);
    result.counts = Counts {
        expected: 100,
        verified_clean: 40,
        ..Counts::default()
    };
    result.bytes_written = 40 * 2352;
    let log = log_for(&result, OffsetApplied::none());
    assert_eq!(log.run_status, "timed_out");
    assert_eq!(log.result.status, "incomplete");
    assert!(log.stop_reason.as_deref().unwrap().contains("time"));
    assert!(log.notes.iter().any(|n| n.contains("partial")));
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
    assert!(render_rip_markdown(&log).contains("timed_out"));
}

#[test]
fn a_user_supplied_offset_is_recorded_as_unvalidated() {
    let log = log_for(&clean_result(), OffsetApplied::user_supplied(6));
    assert_eq!(log.offset.samples, 6);
    assert!(!log.offset.validated_for_physical_drive);
    assert!(log.output.scope.contains("6 samples"));
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
}

fn mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&log_for(&degraded_result(), OffsetApplied::none()));
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_missing_key() {
    let errors = mutated(|v| {
        v.as_object_mut().unwrap().remove("offset");
    });
    assert!(errors.iter().any(|e| e.contains("offset")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_validated_offset() {
    let errors = mutated(|v| v["offset"]["validated_for_physical_drive"] = true.into());
    assert!(errors
        .iter()
        .any(|e| e.contains("validated_for_physical_drive")));
}

#[test]
fn the_validator_rejects_a_database_check_claimed_as_confirmed() {
    let errors = mutated(|v| v["external_verification"]["evidence"] = "confirmed".into());
    assert!(errors.iter().any(|e| e.contains("external_verification")));
}

#[test]
fn the_validator_rejects_a_status_that_is_not_one_of_the_four() {
    for claim in ["verified", "accurate", "perfect"] {
        let errors = mutated(|v| v["result"]["status"] = claim.into());
        assert!(
            errors.iter().any(|e| e.contains("$.result.status")),
            "{claim}"
        );
    }
}

#[test]
fn the_validator_rejects_a_secure_status_over_problem_counts() {
    let errors = mutated(|v| v["result"]["status"] = "secure".into());
    assert!(
        errors.iter().any(|e| e.contains("contradicts")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_counts_that_do_not_add_up_in_a_completed_run() {
    let errors = mutated(|v| v["result"]["counts"]["verified_clean"] = 90.into());
    assert!(
        errors.iter().any(|e| e.contains("accounted for")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_an_issue_list_that_disagrees_with_the_counts() {
    let errors = mutated(|v| {
        v["result"]["issues"].as_array_mut().unwrap().pop();
    });
    assert!(
        errors.iter().any(|e| e.contains("do not match")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_an_issue_outside_the_track() {
    let errors = mutated(|v| v["result"]["issues"][0]["lba"] = 1.into());
    assert!(
        errors
            .iter()
            .any(|e| e.contains("outside the sectors read")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_non_object_and_an_unknown_schema_version() {
    assert!(validate_rip_log_json(&Value::Null).is_err());
    let errors = mutated(|v| v["schema_version"] = "9.9".into());
    assert!(errors.iter().any(|e| e.contains("schema_version")));
}

#[test]
fn clean_log_matches_the_golden_file() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    assert_golden("rip_log_clean.md", &render_rip_markdown(&log));
}

#[test]
fn degraded_log_matches_the_golden_file() {
    let log = log_for(&degraded_result(), OffsetApplied::user_supplied(6));
    assert_golden("rip_log_degraded.md", &render_rip_markdown(&log));
}

#[test]
fn the_markdown_never_calls_a_track_verified_or_accurate() {
    for result in [clean_result(), degraded_result()] {
        let text = render_rip_markdown(&log_for(&result, OffsetApplied::none())).to_lowercase();
        assert!(!text.contains("accuraterip verified"), "{text}");
        assert!(!text.contains("status: verified"), "{text}");
        assert!(text.contains("database verification: not_tested"), "{text}");
    }
}

fn flac_passed(log: &RipLog) -> FlacRecord {
    FlacRecord {
        file: "track02.flac".into(),
        bytes: 1_234_567,
        level: 5,
        encoder: "flac-codec 1.3.3".into(),
        decoder: Some("claxon 0.4.3".into()),
        source_sha256: log.output.sha256.clone(),
        decoded_sha256: Some(log.output.sha256.clone()),
        decode_back: "passed".into(),
        pcm_kept: true,
        error: None,
        meaning: flac_check_meaning().into(),
    }
}

fn flac_failed(log: &RipLog) -> FlacRecord {
    FlacRecord {
        file: "track02.flac.partial".into(),
        bytes: 1_000,
        level: 5,
        encoder: "flac-codec 1.3.3".into(),
        decoder: Some("claxon 0.4.3".into()),
        source_sha256: log.output.sha256.clone(),
        decoded_sha256: Some("0".repeat(64)),
        decode_back: "failed".into(),
        pcm_kept: true,
        error: Some("the FLAC file does not decode to the PCM that was read".into()),
        meaning: flac_check_meaning().into(),
    }
}

#[test]
fn a_log_without_flac_stays_schema_1_0_and_has_no_flac_key() {
    let json = json_of(&log_for(&clean_result(), OffsetApplied::none()));
    assert_eq!(json["schema_version"], "1.0");
    assert!(json.get("flac").is_none());
}

#[test]
fn a_flac_block_makes_the_log_schema_1_1_and_validates() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    let log = log.clone().with_flac(flac_passed(&log));
    let json = json_of(&log);
    assert_eq!(json["schema_version"], "1.1");
    assert_eq!(json["flac"]["decode_back"], "passed");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
}

#[test]
fn a_failed_flac_check_is_recorded_and_validates() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    let log = log.clone().with_flac(flac_failed(&log));
    assert_eq!(validate_rip_log_json(&json_of(&log)), Ok(()));
}

fn flac_mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let log = log_for(&clean_result(), OffsetApplied::none());
    let log = log.clone().with_flac(flac_passed(&log));
    let mut v = json_of(&log);
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_passed_with_unequal_hashes() {
    let errors = flac_mutated(|v| v["flac"]["decoded_sha256"] = "f".repeat(64).into());
    assert!(errors.iter().any(|e| e.contains("flac")), "{errors:?}");
}

#[test]
fn the_validator_rejects_passed_without_a_decoded_hash() {
    let errors = flac_mutated(|v| v["flac"]["decoded_sha256"] = Value::Null);
    assert!(errors.iter().any(|e| e.contains("flac")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_flac_source_hash_that_is_not_the_pcm_hash() {
    let errors = flac_mutated(|v| {
        v["flac"]["source_sha256"] = "a".repeat(64).into();
        v["flac"]["decoded_sha256"] = "a".repeat(64).into();
    });
    assert!(
        errors.iter().any(|e| e.contains("output.sha256")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_an_unknown_decode_back_result() {
    let errors = flac_mutated(|v| v["flac"]["decode_back"] = "verified".into());
    assert!(
        errors.iter().any(|e| e.contains("decode_back")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_failed_check_without_an_error_message() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    let log = log.clone().with_flac(flac_failed(&log));
    let mut v = json_of(&log);
    v["flac"]["error"] = Value::Null;
    let errors = validate_rip_log_json(&v).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("error")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_flac_block_in_a_schema_1_0_log() {
    let errors = flac_mutated(|v| v["schema_version"] = "1.0".into());
    assert!(errors.iter().any(|e| e.contains("1.1")), "{errors:?}");
}

#[test]
fn the_markdown_describes_the_flac_check_without_claiming_accuracy() {
    let log = log_for(&clean_result(), OffsetApplied::none());
    let log = log.clone().with_flac(flac_passed(&log));
    let text = render_rip_markdown(&log);
    assert!(text.contains("## FLAC file"), "{text}");
    assert!(text.contains("Decode-back check: passed"), "{text}");
    let lower = text.to_lowercase();
    assert!(!lower.contains("accuraterip verified"), "{text}");
    assert!(lower.contains("does not show"), "{text}");
}

#[test]
fn the_flac_meaning_text_never_says_verified_or_accurate() {
    let lower = flac_check_meaning().to_lowercase();
    assert!(
        !lower.contains("verified") && !lower.contains("accurate"),
        "{lower}"
    );
}

// ---- AccurateRip block (schema 1.2) ----

fn ar_disc() -> AccurateRipDisc {
    AccurateRipDisc {
        track_count: 3,
        id1: "00001b58".into(),
        id2: "00005dc0".into(),
        cddb: "0f00a203".into(),
        file_name: "dBAR-003-00001b58-00005dc0-0f00a203.bin".into(),
    }
}

fn ar_record(result: &str) -> AccurateRipRecord {
    let matched = result.starts_with("matched");
    let looked_up = !matches!(result, "not_looked_up" | "not_computed");
    AccurateRipRecord {
        disc: (result != "not_computed").then(ar_disc),
        checksum: (result != "not_computed").then(|| AccurateRipChecksum {
            v1: "0a0b0c0d".into(),
            v2: "1a1b1c1d".into(),
        }),
        result: result.into(),
        v1_confidence: matches!(result, "matched_v1" | "matched_v1_and_v2").then_some(12),
        v2_confidence: matches!(result, "matched_v2" | "matched_v1_and_v2").then_some(5),
        entry_source: if looked_up { "file" } else { "none" }.into(),
        reason: matches!(result, "not_computed")
            .then(|| "the last track at a positive offset".into()),
        offset_samples: 0,
        meaning: accuraterip_meaning().into(),
    }
    .tap(|r| assert_eq!(r.result.starts_with("matched"), matched))
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&Self)) -> Self {
        f(&self);
        self
    }
}
impl<T> Tap for T {}

fn ar_log(result: &str) -> RipLog {
    log_for(&clean_result(), OffsetApplied::none()).with_accuraterip(ar_record(result))
}

const AR_RESULTS: [&str; 7] = [
    "not_looked_up",
    "not_computed",
    "matched_v1",
    "matched_v2",
    "matched_v1_and_v2",
    "no_match",
    "disc_not_in_database",
];

#[test]
fn every_accuraterip_result_makes_a_valid_schema_1_2_log() {
    for result in AR_RESULTS {
        let json = json_of(&ar_log(result));
        assert_eq!(json["schema_version"], "1.2", "{result}");
        assert_eq!(json["accuraterip"]["result"], result);
        assert_eq!(validate_rip_log_json(&json), Ok(()), "{result}");
    }
}

#[test]
fn a_match_is_the_only_thing_that_changes_external_verification() {
    for result in AR_RESULTS {
        let ev = &ar_log(result).external_verification;
        if result.starts_with("matched") {
            assert_eq!(ev.evidence.as_str(), "database", "{result}");
            assert!(ev.value.is_some(), "{result}");
        } else {
            assert!(ev.value.is_none(), "{result}");
            assert_ne!(ev.evidence.as_str(), "database", "{result}");
        }
    }
    assert_eq!(
        ar_log("not_looked_up")
            .external_verification
            .evidence
            .as_str(),
        "not_tested"
    );
}

#[test]
fn a_flac_block_keeps_a_schema_1_2_log_at_1_2() {
    let log = ar_log("no_match");
    let flac = flac_passed(&log);
    assert_eq!(json_of(&log.with_flac(flac))["schema_version"], "1.2");
}

fn ar_mutated(result: &str, f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&ar_log(result));
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_match_without_the_external_verification_to_go_with_it() {
    let errors = ar_mutated("matched_v1", |v| {
        v["external_verification"]["evidence"] = "not_tested".into();
        v["external_verification"]["value"] = Value::Null;
    });
    assert!(
        errors.iter().any(|e| e.contains("external_verification")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_external_verification_claimed_without_a_match() {
    let errors = ar_mutated("no_match", |v| {
        v["external_verification"]["evidence"] = "database".into();
        v["external_verification"]["value"] = "AccurateRip".into();
    });
    assert!(
        errors.iter().any(|e| e.contains("external_verification")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_confidences_that_contradict_the_result() {
    let errors = ar_mutated("matched_v1", |v| {
        v["accuraterip"]["v1_confidence"] = Value::Null
    });
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
    let errors = ar_mutated("no_match", |v| v["accuraterip"]["v2_confidence"] = 3.into());
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
    let errors = ar_mutated("matched_v2", |v| {
        v["accuraterip"]["v2_confidence"] = 0.into()
    });
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_result_it_does_not_know_and_a_lookup_that_never_happened() {
    let errors = ar_mutated("no_match", |v| {
        v["accuraterip"]["result"] = "accurate".into()
    });
    assert!(errors.iter().any(|e| e.contains("result")), "{errors:?}");
    let errors = ar_mutated("not_looked_up", |v| {
        v["accuraterip"]["result"] = "no_match".into()
    });
    assert!(
        errors.iter().any(|e| e.contains("entry_source")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_missing_ids_checksums_and_reasons() {
    let errors = ar_mutated("no_match", |v| v["accuraterip"]["disc"] = Value::Null);
    assert!(errors.iter().any(|e| e.contains("disc")), "{errors:?}");
    let errors = ar_mutated("no_match", |v| {
        v["accuraterip"]["checksum"]["v1"] = "xyz".into()
    });
    assert!(errors.iter().any(|e| e.contains("checksum")), "{errors:?}");
    let errors = ar_mutated("not_computed", |v| v["accuraterip"]["reason"] = Value::Null);
    assert!(errors.iter().any(|e| e.contains("reason")), "{errors:?}");
}

#[test]
fn the_validator_rejects_an_accuraterip_block_in_an_older_schema() {
    let errors = ar_mutated("no_match", |v| v["schema_version"] = "1.1".into());
    assert!(errors.iter().any(|e| e.contains("1.2")), "{errors:?}");
}

#[test]
fn the_markdown_reports_the_result_without_calling_anything_verified() {
    for result in AR_RESULTS {
        let text = render_rip_markdown(&ar_log(result));
        assert!(text.contains("## AccurateRip"), "{text}");
        assert!(text.contains(&format!("Result: {result}")), "{text}");
        let lower = text.to_lowercase();
        assert!(!lower.contains("accuraterip verified"), "{text}");
        assert!(!lower.contains("status: verified"), "{text}");
    }
    let matched = render_rip_markdown(&ar_log("matched_v2"));
    assert!(matched.contains("confidence 5"), "{matched}");
}

#[test]
fn the_accuraterip_meaning_never_says_verified_and_says_what_a_miss_means() {
    let lower = accuraterip_meaning().to_lowercase();
    assert!(!lower.contains("verified"), "{lower}");
    assert!(lower.contains("no match"), "{lower}");
}

// ---- CTDB block (schema 1.3) ----

const CTDB_RESULTS: [&str; 5] = [
    "not_looked_up",
    "not_computed",
    "matched",
    "no_match",
    "disc_not_in_database",
];

fn ctdb_record(result: &str) -> CtdbRecord {
    let looked_up = !matches!(result, "not_looked_up" | "not_computed");
    let computed = result != "not_computed";
    CtdbRecord {
        toc_id: computed.then(|| "UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-".to_string()),
        lookup_url: computed.then(|| {
            "https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=0:100:200"
                .to_string()
        }),
        crc32: computed.then(|| "11058cde".to_string()),
        crc32_scope: computed.then(|| "all frames of the track".to_string()),
        result: result.into(),
        confidence: (result == "matched").then_some(9),
        response_source: if looked_up { "file" } else { "none" }.into(),
        reason: (result == "not_computed").then(|| "the last track at a positive offset".into()),
        offset_samples: 0,
        meaning: ctdb_meaning().into(),
    }
}

/// An AccurateRip block that found nothing, then the CTDB block.
fn ctdb_log(result: &str) -> RipLog {
    log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record(result))
}

#[test]
fn every_ctdb_result_makes_a_valid_schema_1_3_log() {
    for result in CTDB_RESULTS {
        let json = json_of(&ctdb_log(result));
        assert_eq!(json["schema_version"], "1.3", "{result}");
        assert_eq!(json["ctdb"]["result"], result);
        assert_eq!(validate_rip_log_json(&json), Ok(()), "{result}");
    }
    // Without an AccurateRip block the log is still 1.3.
    let alone = log_for(&clean_result(), OffsetApplied::none()).with_ctdb(ctdb_record("no_match"));
    let json = json_of(&alone);
    assert_eq!(json["schema_version"], "1.3");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
}

#[test]
fn a_log_without_a_ctdb_block_has_no_ctdb_key_and_keeps_its_version() {
    let json = json_of(&ar_log("no_match"));
    assert!(json.get("ctdb").is_none());
    assert_eq!(json["schema_version"], "1.2");
}

#[test]
fn a_ctdb_match_is_database_evidence_never_confirmed() {
    let ev = &ctdb_log("matched").external_verification;
    assert_eq!(ev.evidence.as_str(), "database");
    let value = ev.value.as_deref().expect("a value");
    assert!(value.contains("CTDB"), "{value}");
    assert!(value.contains("confidence 9"), "{value}");
    for result in CTDB_RESULTS.iter().filter(|r| **r != "matched") {
        let ev = &ctdb_log(result).external_verification;
        assert!(ev.value.is_none(), "{result}");
        assert_ne!(ev.evidence.as_str(), "database", "{result}");
        assert_ne!(ev.evidence.as_str(), "confirmed", "{result}");
    }
}

#[test]
fn a_ctdb_miss_does_not_undo_an_accuraterip_match_and_both_matches_are_named() {
    let ar_only = log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("matched_v2"))
        .with_ctdb(ctdb_record("no_match"));
    let ev = &ar_only.external_verification;
    assert_eq!(ev.evidence.as_str(), "database");
    assert!(ev.value.as_deref().unwrap().contains("AccurateRip"));
    assert_eq!(validate_rip_log_json(&json_of(&ar_only)), Ok(()));

    let both = log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("matched_v2"))
        .with_ctdb(ctdb_record("matched"));
    let value = both.external_verification.value.clone().unwrap();
    assert!(
        value.contains("AccurateRip") && value.contains("CTDB"),
        "{value}"
    );
    assert_eq!(validate_rip_log_json(&json_of(&both)), Ok(()));
}

#[test]
fn a_flac_block_keeps_a_schema_1_3_log_at_1_3() {
    let log = ctdb_log("no_match");
    let flac = flac_passed(&log);
    assert_eq!(json_of(&log.with_flac(flac))["schema_version"], "1.3");
}

fn ctdb_mutated(result: &str, f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&ctdb_log(result));
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_ctdb_match_without_the_external_verification_to_go_with_it() {
    let errors = ctdb_mutated("matched", |v| {
        v["external_verification"]["evidence"] = "not_tested".into();
        v["external_verification"]["value"] = Value::Null;
    });
    assert!(
        errors.iter().any(|e| e.contains("external_verification")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_database_evidence_when_neither_database_matched() {
    let errors = ctdb_mutated("no_match", |v| {
        v["external_verification"]["evidence"] = "database".into();
        v["external_verification"]["value"] = "CTDB".into();
    });
    assert!(
        errors.iter().any(|e| e.contains("external_verification")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_confidence_that_contradicts_the_ctdb_result() {
    let errors = ctdb_mutated("matched", |v| v["ctdb"]["confidence"] = Value::Null);
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
    let errors = ctdb_mutated("matched", |v| v["ctdb"]["confidence"] = 0.into());
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["confidence"] = 3.into());
    assert!(
        errors.iter().any(|e| e.contains("confidence")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_an_unknown_ctdb_result_and_a_lookup_that_never_happened() {
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["result"] = "accurate".into());
    assert!(errors.iter().any(|e| e.contains("result")), "{errors:?}");
    let errors = ctdb_mutated("not_looked_up", |v| v["ctdb"]["result"] = "no_match".into());
    assert!(
        errors.iter().any(|e| e.contains("response_source")),
        "{errors:?}"
    );
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["response_source"] = "none".into());
    assert!(
        errors.iter().any(|e| e.contains("response_source")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_missing_id_url_crc_or_reason() {
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["toc_id"] = Value::Null);
    assert!(errors.iter().any(|e| e.contains("toc_id")), "{errors:?}");
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["crc32"] = "xyz".into());
    assert!(errors.iter().any(|e| e.contains("crc32")), "{errors:?}");
    let errors = ctdb_mutated("no_match", |v| v["ctdb"]["lookup_url"] = Value::Null);
    assert!(
        errors.iter().any(|e| e.contains("lookup_url")),
        "{errors:?}"
    );
    let errors = ctdb_mutated("not_computed", |v| v["ctdb"]["reason"] = Value::Null);
    assert!(errors.iter().any(|e| e.contains("reason")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_ctdb_block_in_an_older_schema() {
    let errors = ctdb_mutated("no_match", |v| v["schema_version"] = "1.2".into());
    assert!(errors.iter().any(|e| e.contains("1.3")), "{errors:?}");
}

#[test]
fn the_markdown_reports_the_ctdb_result_without_calling_anything_verified() {
    for result in CTDB_RESULTS {
        let text = render_rip_markdown(&ctdb_log(result));
        assert!(text.contains("## CTDB"), "{text}");
        assert!(text.contains(&format!("Result: {result}")), "{text}");
        let lower = text.to_lowercase();
        assert!(!lower.contains("ctdb verified"), "{text}");
        assert!(!lower.contains("status: verified"), "{text}");
    }
    let matched = render_rip_markdown(&ctdb_log("matched"));
    assert!(matched.contains("confidence 9"), "{matched}");
}

#[test]
fn the_ctdb_meaning_never_says_verified_and_says_what_a_miss_means() {
    let lower = ctdb_meaning().to_lowercase();
    assert!(!lower.contains("verified"), "{lower}");
    assert!(!lower.contains("accurate"), "{lower}");
    assert!(lower.contains("no match"), "{lower}");
}

// ---- Validated offset (schema 1.4) ----

fn mdm2_drive() -> DriveInfo {
    let mut data = INQUIRY.to_vec();
    data[32..36].copy_from_slice(b"MDM2");
    DriveInfo::from_parts(
        'G',
        Ok(parse_inquiry(&data).unwrap()),
        Ok(WindowsDeviceInfo {
            letter: 'G',
            instance_id: None,
            friendly_name: None,
            bus_type: BusType::Sata,
            driver_version: None,
            driver_provider: None,
            driver_date: None,
        }),
    )
}

fn recorded_validation() -> drive_characterization::OffsetValidation {
    drive_characterization::ValidationSet::bundled()
        .lookup("hp HLDS", "DVDROM DUD1N", "MDM2", 6)
        .expect("the recorded validation")
        .clone()
}

fn validated_log() -> RipLog {
    log_on(
        mdm2_drive(),
        &clean_result(),
        OffsetApplied::validated(6, &recorded_validation()),
    )
}

#[test]
fn a_validated_offset_makes_the_log_schema_1_4_and_validates() {
    let json = json_of(&validated_log());
    assert_eq!(json["schema_version"], "1.4");
    assert_eq!(json["offset"]["samples"], 6);
    assert_eq!(json["offset"]["validated_for_physical_drive"], true);
    assert_eq!(
        json["offset"]["validation"]["record"],
        "docs/offset-validation.md"
    );
    assert_eq!(
        json["offset"]["validation"]["measurements"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(validate_rip_log_json(&json), Ok(()));
}

#[test]
fn the_other_blocks_never_lower_the_schema_below_1_4() {
    let log = validated_log()
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record("no_match"));
    let flac = flac_passed(&log);
    let log = log.with_flac(flac);
    let json = json_of(&log);
    assert_eq!(json["schema_version"], "1.4");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
}

#[test]
fn an_unvalidated_offset_has_no_validation_block_and_keeps_its_schema() {
    let log = log_for(&clean_result(), OffsetApplied::user_supplied(6));
    let json = json_of(&log);
    assert_eq!(json["schema_version"], "1.0");
    assert_eq!(json["offset"]["validated_for_physical_drive"], false);
    assert!(json["offset"].get("validation").is_none());
}

fn validated_mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&validated_log());
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_validated_offset_without_its_record() {
    let errors = validated_mutated(|v| {
        v["offset"].as_object_mut().unwrap().remove("validation");
    });
    assert!(
        errors.iter().any(|e| e.contains("validation")),
        "{errors:?}"
    );
    let errors =
        validated_mutated(|v| v["offset"]["validation"]["measurements"] = serde_json::json!([]));
    assert!(
        errors.iter().any(|e| e.contains("measurements")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_record_that_does_not_fit_the_offset_or_the_drive() {
    let errors = validated_mutated(|v| v["offset"]["samples"] = 7.into());
    assert!(
        errors.iter().any(|e| e.contains("correction_samples")),
        "{errors:?}"
    );
    // The log says another firmware revision than the record covers.
    let errors =
        validated_mutated(|v| v["offset"]["validation"]["firmware_revision"] = "ZZZZ".into());
    assert!(errors.iter().any(|e| e.contains("drive")), "{errors:?}");
    let errors =
        validated_mutated(|v| v["offset"]["validation"]["product"] = "DVDROM OTHER".into());
    assert!(errors.iter().any(|e| e.contains("drive")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_record_on_an_offset_that_is_not_validated() {
    let errors = validated_mutated(|v| v["offset"]["validated_for_physical_drive"] = false.into());
    assert!(
        errors.iter().any(|e| e.contains("validation")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_a_validated_offset_in_an_older_schema() {
    let errors = validated_mutated(|v| v["schema_version"] = "1.3".into());
    assert!(errors.iter().any(|e| e.contains("1.4")), "{errors:?}");
}

#[test]
fn the_markdown_says_the_offset_is_validated_and_names_the_record() {
    let text = render_rip_markdown(&validated_log());
    assert!(
        text.contains("Validated for this physical drive: yes"),
        "{text}"
    );
    assert!(text.contains("docs/offset-validation.md"), "{text}");
    assert!(text.contains("Limits:"), "{text}");
    // The offset section never claims more than a recorded measurement of this drive.
    let section = text.split("## Offset").nth(1).unwrap();
    let section = section
        .split(
            "
## ",
        )
        .next()
        .unwrap()
        .to_lowercase();
    assert!(!section.contains("verified"), "{section}");
    assert!(!section.contains("accurate"), "{section}");
}

#[test]
fn the_validator_rejects_a_ctdb_crc_without_its_scope() {
    let errors = ctdb_mutated("no_match", |v| {
        v["ctdb"]["crc32_scope"] = serde_json::Value::Null
    });
    assert!(
        errors.iter().any(|e| e.contains("crc32_scope")),
        "{errors:?}"
    );
    let errors = ctdb_mutated("not_computed", |v| {
        v["ctdb"]["crc32_scope"] = "all frames".into()
    });
    assert!(
        errors.iter().any(|e| e.contains("crc32_scope")),
        "{errors:?}"
    );
}

#[test]
fn the_markdown_states_what_the_ctdb_crc_covers() {
    let text = render_rip_markdown(&ctdb_log("no_match"));
    assert!(
        text.contains("CRC32 covers: all frames of the track"),
        "{text}"
    );
}

// ---- What the databases said, in words (used for the FLAC comment) ----

#[test]
fn the_database_summary_says_what_was_consulted_and_found() {
    let none = log_for(&clean_result(), OffsetApplied::none());
    assert_eq!(none.database_summary(), "no database was consulted");

    // A computed but not looked up checksum is not a consultation.
    let computed = none
        .clone()
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record("not_looked_up"));
    assert_eq!(computed.database_summary(), "no database was consulted");

    let ctdb = ctdb_log("matched");
    assert_eq!(ctdb.database_summary(), "CTDB matched (confidence 9)");

    let ar =
        log_for(&clean_result(), OffsetApplied::none()).with_accuraterip(ar_record("matched_v2"));
    assert_eq!(
        ar.database_summary(),
        "AccurateRip matched (v2 checksum, confidence 5)"
    );

    let both = log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("matched_v1_and_v2"))
        .with_ctdb(ctdb_record("matched"));
    assert_eq!(
        both.database_summary(),
        "AccurateRip matched (v1 checksum, confidence 12; v2 checksum, confidence 5); CTDB matched (confidence 9)"
    );
}

#[test]
fn a_miss_is_reported_as_nothing_found_never_as_a_problem() {
    let miss = log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("no_match"))
        .with_ctdb(ctdb_record("disc_not_in_database"));
    assert_eq!(
        miss.database_summary(),
        "AccurateRip consulted, no match; CTDB consulted, disc not in the database"
    );
    let mixed = log_for(&clean_result(), OffsetApplied::none())
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record("no_match"));
    assert_eq!(mixed.database_summary(), "CTDB consulted, no match");
}

#[test]
fn the_database_summary_never_says_verified() {
    for ar in AR_RESULTS {
        for ct in CTDB_RESULTS {
            let log = log_for(&clean_result(), OffsetApplied::none())
                .with_accuraterip(ar_record(ar))
                .with_ctdb(ctdb_record(ct));
            let lower = log
                .database_summary()
                .to_lowercase()
                .replace("accuraterip", "");
            assert!(!lower.contains("verified"), "{ar} {ct}: {lower}");
            assert!(!lower.contains("accurate"), "{ar} {ct}: {lower}");
        }
    }
}

// ---- Metadata block (schema 1.5) ----

fn metadata_record(source: &str) -> MetadataRecord {
    let file = source == "file";
    MetadataRecord {
        source: source.into(),
        evidence: if file { "user_supplied" } else { "advertised" }.into(),
        file: file.then(|| "album.json".to_string()),
        file_sha256: file.then(|| "ab".repeat(32)),
        layout: "album".into(),
        album: MetadataAlbumRecord {
            title: "Album".into(),
            artist: "Band".into(),
            date: Some("1999".into()),
            genre: None,
            disc: 1,
            disc_total: 1,
            musicbrainz_release_id: None,
            musicbrainz_release_group_id: None,
        },
        track: MetadataTrackRecord {
            number: 2,
            title: "Two".into(),
            artist: "Guest".into(),
            musicbrainz_recording_id: None,
        },
    }
}

fn metadata_log(source: &str) -> RipLog {
    log_for(&clean_result(), OffsetApplied::none()).with_metadata(metadata_record(source))
}

#[test]
fn each_metadata_source_makes_a_valid_schema_1_5_log() {
    for source in ["file", "cd-text"] {
        let json = json_of(&metadata_log(source));
        assert_eq!(json["schema_version"], "1.5", "{source}");
        assert_eq!(json["metadata"]["source"], source);
        assert_eq!(validate_rip_log_json(&json), Ok(()), "{source}");
    }
    assert!(json_of(&log_for(&clean_result(), OffsetApplied::none()))
        .get("metadata")
        .is_none());
}

#[test]
fn the_other_blocks_never_lower_a_schema_1_5_log() {
    let log = metadata_log("file")
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record("no_match"));
    let flac = flac_passed(&log);
    let json = json_of(&log.with_flac(flac));
    assert_eq!(json["schema_version"], "1.5");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
    // A validated offset (1.4) is raised to 1.5, not the other way round.
    let validated = validated_log().with_metadata(metadata_record("file"));
    assert_eq!(json_of(&validated)["schema_version"], "1.5");
    assert_eq!(validate_rip_log_json(&json_of(&validated)), Ok(()));
}

fn metadata_mutated(source: &str, f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&metadata_log(source));
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_file_source_without_its_file_and_hash() {
    let errors = metadata_mutated("file", |v| v["metadata"]["file"] = Value::Null);
    assert!(
        errors.iter().any(|e| e.contains("metadata.file")),
        "{errors:?}"
    );
    let errors = metadata_mutated("file", |v| v["metadata"]["file_sha256"] = "xyz".into());
    assert!(
        errors.iter().any(|e| e.contains("file_sha256")),
        "{errors:?}"
    );
}

#[test]
fn the_validator_rejects_cd_text_that_claims_a_file_and_the_wrong_evidence() {
    let errors = metadata_mutated("cd-text", |v| v["metadata"]["file"] = "album.json".into());
    assert!(
        errors.iter().any(|e| e.contains("metadata.file")),
        "{errors:?}"
    );
    let errors = metadata_mutated("cd-text", |v| {
        v["metadata"]["evidence"] = "confirmed".into()
    });
    assert!(errors.iter().any(|e| e.contains("evidence")), "{errors:?}");
    let errors = metadata_mutated("file", |v| v["metadata"]["evidence"] = "advertised".into());
    assert!(errors.iter().any(|e| e.contains("evidence")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_record_that_does_not_fit_the_log() {
    // The record is for another track than the one this log is about.
    let errors = metadata_mutated("file", |v| v["metadata"]["track"]["number"] = 5.into());
    assert!(errors.iter().any(|e| e.contains("track")), "{errors:?}");
    let errors = metadata_mutated("file", |v| v["metadata"]["album"]["title"] = "".into());
    assert!(errors.iter().any(|e| e.contains("title")), "{errors:?}");
    let errors = metadata_mutated("file", |v| v["metadata"]["track"]["artist"] = "  ".into());
    assert!(errors.iter().any(|e| e.contains("artist")), "{errors:?}");
    let errors = metadata_mutated("file", |v| {
        v["metadata"]["album"]["disc"] = 3.into();
        v["metadata"]["album"]["disc_total"] = 2.into();
    });
    assert!(errors.iter().any(|e| e.contains("disc")), "{errors:?}");
    let errors = metadata_mutated("file", |v| v["metadata"]["layout"] = "tree".into());
    assert!(errors.iter().any(|e| e.contains("layout")), "{errors:?}");
    let errors = metadata_mutated("file", |v| v["metadata"]["source"] = "musicbrainz".into());
    assert!(errors.iter().any(|e| e.contains("source")), "{errors:?}");
}

#[test]
fn the_validator_rejects_a_metadata_block_in_an_older_schema() {
    let errors = metadata_mutated("file", |v| v["schema_version"] = "1.4".into());
    assert!(errors.iter().any(|e| e.contains("1.5")), "{errors:?}");
}

#[test]
fn the_markdown_names_the_source_of_the_metadata() {
    let file = render_rip_markdown(&metadata_log("file"));
    assert!(file.contains("## Metadata"), "{file}");
    assert!(file.contains("album.json"), "{file}");
    assert!(file.contains(&"ab".repeat(32)), "{file}");
    assert!(file.contains("Title: Two"), "{file}");
    let cd = render_rip_markdown(&metadata_log("cd-text"));
    assert!(cd.contains("CD-Text"), "{cd}");
    assert!(cd.contains("advertised"), "{cd}");
    for text in [&file, &cd] {
        let section = text.split("## Metadata").nth(1).unwrap();
        let section = section.split("\n## ").next().unwrap().to_lowercase();
        assert!(!section.contains("verified"), "{section}");
        assert!(!section.contains("accurate"), "{section}");
    }
}

// ---- CUE block (schema 1.6) ----

fn cue_record() -> CueRecord {
    CueRecord {
        file: "Band/1999 - Album/Album.cue".into(),
        sha256: "cd".repeat(32),
        tracks: 3,
        index_00: false,
        isrc: false,
        catalog: false,
        note: "no INDEX 00, ISRC or CATALOG lines: the sub-channel is not read".into(),
    }
}

fn cue_log() -> RipLog {
    metadata_log("file").with_cue(cue_record())
}

#[test]
fn a_cue_block_makes_a_valid_schema_1_6_log_and_nothing_lowers_it() {
    let json = json_of(&cue_log());
    assert_eq!(json["schema_version"], "1.6");
    assert_eq!(json["cue"]["file"], "Band/1999 - Album/Album.cue");
    assert_eq!(validate_rip_log_json(&json), Ok(()));

    let log = cue_log()
        .with_accuraterip(ar_record("not_looked_up"))
        .with_ctdb(ctdb_record("no_match"));
    let flac = flac_passed(&log);
    let json = json_of(&log.with_flac(flac).with_metadata(metadata_record("file")));
    assert_eq!(json["schema_version"], "1.6");
    assert_eq!(validate_rip_log_json(&json), Ok(()));

    assert!(json_of(&metadata_log("file")).get("cue").is_none());
}

fn cue_mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&cue_log());
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_sheet_that_claims_what_the_tool_cannot_know() {
    for key in ["index_00", "isrc", "catalog"] {
        let errors = cue_mutated(|v| v["cue"][key] = true.into());
        assert!(errors.iter().any(|e| e.contains(key)), "{key}: {errors:?}");
        let errors = cue_mutated(|v| v["cue"][key] = Value::Null);
        assert!(errors.iter().any(|e| e.contains(key)), "{key}: {errors:?}");
    }
}

#[test]
fn the_validator_rejects_a_cue_block_with_bad_fields_or_in_an_older_schema() {
    let errors = cue_mutated(|v| v["cue"]["file"] = "Album.txt".into());
    assert!(errors.iter().any(|e| e.contains("cue.file")), "{errors:?}");
    let errors = cue_mutated(|v| v["cue"]["sha256"] = "xyz".into());
    assert!(errors.iter().any(|e| e.contains("sha256")), "{errors:?}");
    let errors = cue_mutated(|v| v["cue"]["tracks"] = 0.into());
    assert!(errors.iter().any(|e| e.contains("tracks")), "{errors:?}");
    let errors = cue_mutated(|v| v["cue"]["note"] = "".into());
    assert!(errors.iter().any(|e| e.contains("note")), "{errors:?}");
    let errors = cue_mutated(|v| v["schema_version"] = "1.5".into());
    assert!(errors.iter().any(|e| e.contains("1.6")), "{errors:?}");
}

#[test]
fn the_markdown_names_the_sheet_and_its_limits() {
    let text = render_rip_markdown(&cue_log());
    assert!(text.contains("## CUE sheet"), "{text}");
    assert!(text.contains("Band/1999 - Album/Album.cue"), "{text}");
    assert!(text.contains(&"cd".repeat(32)), "{text}");
    assert!(text.contains("no INDEX 00, ISRC or CATALOG"), "{text}");
    let section = text.split("## CUE sheet").nth(1).unwrap();
    let section = section.split("\n## ").next().unwrap().to_lowercase();
    assert!(!section.contains("verified"), "{section}");
    assert!(!section.contains("accurate"), "{section}");
}

// ---- cover block (schema 1.7) ----

fn cover_record() -> CoverRecord {
    CoverRecord {
        file: "cover.jpg".into(),
        sha256: "ab".repeat(32),
        media_type: "image/jpeg".into(),
        width: 500,
        height: 500,
        bytes: 61_440,
        embedded: true,
        source: "user_supplied_file".into(),
        note: "decoration only: a picture says nothing about the rip".into(),
    }
}

fn cover_log() -> RipLog {
    let log = metadata_log("file");
    let flac = flac_passed(&log);
    log.with_flac(flac).with_cover(cover_record())
}

#[test]
fn a_cover_block_makes_a_valid_schema_1_7_log_and_nothing_lowers_it() {
    let json = json_of(&cover_log());
    assert_eq!(json["schema_version"], "1.7");
    assert_eq!(json["cover"]["file"], "cover.jpg");
    assert_eq!(json["cover"]["embedded"], true);
    assert_eq!(validate_rip_log_json(&json), Ok(()));

    let log = cover_log().with_cue(cue_record());
    assert_eq!(json_of(&log)["schema_version"], "1.7");
    assert!(json_of(&metadata_log("file")).get("cover").is_none());
}

fn cover_mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&cover_log());
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_cover_block_that_claims_more_than_it_knows() {
    let errors = cover_mutated(|v| v["cover"]["source"] = "coverartarchive".into());
    assert!(
        errors.iter().any(|e| e.contains("cover.source")),
        "{errors:?}"
    );
    let errors = cover_mutated(|v| v["cover"]["embedded"] = false.into());
    assert!(errors.iter().any(|e| e.contains("embedded")), "{errors:?}");
    let errors = cover_mutated(|v| v["cover"]["media_type"] = "image/gif".into());
    assert!(
        errors.iter().any(|e| e.contains("media_type")),
        "{errors:?}"
    );
    let errors = cover_mutated(|v| v["cover"]["sha256"] = "xyz".into());
    assert!(errors.iter().any(|e| e.contains("sha256")), "{errors:?}");
    let errors = cover_mutated(|v| v["cover"]["width"] = 0.into());
    assert!(errors.iter().any(|e| e.contains("width")), "{errors:?}");
    let errors = cover_mutated(|v| v["cover"]["bytes"] = 6_000_000.into());
    assert!(errors.iter().any(|e| e.contains("bytes")), "{errors:?}");
    let errors = cover_mutated(|v| v["cover"]["file"] = "".into());
    assert!(
        errors.iter().any(|e| e.contains("cover.file")),
        "{errors:?}"
    );
    let errors = cover_mutated(|v| v["cover"]["note"] = "".into());
    assert!(errors.iter().any(|e| e.contains("note")), "{errors:?}");
}

#[test]
fn a_cover_block_needs_schema_1_7_and_a_flac_file_to_be_embedded_in() {
    let errors = cover_mutated(|v| v["schema_version"] = "1.6".into());
    assert!(errors.iter().any(|e| e.contains("1.7")), "{errors:?}");
    let errors = cover_mutated(|v| {
        v.as_object_mut().unwrap().remove("flac");
    });
    assert!(errors.iter().any(|e| e.contains("flac")), "{errors:?}");
}

#[test]
fn the_markdown_names_the_picture_and_calls_it_decoration() {
    let text = render_rip_markdown(&cover_log());
    assert!(text.contains("## Cover picture"), "{text}");
    assert!(text.contains("cover.jpg"), "{text}");
    assert!(text.contains(&"ab".repeat(32)), "{text}");
    assert!(text.contains("decoration"), "{text}");
    let section = text.split("## Cover picture").nth(1).unwrap();
    let section = section
        .split(
            "
## ",
        )
        .next()
        .unwrap()
        .to_lowercase();
    assert!(!section.contains("verified"), "{section}");
    assert!(!section.contains("accurate"), "{section}");
}

// ---- subchannel block (schema 1.8) ----

fn subchannel_record() -> SubchannelRecord {
    SubchannelRecord {
        file: "scan.json".into(),
        sha256: "ef".repeat(32),
        pregap_start_lba: Some(119_390),
        pregap_sectors: Some(383),
        isrc: Some("USRC17607839".into()),
        mcn: Some("0028941381828".into()),
        evidence: "advertised_by_disc_crc_checked".into(),
        note: "what the disc advertises in its Q sub-channel, not compared with any database"
            .into(),
    }
}

fn subchannel_log() -> RipLog {
    cover_log().with_subchannel(subchannel_record())
}

#[test]
fn a_subchannel_block_makes_a_valid_schema_1_8_log_and_nothing_lowers_it() {
    let json = json_of(&subchannel_log());
    assert_eq!(json["schema_version"], "1.8");
    assert_eq!(json["subchannel"]["file"], "scan.json");
    assert_eq!(json["subchannel"]["isrc"], "USRC17607839");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
    let json = json_of(&metadata_log("file").with_subchannel(subchannel_record()));
    assert_eq!(json["schema_version"], "1.8");
    assert_eq!(validate_rip_log_json(&json), Ok(()));
    assert!(json_of(&cover_log()).get("subchannel").is_none());
}

fn sub_mutated(f: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut v = json_of(&subchannel_log());
    f(&mut v);
    validate_rip_log_json(&v).expect_err("the change must be rejected")
}

#[test]
fn the_validator_rejects_a_subchannel_block_that_claims_more_than_a_scan_could_read() {
    let errors = sub_mutated(|v| v["subchannel"]["evidence"] = "verified".into());
    assert!(errors.iter().any(|e| e.contains("evidence")), "{errors:?}");
    let errors = sub_mutated(|v| v["subchannel"]["sha256"] = "xyz".into());
    assert!(errors.iter().any(|e| e.contains("sha256")), "{errors:?}");
    let errors = sub_mutated(|v| v["subchannel"]["isrc"] = "us-rc".into());
    assert!(errors.iter().any(|e| e.contains("isrc")), "{errors:?}");
    let errors = sub_mutated(|v| v["subchannel"]["mcn"] = "4006381333932".into());
    assert!(errors.iter().any(|e| e.contains("mcn")), "{errors:?}");
    let errors = sub_mutated(|v| v["subchannel"]["pregap_sectors"] = 0.into());
    assert!(errors.iter().any(|e| e.contains("pregap")), "{errors:?}");
    let errors = sub_mutated(|v| {
        v["subchannel"]["pregap_start_lba"] = Value::Null;
    });
    assert!(errors.iter().any(|e| e.contains("pregap")), "{errors:?}");
    let errors = sub_mutated(|v| v["subchannel"]["file"] = "".into());
    assert!(
        errors.iter().any(|e| e.contains("subchannel.file")),
        "{errors:?}"
    );
    let errors = sub_mutated(|v| v["subchannel"]["note"] = "".into());
    assert!(errors.iter().any(|e| e.contains("note")), "{errors:?}");
    let errors = sub_mutated(|v| v["schema_version"] = "1.7".into());
    assert!(errors.iter().any(|e| e.contains("1.8")), "{errors:?}");
}

#[test]
fn a_sheet_may_claim_index_00_isrc_or_catalog_only_with_a_subchannel_block() {
    // Without a block the flags must be false, as before.
    for key in ["index_00", "isrc", "catalog"] {
        let errors = cue_mutated(|v| v["cue"][key] = true.into());
        assert!(errors.iter().any(|e| e.contains(key)), "{key}: {errors:?}");
    }
    // With one they may be true.
    let mut v = json_of(&subchannel_log().with_cue(cue_record()));
    for key in ["index_00", "isrc", "catalog"] {
        v["cue"][key] = true.into();
    }
    assert_eq!(validate_rip_log_json(&v), Ok(()));
    // But never anything other than a boolean.
    v["cue"]["isrc"] = Value::Null;
    assert!(validate_rip_log_json(&v).is_err());
}

#[test]
fn the_markdown_names_the_scan_and_says_what_the_values_are() {
    let text = render_rip_markdown(&subchannel_log());
    assert!(text.contains("## Sub-channel scan"), "{text}");
    assert!(text.contains("scan.json"), "{text}");
    assert!(text.contains("USRC17607839"), "{text}");
    assert!(text.contains("0028941381828"), "{text}");
    assert!(text.contains("advertises"), "{text}");
    let section = text.split("## Sub-channel scan").nth(1).unwrap();
    let section = section
        .split(
            "
## ",
        )
        .next()
        .unwrap()
        .to_lowercase();
    assert!(!section.contains("verified"), "{section}");
    assert!(!section.contains("accurate"), "{section}");
}
