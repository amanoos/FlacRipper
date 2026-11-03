use mmc_transport::{Sense, SenseError};

const NOT_READY_NO_MEDIA: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");
const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");
const DESCRIPTOR_NO_MEDIA: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/descriptor_not_ready_no_media.bin");
const TRUNCATED: &[u8] = include_bytes!("../../../tests/fixtures/sense/truncated.bin");

#[test]
fn fixed_format_not_ready_no_medium() {
    let s = Sense::parse(NOT_READY_NO_MEDIA).unwrap();
    assert_eq!((s.key, s.asc, s.ascq), (0x02, 0x3A, 0x00));
    assert!(s.is_no_media());
    assert_eq!(s.key_name(), "NOT READY");
    assert_eq!(s.raw, NOT_READY_NO_MEDIA);
}

#[test]
fn fixed_format_medium_error_unrecovered_read() {
    let s = Sense::parse(MEDIUM_ERROR).unwrap();
    assert_eq!((s.key, s.asc, s.ascq), (0x03, 0x11, 0x00));
    assert!(!s.is_no_media());
    assert_eq!(s.key_name(), "MEDIUM ERROR");
}

#[test]
fn descriptor_format_decodes_same_condition() {
    let s = Sense::parse(DESCRIPTOR_NO_MEDIA).unwrap();
    assert_eq!((s.key, s.asc, s.ascq), (0x02, 0x3A, 0x00));
    assert!(s.is_no_media());
}

#[test]
fn truncated_sense_is_an_error_not_a_panic() {
    assert!(matches!(
        Sense::parse(TRUNCATED),
        Err(SenseError::Truncated { .. })
    ));
    assert!(matches!(
        Sense::parse(&[]),
        Err(SenseError::Truncated { .. })
    ));
}

#[test]
fn unknown_response_code_is_rejected() {
    assert!(matches!(
        Sense::parse(&[0x60, 0, 0, 0]),
        Err(SenseError::UnknownFormat(0x60))
    ));
}

#[test]
fn unlisted_sense_key_has_a_hex_name() {
    let mut raw = NOT_READY_NO_MEDIA.to_vec();
    raw[2] = 0x0C;
    assert_eq!(Sense::parse(&raw).unwrap().key_name(), "UNKNOWN (0x0C)");
}
