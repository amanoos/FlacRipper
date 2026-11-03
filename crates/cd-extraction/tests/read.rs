use std::io;

use cd_extraction::{read_range, PcmHasher, ReadError, ReadOptions, ReadSummary, BYTES_PER_SECTOR};
use mmc_transport::{CancelToken, Cdb, FakeTransport, Reply, Sense, TransportError};

const MEDIUM_ERROR: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");

/// Deterministic fake audio: every byte of sector `n` is `n % 251`.
fn sectors(first_lba: u32, count: u32) -> Vec<u8> {
    (first_lba..first_lba + count)
        .flat_map(|lba| vec![(lba % 251) as u8; BYTES_PER_SECTOR])
        .collect()
}

fn opts(chunk: u32) -> ReadOptions {
    ReadOptions {
        chunk_sectors: chunk,
        timeout_ms: 1000,
    }
}

struct Run {
    result: Result<ReadSummary, ReadError>,
    /// What was read before a failure, if the read failed.
    partial: Option<ReadSummary>,
    pcm: Vec<u8>,
    progress: Vec<(u32, u32)>,
}

fn run(fake: &FakeTransport, cancel: &CancelToken, first: u32, count: u32, o: &ReadOptions) -> Run {
    let mut pcm = Vec::new();
    let mut progress = Vec::new();
    let outcome = read_range(
        fake,
        cancel,
        first,
        count,
        o,
        &mut |chunk: &[u8]| {
            pcm.extend_from_slice(chunk);
            Ok(())
        },
        &mut |done, total| progress.push((done, total)),
    );
    let (result, partial) = match outcome {
        Ok(s) => (Ok(s), None),
        Err(f) => (Err(f.error), Some(f.partial)),
    };
    Run {
        result,
        partial,
        pcm,
        progress,
    }
}

fn checksums_of(data: &[u8]) -> cd_extraction::PcmChecksums {
    let mut h = PcmHasher::new();
    h.update(data);
    h.finish()
}

#[test]
fn reads_in_chunks_with_exact_lba_and_length_and_assembles_the_audio() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(100, 26)));
    fake.push(Reply::Data(sectors(126, 26)));
    fake.push(Reply::Data(sectors(152, 8)));

    let r = run(&fake, &CancelToken::new(), 100, 60, &opts(26));

    let summary = r.result.unwrap();
    assert_eq!(
        fake.executed_cdbs(),
        vec![
            Cdb::read_cd(100, 26, false),
            Cdb::read_cd(126, 26, false),
            Cdb::read_cd(152, 8, false),
        ]
    );
    assert_eq!(r.pcm, sectors(100, 60));
    assert_eq!((summary.first_lba, summary.sectors), (100, 60));
    assert_eq!(summary.bytes, 60 * BYTES_PER_SECTOR as u64);
    assert_eq!(r.progress.last(), Some(&(60, 60)));
    assert_eq!(r.progress.first(), Some(&(26, 60)));
    assert!(r.partial.is_none());
}

#[test]
fn checksums_cover_exactly_the_bytes_that_were_streamed() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 3)));
    let summary = run(&fake, &CancelToken::new(), 0, 3, &opts(26))
        .result
        .unwrap();

    assert_eq!(summary.checksums, checksums_of(&sectors(0, 3)));
    assert!(summary.scope().contains("LBA 0..2"));
    assert!(summary.scope().contains("no offset correction"));
}

#[test]
fn zero_sectors_is_ok_and_sends_nothing() {
    let fake = FakeTransport::new();
    let summary = run(&fake, &CancelToken::new(), 500, 0, &opts(26))
        .result
        .unwrap();
    assert_eq!(summary.sectors, 0);
    assert!(fake.executed_cdbs().is_empty());
}

#[test]
fn a_zero_chunk_size_is_treated_as_one_sector() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(5, 1)));
    fake.push(Reply::Data(sectors(6, 1)));
    run(&fake, &CancelToken::new(), 5, 2, &opts(0))
        .result
        .unwrap();
    assert_eq!(fake.executed_cdbs().len(), 2);
}

#[test]
fn medium_error_reports_the_lba_and_sense_and_keeps_earlier_data() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(100, 26)));
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));

    let r = run(&fake, &CancelToken::new(), 100, 60, &opts(26));

    let err = r.result.unwrap_err();
    match &err {
        ReadError::CommandFailed { lba, failure } => {
            assert_eq!(*lba, 126);
            assert_eq!(failure.sense.as_ref().unwrap().key, 3);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let text = err.to_string();
    assert!(text.contains("LBA 126"), "{text}");
    assert!(text.contains("MEDIUM ERROR"), "{text}");
    assert!(text.contains("11/00"), "{text}");
    assert_eq!(r.pcm, sectors(100, 26));
}

#[test]
fn a_failure_carries_a_summary_of_exactly_what_was_delivered() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(100, 26)));
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));

    let r = run(&fake, &CancelToken::new(), 100, 60, &opts(26));

    let partial = r.partial.expect("failed reads report a partial summary");
    assert_eq!((partial.first_lba, partial.sectors), (100, 26));
    assert_eq!(partial.bytes, 26 * BYTES_PER_SECTOR as u64);
    assert_eq!(partial.checksums, checksums_of(&sectors(100, 26)));
    assert!(
        partial.scope().contains("LBA 100..125"),
        "{}",
        partial.scope()
    );
}

#[test]
fn a_failure_on_the_very_first_chunk_has_an_empty_partial() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(Sense::parse(MEDIUM_ERROR).unwrap()));

    let r = run(&fake, &CancelToken::new(), 100, 60, &opts(26));

    assert!(r.result.is_err());
    let partial = r.partial.unwrap();
    assert_eq!((partial.sectors, partial.bytes), (0, 0));
    assert_eq!(partial.checksums, checksums_of(&[]));
    assert!(r.pcm.is_empty());
}

#[test]
fn a_short_read_is_an_error_not_silent_truncation() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0; 25 * BYTES_PER_SECTOR]));
    let r = run(&fake, &CancelToken::new(), 100, 26, &opts(26));
    match r.result.unwrap_err() {
        ReadError::ShortRead { lba, expected, got } => {
            assert_eq!(lba, 100);
            assert_eq!(expected, 26 * BYTES_PER_SECTOR);
            assert_eq!(got, 25 * BYTES_PER_SECTOR);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    // The short chunk is not counted or delivered.
    assert_eq!(r.partial.unwrap().sectors, 0);
    assert!(r.pcm.is_empty());
}

#[test]
fn transport_errors_carry_the_lba() {
    let fake = FakeTransport::new();
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));
    let err = run(&fake, &CancelToken::new(), 42, 10, &opts(26))
        .result
        .unwrap_err();
    assert!(matches!(err, ReadError::Transport { lba: 42, .. }));
    assert!(err.to_string().contains("LBA 42"));
}

#[test]
fn a_timeout_after_some_chunks_keeps_what_was_read() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 26)));
    fake.push(Reply::Data(sectors(26, 26)));
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 1000 }));

    let r = run(&fake, &CancelToken::new(), 0, 100, &opts(26));

    assert!(matches!(
        r.result.unwrap_err(),
        ReadError::Transport { lba: 52, .. }
    ));
    let partial = r.partial.unwrap();
    assert_eq!(partial.sectors, 52);
    assert_eq!(partial.checksums, checksums_of(&sectors(0, 52)));
    assert_eq!(r.pcm, sectors(0, 52));
}

#[test]
fn cancelling_before_the_first_read_stops_with_nothing_read() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 10)));
    let token = CancelToken::new();
    token.cancel();
    let r = run(&fake, &token, 0, 10, &opts(26));
    assert!(matches!(
        r.result.unwrap_err(),
        ReadError::Cancelled { sectors_read: 0 }
    ));
    assert_eq!(r.partial.unwrap().sectors, 0);
}

#[test]
fn cancelling_between_chunks_reports_how_many_sectors_were_read() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 26)));
    fake.push(Reply::Data(sectors(26, 26)));
    let token = CancelToken::new();
    let canceller = token.clone();
    let mut pcm = Vec::new();
    let failure = read_range(
        &fake,
        &token,
        0,
        52,
        &opts(26),
        &mut |chunk: &[u8]| {
            pcm.extend_from_slice(chunk);
            canceller.cancel();
            Ok(())
        },
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(
        failure.error,
        ReadError::Cancelled { sectors_read: 26 }
    ));
    assert_eq!(failure.partial.sectors, 26);
    assert_eq!(failure.partial.checksums, checksums_of(&sectors(0, 26)));
    assert_eq!(pcm, sectors(0, 26));
}

#[test]
fn the_transport_reporting_cancellation_mid_chunk_counts_only_completed_chunks() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 26)));
    fake.push(Reply::Error(TransportError::Cancelled));
    let r = run(&fake, &CancelToken::new(), 0, 100, &opts(26));
    assert!(matches!(
        r.result.unwrap_err(),
        ReadError::Cancelled { sectors_read: 26 }
    ));
    assert_eq!(r.partial.unwrap().sectors, 26);
    assert_eq!(r.pcm, sectors(0, 26));
}

#[test]
fn a_failing_sink_stops_the_read_and_is_reported() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(sectors(0, 26)));
    let failure = read_range(
        &fake,
        &CancelToken::new(),
        0,
        52,
        &opts(26),
        &mut |_: &[u8]| Err(io::Error::other("disk full")),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(failure.error, ReadError::Sink(_)));
    assert!(failure.to_string().contains("disk full"));
    assert_eq!(fake.executed_cdbs().len(), 1);
    // The chunk the sink refused was not delivered, so it is not counted.
    assert_eq!(failure.partial.sectors, 0);
}
