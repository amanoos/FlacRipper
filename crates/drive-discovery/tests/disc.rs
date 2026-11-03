mod common;

use common::{cd_text_response, toc_response};
use drive_discovery::{probe_disc, Evidence};
use mmc_transport::{CancelToken, FakeTransport, Reply, Sense, TransportError};

const AUDIO: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");
const NO_MEDIA: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");

fn illegal_request() -> Sense {
    Sense::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0]).unwrap()
}

#[test]
fn audio_cd_with_cd_text_yields_toc_and_text() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(AUDIO.to_vec()));
    fake.push(Reply::Data(cd_text_response(&[(
        0x80,
        0,
        &["Album", "One", "Two", "Three"],
    )])));

    let disc = probe_disc(&fake, &CancelToken::new());

    assert_eq!(fake.executed_opcodes(), vec![0x43, 0x43]);
    let toc = disc.toc.value.as_ref().unwrap();
    assert_eq!(toc.tracks.len(), 3);
    assert_eq!(disc.toc.evidence, Evidence::Advertised);
    let text = disc.cd_text.value.as_ref().unwrap();
    assert_eq!(text.album_title.as_deref(), Some("Album"));
    assert_eq!(disc.cd_text.evidence, Evidence::Advertised);
    assert!(disc.command_log.iter().all(|r| !r.is_failure()));
}

#[test]
fn empty_tray_makes_both_unknown_with_the_sense_and_logs_the_failures() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()));
    fake.push(Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()));

    let disc = probe_disc(&fake, &CancelToken::new());

    assert!(disc.toc.value.is_none());
    assert_eq!(disc.toc.evidence, Evidence::Unknown);
    assert!(disc.toc.source.contains("NOT READY"));
    assert_eq!(disc.cd_text.evidence, Evidence::Unknown);
    assert_eq!(
        disc.command_log.iter().filter(|r| r.is_failure()).count(),
        2
    );
}

#[test]
fn disc_without_cd_text_says_so_instead_of_failing() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(toc_response(&[(0, 0), (0, 15000)], 30000)));
    fake.push(Reply::Data(vec![0x00, 0x02, 0x00, 0x00]));

    let disc = probe_disc(&fake, &CancelToken::new());

    assert!(disc.toc.value.is_some());
    assert!(disc.cd_text.value.is_none());
    assert_eq!(disc.cd_text.evidence, Evidence::Advertised);
    assert!(disc.cd_text.source.contains("no CD-Text"));
}

#[test]
fn rejected_cd_text_request_is_unknown_and_does_not_hide_the_toc() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(AUDIO.to_vec()));
    fake.push(Reply::CheckCondition(illegal_request()));

    let disc = probe_disc(&fake, &CancelToken::new());

    assert!(disc.toc.value.is_some());
    assert_eq!(disc.cd_text.evidence, Evidence::Unknown);
    assert!(disc.cd_text.source.contains("ILLEGAL REQUEST"));
}

#[test]
fn unparseable_toc_is_unknown_with_the_parse_reason() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![0, 1]));
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 5000 }));

    let disc = probe_disc(&fake, &CancelToken::new());

    assert_eq!(disc.toc.evidence, Evidence::Unknown);
    assert!(disc.toc.source.contains("truncated"));
    assert!(disc.cd_text.source.contains("timed out"));
}

#[test]
fn probe_toc_reads_only_the_toc_and_never_asks_for_cd_text() {
    use drive_discovery::probe_toc;
    use mmc_transport::Cdb;

    let fake = FakeTransport::new();
    fake.push(Reply::Data(AUDIO.to_vec()));

    let info = probe_toc(&fake, &CancelToken::new());

    assert_eq!(fake.executed_cdbs(), vec![Cdb::read_toc(0, false, 1, 804)]);
    assert_eq!(info.toc.value.as_ref().unwrap().tracks.len(), 3);
    assert_eq!(info.toc.evidence, Evidence::Advertised);
    assert_eq!(info.command_log.len(), 1);
}

#[test]
fn probe_toc_failure_is_unknown_with_the_reason() {
    use drive_discovery::probe_toc;

    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(Sense::parse(NO_MEDIA).unwrap()));
    let info = probe_toc(&fake, &CancelToken::new());
    assert!(info.toc.value.is_none());
    assert_eq!(info.toc.evidence, Evidence::Unknown);
    assert!(info.toc.source.contains("NOT READY"));
    assert!(info.command_log[0].is_failure());
}
