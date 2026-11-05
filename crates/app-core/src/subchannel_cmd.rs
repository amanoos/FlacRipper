//! `subchannel-probe`: can this drive return the Q sub-channel, and does it pass its CRC? Reads
//! sixteen sectors each way in the first audio track and prints what came back. Read-only; it
//! uses the READ CD command that already reads audio and writes nothing.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use drive_characterization::format_utc;
use drive_discovery::{probe_toc, read_inquiry, Toc};
use metadata::sha256_hex;
use mmc_transport::{CancelToken, SptiTransport};
use secure_rip::SubchannelRecord;
use subchannel::{
    parse_scan_file, probe, scan_disc, DiscLayout, DriveQ, Layout, Limits, ProbeReport,
    ProbeSample, QData, QTrack, Scan, ScanError, ScanFile, ScanSource, TrackStart, PROBE_SECTORS,
};

use crate::read_test::Failure;
use crate::report_cmd::tool_info;

fn timecode(frames: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        frames / 4500,
        (frames / 75) % 60,
        frames % 75
    )
}

fn describe_sample(s: &ProbeSample) -> String {
    let mut text = format!(
        "{} of {} Q frames passed their CRC, {} did not",
        s.good, s.sectors, s.bad
    );
    if let Some(frame) = &s.first {
        match &frame.data {
            QData::Position {
                track,
                index,
                absolute_frames,
                ..
            } => {
                let track = match track {
                    QTrack::Track(n) => format!("track {n}"),
                    QTrack::LeadIn => "lead-in".to_string(),
                    QTrack::LeadOut => "lead-out".to_string(),
                };
                text.push_str(&format!(
                    "; the first says {track}, index {index}, absolute time {}",
                    timecode(*absolute_frames)
                ));
            }
            QData::Mcn(m) => {
                text.push_str(&format!("; the first carries the catalogue number {m}"))
            }
            QData::Isrc(i) => text.push_str(&format!("; the first carries the ISRC {i}")),
        }
    }
    text
}

fn describe(way: &str, result: &Result<ProbeSample, String>) -> String {
    match result {
        Ok(s) if s.good > 0 => format!("{way}: usable. {}.\n", describe_sample(s)),
        Ok(s) => format!(
            "{way}: the drive answered but no Q frame passed its CRC. {}.\n",
            describe_sample(s)
        ),
        Err(why) => format!("{way}: not available. {why}.\n"),
    }
}

/// The probe's report as text, including what it does and does not show.
pub fn render_probe(report: &ProbeReport, track: u8) -> String {
    let mut text = format!(
        "Sub-channel probe at LBA {} (in track {track}), {PROBE_SECTORS} sectors each way:\n",
        report.lba
    );
    text.push_str(&describe(
        "Sub-channel only (READ CD, raw P-W, 96 bytes per sector)",
        &report.sub_only,
    ));
    text.push_str(&describe(
        "With the audio bytes (READ CD, 2352 + 96 bytes per sector)",
        &report.with_user_data,
    ));
    text.push_str(
        match (report.sub_only_usable(), report.with_user_data_usable()) {
            (true, _) => "Result: the sub-channel can be read on its own; a scan is possible.\n",
            (false, true) => {
                "Result: the sub-channel can be read only together with the audio bytes; a scan \
                 is possible in that form.\n"
            }
            (false, false) => {
                "Result: no sub-channel data passed its CRC with either request, so this drive \
                 cannot be used for a scan.\n"
            }
        },
    );
    text.push_str(
        "This was observed on this drive and disc just now; it says nothing about other discs or \
         drives, and what the frames carry is what the disc advertises, not checked against any \
         database.\n",
    );
    text
}

/// The first audio track and a sector a little way into it.
pub fn probe_point(toc: &Toc) -> Result<(u8, u32), Failure> {
    let track = toc
        .tracks
        .iter()
        .find(|t| t.is_audio)
        .ok_or_else(|| Failure::Usage("the disc has no audio track".to_string()))?;
    Ok((track.number, track.lba_start + 100))
}

pub fn run_probe(drive: char) -> Result<String, Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let cancel = CancelToken::new();
    let info = probe_toc(&transport, &cancel);
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    let (track, lba) = probe_point(&toc)?;
    Ok(render_probe(&probe(&transport, &cancel, lba), track))
}

// ---- using a saved scan ----

/// A scan file read, validated and matched to the disc in the drive.
#[derive(Debug, Clone)]
pub struct LoadedScan {
    pub file: ScanFile,
    /// The scan file as the user gave it.
    pub path: String,
    pub sha256: String,
}

/// Read a scan file for the disc whose table of contents is `toc`. A scan of another disc, or a
/// file that is not a valid scan, is refused: this runs before any sector is read.
pub fn load_scan(path: &Path, toc: &Toc) -> Result<LoadedScan, Failure> {
    let bytes = fs::read(path)
        .map_err(|e| Failure::Usage(format!("cannot read the scan {}: {e}", path.display())))?;
    let text = String::from_utf8(bytes.clone())
        .map_err(|_| Failure::Usage(format!("the scan {} is not text", path.display())))?;
    let file = parse_scan_file(&text)
        .map_err(|e| Failure::Usage(format!("{} is not a valid scan: {e}", path.display())))?;
    let tracks: Vec<(u8, u32)> = toc
        .audio_tracks()
        .map(|t| (t.number, t.lba_start))
        .collect();
    let leadout = toc.leadout_lba.unwrap_or(0);
    file.matches_disc(&tracks, leadout)
        .map_err(|e| Failure::Usage(format!("{}: {e}", path.display())))?;
    Ok(LoadedScan {
        file,
        path: path.display().to_string(),
        sha256: sha256_hex(&bytes),
    })
}

/// What the log records of a scan for one track.
pub fn subchannel_record(scan: &LoadedScan, toc: &Toc, track: u8) -> SubchannelRecord {
    let start = toc
        .tracks
        .iter()
        .find(|t| t.number == track)
        .map(|t| t.lba_start);
    let pregap = scan.file.pregap_start(track);
    SubchannelRecord {
        file: scan.path.clone(),
        sha256: scan.sha256.clone(),
        pregap_start_lba: pregap,
        pregap_sectors: pregap.zip(start).map(|(p, s)| s - p),
        isrc: scan.file.isrc(track).map(str::to_string),
        mcn: scan.file.mcn().map(str::to_string),
        evidence: "advertised_by_disc_crc_checked".to_string(),
        note: "what the disc advertises in its Q sub-channel, read with the CRC checked and not \
               compared with any database"
            .to_string(),
    }
}

// ---- subchannel (scan) and subchannel-check ----

/// The audio tracks and the lead-out, as a scan needs them.
pub fn layout_from_toc(toc: &Toc) -> Result<DiscLayout, Failure> {
    let tracks: Vec<TrackStart> = toc
        .audio_tracks()
        .map(|t| TrackStart {
            number: t.number,
            lba: t.lba_start,
        })
        .collect();
    if tracks.is_empty() {
        return Err(Failure::Usage("the disc has no audio track".to_string()));
    }
    let leadout = toc.leadout_lba.ok_or_else(|| {
        Failure::Device("the table of contents has no lead-out, so the disc size is unknown".into())
    })?;
    Ok(DiscLayout { tracks, leadout })
}

/// Scan asking for the sub-channel alone, and with the audio bytes if that gives no data.
pub fn scan_with_fallback(
    scan: &mut dyn FnMut(Layout) -> Result<Scan, ScanError>,
) -> Result<(Scan, Layout), Failure> {
    match scan(Layout::SubOnly) {
        Ok(found) => Ok((found, Layout::SubOnly)),
        Err(ScanError::NoData(first)) => match scan(Layout::WithUserData) {
            Ok(found) => Ok((found, Layout::WithUserData)),
            Err(ScanError::NoData(second)) => Err(Failure::Device(format!(
                "the drive returned no usable sub-channel data (alone: {first}; with the audio \
                 bytes: {second}). `discovery subchannel-probe` shows what it does return"
            ))),
            Err(other) => Err(Failure::Usage(other.to_string())),
        },
        Err(other) => Err(Failure::Usage(other.to_string())),
    }
}

fn time_of(sectors: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        sectors / 4500,
        (sectors / 75) % 60,
        sectors % 75
    )
}

fn found_text(f: &subchannel::FoundRecord) -> String {
    match (f.state.as_str(), &f.value) {
        ("present", Some(v)) => format!("{v} ({} frames agree)", f.frames.unwrap_or(0)),
        ("absent", _) => "none seen".to_string(),
        (_, _) => format!(
            "not used: {}",
            f.reason.as_deref().unwrap_or("no reason given")
        ),
    }
}

/// The scan as a table, with what the values are and are not.
pub fn render_table(file: &ScanFile) -> String {
    let mut text = format!(
        "Sub-channel scan: drive {} {} {}, sub-channel read {}, {} read commands.\n",
        file.drive.vendor.trim(),
        file.drive.product.trim(),
        file.drive.revision.trim(),
        file.layout,
        file.reads
    );
    text.push_str("Track  Pre-gap before the track                       ISRC\n");
    for (i, t) in file.tracks.iter().enumerate() {
        let start = file.disc.tracks[i].start_lba;
        let pregap = match (t.pregap.state.as_str(), t.pregap.lba) {
            ("none", _) => "none".to_string(),
            ("starts", Some(lba)) => format!(
                "from sector {lba}, {} sectors ({})",
                start - lba,
                time_of(start - lba)
            ),
            _ => format!(
                "unknown: {}",
                t.pregap.reason.as_deref().unwrap_or("no reason given")
            ),
        };
        text.push_str(&format!(
            "{:>5}  {:<42} {}\n",
            t.number,
            pregap,
            found_text(&t.isrc)
        ));
    }
    text.push_str(&format!("Catalogue number: {}\n", found_text(&file.mcn)));
    text.push_str(&format!("{}\n", file.meaning));
    text
}

pub struct ScanArgs {
    pub drive: char,
    pub out: Option<PathBuf>,
    pub overwrite: bool,
}

fn write_new(path: &Path, text: &str, overwrite: bool) -> Result<(), Failure> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| Failure::Usage(format!("cannot create {}: {e}", parent.display())))?;
    }
    let result = if overwrite {
        fs::write(path, text)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut f| f.write_all(text.as_bytes()))
    };
    result.map_err(|e| Failure::Usage(format!("cannot write {}: {e}", path.display())))
}

pub fn run_scan(args: &ScanArgs) -> Result<String, Failure> {
    if let Some(out) = &args.out {
        if !args.overwrite && out.exists() {
            return Err(Failure::Usage(format!(
                "{} already exists; nothing was read. Use --overwrite to replace it.",
                out.display()
            )));
        }
    }
    let transport = SptiTransport::open(args.drive).map_err(|e| Failure::Device(e.to_string()))?;
    let cancel = CancelToken::new();
    let info = probe_toc(&transport, &cancel);
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    scan_and_save(
        &transport,
        &cancel,
        &toc,
        args.out.as_deref(),
        args.overwrite,
    )
}

/// Scan the disc whose table of contents is `toc` and, with `out`, save the scan file.
pub fn scan_and_save<T: mmc_transport::Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    toc: &Toc,
    out: Option<&Path>,
    overwrite: bool,
) -> Result<String, Failure> {
    let layout = layout_from_toc(toc)?;
    let identity = read_inquiry(transport, cancel).ok();
    let (scan, used) = scan_with_fallback(&mut |way| {
        let mut source = DriveQ::new(transport, cancel, way);
        scan_disc(&mut source, &layout, &Limits::default())
    })?;
    let tool = tool_info();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let source = ScanSource {
        tool_name: tool.name,
        tool_version: tool.version,
        generated_utc: format_utc(now),
        drive_vendor: identity
            .as_ref()
            .map_or(String::new(), |i| i.vendor.clone()),
        drive_product: identity
            .as_ref()
            .map_or(String::new(), |i| i.product.clone()),
        drive_revision: identity
            .as_ref()
            .map_or(String::new(), |i| i.revision.clone()),
        layout: match used {
            Layout::SubOnly => "sub_only".to_string(),
            Layout::WithUserData => "with_user_data".to_string(),
        },
    };
    let file = ScanFile::new(&scan, &layout, &source);
    file.validate()
        .map_err(|e| Failure::Device(format!("the scan is not a valid scan file: {e}")))?;
    let mut text = render_table(&file);
    if let Some(out) = out {
        write_new(out, &file.to_json(), overwrite)?;
        text.push_str(&format!("Saved the scan as {}.\n", out.display()));
    }
    Ok(text)
}

/// Validate a saved scan and show it. Reads the file only.
pub fn run_check(path: &Path) -> Result<String, Failure> {
    let text = fs::read_to_string(path)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
    let file = parse_scan_file(&text)
        .map_err(|e| Failure::Usage(format!("{} is not a valid scan: {e}", path.display())))?;
    Ok(format!(
        "{}\n{} is a valid scan file (schema {}). No drive was used.\n",
        render_table(&file),
        path.display(),
        file.schema_version
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use subchannel::{Found, Pregap, QFrame};

    fn good(n: usize) -> ProbeSample {
        ProbeSample {
            sectors: 16,
            good: n,
            bad: 16 - n,
            first: (n > 0).then_some(QFrame {
                control: 0,
                data: QData::Position {
                    track: QTrack::Track(1),
                    index: 1,
                    relative_frames: 100,
                    absolute_frames: 4500 + 3 * 75 + 7,
                },
            }),
        }
    }

    #[test]
    fn a_usable_drive_is_described_with_the_first_frame() {
        let text = render_probe(
            &ProbeReport {
                lba: 133,
                sub_only: Ok(good(16)),
                with_user_data: Ok(good(16)),
            },
            1,
        );
        assert!(text.contains("16 of 16 Q frames passed"), "{text}");
        assert!(
            text.contains("track 1, index 1, absolute time 01:03:07"),
            "{text}"
        );
        assert!(text.contains("a scan is possible"), "{text}");
        assert!(text.contains("not checked against any database"), "{text}");
    }

    #[test]
    fn a_drive_that_gives_only_noise_cannot_be_used_and_says_so() {
        let text = render_probe(
            &ProbeReport {
                lba: 133,
                sub_only: Ok(good(0)),
                with_user_data: Err("the drive refused the sub-channel read".to_string()),
            },
            1,
        );
        assert!(text.contains("no Q frame passed its CRC"), "{text}");
        assert!(text.contains("not available"), "{text}");
        assert!(text.contains("cannot be used for a scan"), "{text}");
    }

    #[test]
    fn the_second_way_alone_is_reported_as_such() {
        let text = render_probe(
            &ProbeReport {
                lba: 0,
                sub_only: Err("refused".to_string()),
                with_user_data: Ok(good(15)),
            },
            2,
        );
        assert!(
            text.contains("only together with the audio bytes"),
            "{text}"
        );
    }

    fn sample_file() -> ScanFile {
        let layout = DiscLayout {
            tracks: vec![
                TrackStart { number: 1, lba: 33 },
                TrackStart {
                    number: 2,
                    lba: 20_033,
                },
            ],
            leadout: 40_000,
        };
        let scan = Scan {
            tracks: vec![
                subchannel::TrackScan {
                    number: 1,
                    pregap: Pregap::Starts(0),
                    isrc: Found::Present {
                        value: "USRC17607839".into(),
                        frames: 3,
                    },
                },
                subchannel::TrackScan {
                    number: 2,
                    pregap: Pregap::Starts(19_883),
                    isrc: Found::Absent,
                },
            ],
            mcn: Found::Absent,
            reads: 40,
        };
        let source = ScanSource {
            tool_name: "discovery".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-04T07:00:00Z".into(),
            drive_vendor: "HP".into(),
            drive_product: "DVDROM DUD1N".into(),
            drive_revision: "MDM2".into(),
            layout: "sub_only".into(),
        };
        ScanFile::new(&scan, &layout, &source)
    }

    #[test]
    fn the_table_shows_pre_gap_lengths_isrcs_and_what_the_values_are() {
        let text = render_table(&sample_file());
        assert!(
            text.contains("from sector 0, 33 sectors (00:00:33)"),
            "{text}"
        );
        assert!(
            text.contains("from sector 19883, 150 sectors (00:02:00)"),
            "{text}"
        );
        assert!(text.contains("USRC17607839 (3 frames agree)"), "{text}");
        assert!(text.contains("none seen"), "{text}");
        assert!(text.contains("Catalogue number: none seen"), "{text}");
        assert!(text.contains("not compared with any database"), "{text}");
    }

    #[test]
    fn the_layout_leaves_out_data_tracks_and_needs_a_lead_out() {
        use drive_discovery::TocTrack;
        let track = |number: u8, lba: u32, audio: bool| TocTrack {
            number,
            adr: 1,
            control: if audio { 0 } else { 4 },
            lba_start: lba,
            length_sectors: None,
            is_audio: audio,
            pre_emphasis: false,
            copy_permitted: false,
            four_channel: false,
        };
        let toc = |leadout| Toc {
            first_track: 1,
            last_track: 3,
            tracks: vec![
                track(1, 0, true),
                track(2, 5000, true),
                track(3, 9000, false),
            ],
            leadout_lba: leadout,
            complete: true,
            raw: vec![],
        };
        let layout = layout_from_toc(&toc(Some(12_000))).unwrap();
        assert_eq!(layout.tracks.len(), 2);
        assert_eq!(layout.leadout, 12_000);
        assert!(layout_from_toc(&toc(None)).is_err());
    }

    #[test]
    fn the_second_way_is_tried_only_when_the_first_gives_no_data() {
        let ok = || Scan {
            tracks: vec![],
            mcn: Found::Absent,
            reads: 1,
        };
        let mut asked = Vec::new();
        let (_, used) = scan_with_fallback(&mut |way| {
            asked.push(way);
            Ok(ok())
        })
        .unwrap();
        assert_eq!((asked.len(), used), (1, Layout::SubOnly));

        let mut asked = Vec::new();
        let (_, used) = scan_with_fallback(&mut |way| {
            asked.push(way);
            if way == Layout::SubOnly {
                Err(ScanError::NoData("refused".into()))
            } else {
                Ok(ok())
            }
        })
        .unwrap();
        assert_eq!((asked.len(), used), (2, Layout::WithUserData));

        assert!(scan_with_fallback(&mut |_| Err(ScanError::NoData("x".into()))).is_err());
        // A layout the scan cannot use is not retried the other way.
        let mut asked = 0;
        assert!(scan_with_fallback(&mut |_| {
            asked += 1;
            Err(ScanError::Layout("bad".into()))
        })
        .is_err());
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_saved_scan_is_checked_offline_and_a_damaged_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("flacripper-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let good = dir.join("scan.json");
        fs::write(&good, sample_file().to_json()).unwrap();
        let text = run_check(&good).unwrap();
        assert!(text.contains("is a valid scan file"), "{text}");
        assert!(text.contains("No drive was used."), "{text}");
        let bad = dir.join("bad.json");
        fs::write(
            &bad,
            sample_file().to_json().replace("USRC17607839", "us-rc"),
        )
        .unwrap();
        assert!(run_check(&bad).is_err());
        assert!(run_check(&dir.join("missing.json")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
