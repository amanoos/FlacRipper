//! The offset page parser, against a hand-written fixture shaped like the real page.

use drive_characterization::{find_offset, OffsetSnapshot};
use drive_discovery::{parse_inquiry, Evidence};
use offset_fetch::parse_offsets_page;

const PAGE: &str = include_str!("fixtures/offsets_page_sample.htm");
const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

/// The fixture has 12 four-cell rows after the header (the short row has three cells).
fn parse() -> OffsetSnapshot {
    parse_offsets_page(PAGE, "2026-11-03", 12).unwrap()
}

#[test]
fn listed_drives_come_out_with_their_offset_submissions_and_agreement() {
    let s = parse();
    let acme = s.lookup("ACME", "CD 9000").unwrap();
    assert_eq!(
        (
            acme.correction_samples,
            acme.submissions,
            acme.agreement_percent
        ),
        (-24, 31, 97)
    );
    let zero = s.lookup("ACME", "CD 9001").unwrap();
    assert_eq!(zero.correction_samples, 0, "zero is a value, not a gap");
    let plus = s.lookup("hp HLDS", "DVDROM DUD1N").unwrap();
    assert_eq!(plus.correction_samples, 6);
}

#[test]
fn the_snapshot_is_dated_and_names_its_source() {
    let s = parse();
    assert_eq!(s.snapshot_date, "2026-11-03");
    assert!(
        s.source.contains("accuraterip.com/driveoffsets.htm"),
        "{}",
        s.source
    );
    assert!(s.source.contains("fetched online"), "{}", s.source);
    assert_eq!(s.format, 1);
}

#[test]
fn entities_and_markup_in_names_are_decoded() {
    let s = parse();
    let e = s.lookup("Fish & Chips Co", "Model \"A\"").unwrap();
    assert_eq!(e.correction_samples, 12);
}

#[test]
fn a_purged_drive_is_recorded_as_purged_and_has_no_entry() {
    let s = parse();
    assert!(s.lookup("Purged Inc", "Wobbly 1").is_none());
    assert_eq!(s.purged, vec!["Purged Inc - Wobbly 1".to_string()]);
}

#[test]
fn duplicate_rows_with_the_same_offset_are_merged_conservatively() {
    let s = parse();
    let e = s.lookup("Dupe Co", "Same Offset").unwrap();
    assert_eq!(e.correction_samples, 6);
    assert_eq!(e.submissions, 744, "submissions are added");
    assert_eq!(e.agreement_percent, 99, "the lowest agreement is kept");
    let listed = s
        .entries
        .iter()
        .filter(|e| e.drive.contains("Same") && e.drive.contains("Offset"))
        .count();
    assert_eq!(listed, 1);
}

#[test]
fn duplicate_rows_with_different_offsets_are_ambiguous_and_give_no_offset() {
    let s = parse();
    assert!(s.lookup("Dupe Co", "Conflict").is_none());
    assert_eq!(s.ambiguous, vec!["Dupe Co - Conflict".to_string()]);
}

#[test]
fn rows_that_cannot_match_a_real_drive_or_do_not_parse_are_left_out() {
    let s = parse();
    let names: Vec<&str> = s.entries.iter().map(|e| e.drive.as_str()).collect();
    assert!(
        !names.iter().any(|n| n.contains("16X12")),
        "no vendor: {names:?}"
    );
    assert!(!names.iter().any(|n| n.contains("Broken")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("Percent")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("Short row")), "{names:?}");
}

#[test]
fn the_result_is_a_valid_list_that_survives_saving_and_loading() {
    let s = parse();
    let json = serde_json::to_string_pretty(&s).unwrap();
    let again = OffsetSnapshot::from_json(&json).unwrap();
    assert_eq!(again, s);
}

#[test]
fn the_reference_drive_resolves_as_database_evidence_never_validated() {
    let s = parse();
    let fact = find_offset(&s, Some(&parse_inquiry(INQUIRY).unwrap()));
    assert_eq!(fact.evidence, Evidence::Database);
    assert!(fact.source.contains("fetched online"), "{}", fact.source);
    let finding = fact.value.unwrap();
    assert_eq!(finding.correction_samples, 6);
    assert!(!finding.validated_for_physical_drive);
}

#[test]
fn a_page_without_the_expected_header_is_an_error_not_a_guess() {
    let changed = PAGE.replace("Correction Offset", "Offset");
    let err = parse_offsets_page(&changed, "d", 1).unwrap_err();
    assert!(err.contains("layout has changed"), "{err}");
}

#[test]
fn a_page_with_too_few_rows_is_an_error() {
    let err = parse_offsets_page(PAGE, "d", 13).unwrap_err();
    assert!(
        err.contains("only 12 rows") && err.contains("at least 13"),
        "{err}"
    );
}

#[test]
fn text_that_is_not_a_page_is_an_error() {
    for text in ["", "not html at all", "<html><body><p>hi</p></body></html>"] {
        assert!(parse_offsets_page(text, "d", 1).is_err(), "{text:?}");
    }
}

/// Run with `OFFSET_PAGE_PATH=<saved page>` and `-- --ignored` to check the parser against a
/// copy of the real page. The page itself is never committed (it carries a copyright notice).
#[test]
#[ignore = "needs a saved copy of the real page in OFFSET_PAGE_PATH"]
fn the_real_page_parses_into_thousands_of_drives() {
    let path = std::env::var("OFFSET_PAGE_PATH").expect("set OFFSET_PAGE_PATH");
    let bytes = std::fs::read(path).unwrap();
    let text: String = bytes.iter().map(|&b| char::from(b)).collect();
    let s = parse_offsets_page(&text, "test", offset_fetch::MIN_REAL_ROWS).unwrap();
    assert!(s.entries.len() > 4000, "{} entries", s.entries.len());
    assert!(!s.purged.is_empty() && !s.ambiguous.is_empty());
    let dud1n = s.lookup("hp HLDS", "DVDROM DUD1N").unwrap();
    assert_eq!(dud1n.correction_samples, 6);
    eprintln!(
        "entries {}, purged {}, ambiguous {}",
        s.entries.len(),
        s.purged.len(),
        s.ambiguous.len()
    );
}
