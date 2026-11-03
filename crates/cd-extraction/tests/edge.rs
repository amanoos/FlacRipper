use cd_extraction::{probe_edge_read, EdgeRead, BYTES_PER_SECTOR};
use mmc_transport::{CancelToken, Cdb, FakeTransport, Reply, Sense, TransportError};

fn illegal_request() -> Sense {
    Sense::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x21, 0, 0, 0, 0, 0]).unwrap()
}

fn probe(fake: &FakeTransport, lba: i64, sectors: u32) -> EdgeRead {
    probe_edge_read(fake, &CancelToken::new(), lba, sectors)
}

#[test]
fn a_negative_lba_is_sent_as_its_twos_complement() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 24 * BYTES_PER_SECTOR]));
    probe(&fake, -150, 24);
    // -150 as a 32-bit two's complement value.
    assert_eq!(
        fake.executed_cdbs(),
        vec![Cdb::read_cd(0xFFFF_FF6A, 24, false)]
    );
}

#[test]
fn an_ordinary_lba_is_sent_unchanged() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![1; 8 * BYTES_PER_SECTOR]));
    probe(&fake, 267_415, 8);
    assert_eq!(fake.executed_cdbs(), vec![Cdb::read_cd(267_415, 8, false)]);
}

#[test]
fn silence_is_reported_as_all_zero() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 24 * BYTES_PER_SECTOR]));
    assert_eq!(
        probe(&fake, -150, 24),
        EdgeRead::Delivered {
            sectors: 24,
            all_zero: true
        }
    );
}

#[test]
fn audio_is_reported_as_not_all_zero() {
    let mut data = vec![0; 24 * BYTES_PER_SECTOR];
    data[5000] = 1;
    let fake = FakeTransport::new();
    fake.push(Reply::Data(data));
    assert_eq!(
        probe(&fake, 0, 24),
        EdgeRead::Delivered {
            sectors: 24,
            all_zero: false
        }
    );
}

#[test]
fn a_refused_read_carries_the_sense() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(illegal_request()));
    match probe(&fake, 300_000, 8) {
        EdgeRead::Rejected {
            key_name,
            asc,
            ascq,
        } => {
            assert_eq!(key_name, "ILLEGAL REQUEST");
            assert_eq!((asc, ascq), (0x21, 0x00));
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn a_short_answer_is_a_failure_not_data() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; BYTES_PER_SECTOR]));
    match probe(&fake, 0, 24) {
        EdgeRead::Failed(reason) => assert!(reason.contains("short"), "{reason}"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn a_timeout_is_a_failure_with_the_reason() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 5000 }));
    match probe(&fake, -150, 24) {
        EdgeRead::Failed(reason) => assert!(reason.contains("timed out"), "{reason}"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn cancelling_stops_the_probe() {
    let token = CancelToken::new();
    token.cancel();
    let fake = FakeTransport::new();
    assert!(matches!(
        probe_edge_read(&fake, &token, 0, 8),
        EdgeRead::Failed(reason) if reason.contains("cancelled")
    ));
}
