//! Recorded offset validations: a measurement on a physical drive that the owner has accepted,
//! bound to the drive model, its firmware revision and the offset value.

use drive_characterization::{find_offset, find_offset_validated, OffsetSnapshot, ValidationSet};
use drive_discovery::{parse_inquiry, Evidence, Inquiry};

const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

/// The reference drive as it identifies itself: vendor "hp HLDS", product "DVDROM DUD1N", with
/// the given firmware revision.
fn dud1n_with_revision(revision: &[u8; 4]) -> Inquiry {
    let mut data = INQUIRY.to_vec();
    data[32..36].copy_from_slice(revision);
    parse_inquiry(&data).unwrap()
}

#[test]
fn the_bundled_record_holds_the_owners_validation_of_the_dud1n_offset() {
    let set = ValidationSet::bundled();
    let v = set
        .lookup("hp HLDS", "DVDROM DUD1N", "MDM2", 6)
        .expect("the DUD1N validation");
    assert_eq!(v.correction_samples, 6);
    assert_eq!(v.decided_by, "owner");
    assert_eq!(v.decided_on, "2026-11-03");
    assert_eq!(v.record, "docs/offset-validation.md");
    assert_eq!(v.measurements.len(), 2);
    for e in &v.measurements {
        assert_eq!(e.database, "CTDB");
        assert_eq!(e.track, 2);
        assert!(e.confidence > 0);
        assert!(!e.matched_at_zero, "the control at offset 0 must not match");
    }
    assert!(v.limits.contains("middle track"), "{}", v.limits);
}

#[test]
fn a_validation_applies_only_to_its_model_revision_and_offset() {
    let set = ValidationSet::bundled();
    assert!(set.lookup("hp HLDS", "DVDROM DUD1N", "MDM2", 6).is_some());
    // Case and runs of white space do not matter for names, as in the offset list.
    assert!(set
        .lookup("HP  HLDS", " dvdrom  dud1n", "mdm2", 6)
        .is_some());
    // Anything else does not count.
    assert!(set.lookup("hp HLDS", "DVDROM DUD1N", "MDM3", 6).is_none());
    assert!(set.lookup("hp HLDS", "DVDROM DUD1N", "MDM2", 0).is_none());
    assert!(set.lookup("hp HLDS", "DVDROM DUD1N", "MDM2", 7).is_none());
    assert!(set.lookup("hp HLDS", "DVDROM DUD1N", "MDM2", -6).is_none());
    assert!(set.lookup("hp HLDS", "DVDROM DUD1", "MDM2", 6).is_none());
    assert!(set.lookup("HL-DT-ST", "DVDROM DUD1N", "MDM2", 6).is_none());
}

#[test]
fn the_database_value_becomes_confirmed_only_for_the_recorded_drive() {
    let snapshot = OffsetSnapshot::bundled();
    let set = ValidationSet::bundled();

    let fact = find_offset_validated(&snapshot, &set, Some(&dud1n_with_revision(b"MDM2")));
    assert_eq!(fact.evidence, Evidence::Confirmed);
    let finding = fact.value.expect("finding");
    assert_eq!(finding.correction_samples, 6);
    assert!(finding.validated_for_physical_drive);
    let validation = finding
        .validation
        .as_ref()
        .expect("the evidence is carried");
    assert_eq!(validation.measurements.len(), 2);
    assert!(
        finding.note.contains("docs/offset-validation.md"),
        "{}",
        finding.note
    );
    assert!(
        fact.source.contains("recorded measurement"),
        "{}",
        fact.source
    );
    assert!(
        fact.source.contains("AccurateRip"),
        "the database source stays named"
    );

    // The same model with another firmware revision is the database value again.
    let other = find_offset_validated(&snapshot, &set, Some(&dud1n_with_revision(b"ABCD")));
    assert_eq!(other.evidence, Evidence::Database);
    let finding = other.value.expect("finding");
    assert!(!finding.validated_for_physical_drive);
    assert!(finding.validation.is_none());
}

#[test]
fn without_a_record_the_result_is_exactly_the_database_lookup() {
    let snapshot = OffsetSnapshot::bundled();
    let empty = ValidationSet::empty();
    let inquiry = dud1n_with_revision(b"MDM2");
    assert_eq!(
        find_offset_validated(&snapshot, &empty, Some(&inquiry)),
        find_offset(&snapshot, Some(&inquiry))
    );
    assert_eq!(
        find_offset_validated(&snapshot, &ValidationSet::bundled(), None).evidence,
        Evidence::Unknown
    );
}

fn record(evidence: &str) -> String {
    format!(
        r#"{{"format":1,"validations":[{{"vendor":"v","product":"p","firmware_revision":"r",
        "correction_samples":6,"decided_by":"owner","decided_on":"2026-11-03",
        "record":"docs/offset-validation.md","limits":"some limits","measurements":[{evidence}]}}]}}"#
    )
}

const GOOD: &str = r#"{"database":"CTDB","disc_id":"x","track":2,"crc32_at_offset":"0a594d21",
    "confidence":3,"matched_at_zero":false}"#;

#[test]
fn a_record_must_have_evidence_and_sane_fields() {
    assert!(ValidationSet::from_json(&record(GOOD)).is_ok());
    // No evidence at all.
    assert!(ValidationSet::from_json(&record(""))
        .unwrap_err()
        .contains("measurements"));
    // A match with confidence zero is not a match.
    let zero = GOOD.replace("\"confidence\":3", "\"confidence\":0");
    assert!(ValidationSet::from_json(&record(&zero))
        .unwrap_err()
        .contains("confidence"));
    // A CRC that is not eight hex digits.
    let bad_crc = GOOD.replace("0a594d21", "xyz");
    assert!(ValidationSet::from_json(&record(&bad_crc))
        .unwrap_err()
        .contains("crc32"));
    // A control that matched at offset 0 would not show the offset matters.
    let matched_zero = GOOD.replace("\"matched_at_zero\":false", "\"matched_at_zero\":true");
    assert!(ValidationSet::from_json(&record(&matched_zero))
        .unwrap_err()
        .contains("offset 0"));
}

#[test]
fn an_unknown_format_or_a_duplicate_is_refused() {
    let wrong = record(GOOD).replace("\"format\":1", "\"format\":2");
    assert!(ValidationSet::from_json(&wrong)
        .unwrap_err()
        .contains("format"));
    let one = record(GOOD);
    let entry = &one[one.find("[{").unwrap() + 1..one.rfind("}]").unwrap() + 1];
    let twice = format!("{{\"format\":1,\"validations\":[{entry},{entry}]}}");
    assert!(ValidationSet::from_json(&twice)
        .unwrap_err()
        .contains("duplicate"));
    assert!(ValidationSet::from_json("not json").is_err());
}
