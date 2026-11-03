use drive_discovery::{probe_capabilities, CommandOutcome, Evidence, MediaState};
use mmc_transport::{CancelToken, FakeTransport, Reply, Sense, TransportError};

const CONFIG: &[u8] =
    include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
const PAGE_2A: &[u8] = include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");
const NO_MEDIA: &[u8] =
    include_bytes!("../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");

/// READ CAPACITY(10): last LBA 0x0003FA01, block length 2048.
const CAPACITY: &[u8] = &[0x00, 0x03, 0xFA, 0x01, 0x00, 0x00, 0x08, 0x00];

fn sense(bytes: &[u8]) -> Sense {
    Sense::parse(bytes).unwrap()
}

fn illegal_request() -> Sense {
    sense(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0])
}

#[test]
fn healthy_drive_with_disc_yields_media_features_and_page_2a() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![])); // TEST UNIT READY
    fake.push(Reply::Data(CAPACITY.to_vec()));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert_eq!(fake.executed_opcodes(), vec![0x00, 0x25, 0x46, 0x5A]);
    match &caps.media.value {
        MediaState::Present { capacity: Some(c) } => {
            assert_eq!(c.last_lba, 0x0003FA01);
            assert_eq!(c.block_len, 2048);
        }
        other => panic!("unexpected media state: {other:?}"),
    }
    assert_eq!(caps.media.evidence, Evidence::Advertised);
    let cfg = caps.configuration.value.as_ref().unwrap();
    assert_eq!(cfg.current_profile, 0x0008);
    assert_eq!(caps.configuration.evidence, Evidence::Advertised);
    assert!(
        caps.cd_capabilities
            .value
            .as_ref()
            .unwrap()
            .c2_pointers_supported
    );
    assert_eq!(caps.cd_capabilities.evidence, Evidence::Advertised);
    assert_eq!(caps.command_log.len(), 4);
    assert!(caps.command_log.iter().all(|r| !r.is_failure()));
}

#[test]
fn empty_tray_is_no_media_and_still_reads_features() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(sense(NO_MEDIA)));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert_eq!(fake.executed_opcodes(), vec![0x00, 0x46, 0x5A]);
    assert_eq!(caps.media.value, MediaState::NoMedia);
    assert!(caps.configuration.value.is_some());
    // The failed TEST UNIT READY is recorded, not hidden.
    assert!(caps.command_log[0].is_failure());
}

#[test]
fn unsupported_get_configuration_is_unknown_and_logged_with_sense() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::Data(CAPACITY.to_vec()));
    fake.push(Reply::CheckCondition(illegal_request()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert!(caps.configuration.value.is_none());
    assert_eq!(caps.configuration.evidence, Evidence::Unknown);
    assert!(caps.configuration.source.contains("ILLEGAL REQUEST"));
    assert!(caps.cd_capabilities.value.is_some());
    let failed: Vec<_> = caps.command_log.iter().filter(|r| r.is_failure()).collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].command, "GET CONFIGURATION");
    match &failed[0].outcome {
        CommandOutcome::CheckCondition {
            key,
            asc,
            ascq,
            key_name,
            ..
        } => {
            assert_eq!((*key, *asc, *ascq), (5, 0x20, 0));
            assert_eq!(key_name, "ILLEGAL REQUEST");
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
}

#[test]
fn transport_error_becomes_unknown_with_the_reason_and_other_probes_continue() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::Data(CAPACITY.to_vec()));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Error(TransportError::Timeout { timeout_ms: 5000 }));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert!(caps.cd_capabilities.value.is_none());
    assert_eq!(caps.cd_capabilities.evidence, Evidence::Unknown);
    assert!(caps.cd_capabilities.source.contains("timed out"));
    assert!(caps.configuration.value.is_some());
}

#[test]
fn garbage_payload_is_unknown_not_a_panic() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::Data(CAPACITY.to_vec()));
    fake.push(Reply::Data(vec![1, 2, 3])); // too short for a GET CONFIGURATION header
    fake.push(Reply::Data(vec![0xFF; 4]));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert_eq!(caps.configuration.evidence, Evidence::Unknown);
    assert!(caps.configuration.source.contains("truncated"));
    assert_eq!(caps.cd_capabilities.evidence, Evidence::Unknown);
}

#[test]
fn capacity_failure_with_media_present_is_recorded_without_losing_media_state() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::CheckCondition(illegal_request()));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));

    let caps = probe_capabilities(&fake, &CancelToken::new());

    assert_eq!(caps.media.value, MediaState::Present { capacity: None });
    assert!(caps
        .command_log
        .iter()
        .any(|r| r.command == "READ CAPACITY(10)" && r.is_failure()));
}

#[test]
fn serializes_with_snake_case_states() {
    let fake = FakeTransport::new();
    fake.push(Reply::CheckCondition(sense(NO_MEDIA)));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));
    let caps = probe_capabilities(&fake, &CancelToken::new());
    let json = serde_json::to_value(&caps).unwrap();
    assert_eq!(json["media"]["value"]["state"], "no_media");
    assert_eq!(json["configuration"]["evidence"], "advertised");
    assert_eq!(
        json["command_log"][0]["outcome"]["result"],
        "check_condition"
    );
}

#[test]
fn every_logged_command_records_how_long_it_took() {
    let fake = FakeTransport::new();
    fake.push(Reply::Data(vec![]));
    fake.push(Reply::Data(CAPACITY.to_vec()));
    fake.push(Reply::Data(CONFIG.to_vec()));
    fake.push(Reply::Data(PAGE_2A.to_vec()));
    let caps = probe_capabilities(&fake, &CancelToken::new());
    let json = serde_json::to_value(&caps).unwrap();
    let log = json["command_log"].as_array().unwrap();
    assert_eq!(log.len(), 4);
    for record in log {
        assert!(record["duration_ms"].is_u64(), "record was {record}");
    }
}
