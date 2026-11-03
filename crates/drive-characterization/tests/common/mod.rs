#![allow(dead_code)]

use std::path::Path;

use drive_characterization::{
    find_offset, OffsetSnapshot, Report, ReportInput, SystemInfo, ToolInfo,
};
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
        repeat_read: None,
        cache_test: None,
        c2_probe: None,
        overlap_test: None,
        pregap_probe: None,
        lead_out_probe: None,
        cancelled: false,
        read_offset: Some(find_offset(
            &OffsetSnapshot::bundled(),
            Some(&parse_inquiry(INQUIRY).unwrap()),
        )),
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

/// A repeat-read fact over LBA 0..52 (two passes); `flip` alters one byte of that sector in
/// the second pass.
pub fn repeat_fact(
    flip: Option<u32>,
) -> drive_discovery::Evidenced<Option<drive_characterization::RepeatReadResult>> {
    use cd_extraction::{ReadOptions, BYTES_PER_SECTOR};

    let fake = FakeTransport::new();
    for pass in 0..2 {
        let mut data: Vec<u8> = (0..52u32)
            .flat_map(|lba| vec![(lba % 251) as u8; BYTES_PER_SECTOR])
            .collect();
        if let (1, Some(lba)) = (pass, flip) {
            data[lba as usize * BYTES_PER_SECTOR + 5] ^= 0xFF;
        }
        for chunk in data.chunks(26 * BYTES_PER_SECTOR) {
            fake.push(Reply::Data(chunk.to_vec()));
        }
    }
    drive_characterization::run_repeat_read(
        &fake,
        &CancelToken::new(),
        0,
        52,
        2,
        &ReadOptions::default(),
        Some("Synthetic test disc"),
        &mut |_| Ok(()),
        &mut |_, _, _| {},
    )
}

pub fn input_with_repeat(
    fact: drive_discovery::Evidenced<Option<drive_characterization::RepeatReadResult>>,
) -> ReportInput {
    let mut input = healthy_input();
    input.repeat_read = Some(fact);
    input
}

/// A cache-test fact with fixed timings (real ones vary run to run, so goldens need fixed ones).
pub fn cache_fact(
    detected: bool,
) -> drive_discovery::Evidenced<Option<drive_characterization::CacheTestResult>> {
    use drive_characterization::{CacheTestResult, CacheTrialRecord, CacheVerdict};
    use drive_discovery::{Evidence, Evidenced};

    let (cold, rewarm) = if detected {
        (120.0, 6.0)
    } else {
        (100.0, 98.0)
    };
    let trial = CacheTrialRecord {
        cold_ms: cold,
        rewarm_ms: rewarm,
        speedup: cold / rewarm,
        counted_as_cached: detected,
        data_matched: true,
        first_mismatch_lba: None,
    };
    let result = CacheTestResult {
        target_lba: 200,
        target_sectors: 52,
        flush_lba: 452,
        flush_sectors: 2_500,
        trials: vec![trial.clone(), trial.clone(), trial],
        verdict: if detected {
            CacheVerdict::CacheDetected
        } else {
            CacheVerdict::NoEffectObserved
        },
        cached_trials: if detected { 3 } else { 0 },
        confidence: if detected { "high" } else { "low" }.to_string(),
        median_speedup: Some(cold / rewarm),
        media_label: Some("Synthetic test disc".into()),
        notes: vec![
            "READ CD has no forced-unit-access bit, so bypassing the cache could not be tested."
                .into(),
        ],
    };
    if detected {
        Evidenced::new(Some(result), Evidence::Confirmed, "repeated reads were served faster in 3 of 3 trials (median speed-up 20.0x): the drive caches audio")
    } else {
        Evidenced::new(Some(result), Evidence::Unknown, "no speed-up was observed in 3 trials; this does not prove the drive has no audio cache")
    }
}

pub fn input_with_cache(
    fact: drive_discovery::Evidenced<Option<drive_characterization::CacheTestResult>>,
) -> ReportInput {
    let mut input = healthy_input();
    input.cache_test = Some(fact);
    input
}

/// An overlap-test fact with `mismatched` of 9 comparisons disagreeing at LBA 1013.
pub fn overlap_fact(
    mismatched: u32,
) -> drive_discovery::Evidenced<Option<drive_characterization::OverlapTestResult>> {
    use drive_characterization::{OverlapComparison, OverlapTestResult};
    let comparisons: Vec<OverlapComparison> = (0..9u32)
        .map(|i| OverlapComparison {
            kind: ["overlap", "chunk_boundaries", "after_seek"][(i % 3) as usize].into(),
            position_lba: 1000,
            first_lba: 1000,
            sectors: 26,
            matched: i >= mismatched,
            first_mismatch_lba: (i < mismatched).then_some(1013),
            shift_frames: (i < mismatched).then_some(3),
        })
        .collect();
    let notes = if mismatched > 0 {
        vec!["overlap comparison at LBA 1000: the second read's audio was shifted by 3 frame(s) relative to the first".to_string()]
    } else {
        vec![]
    };
    drive_discovery::Evidenced::new(
        Some(OverlapTestResult {
            compared: 9,
            mismatched,
            comparisons,
            repeats: 1,
            media_label: Some("Synthetic test disc".into()),
            notes,
        }),
        drive_discovery::Evidence::Confirmed,
        format!("9 comparisons at 3 positions: {mismatched} disagreed"),
    )
}
