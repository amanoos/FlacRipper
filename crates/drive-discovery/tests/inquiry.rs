use drive_discovery::{parse_inquiry, read_inquiry, DiscoveryError, ParseError};
use mmc_transport::{CancelToken, FakeTransport, Reply, Sense, TransportError};

// Synthetic 36-byte INQUIRY response (not captured from a real drive).
const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

#[test]
fn parses_vendor_product_and_revision_trimmed() {
    let inq = parse_inquiry(INQUIRY).unwrap();
    assert_eq!(inq.vendor, "hp HLDS");
    assert_eq!(inq.product, "DVDROM DUD1N");
    assert_eq!(inq.revision, "T001");
    assert_eq!(inq.peripheral_device_type, 0x05);
    assert!(inq.is_optical());
    assert_eq!(inq.raw, INQUIRY);
}

#[test]
fn non_optical_device_type_is_reported() {
    let mut data = INQUIRY.to_vec();
    data[0] = 0x00; // direct-access block device
    assert!(!parse_inquiry(&data).unwrap().is_optical());
}

#[test]
fn truncated_response_is_an_error_not_a_panic() {
    assert_eq!(
        parse_inquiry(&INQUIRY[..20]),
        Err(ParseError::Truncated { need: 36, got: 20 })
    );
    assert!(parse_inquiry(&[]).is_err());
}

#[test]
fn non_ascii_bytes_do_not_panic() {
    let mut data = INQUIRY.to_vec();
    data[8] = 0xFF;
    data[16] = 0x00;
    assert!(parse_inquiry(&data).is_ok());
}

#[test]
fn read_inquiry_sends_inquiry_and_parses_reply() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(INQUIRY.to_vec()));
    let inq = read_inquiry(&fake, &CancelToken::new()).unwrap();
    assert_eq!(inq.product, "DVDROM DUD1N");
    assert_eq!(fake.executed_opcodes(), vec![0x12]);
}

#[test]
fn read_inquiry_surfaces_check_condition_with_sense() {
    let sense = Sense::parse(include_bytes!(
        "../../../tests/fixtures/sense/fixed_not_ready_no_media.bin"
    ))
    .unwrap();
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(sense));
    let err = read_inquiry(&fake, &CancelToken::new()).unwrap_err();
    match err {
        DiscoveryError::CommandFailed(f) => assert!(f.sense.unwrap().is_no_media()),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn read_inquiry_surfaces_transport_errors() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 5000 }));
    let err = read_inquiry(&fake, &CancelToken::new()).unwrap_err();
    assert!(matches!(
        err,
        DiscoveryError::Transport(TransportError::Timeout { .. })
    ));
}
