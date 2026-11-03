use cd_extraction::EdgeRead;
use drive_characterization::{
    assess_lead_out, assess_pregap, EDGE_PROBE_SECTORS, PREGAP_PROBE_LBA,
};
use drive_discovery::{parse_toc, Evidence, Toc};

const TOC_AUDIO: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");

fn toc() -> Toc {
    parse_toc(TOC_AUDIO).unwrap()
}

/// A TOC whose first track starts at LBA 300, which is how a disc with hidden audio before
/// track 1 appears.
fn toc_with_hidden_audio_candidate() -> Toc {
    let mut data = TOC_AUDIO.to_vec();
    data[4 + 4..4 + 8].copy_from_slice(&300u32.to_be_bytes());
    parse_toc(&data).unwrap()
}

fn delivered(all_zero: bool) -> EdgeRead {
    EdgeRead::Delivered {
        sectors: EDGE_PROBE_SECTORS,
        all_zero,
    }
}

fn rejected() -> EdgeRead {
    EdgeRead::Rejected {
        key_name: "ILLEGAL REQUEST".into(),
        asc: 0x21,
        ascq: 0,
    }
}

// ---- pregap / hidden track one audio -----------------------------------------------------

#[test]
fn the_pregap_probe_starts_two_seconds_before_lba_zero() {
    assert_eq!(PREGAP_PROBE_LBA, -150);
}

#[test]
fn a_readable_silent_pregap_is_confirmed_and_not_a_hidden_track() {
    let fact = assess_pregap(&toc(), Some(&delivered(true)));
    assert_eq!(fact.evidence, Evidence::Confirmed);
    let f = fact.value.unwrap();
    assert!(!f.htoa_candidate);
    let read = f.read.unwrap();
    assert_eq!(read.outcome, "delivered");
    assert_eq!(read.lba, -150);
    assert_eq!(read.all_zero, Some(true));
    assert!(
        f.notes.iter().any(|n| n.contains("silence")),
        "{:?}",
        f.notes
    );
}

#[test]
fn audio_in_the_pregap_is_called_out() {
    let f = assess_pregap(&toc(), Some(&delivered(false)))
        .value
        .unwrap();
    assert!(
        f.notes.iter().any(|n| n.contains("hidden")),
        "{:?}",
        f.notes
    );
}

#[test]
fn a_first_track_that_starts_after_lba_zero_is_a_hidden_audio_candidate() {
    let f = assess_pregap(&toc_with_hidden_audio_candidate(), Some(&delivered(true)))
        .value
        .unwrap();
    assert!(f.htoa_candidate);
    assert!(
        f.notes.iter().any(|n| n.contains("starts at LBA 300")),
        "{:?}",
        f.notes
    );
}

#[test]
fn a_drive_that_refuses_the_pregap_is_disproven_and_a_candidate_disc_is_flagged() {
    let fact = assess_pregap(&toc_with_hidden_audio_candidate(), Some(&rejected()));
    assert_eq!(fact.evidence, Evidence::Disproven);
    let f = fact.value.unwrap();
    assert_eq!(f.read.unwrap().outcome, "rejected");
    assert!(
        f.notes.iter().any(|n| n.contains("cannot read")),
        "{:?}",
        f.notes
    );
}

#[test]
fn a_failed_pregap_probe_is_unknown_with_the_reason() {
    let fact = assess_pregap(&toc(), Some(&EdgeRead::Failed("command timed out".into())));
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert_eq!(
        fact.value.unwrap().read.unwrap().detail.as_deref(),
        Some("command timed out")
    );
}

#[test]
fn a_skipped_pregap_probe_is_not_tested_not_unknown() {
    let fact = assess_pregap(&toc(), None);
    assert_eq!(fact.evidence, Evidence::NotTested);
    assert!(fact.value.is_none());
    assert!(fact.source.contains("not run"), "{}", fact.source);
}

// ---- lead-out overread -------------------------------------------------------------------

#[test]
fn reading_past_the_lead_out_is_confirmed_and_explained() {
    let fact = assess_lead_out(&toc(), Some(&delivered(true)));
    assert_eq!(fact.evidence, Evidence::Confirmed);
    let f = fact.value.unwrap();
    assert_eq!(f.leadout_lba, 45_000);
    assert_eq!(f.read.unwrap().lba, 45_000);
    assert!(
        f.notes.iter().any(|n| n.contains("positive")),
        "{:?}",
        f.notes
    );
}

#[test]
fn a_drive_that_refuses_to_read_past_the_lead_out_is_disproven_with_the_consequence() {
    let fact = assess_lead_out(&toc(), Some(&rejected()));
    assert_eq!(fact.evidence, Evidence::Disproven);
    let f = fact.value.unwrap();
    assert!(f.notes.iter().any(|n| n.contains("last")), "{:?}", f.notes);
}

#[test]
fn a_failed_lead_out_probe_is_unknown() {
    let fact = assess_lead_out(&toc(), Some(&EdgeRead::Failed("x".into())));
    assert_eq!(fact.evidence, Evidence::Unknown);
}

#[test]
fn a_skipped_lead_out_probe_is_not_tested() {
    let fact = assess_lead_out(&toc(), None);
    assert_eq!(fact.evidence, Evidence::NotTested);
    assert!(fact.value.is_none());
}

#[test]
fn a_toc_without_a_lead_out_cannot_be_probed() {
    let toc = parse_toc(&TOC_AUDIO[..28]).unwrap();
    let fact = assess_lead_out(&toc, Some(&delivered(true)));
    assert_eq!(fact.evidence, Evidence::Unknown);
    assert!(fact.source.contains("lead-out"), "{}", fact.source);
}

#[test]
fn the_findings_serialize_with_plain_fields() {
    let json =
        serde_json::to_value(assess_pregap(&toc(), Some(&delivered(true))).value.unwrap()).unwrap();
    assert_eq!(json["htoa_candidate"], false);
    assert_eq!(json["read"]["outcome"], "delivered");
    assert_eq!(json["read"]["lba"], -150);
    assert!(json["notes"].is_array());
}
