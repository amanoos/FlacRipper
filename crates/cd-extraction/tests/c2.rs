use cd_extraction::{probe_c2, C2Outcome, BYTES_PER_SECTOR, C2_BYTES_PER_SECTOR, C2_PROBE_SECTORS};
use mmc_transport::{CancelToken, Cdb, FakeTransport, Reply, Sense, TransportError};

/// What a READ CD that requests user data plus C2 error pointers returns per sector.
const WITH_C2: usize = BYTES_PER_SECTOR + C2_BYTES_PER_SECTOR;

fn illegal_request() -> Sense {
    Sense::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0]).unwrap()
}

fn probe(fake: &FakeTransport) -> C2Outcome {
    probe_c2(fake, &CancelToken::new(), 200)
}

#[test]
fn a_sector_with_c2_data_is_2646_bytes_and_the_probe_is_small_enough_for_one_transfer() {
    assert_eq!(C2_BYTES_PER_SECTOR, 294);
    assert_eq!(WITH_C2, 2646);
    assert!(C2_PROBE_SECTORS as usize * WITH_C2 <= 64 * 1024);
}

#[test]
fn the_probe_asks_for_user_data_plus_c2_pointers_in_one_read() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; C2_PROBE_SECTORS as usize * WITH_C2]));
    probe(&fake);
    assert_eq!(
        fake.executed_cdbs(),
        vec![Cdb::read_cd(200, C2_PROBE_SECTORS, true)]
    );
}

#[test]
fn a_drive_that_returns_c2_data_with_no_error_bits_set_delivered_clean_pointers() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; C2_PROBE_SECTORS as usize * WITH_C2]));
    match probe(&fake) {
        C2Outcome::Delivered {
            sectors,
            c2_error_bits_set,
            bytes_per_sector,
        } => {
            assert_eq!(sectors, C2_PROBE_SECTORS);
            assert_eq!(c2_error_bits_set, 0);
            assert_eq!(bytes_per_sector, WITH_C2);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
}

#[test]
fn set_c2_bits_are_counted_across_all_sectors() {
    let mut data = vec![0u8; C2_PROBE_SECTORS as usize * WITH_C2];
    // Set 3 bits in sector 0's C2 block and 8 bits in sector 5's.
    data[BYTES_PER_SECTOR] = 0b0000_0111;
    data[5 * WITH_C2 + BYTES_PER_SECTOR + 10] = 0xFF;
    // Bytes in the audio part must not be counted as C2 bits.
    data[5] = 0xFF;
    let fake = FakeTransport::new();
    fake.push(Reply::Data(data));
    match probe(&fake) {
        C2Outcome::Delivered {
            c2_error_bits_set, ..
        } => assert_eq!(c2_error_bits_set, 11),
        other => panic!("unexpected outcome: {other:?}"),
    }
}

#[test]
fn a_drive_that_ignores_the_c2_request_returns_plain_audio_and_is_reported_as_ignored() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![
        0;
        C2_PROBE_SECTORS as usize
            * BYTES_PER_SECTOR
    ]));
    assert!(matches!(
        probe(&fake),
        C2Outcome::Ignored { bytes_per_sector } if bytes_per_sector == BYTES_PER_SECTOR
    ));
}

#[test]
fn a_drive_that_rejects_the_command_is_reported_with_its_sense() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(illegal_request()));
    match probe(&fake) {
        C2Outcome::Rejected {
            key_name,
            asc,
            ascq,
        } => {
            assert_eq!(key_name, "ILLEGAL REQUEST");
            assert_eq!((asc, ascq), (0x20, 0x00));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
}

#[test]
fn an_unexpected_length_is_a_failure_not_a_guess() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 1000]));
    match probe(&fake) {
        C2Outcome::Failed(reason) => assert!(reason.contains("1000"), "{reason}"),
        other => panic!("unexpected outcome: {other:?}"),
    }
}

#[test]
fn a_timeout_is_a_failure_with_the_reason() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    match probe(&fake) {
        C2Outcome::Failed(reason) => assert!(reason.contains("timed out"), "{reason}"),
        other => panic!("unexpected outcome: {other:?}"),
    }
}
