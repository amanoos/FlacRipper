//! Tests against a real optical drive. Run with:
//!   cargo test -p drive-discovery --features hardware -- --ignored --test-threads=1 --nocapture
//! The drive letter comes from FLAC_DRIVE (default G).
#![cfg(all(windows, feature = "hardware"))]

use drive_discovery::{parse_configuration, probe_capabilities, Evidence};
use mmc_transport::{CancelToken, Cdb, Command, SptiTransport, Transport};

fn open() -> SptiTransport {
    let letter = std::env::var("FLAC_DRIVE")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('G');
    SptiTransport::open(letter).expect("open optical drive via SPTI")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
#[ignore = "needs an optical drive"]
fn real_get_configuration_response_parses_and_every_byte_is_accounted_for() {
    let t = open();
    let cmd = Command::new(Cdb::get_configuration(0, 8192), 8192, 10_000);
    let data = t
        .execute(&cmd, &CancelToken::new())
        .unwrap()
        .into_data()
        .expect("GET CONFIGURATION should succeed on this drive");
    println!(
        "raw GET CONFIGURATION ({} bytes): {}",
        data.len(),
        hex(&data)
    );

    let cfg = parse_configuration(&data).expect("real response should parse");
    let consumed: usize = 8 + cfg.features.iter().map(|f| 4 + f.data.len()).sum::<usize>();
    for f in &cfg.features {
        println!(
            "  {:#06x} v{} cur={} len={}",
            f.code,
            f.version,
            f.current,
            f.data.len()
        );
    }
    assert!(cfg.complete, "response was cut short");
    assert_eq!(
        consumed,
        u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize + 4,
        "descriptors must account for the declared length"
    );
}

#[test]
#[ignore = "needs an optical drive"]
fn probe_capabilities_labels_what_it_reads_as_advertised() {
    let caps = probe_capabilities(&open(), &CancelToken::new());
    assert_ne!(caps.configuration.evidence, Evidence::Confirmed);
    assert_ne!(caps.cd_capabilities.evidence, Evidence::Confirmed);
    println!("{}", serde_json::to_string_pretty(&caps).unwrap());
}

#[test]
#[ignore = "needs an optical drive with a CD in it"]
fn real_toc_is_consistent_with_the_reported_capacity() {
    use drive_discovery::{probe_disc, MediaState};

    let t = open();
    let cancel = CancelToken::new();
    let caps = probe_capabilities(&t, &cancel);
    let disc = probe_disc(&t, &cancel);

    let toc = disc.toc.value.as_ref().expect("TOC should be readable");
    let cfg = caps.configuration.value.as_ref().expect("features");
    assert_eq!(
        cfg.current_profile, 0x0008,
        "put a CD (not a DVD) in the drive"
    );

    // Lead-out starts right after the last addressable sector.
    let MediaState::Present {
        capacity: Some(cap),
    } = caps.media.value
    else {
        panic!("expected media with a capacity");
    };
    assert_eq!(toc.leadout_lba, Some(cap.last_lba + 1));

    // Track lengths tile the disc from the first track to the lead-out.
    let total: u32 = toc.tracks.iter().filter_map(|t| t.length_sectors).sum();
    assert_eq!(total, toc.leadout_lba.unwrap() - toc.tracks[0].lba_start);
    assert_eq!(
        toc.tracks.len(),
        usize::from(toc.last_track - toc.first_track) + 1
    );
    if let Ok(expected) = std::env::var("FLAC_EXPECT_TRACKS") {
        assert_eq!(toc.tracks.len().to_string(), expected);
    }
}
