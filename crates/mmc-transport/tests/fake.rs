use mmc_transport::{
    CancelToken, Cdb, Command, FakeTransport, Reply, Sense, Transport, TransportError,
};

fn inquiry_cmd() -> Command {
    Command::new(Cdb::inquiry(36), 36, 1000)
}

#[test]
fn scripted_ok_reply_is_returned_and_logged() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0x05; 36]));
    let resp = fake.execute(&inquiry_cmd(), &CancelToken::new()).unwrap();
    assert!(resp.is_good());
    assert_eq!(resp.data.len(), 36);
    assert_eq!(fake.executed_opcodes(), vec![0x12]);
}

#[test]
fn data_is_truncated_to_allocation_length() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![1; 100]));
    let resp = fake.execute(&inquiry_cmd(), &CancelToken::new()).unwrap();
    assert_eq!(resp.data.len(), 36);
}

#[test]
fn check_condition_carries_sense_and_into_data_fails() {
    let sense = Sense::parse(include_bytes!(
        "../../../tests/fixtures/sense/fixed_not_ready_no_media.bin"
    ))
    .unwrap();
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(sense));
    let resp = fake.execute(&inquiry_cmd(), &CancelToken::new()).unwrap();
    assert!(!resp.is_good());
    assert_eq!(resp.scsi_status, 0x02);
    let failure = resp.into_data().unwrap_err();
    assert!(failure.sense.unwrap().is_no_media());
}

#[test]
fn scripted_transport_error_is_returned() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    let err = fake
        .execute(&inquiry_cmd(), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(err, TransportError::Timeout { timeout_ms: 1000 }));
}

#[test]
fn cancelled_token_stops_before_the_command_runs() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 36]));
    let token = CancelToken::new();
    token.cancel();
    let err = fake.execute(&inquiry_cmd(), &token).unwrap_err();
    assert!(matches!(err, TransportError::Cancelled));
    assert!(fake.executed_opcodes().is_empty());
}

#[test]
fn cancel_token_clones_share_state() {
    let a = CancelToken::new();
    let b = a.clone();
    assert!(!b.is_cancelled());
    a.cancel();
    assert!(b.is_cancelled());
}

#[test]
fn unscripted_command_is_an_error_not_a_panic() {
    let fake = FakeTransport::new();
    let err = fake
        .execute(&inquiry_cmd(), &CancelToken::new())
        .unwrap_err();
    assert!(matches!(err, TransportError::Io(_)));
}

#[test]
fn executed_cdbs_are_recorded_in_order_with_their_full_bytes() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 36]));
    fake.push(Reply::Data(vec![]));
    let token = CancelToken::new();
    fake.execute(&inquiry_cmd(), &token).unwrap();
    let read = Command::new(Cdb::read_cd(100, 26, false), 26 * 2352, 1000);
    fake.execute(&read, &token).unwrap();
    assert_eq!(
        fake.executed_cdbs(),
        vec![Cdb::inquiry(36), Cdb::read_cd(100, 26, false)]
    );
}

#[test]
fn a_slow_reply_takes_at_least_its_delay_and_still_returns_its_data() {
    use std::time::{Duration, Instant};

    let fake = FakeTransport::new();
    fake.push(Reply::Slow {
        delay: Duration::from_millis(40),
        data: vec![7; 36],
    });
    let started = Instant::now();
    let resp = fake.execute(&inquiry_cmd(), &CancelToken::new()).unwrap();
    assert!(started.elapsed() >= Duration::from_millis(40));
    assert_eq!(resp.data, vec![7; 36]);
    assert!(resp.is_good());
}
