//! Tests that talk to a real optical drive. Run with:
//!   cargo test -p mmc-transport --features hardware -- --ignored --test-threads=1
//! The drive letter comes from FLAC_DRIVE (default G). Set FLAC_EXPECT_NO_MEDIA=1 with the
//! tray empty to also assert the NOT READY / medium-not-present decoding.
#![cfg(all(windows, feature = "hardware"))]

use std::thread;
use std::time::{Duration, Instant};

use mmc_transport::{CancelToken, Cdb, Command, SptiTransport, Transport, TransportError};

fn drive() -> char {
    std::env::var("FLAC_DRIVE")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('G')
}

fn open() -> SptiTransport {
    SptiTransport::open(drive()).expect("open optical drive via SPTI")
}

#[test]
#[ignore = "needs an optical drive"]
fn inquiry_identifies_an_optical_device() {
    let t = open();
    let cmd = Command::new(Cdb::inquiry(36), 36, 5_000);
    let data = t
        .execute(&cmd, &CancelToken::new())
        .unwrap()
        .into_data()
        .expect("INQUIRY should succeed");
    assert_eq!(data.len(), 36);
    assert_eq!(
        data[0] & 0x1F,
        0x05,
        "peripheral device type should be CD/DVD"
    );
    assert!(data[8..16].iter().any(|&b| b != b' '), "vendor is blank");
}

#[test]
#[ignore = "needs an optical drive"]
fn test_unit_ready_reports_media_state_with_decoded_sense() {
    let t = open();
    let cmd = Command::new(Cdb::test_unit_ready(), 0, 5_000);
    let resp = t.execute(&cmd, &CancelToken::new()).unwrap();
    if std::env::var("FLAC_EXPECT_NO_MEDIA").as_deref() == Ok("1") {
        let sense = resp
            .sense
            .expect("expected CHECK CONDITION with sense data");
        assert_eq!(sense.key_name(), "NOT READY");
        assert!(sense.is_no_media(), "sense was {sense:?}");
    } else if !resp.is_good() {
        // Tray empty, spinning up or changed: sense must at least decode.
        assert!(
            resp.sense.is_some(),
            "status {:#04x} without sense",
            resp.scsi_status
        );
    }
}

#[test]
#[ignore = "needs an optical drive"]
fn pre_cancelled_token_returns_cancelled_without_touching_the_drive() {
    let t = open();
    let token = CancelToken::new();
    token.cancel();
    let cmd = Command::new(Cdb::test_unit_ready(), 0, 5_000);
    assert!(matches!(
        t.execute(&cmd, &token),
        Err(TransportError::Cancelled)
    ));
}

#[test]
#[ignore = "needs an optical drive"]
fn cancelling_from_another_thread_stops_a_command_loop_promptly() {
    let t = open();
    let token = CancelToken::new();
    let canceller = token.clone();
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        canceller.cancel();
    });
    let cmd = Command::new(Cdb::test_unit_ready(), 0, 5_000);
    let started = Instant::now();
    let outcome = loop {
        match t.execute(&cmd, &token) {
            Ok(_) => continue,
            Err(e) => break e,
        }
    };
    handle.join().unwrap();
    assert!(matches!(outcome, TransportError::Cancelled), "{outcome:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
#[ignore = "needs an optical drive"]
fn optical_drive_letters_include_the_test_drive() {
    assert!(mmc_transport::optical_drive_letters().contains(&drive().to_ascii_uppercase()));
}

#[test]
#[ignore = "needs an optical drive"]
fn windows_device_info_reports_bus_instance_and_driver() {
    let info = mmc_transport::windows_device_info(drive()).expect("query Windows device info");
    assert_eq!(info.letter, drive().to_ascii_uppercase());
    assert_ne!(info.bus_type, mmc_transport::BusType::Unknown);
    let instance = info.instance_id.expect("instance id");
    assert!(instance.to_uppercase().contains("CDROM"), "{instance}");
    let version = info.driver_version.expect("driver version");
    assert!(version.split('.').count() >= 3, "version was {version}");
    if let Ok(expected) = std::env::var("FLAC_EXPECT_DRIVER_VERSION") {
        assert_eq!(version, expected);
    }
}
