use cd_extraction::SampleOffset;
use drive_characterization::{find_offset, OffsetSnapshot};
use drive_discovery::{parse_inquiry, Evidence, Inquiry};

const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

fn dud1n() -> Inquiry {
    // The synthetic INQUIRY fixture reports vendor "hp HLDS", product "DVDROM DUD1N".
    parse_inquiry(INQUIRY).unwrap()
}

fn other_drive() -> Inquiry {
    let mut data = INQUIRY.to_vec();
    data[16..32].copy_from_slice(b"SOMETHING ELSE  ");
    parse_inquiry(&data).unwrap()
}

#[test]
fn the_bundled_snapshot_carries_the_entry_documented_in_the_prd() {
    let snapshot = OffsetSnapshot::bundled();
    let entry = snapshot
        .lookup("hp HLDS", "DVDROM DUD1N")
        .expect("DUD1N entry");
    assert_eq!(entry.correction_samples, 6);
    assert_eq!(entry.submissions, 6);
    assert_eq!(entry.agreement_percent, 100);
    assert!(!snapshot.snapshot_date.is_empty());
    assert!(snapshot.source.contains("accuraterip.com"));
}

#[test]
fn lookup_ignores_case_and_extra_spacing_but_nothing_else() {
    let snapshot = OffsetSnapshot::bundled();
    assert!(snapshot.lookup("HP  HLDS ", " dvdrom   dud1n").is_some());
    assert!(snapshot.lookup("hp HLDS", "DVDROM DUD1").is_none());
    assert!(snapshot.lookup("HL-DT-ST", "DVDROM DUD1N").is_none());
}

#[test]
fn a_known_model_gives_a_database_value_that_is_not_validated() {
    let fact = find_offset(&OffsetSnapshot::bundled(), Some(&dud1n()));

    assert_eq!(fact.evidence, Evidence::Database);
    let finding = fact.value.expect("finding");
    assert_eq!(finding.correction_samples, 6);
    assert_eq!(finding.submissions, 6);
    assert_eq!(finding.drive_entry, "hp HLDS - DVDROM DUD1N");
    assert!(!finding.validated_for_physical_drive);
    assert!(
        finding.note.contains("not been measured"),
        "{}",
        finding.note
    );
    assert!(fact.source.contains("AccurateRip"), "{}", fact.source);
    assert!(fact.source.contains(&finding.snapshot_date));
    assert_eq!(finding.sample_offset(), SampleOffset(6));
}

#[test]
fn an_unlisted_model_is_unknown_not_zero() {
    let fact = find_offset(&OffsetSnapshot::bundled(), Some(&other_drive()));
    assert!(fact.value.is_none());
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("no entry"), "{}", fact.source);
    assert!(fact.source.contains("SOMETHING ELSE"), "{}", fact.source);
}

#[test]
fn an_unreadable_identity_is_unknown() {
    let fact = find_offset(&OffsetSnapshot::bundled(), None);
    assert!(fact.value.is_none());
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("identity"), "{}", fact.source);
}

#[test]
fn no_entry_in_the_bundled_snapshot_can_come_out_validated() {
    let snapshot = OffsetSnapshot::bundled();
    for entry in &snapshot.entries {
        let (vendor, product) = entry.drive.split_once(" - ").expect("vendor - product");
        let mut data = INQUIRY.to_vec();
        data[8..16].copy_from_slice(format!("{vendor:<8}").as_bytes());
        data[16..32].copy_from_slice(format!("{product:<16}").as_bytes());
        let inquiry = parse_inquiry(&data).unwrap();
        let finding = find_offset(&snapshot, Some(&inquiry)).value.unwrap();
        assert!(!finding.validated_for_physical_drive, "{}", entry.drive);
    }
}

const CUSTOM: &str = r#"{
  "format": 1,
  "source": "user-supplied list",
  "snapshot_date": "2026-01-01",
  "entries": [
    { "drive": "ACME - CD 9000", "correction_samples": -24, "submissions": 31, "agreement_percent": 97 },
    { "drive": "ACME - CD 9001", "correction_samples": 0,   "submissions": 4,  "agreement_percent": 100 }
  ]
}"#;

#[test]
fn a_user_supplied_snapshot_can_replace_the_bundled_one() {
    let snapshot = OffsetSnapshot::from_json(CUSTOM).unwrap();
    assert_eq!(snapshot.entries.len(), 2);
    let entry = snapshot.lookup("ACME", "CD 9000").unwrap();
    assert_eq!(entry.correction_samples, -24);
    assert_eq!(
        snapshot
            .lookup("ACME", "CD 9001")
            .unwrap()
            .correction_samples,
        0
    );
}

#[test]
fn a_zero_offset_is_a_real_value_not_a_missing_one() {
    let snapshot = OffsetSnapshot::from_json(CUSTOM).unwrap();
    let mut data = INQUIRY.to_vec();
    data[8..16].copy_from_slice(b"ACME    ");
    data[16..32].copy_from_slice(b"CD 9001         ");
    let fact = find_offset(&snapshot, Some(&parse_inquiry(&data).unwrap()));
    assert_eq!(fact.value.unwrap().correction_samples, 0);
    assert_eq!(fact.evidence, Evidence::Database);
}

#[test]
fn malformed_snapshots_are_rejected_with_a_reason() {
    for (json, expect) in [
        ("not json", "not valid JSON"),
        (
            r#"{"format": 2, "source": "x", "snapshot_date": "d", "entries": []}"#,
            "format",
        ),
        (
            r#"{"format": 1, "source": "x", "snapshot_date": "d",
                "entries": [{"drive": "no separator", "correction_samples": 1, "submissions": 1, "agreement_percent": 100}]}"#,
            "vendor - product",
        ),
        (
            r#"{"format": 1, "source": "x", "snapshot_date": "d",
                "entries": [{"drive": "A - B", "correction_samples": 1, "submissions": 1, "agreement_percent": 101}]}"#,
            "agreement",
        ),
        (
            r#"{"format": 1, "source": "x", "snapshot_date": "d", "entries": [
                {"drive": "A - B", "correction_samples": 1, "submissions": 1, "agreement_percent": 100},
                {"drive": "a  -  b", "correction_samples": 2, "submissions": 1, "agreement_percent": 100}]}"#,
            "duplicate",
        ),
    ] {
        let err = OffsetSnapshot::from_json(json).unwrap_err();
        assert!(err.contains(expect), "expected {expect:?} in {err:?}");
    }
}

#[test]
fn the_finding_serializes_with_the_fields_the_schema_documents() {
    let fact = find_offset(&OffsetSnapshot::bundled(), Some(&dud1n()));
    let json = serde_json::to_value(fact.value.unwrap()).unwrap();
    assert_eq!(json["correction_samples"], 6);
    assert_eq!(json["validated_for_physical_drive"], false);
    assert_eq!(json["drive_entry"], "hp HLDS - DVDROM DUD1N");
    assert!(json["snapshot_date"].is_string());
    assert!(json["convention"].as_str().unwrap().contains("correction"));
}

const WITH_UNUSABLE_ROWS: &str = r#"{
  "format": 1,
  "source": "test list",
  "snapshot_date": "2026-11-03",
  "entries": [
    { "drive": "ACME - CD 9000", "correction_samples": 6, "submissions": 31, "agreement_percent": 97 }
  ],
  "purged": ["ACME - CD 1234"],
  "ambiguous": ["ACME - CD 5678"]
}"#;

fn acme(product: &str) -> Inquiry {
    let mut data = INQUIRY.to_vec();
    data[8..16].copy_from_slice(b"ACME    ");
    let mut field = [b' '; 16];
    field[..product.len()].copy_from_slice(product.as_bytes());
    data[16..32].copy_from_slice(&field);
    parse_inquiry(&data).unwrap()
}

#[test]
fn a_drive_listed_as_purged_has_no_offset_and_the_reason_is_given() {
    let snapshot = OffsetSnapshot::from_json(WITH_UNUSABLE_ROWS).unwrap();
    let fact = find_offset(&snapshot, Some(&acme("CD 1234")));
    assert_eq!(fact.value, None);
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("Purged"), "{}", fact.source);
    assert!(
        fact.source.contains("no constant offset"),
        "{}",
        fact.source
    );
}

#[test]
fn a_drive_with_conflicting_rows_has_no_offset_and_the_reason_is_given() {
    let snapshot = OffsetSnapshot::from_json(WITH_UNUSABLE_ROWS).unwrap();
    let fact = find_offset(&snapshot, Some(&acme("CD 5678")));
    assert_eq!(fact.value, None);
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("conflicting"), "{}", fact.source);
}

#[test]
fn a_listed_drive_still_resolves_beside_purged_and_ambiguous_ones() {
    let snapshot = OffsetSnapshot::from_json(WITH_UNUSABLE_ROWS).unwrap();
    let fact = find_offset(&snapshot, Some(&acme("CD 9000")));
    assert_eq!(fact.value.unwrap().correction_samples, 6);
}

#[test]
fn lists_without_the_purged_keys_still_load() {
    let snapshot = OffsetSnapshot::from_json(CUSTOM).unwrap();
    assert!(snapshot.purged.is_empty() && snapshot.ambiguous.is_empty());
}

#[test]
fn a_drive_cannot_be_both_listed_and_purged_or_ambiguous() {
    for key in ["purged", "ambiguous"] {
        let json = format!(
            r#"{{"format": 1, "source": "x", "snapshot_date": "d",
                "entries": [{{"drive": "A - B", "correction_samples": 1, "submissions": 1, "agreement_percent": 100}}],
                "{key}": ["a  -  b"]}}"#
        );
        let err = OffsetSnapshot::from_json(&json).unwrap_err();
        assert!(err.contains(key) && err.contains("also"), "{err}");
    }
}
