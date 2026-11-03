#![allow(dead_code)]

use std::path::Path;

use drive_characterization::{Report, ReportInput, SystemInfo, ToolInfo};
use drive_discovery::{parse_inquiry, probe_capabilities, probe_disc, DriveInfo};
use mmc_transport::{BusType, CancelToken, FakeTransport, Reply, Sense, WindowsDeviceInfo};

// Synthetic responses built from the MMC layouts (not captured from a real drive).
pub const INQUIRY: &[u8] =
    include_bytes!("../../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");
pub const CONFIG: &[u8] =
    include_bytes!("../../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
pub const PAGE_2A: &[u8] =
    include_bytes!("../../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");
pub const TOC: &[u8] =
    include_bytes!("../../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");
pub const NO_MEDIA: &[u8] =
    include_bytes!("../../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");

/// READ CAPACITY(10): last LBA 44999 (the synthetic TOC's lead-out is 45000), 2048-byte blocks.
pub const CAPACITY: &[u8] = &[0x00, 0x00, 0xAF, 0xC7, 0x00, 0x00, 0x08, 0x00];

pub fn illegal_request() -> Sense {
    Sense::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0]).unwrap()
}

pub fn windows_info() -> WindowsDeviceInfo {
    WindowsDeviceInfo {
        letter: 'G',
        instance_id: Some(r"SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&324997BD&0&000400".into()),
        friendly_name: Some("hp HLDS DVDROM DUD1N".into()),
        bus_type: BusType::Sata,
        driver_version: Some("10.0.26100.9711".into()),
        driver_provider: Some("Microsoft".into()),
        driver_date: Some("2006-06-21".into()),
    }
}

pub fn tool() -> ToolInfo {
    ToolInfo {
        name: "discovery".into(),
        version: "0.1.0".into(),
        rustc: "rustc 1.99.1 (test build)".into(),
        git_commit: Some("abc1234".into()),
        target: "x86_64-pc-windows-msvc".into(),
    }
}

pub fn system() -> SystemInfo {
    SystemInfo {
        windows_version: Some("10.0.26300".into()),
        architecture: "x86_64".into(),
        elevated: false,
    }
}

/// Fix timings so reports are reproducible.
fn pin_timings(records: &mut [drive_discovery::CommandRecord]) {
    for r in records {
        r.duration_ms = 2;
    }
}

/// Replies for `probe_capabilities`: TEST UNIT READY, READ CAPACITY, GET CONFIGURATION, MODE SENSE.
pub fn healthy_capability_replies() -> Vec<Reply> {
    vec![
        Reply::Data(vec![]),
        Reply::Data(CAPACITY.to_vec()),
        Reply::Data(CONFIG.to_vec()),
        Reply::Data(PAGE_2A.to_vec()),
    ]
}

/// Replies for `probe_disc`: the TOC, then "no CD-Text".
pub fn healthy_disc_replies() -> Vec<Reply> {
    vec![
        Reply::Data(TOC.to_vec()),
        Reply::Data(vec![0x00, 0x02, 0x00, 0x00]),
    ]
}

fn scripted(replies: Vec<Reply>) -> FakeTransport {
    let fake = FakeTransport::new();
    for r in replies {
        fake.push(r);
    }
    fake
}

pub fn input_with(capability_replies: Vec<Reply>, disc_replies: Vec<Reply>) -> ReportInput {
    let mut capabilities = probe_capabilities(&scripted(capability_replies), &CancelToken::new());
    let mut disc = probe_disc(&scripted(disc_replies), &CancelToken::new());
    pin_timings(&mut capabilities.command_log);
    pin_timings(&mut disc.command_log);
    ReportInput {
        tool: tool(),
        system: system(),
        generated_utc: "2026-11-02T21:30:00Z".into(),
        media_label: Some("Synthetic test disc".into()),
        drive: DriveInfo::from_parts('G', Ok(parse_inquiry(INQUIRY).unwrap()), Ok(windows_info())),
        capabilities,
        disc,
    }
}

pub fn healthy_input() -> ReportInput {
    input_with(healthy_capability_replies(), healthy_disc_replies())
}

pub fn healthy_report() -> Report {
    Report::build(healthy_input())
}

pub fn golden_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(name)
}

/// Compare with a checked-in file; run with UPDATE_GOLDEN=1 to rewrite it after reviewing the diff.
pub fn assert_golden(name: &str, actual: &str) {
    let path = golden_path(name);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, actual).expect("write golden file");
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing golden file {}; run with UPDATE_GOLDEN=1",
            path.display()
        )
    });
    assert_eq!(
        expected.replace("\r\n", "\n"),
        actual,
        "output differs from {}; rerun with UPDATE_GOLDEN=1 to accept after review",
        path.display()
    );
}
