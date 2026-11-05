use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use cd_extraction::{probe_c2, probe_edge_read, ReadOptions};
use drive_characterization::{
    choose_cache_regions, choose_overlap_positions, compact_utc, find_offset_validated, format_utc,
    judge, render_markdown, run_cache_test, run_overlap_test, run_repeat_read, to_json, CachePlan,
    CacheTestResult, OffsetSnapshot, OverlapPlan, OverlapTestResult, RepeatReadResult, Report,
    ReportInput, SystemInfo, ToolInfo, EDGE_PROBE_SECTORS, PREGAP_PROBE_LBA,
};
use drive_discovery::{
    probe_capabilities, probe_disc, read_inquiry, DriveInfo, Evidence, Evidenced,
};

use crate::read_test::{limit_sectors, select_track};
use mmc_transport::{
    cancel_on_ctrl_c, is_elevated, windows_device_info, windows_version, CancelToken,
    SptiTransport, Transport, WindowsDeviceInfo,
};

/// Which build produced a report, recorded at compile time by `build.rs`.
pub fn tool_info() -> ToolInfo {
    let commit = env!("DISCOVERY_GIT_COMMIT");
    ToolInfo {
        name: "discovery".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        rustc: env!("DISCOVERY_RUSTC_VERSION").to_string(),
        git_commit: (!commit.is_empty()).then(|| commit.to_string()),
        target: env!("DISCOVERY_TARGET").to_string(),
    }
}

/// `(json name, markdown name)` for a report generated at `unix_secs`.
pub fn report_file_names(unix_secs: u64) -> (String, String) {
    let stem = format!("drive-report-{}", compact_utc(unix_secs));
    (format!("{stem}.json"), format!("{stem}.md"))
}

/// Write the JSON and Markdown reports into `dir`. Existing files are never replaced.
pub fn write_report(dir: &Path, report: &Report, unix_secs: u64) -> io::Result<(PathBuf, PathBuf)> {
    fs::create_dir_all(dir)?;
    let (json_name, md_name) = report_file_names(unix_secs);
    let (json_path, md_path) = (dir.join(json_name), dir.join(md_name));
    for path in [&json_path, &md_path] {
        if path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", path.display()),
            ));
        }
    }
    for (path, text) in [
        (&json_path, to_json(report)),
        (&md_path, render_markdown(report)),
    ] {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(text.as_bytes())?;
    }
    Ok((json_path, md_path))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A repeat-read test to include in the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatPlan {
    pub track: u8,
    pub passes: u32,
    /// Sectors from the start of the track to cover.
    pub sectors: u32,
}

/// Run the planned repeat-read test. A track that cannot be used makes the result `Unknown`
/// with the reason, so the report is still written.
fn repeat_read_finding<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    disc: &drive_discovery::DiscInfo,
    plan: RepeatPlan,
    media_label: Option<&str>,
) -> Evidenced<Option<RepeatReadResult>> {
    let unknown = |reason: String| Evidenced::new(None, Evidence::Unknown, reason);
    let Some(toc) = disc.toc.value.as_ref() else {
        return unknown(format!(
            "repeat read not run: the table of contents is unknown ({})",
            disc.toc.source
        ));
    };
    let (first_lba, track_sectors) = match select_track(toc, plan.track) {
        Ok(range) => range,
        Err(e) => return unknown(format!("repeat read not run: {e}")),
    };
    let sectors = limit_sectors(track_sectors, Some(plan.sectors));

    eprintln!(
        "Repeat read: track {}, {} sectors, {} passes...",
        plan.track, sectors, plan.passes
    );
    let mut last_pass = 0;
    run_repeat_read(
        transport,
        cancel,
        first_lba,
        sectors,
        plan.passes,
        &ReadOptions::default(),
        media_label,
        &mut |_| Ok(()),
        &mut |pass, done, total| {
            if pass != last_pass && done == total {
                last_pass = pass;
                eprintln!("  pass {pass} of {} done", plan.passes);
            }
        },
    )
}

/// Probe the drive and write `drive-report-<timestamp>.json` and `.md` into `out_dir`.
/// Where the C2 probe reads: a little way into the first audio track, or `None` if the disc
/// has no audio track.
pub fn c2_probe_lba(toc: &drive_discovery::Toc) -> Option<u32> {
    toc.audio_tracks().next().map(|t| t.lba_start + 200)
}

/// Positions for the overlap test, spread over the disc from the first audio track.
pub fn overlap_plan_for(toc: &drive_discovery::Toc, repeats: u32) -> Result<OverlapPlan, String> {
    let first_audio = toc
        .audio_tracks()
        .next()
        .ok_or("the disc has no audio track to run the overlap test on")?;
    let leadout = toc
        .leadout_lba
        .ok_or("the table of contents has no lead-out, so the disc size is unknown")?;
    Ok(OverlapPlan {
        positions: choose_overlap_positions(leadout, first_audio.lba_start)?,
        repeats,
    })
}

/// Run the overlap test. If it cannot be planned the result is `Unknown` with the reason, so the
/// report is still written.
fn overlap_finding<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    disc: &drive_discovery::DiscInfo,
    repeats: u32,
    media_label: Option<&str>,
) -> Evidenced<Option<OverlapTestResult>> {
    let unknown = |reason: String| Evidenced::new(None, Evidence::Unknown, reason);
    let Some(toc) = disc.toc.value.as_ref() else {
        return unknown(format!(
            "overlap test not run: the table of contents is unknown ({})",
            disc.toc.source
        ));
    };
    let plan = match overlap_plan_for(toc, repeats) {
        Ok(plan) => plan,
        Err(e) => return unknown(format!("overlap test not run: {e}")),
    };
    eprintln!(
        "Overlap test: {} comparisons at {} positions...",
        plan.positions.len() as u32 * plan.repeats * 3,
        plan.positions.len()
    );
    run_overlap_test(
        transport,
        cancel,
        &plan,
        &ReadOptions::default(),
        media_label,
        &mut |done, total| eprintln!("  comparison {done} of {total}"),
    )
}

/// Where to read for the cache test: near the start of the first audio track, with a flush
/// region far away on the same disc.
pub fn cache_plan_for(toc: &drive_discovery::Toc, trials: u32) -> Result<CachePlan, String> {
    let first_audio = toc
        .audio_tracks()
        .next()
        .ok_or("the disc has no audio track to run the cache test on")?;
    let leadout = toc
        .leadout_lba
        .ok_or("the table of contents has no lead-out, so the disc size is unknown")?;
    let mut plan = choose_cache_regions(leadout, first_audio.lba_start + 200)?;
    plan.trials = trials;
    Ok(plan)
}

/// Run the cache test. If it cannot be planned the result is `Unknown` with the reason, so the
/// report is still written.
fn cache_finding<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    disc: &drive_discovery::DiscInfo,
    trials: u32,
    media_label: Option<&str>,
) -> Evidenced<Option<CacheTestResult>> {
    let unknown = |reason: String| Evidenced::new(None, Evidence::Unknown, reason);
    let Some(toc) = disc.toc.value.as_ref() else {
        return unknown(format!(
            "cache test not run: the table of contents is unknown ({})",
            disc.toc.source
        ));
    };
    let plan = match cache_plan_for(toc, trials) {
        Ok(plan) => plan,
        Err(e) => return unknown(format!("cache test not run: {e}")),
    };
    eprintln!(
        "Cache test: {} trials (each flushes {} sectors, then reads {} sectors twice)...",
        plan.trials, plan.flush_sectors, plan.target_sectors
    );
    run_cache_test(
        transport,
        cancel,
        &plan,
        &ReadOptions::default(),
        media_label,
        &mut |trial, total| eprintln!("  trial {trial} of {total}"),
    )
}

/// The offset list to use: the one shipped with the tool, or a file the user supplies.
pub fn load_offsets(path: Option<&Path>) -> Result<OffsetSnapshot, String> {
    let Some(path) = path else {
        return Ok(OffsetSnapshot::bundled());
    };
    let text = fs::read_to_string(path)
        .map_err(|e| format!("cannot read the offsets file {}: {e}", path.display()))?;
    OffsetSnapshot::from_json(&text).map_err(|e| format!("offsets file {}: {e}", path.display()))
}

/// Fetch the published offset list and keep a copy in `out_dir`, for that person's own reuse
/// with `--offsets-file`. Called only when the person passed `--online-lookups`.
pub fn online_offsets_from(
    url: &str,
    limits: &offset_fetch::FetchLimits,
    min_rows: usize,
    out_dir: &Path,
    unix_secs: u64,
) -> Result<(OffsetSnapshot, PathBuf), String> {
    let date = format_utc(unix_secs)[..10].to_string();
    let snapshot = offset_fetch::fetch_snapshot(url, limits, &date, min_rows)?;
    fs::create_dir_all(out_dir).map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let path = out_dir.join(format!(
        "accuraterip-offsets-{}.json",
        compact_utc(unix_secs)
    ));
    let mut json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
    json.push('\n');
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut f| f.write_all(json.as_bytes()))
        .map_err(|e| format!("cannot save the fetched list to {}: {e}", path.display()))?;
    Ok((snapshot, path))
}

/// [`online_offsets_from`] for the real page.
pub fn online_offsets(out_dir: &Path) -> Result<(OffsetSnapshot, PathBuf), String> {
    online_offsets_from(
        offset_fetch::SOURCE_URL,
        &offset_fetch::FetchLimits::default(),
        offset_fetch::MIN_REAL_ROWS,
        out_dir,
        unix_now(),
    )
}

/// The optional tests a report can include besides the always-run identity, feature and C2 probes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtraTests {
    pub repeat: Option<RepeatPlan>,
    pub cache_trials: Option<u32>,
    pub overlap_repeats: Option<u32>,
    /// Do not read before LBA 0 or past the lead-out.
    pub skip_edge_probes: bool,
}

/// What identifies this run in the report, supplied by the caller so the same input gives the
/// same report.
pub struct RunContext {
    pub drive: char,
    pub windows: Result<WindowsDeviceInfo, String>,
    pub media_label: Option<String>,
    pub system: SystemInfo,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub generated_utc: String,
}

/// Run every probe and test against `transport` and build the report. Nothing here gives up
/// early: a failed command is recorded and the next probe still runs. Once `cancel` is set, no
/// further command is sent, optional tests are skipped, and the report is marked cancelled.
pub fn collect_report<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    offsets: &OffsetSnapshot,
    tests: &ExtraTests,
    context: RunContext,
) -> Report {
    let RunContext {
        drive,
        windows,
        media_label,
        system,
        generated_utc,
    } = context;
    eprintln!("Probing drive {drive}: (reading CD-Text can take several seconds)...");
    let inquiry = read_inquiry(transport, cancel).map_err(|e| e.to_string());
    let read_offset = Some(find_offset_validated(
        offsets,
        &drive_characterization::ValidationSet::bundled(),
        inquiry.as_ref().ok(),
    ));
    let capabilities = probe_capabilities(transport, cancel);
    let disc = probe_disc(transport, cancel);
    // Each optional test is skipped once the run is cancelled, and is then listed as not tested.
    let repeat_read = tests
        .repeat
        .filter(|_| !cancel.is_cancelled())
        .map(|plan| repeat_read_finding(transport, cancel, &disc, plan, media_label.as_deref()));
    let cache_test = tests
        .cache_trials
        .filter(|_| !cancel.is_cancelled())
        .map(|trials| cache_finding(transport, cancel, &disc, trials, media_label.as_deref()));
    // One small read asking for C2 pointers: it shows whether the drive returns them at all.
    let c2_probe = disc
        .toc
        .value
        .as_ref()
        .and_then(c2_probe_lba)
        .filter(|_| !cancel.is_cancelled())
        .map(|lba| probe_c2(transport, cancel, lba));
    let overlap_test = tests
        .overlap_repeats
        .filter(|_| !cancel.is_cancelled())
        .map(|repeats| overlap_finding(transport, cancel, &disc, repeats, media_label.as_deref()));
    let toc = disc.toc.value.as_ref();
    let (pregap_probe, lead_out_probe) =
        if tests.skip_edge_probes || toc.is_none() || cancel.is_cancelled() {
            (None, None)
        } else {
            eprintln!("Edge probes: reading before LBA 0 and past the lead-out...");
            let pregap = probe_edge_read(transport, cancel, PREGAP_PROBE_LBA, EDGE_PROBE_SECTORS);
            let lead_out = toc
                .and_then(|t| t.leadout_lba)
                .map(|lba| probe_edge_read(transport, cancel, i64::from(lba), EDGE_PROBE_SECTORS));
            (Some(pregap), lead_out)
        };

    Report::build(ReportInput {
        tool: tool_info(),
        system,
        generated_utc,
        media_label,
        drive: DriveInfo::from_parts(drive, inquiry, windows),
        capabilities,
        disc,
        repeat_read,
        cache_test,
        c2_probe,
        overlap_test,
        pregap_probe,
        lead_out_probe,
        // Read last: a cancel that arrived during any phase above marks the report partial.
        cancelled: cancel.is_cancelled(),
        read_offset,
    })
}

/// Probe the drive, write `drive-report-<timestamp>.json` and `.md` into `out_dir`, say what the
/// run found, and return the exit code (see `drive_characterization::judge`).
///
/// Failing to open the drive is the only error before a report exists; after that a report is
/// always written, even a partial one.
pub fn run(
    drive: char,
    out_dir: &Path,
    offsets: &OffsetSnapshot,
    media_label: Option<String>,
    tests: &ExtraTests,
) -> Result<u8, String> {
    let windows = windows_device_info(drive).map_err(|e| e.to_string());
    let transport = SptiTransport::open(drive).map_err(|e| e.to_string())?;
    let cancel = CancelToken::new();
    if let Err(e) = cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the probe cleanly: {e}");
    }

    let now = unix_now();
    let report = collect_report(
        &transport,
        &cancel,
        offsets,
        tests,
        RunContext {
            drive,
            windows,
            media_label,
            system: SystemInfo {
                windows_version: windows_version(),
                architecture: std::env::consts::ARCH.to_string(),
                elevated: is_elevated(),
            },
            generated_utc: format_utc(now),
        },
    );

    let (json_path, md_path) =
        write_report(out_dir, &report, now).map_err(|e| format!("cannot write the report: {e}"))?;
    println!("Wrote {}", json_path.display());
    println!("Wrote {}", md_path.display());
    println!(
        "{} command(s) failed; {} behaviour test(s) not run (listed in the report).",
        report.command_failures.len(),
        report.not_tested.len()
    );
    for note in &report.redactions {
        println!("Redacted: {note}");
    }
    let verdict = judge(&report);
    for reason in &verdict.reasons {
        eprintln!("{reason}");
    }
    Ok(verdict.exit_code)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("flacripper-report-test-{}-{n}", std::process::id()))
    }

    #[test]
    fn report_files_are_named_by_utc_timestamp() {
        let (json, md) = report_file_names(1_000_000_000);
        assert_eq!(json, "drive-report-20010909T014640Z.json");
        assert_eq!(md, "drive-report-20010909T014640Z.md");
    }

    #[test]
    fn tool_info_identifies_the_build() {
        let tool = tool_info();
        assert_eq!(tool.name, "discovery");
        assert!(!tool.version.is_empty());
        assert!(tool.rustc.starts_with("rustc "), "{}", tool.rustc);
        assert!(tool.target.contains("windows"), "{}", tool.target);
    }

    #[test]
    fn writing_a_report_creates_valid_json_and_markdown_and_never_overwrites() {
        use drive_characterization::validate_report_json;

        let dir = scratch_dir();
        let report = sample_report();
        let (json_path, md_path) = write_report(&dir, &report, 1_000_000_000).unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(validate_report_json(&json), Ok(()));
        let md = std::fs::read_to_string(&md_path).unwrap();
        assert!(md.starts_with("# Optical drive capability report"));

        // A second report with the same timestamp must not replace the first.
        let err = write_report(&dir, &report, 1_000_000_000).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&md_path).unwrap(), md);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn sample_report() -> drive_characterization::Report {
        use drive_discovery::{parse_inquiry, probe_capabilities, probe_disc, DriveInfo};
        use mmc_transport::{BusType, CancelToken, FakeTransport, Reply, WindowsDeviceInfo};

        let fake = FakeTransport::new();
        fake.push(Reply::Data(vec![]));
        fake.push(Reply::Data(vec![0, 0, 0xAF, 0xC7, 0, 0, 8, 0]));
        fake.push(Reply::Data(
            include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin")
                .to_vec(),
        ));
        fake.push(Reply::Data(
            include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin").to_vec(),
        ));
        fake.push(Reply::Data(
            include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin").to_vec(),
        ));
        fake.push(Reply::Data(vec![0, 2, 0, 0]));
        let cancel = CancelToken::new();
        let capabilities = probe_capabilities(&fake, &cancel);
        let disc = probe_disc(&fake, &cancel);
        let windows = WindowsDeviceInfo {
            letter: 'G',
            instance_id: None,
            friendly_name: None,
            bus_type: BusType::Sata,
            driver_version: Some("1.0".into()),
            driver_provider: None,
            driver_date: None,
        };
        let inquiry = parse_inquiry(include_bytes!(
            "../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin"
        ))
        .unwrap();
        drive_characterization::Report::build(drive_characterization::ReportInput {
            tool: tool_info(),
            system: drive_characterization::SystemInfo {
                windows_version: None,
                architecture: "x86_64".into(),
                elevated: false,
            },
            generated_utc: drive_characterization::format_utc(1_000_000_000),
            media_label: None,
            drive: DriveInfo::from_parts('G', Ok(inquiry), Ok(windows)),
            capabilities,
            disc,
            repeat_read: None,
            cache_test: None,
            c2_probe: None,
            overlap_test: None,
            pregap_probe: None,
            lead_out_probe: None,
            cancelled: false,
            read_offset: None,
        })
    }

    #[test]
    fn without_a_file_the_bundled_offset_list_is_used() {
        let snapshot = load_offsets(None).unwrap();
        assert!(snapshot.lookup("hp HLDS", "DVDROM DUD1N").is_some());
    }

    #[test]
    fn a_supplied_offset_file_replaces_the_bundled_list() {
        let dir = scratch_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("offsets.json");
        std::fs::write(
            &path,
            r#"{"format":1,"source":"mine","snapshot_date":"2026-01-01","entries":[
                {"drive":"ACME - CD 9000","correction_samples":-24,"submissions":3,"agreement_percent":100}]}"#,
        )
        .unwrap();
        let snapshot = load_offsets(Some(&path)).unwrap();
        assert!(snapshot.lookup("ACME", "CD 9000").is_some());
        assert!(snapshot.lookup("hp HLDS", "DVDROM DUD1N").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unreadable_or_invalid_offset_file_is_an_error_naming_the_file() {
        let dir = scratch_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.json");
        let err = load_offsets(Some(&missing)).unwrap_err();
        assert!(err.contains("missing.json"), "{err}");

        let bad = dir.join("bad.json");
        std::fs::write(&bad, "not json").unwrap();
        let err = load_offsets(Some(&bad)).unwrap_err();
        assert!(
            err.contains("bad.json") && err.contains("not valid JSON"),
            "{err}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn toc(bytes: &[u8]) -> drive_discovery::Toc {
        drive_discovery::parse_toc(bytes).unwrap()
    }

    const TOC_AUDIO: &[u8] =
        include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");

    #[test]
    fn the_cache_target_is_near_the_start_of_the_first_audio_track_with_the_flush_beside_it() {
        let plan = cache_plan_for(&toc(TOC_AUDIO), 5).unwrap();
        assert_eq!(plan.target_lba, 200);
        assert_eq!(plan.trials, 5);
        assert!(plan.flush_lba >= plan.target_lba + plan.target_sectors);
        assert!(plan.flush_lba + plan.flush_sectors <= 45_000);
    }

    #[test]
    fn a_toc_without_a_lead_out_cannot_plan_a_cache_test() {
        let err = cache_plan_for(&toc(&TOC_AUDIO[..28]), 5).unwrap_err();
        assert!(err.contains("lead-out"), "{err}");
    }

    #[test]
    fn a_disc_without_audio_tracks_cannot_plan_a_cache_test() {
        let mut data_only = TOC_AUDIO.to_vec();
        for track in 0..4 {
            data_only[4 + track * 8 + 1] = 0x14; // ADR 1, control 4 = data
        }
        let err = cache_plan_for(&toc(&data_only), 5).unwrap_err();
        assert!(err.contains("audio track"), "{err}");
    }

    #[test]
    fn the_c2_probe_reads_near_the_start_of_the_first_audio_track() {
        assert_eq!(c2_probe_lba(&toc(TOC_AUDIO)), Some(200));
    }

    #[test]
    fn a_disc_without_an_audio_track_has_no_c2_probe_location() {
        let mut data_only = TOC_AUDIO.to_vec();
        for track in 0..4 {
            data_only[4 + track * 8 + 1] = 0x14;
        }
        assert_eq!(c2_probe_lba(&toc(&data_only)), None);
    }

    #[test]
    fn the_overlap_plan_spreads_three_positions_and_carries_the_repeat_count() {
        let plan = overlap_plan_for(&toc(TOC_AUDIO), 4).unwrap();
        assert_eq!(plan.positions.len(), 3);
        assert_eq!(plan.repeats, 4);
        assert_eq!(plan.positions[0].lba, 200);
    }

    #[test]
    fn a_toc_without_a_lead_out_or_audio_cannot_plan_an_overlap_test() {
        let err = overlap_plan_for(&toc(&TOC_AUDIO[..28]), 3).unwrap_err();
        assert!(err.contains("lead-out"), "{err}");

        let mut data_only = TOC_AUDIO.to_vec();
        for track in 0..4 {
            data_only[4 + track * 8 + 1] = 0x14;
        }
        let err = overlap_plan_for(&toc(&data_only), 3).unwrap_err();
        assert!(err.contains("audio track"), "{err}");
    }

    // ---- fail-safe paths: each runs the whole collection against a scripted fake drive ----

    use mmc_transport::{CancelToken as Token, FakeTransport as Fake, Reply, Sense as Sn};

    const INQUIRY: &[u8] =
        include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");
    const CONFIG: &[u8] =
        include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
    const PAGE_2A: &[u8] =
        include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");
    const NO_MEDIA: &[u8] =
        include_bytes!("../../../tests/fixtures/sense/fixed_not_ready_no_media.bin");

    fn windows_ok() -> Result<mmc_transport::WindowsDeviceInfo, String> {
        Ok(mmc_transport::WindowsDeviceInfo {
            letter: 'G',
            instance_id: None,
            friendly_name: None,
            bus_type: mmc_transport::BusType::Sata,
            driver_version: Some("1.0".into()),
            driver_provider: None,
            driver_date: None,
        })
    }

    fn illegal() -> Sn {
        Sn::parse(&[0x70, 0, 5, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0x21, 0, 0, 0, 0, 0]).unwrap()
    }

    fn context(windows: Result<mmc_transport::WindowsDeviceInfo, String>) -> RunContext {
        RunContext {
            drive: 'G',
            windows,
            media_label: Some("fake disc".into()),
            system: SystemInfo {
                windows_version: None,
                architecture: "x86_64".into(),
                elevated: false,
            },
            generated_utc: "2026-11-02T21:30:00Z".into(),
        }
    }

    fn collect(fake: &Fake, cancel: &Token, tests: &ExtraTests) -> drive_characterization::Report {
        collect_report(
            fake,
            cancel,
            &OffsetSnapshot::bundled(),
            tests,
            context(windows_ok()),
        )
    }

    /// Replies for a healthy audio CD: INQUIRY, the four capability reads, the two disc reads,
    /// the C2 probe, and two edge reads that the drive refuses (a normal answer).
    fn script_healthy(fake: &Fake) {
        fake.push(Reply::Data(INQUIRY.to_vec()));
        fake.push(Reply::Data(vec![]));
        fake.push(Reply::Data(vec![0, 0, 0xAF, 0xC7, 0, 0, 8, 0]));
        fake.push(Reply::Data(CONFIG.to_vec()));
        fake.push(Reply::Data(PAGE_2A.to_vec()));
        fake.push(Reply::Data(TOC_AUDIO.to_vec()));
        fake.push(Reply::Data(vec![0, 2, 0, 0]));
        fake.push(Reply::Data(vec![0; 24 * 2646]));
        fake.push(Reply::CheckCondition(illegal()));
        fake.push(Reply::CheckCondition(illegal()));
    }

    #[test]
    fn a_healthy_disc_collects_a_complete_report_and_exits_zero() {
        let fake = Fake::new();
        script_healthy(&fake);
        let report = collect(&fake, &Token::new(), &ExtraTests::default());
        assert_eq!(report.run_status, "completed");
        assert!(report.disc.toc.value.is_some());
        let verdict = judge(&report);
        assert_eq!(
            (verdict.exit_code, verdict.reasons.len()),
            (0, 0),
            "{verdict:?}"
        );
    }

    #[test]
    fn an_empty_tray_still_produces_a_report_and_exits_three() {
        let fake = Fake::new();
        fake.push(Reply::Data(INQUIRY.to_vec()));
        fake.push(Reply::CheckCondition(Sn::parse(NO_MEDIA).unwrap()));
        fake.push(Reply::Data(CONFIG.to_vec()));
        fake.push(Reply::Data(PAGE_2A.to_vec()));
        fake.push(Reply::CheckCondition(Sn::parse(NO_MEDIA).unwrap()));
        fake.push(Reply::CheckCondition(Sn::parse(NO_MEDIA).unwrap()));
        let report = collect(&fake, &Token::new(), &ExtraTests::default());

        // What the drive could say without a disc is kept.
        assert!(report.drive.identity.value.is_some());
        assert!(report.capabilities.configuration.value.is_some());
        assert!(report.disc.toc.value.is_none());
        let verdict = judge(&report);
        assert_eq!(verdict.exit_code, 3);
        assert!(verdict
            .reasons
            .iter()
            .any(|r| r.contains("no readable disc")));
        // No probe that needs a disc was attempted.
        assert_eq!(fake.executed_opcodes().len(), 6);
    }

    #[test]
    fn an_unsupported_command_is_recorded_and_exits_one() {
        let fake = Fake::new();
        fake.push(Reply::Data(INQUIRY.to_vec()));
        fake.push(Reply::Data(vec![]));
        fake.push(Reply::Data(vec![0, 0, 0xAF, 0xC7, 0, 0, 8, 0]));
        fake.push(Reply::CheckCondition(illegal()));
        fake.push(Reply::Data(PAGE_2A.to_vec()));
        fake.push(Reply::Data(TOC_AUDIO.to_vec()));
        fake.push(Reply::Data(vec![0, 2, 0, 0]));
        fake.push(Reply::Data(vec![0; 24 * 2646]));
        fake.push(Reply::CheckCondition(illegal()));
        fake.push(Reply::CheckCondition(illegal()));
        let report = collect(&fake, &Token::new(), &ExtraTests::default());

        assert!(report.capabilities.configuration.value.is_none());
        let verdict = judge(&report);
        assert_eq!(verdict.exit_code, 1);
        assert!(verdict
            .reasons
            .iter()
            .any(|r| r.contains("GET CONFIGURATION")));
    }

    #[test]
    fn cancelling_before_anything_runs_still_gives_a_partial_report_and_130() {
        let token = Token::new();
        token.cancel();
        let fake = Fake::new();
        let report = collect(
            &fake,
            &token,
            &ExtraTests {
                cache_trials: Some(3),
                overlap_repeats: Some(1),
                ..ExtraTests::default()
            },
        );
        assert_eq!(report.run_status, "cancelled");
        assert_eq!(judge(&report).exit_code, 130);
        // Nothing was sent to the drive, and the optional tests were not started.
        assert!(fake.executed_opcodes().is_empty());
        assert!(report.findings.audio_cache.is_none());
        assert!(report.findings.boundary_overlap.is_none());
    }

    #[test]
    fn cancelling_part_way_keeps_what_was_read_and_skips_the_rest() {
        let token = Token::new();
        let canceller = token.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            canceller.cancel();
        });
        let fake = Fake::new();
        fake.push(Reply::Data(INQUIRY.to_vec()));
        // The TEST UNIT READY answers slowly; the cancel arrives while it is in flight.
        fake.push(Reply::Slow {
            delay: std::time::Duration::from_millis(400),
            data: vec![],
        });
        let report = collect(
            &fake,
            &token,
            &ExtraTests {
                cache_trials: Some(3),
                ..ExtraTests::default()
            },
        );
        handle.join().unwrap();

        assert_eq!(report.run_status, "cancelled");
        assert!(
            report.drive.identity.value.is_some(),
            "what was read is kept"
        );
        assert!(
            report.findings.audio_cache.is_none(),
            "later tests are skipped"
        );
        assert_eq!(judge(&report).exit_code, 130);
    }

    #[test]
    fn a_failed_windows_lookup_is_recorded_not_fatal() {
        let fake = Fake::new();
        script_healthy(&fake);
        let report = collect_report(
            &fake,
            &Token::new(),
            &OffsetSnapshot::bundled(),
            &ExtraTests::default(),
            context(Err("setupapi failed".into())),
        );
        assert!(report.drive.windows_driver.value.is_none());
        assert!(report
            .drive
            .windows_driver
            .source
            .contains("setupapi failed"));
        assert!(report.drive.identity.value.is_some());
    }

    // ---- online offset list: fetched only on request, against a local server here ----

    fn serve_once(response: Vec<u8>) -> String {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/driveoffsets.htm", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 512];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let _ = stream.write_all(&response);
        });
        url
    }

    fn page_response() -> Vec<u8> {
        let body = include_bytes!("../../offset-fetch/tests/fixtures/offsets_page_sample.htm");
        let mut r = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        r.extend_from_slice(body);
        r
    }

    #[test]
    fn the_online_list_is_fetched_saved_for_reuse_and_loadable_with_offsets_file() {
        let dir = scratch_dir();
        let url = serve_once(page_response());
        let (snapshot, path) = online_offsets_from(
            &url,
            &offset_fetch::FetchLimits::default(),
            12,
            &dir,
            1_793_697_600, // 2026-11-03 09:20:00 UTC
        )
        .unwrap();

        assert_eq!(snapshot.snapshot_date, "2026-11-03");
        assert!(snapshot.lookup("hp HLDS", "DVDROM DUD1N").is_some());
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("accuraterip-offsets-20261103T"));
        // The saved copy is a valid list for `--offsets-file`, and says where it came from.
        let reloaded = load_offsets(Some(&path)).unwrap();
        assert_eq!(reloaded, snapshot);
        assert!(reloaded.source.contains("fetched online"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_fetch_saves_nothing_and_says_why() {
        let dir = scratch_dir();
        let url = serve_once(
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec(),
        );
        let err = online_offsets_from(&url, &offset_fetch::FetchLimits::default(), 12, &dir, 0)
            .unwrap_err();
        assert!(err.contains("503"), "{err}");
        assert!(!dir.exists(), "no file or folder is created on failure");
    }

    #[test]
    fn a_page_that_is_too_short_is_not_saved_or_used() {
        let dir = scratch_dir();
        let url = serve_once(page_response());
        let err = online_offsets_from(&url, &offset_fetch::FetchLimits::default(), 5000, &dir, 0)
            .unwrap_err();
        assert!(err.contains("only 12 rows"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn a_saved_list_is_never_overwritten() {
        let dir = scratch_dir();
        let limits = offset_fetch::FetchLimits::default();
        let at = 1_793_697_600;
        online_offsets_from(&serve_once(page_response()), &limits, 12, &dir, at).unwrap();
        let err =
            online_offsets_from(&serve_once(page_response()), &limits, 12, &dir, at).unwrap_err();
        assert!(err.contains("cannot save"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
