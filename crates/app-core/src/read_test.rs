use std::fmt;
use std::fs::OpenOptions;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cd_extraction::{read_range, ReadError, ReadOptions, ReadSummary};
use drive_characterization::{run_repeat_read, RepeatReadResult};
use drive_discovery::{probe_toc, Evidenced, Toc};
use mmc_transport::{cancel_on_ctrl_c, CancelToken, SptiTransport};

const SECTORS_PER_SECOND: f64 = 75.0;

/// Why `read-test` stopped. Usage problems are the caller's to fix; device problems are not.
#[derive(Debug)]
pub enum Failure {
    Usage(String),
    Device(String),
    /// Stopped by Ctrl-C; the message says what had been read.
    Cancelled(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Usage(m) | Failure::Device(m) | Failure::Cancelled(m) => f.write_str(m),
        }
    }
}

/// First sector and length of an audio track, or the reason it cannot be read as audio.
pub fn select_track(toc: &Toc, number: u8) -> Result<(u32, u32), String> {
    let track = toc
        .tracks
        .iter()
        .find(|t| t.number == number)
        .ok_or_else(|| {
            format!(
                "no track {number} on this disc (tracks {}-{})",
                toc.first_track, toc.last_track
            )
        })?;
    if !track.is_audio {
        return Err(format!("track {number} is a data track, not audio"));
    }
    let sectors = track.length_sectors.ok_or_else(|| {
        format!("the length of track {number} is unknown (no lead-out in the TOC)")
    })?;
    Ok((track.lba_start, sectors))
}

pub fn pcm_path(dir: &Path, track: u8) -> PathBuf {
    dir.join(format!("track{track:02}.pcm"))
}

pub fn render_summary(track: u8, s: &ReadSummary, path: &Path, elapsed: Duration) -> String {
    let audio_seconds = f64::from(s.sectors) / SECTORS_PER_SECOND;
    let speed = if elapsed.as_secs_f64() > 0.0 {
        audio_seconds / elapsed.as_secs_f64()
    } else {
        0.0
    };
    let last = (s.first_lba + s.sectors).saturating_sub(1);
    format!(
        "Track {track}: LBA {}..{last} ({} sectors, {} bytes)\n\
         Output: {}\n\
         Checksums ({}):\n  CRC32:   {:08X}\n  SHA-256: {}\n\
         Read in {:.1} s ({speed:.1}x real time)\n",
        s.first_lba,
        s.sectors,
        s.bytes,
        path.display(),
        s.scope(),
        s.checksums.crc32,
        s.checksums.sha256_hex(),
        elapsed.as_secs_f64(),
    )
}

/// Exit codes from SPEC-discovery-app.md.
pub fn exit_code(failure: &Failure) -> u8 {
    match failure {
        Failure::Usage(_) => 2,
        Failure::Device(_) => 3,
        Failure::Cancelled(_) => 130,
    }
}

/// What a read that stopped early had delivered, with checksums of exactly that data.
pub fn render_partial(p: &ReadSummary, total_sectors: u32, path: &Path) -> String {
    if p.sectors == 0 {
        return format!(
            "Partial output kept at {}: nothing was read.\n",
            path.display()
        );
    }
    [
        format!(
            "Read before stopping: {} of {total_sectors} sectors ({} bytes)",
            p.sectors, p.bytes
        ),
        format!("Checksums of the partial data ({}):", p.scope()),
        format!("  CRC32:   {:08X}", p.checksums.crc32),
        format!("  SHA-256: {}", p.checksums.sha256_hex()),
        format!("Partial output kept at {}", path.display()),
    ]
    .join("\n")
        + "\n"
}

/// Number of sectors to read: the whole track, or the first `limit` sectors of it.
pub fn limit_sectors(track_sectors: u32, limit: Option<u32>) -> u32 {
    limit.map_or(track_sectors, |l| l.min(track_sectors))
}

/// The repeat-read result as printed by `read-test`.
pub fn render_repeat(fact: &Evidenced<Option<RepeatReadResult>>) -> String {
    let Some(r) = &fact.value else {
        return format!("Repeat read: unknown ({})\n", fact.source);
    };
    let last = r.first_lba + r.sectors.saturating_sub(1);
    let mut out = format!(
        "Repeat read: {} passes over LBA {}..{last} (media: {})\n",
        r.passes,
        r.first_lba,
        r.media_label.as_deref().unwrap_or("not labelled")
    );
    if r.identical {
        out.push_str(&format!("  Result: identical across {} passes\n", r.passes));
    } else {
        let ranges: Vec<String> = r
            .mismatch_ranges
            .iter()
            .map(|[a, b]| {
                if a == b {
                    format!("LBA {a}")
                } else {
                    format!("LBA {a}-{b}")
                }
            })
            .collect();
        let more = if r.lists_truncated {
            " (list truncated)"
        } else {
            ""
        };
        out.push_str(&format!(
            "  Result: {} sector(s) differ from the first pass: {}{more}\n",
            r.mismatched_sector_count,
            ranges.join(", ")
        ));
    }
    for (i, hash) in r.pass_sha256.iter().enumerate() {
        out.push_str(&format!("  Pass {} SHA-256: {hash}\n", i + 1));
    }
    out.push_str(&format!("  Note: {}\n", r.caveat));
    out
}

/// Read one audio track (or its first `limit` sectors) to a raw PCM file and print its
/// checksums. With `repeat`, read it that many times and compare the passes.
pub fn run(
    drive: char,
    track: u8,
    out_dir: &Path,
    overwrite: bool,
    repeat: Option<u32>,
    limit: Option<u32>,
    media_label: Option<&str>,
) -> Result<(), Failure> {
    let device = |e: &dyn fmt::Display| Failure::Device(e.to_string());
    let transport = SptiTransport::open(drive).map_err(|e| device(&e))?;
    let cancel = CancelToken::new();
    if let Err(e) = cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the read cleanly: {e}");
    }

    let disc = probe_toc(&transport, &cancel);
    let toc = disc.toc.value.as_ref().ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            disc.toc.source
        ))
    })?;
    let (first_lba, track_sectors) = select_track(toc, track).map_err(Failure::Usage)?;
    let sectors = limit_sectors(track_sectors, limit);

    std::fs::create_dir_all(out_dir).map_err(|e| device(&e))?;
    let path = pcm_path(out_dir, track);
    let mut options = OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let file = options.open(&path).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => Failure::Usage(format!(
            "{} already exists; pass --overwrite to replace it",
            path.display()
        )),
        _ => Failure::Device(format!("cannot create {}: {e}", path.display())),
    })?;
    let mut out = BufWriter::new(file);

    let started = Instant::now();

    if let Some(passes) = repeat {
        let mut next_report = 25u32;
        let mut last_pass = 0u32;
        let fact = run_repeat_read(
            &transport,
            &cancel,
            first_lba,
            sectors,
            passes,
            &ReadOptions::default(),
            media_label,
            &mut |chunk| out.write_all(chunk),
            &mut |pass, done, total| {
                if pass != last_pass {
                    last_pass = pass;
                    next_report = 25;
                }
                let percent = (u64::from(done) * 100 / u64::from(total.max(1))) as u32;
                if percent >= next_report {
                    eprintln!("  pass {pass} of {passes}: {percent}%");
                    next_report = percent / 25 * 25 + 25;
                }
            },
        );
        let flushed = out.flush();
        if fact.value.is_none() {
            let message = format!(
                "{}\nthe first pass was saved to {} (it may be incomplete)",
                fact.source,
                path.display()
            );
            return Err(if cancel.is_cancelled() {
                Failure::Cancelled(message)
            } else {
                Failure::Device(message)
            });
        }
        flushed.map_err(|e| device(&e))?;
        println!("Output: {} (audio of pass 1)", path.display());
        print!("{}", render_repeat(&fact));
        println!("Read in {:.1} s", started.elapsed().as_secs_f64());
        return Ok(());
    }

    let mut next_report = 10u32;
    let result = read_range(
        &transport,
        &cancel,
        first_lba,
        sectors,
        &ReadOptions::default(),
        &mut |chunk| out.write_all(chunk),
        &mut |done, total| {
            let percent = (u64::from(done) * 100 / u64::from(total.max(1))) as u32;
            if percent >= next_report {
                eprintln!("  {percent}% ({done}/{total} sectors)");
                next_report = percent / 10 * 10 + 10;
            }
        },
    );
    let flushed = out.flush();

    match result {
        Ok(summary) => {
            flushed.map_err(|e| device(&e))?;
            print!(
                "{}",
                render_summary(track, &summary, &path, started.elapsed())
            );
            Ok(())
        }
        Err(failure) => {
            let report = render_partial(&failure.partial, sectors, &path);
            let message = format!("{}\n{report}", failure.error);
            Err(match failure.error {
                ReadError::Cancelled { .. } => Failure::Cancelled(message),
                _ => Failure::Device(message),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use cd_extraction::{PcmChecksums, ReadSummary};
    use drive_discovery::parse_toc;

    use super::*;

    const AUDIO: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_audio_3_tracks.bin");
    const MIXED: &[u8] = include_bytes!("../../../tests/fixtures/toc/synthetic_mixed_mode.bin");

    #[test]
    fn selecting_an_audio_track_gives_its_first_sector_and_length() {
        let toc = parse_toc(AUDIO).unwrap();
        assert_eq!(select_track(&toc, 1), Ok((0, 15000)));
        assert_eq!(select_track(&toc, 2), Ok((15000, 15000)));
        assert_eq!(select_track(&toc, 3), Ok((30000, 15000)));
    }

    #[test]
    fn a_track_that_is_not_on_the_disc_is_rejected_with_the_valid_range() {
        let toc = parse_toc(AUDIO).unwrap();
        let err = select_track(&toc, 9).unwrap_err();
        assert!(err.contains("track 9"), "{err}");
        assert!(err.contains("1-3"), "{err}");
    }

    #[test]
    fn a_data_track_is_not_read_as_audio() {
        let toc = parse_toc(MIXED).unwrap();
        assert!(select_track(&toc, 1).is_ok());
        let err = select_track(&toc, 2).unwrap_err();
        assert!(err.contains("data track"), "{err}");
    }

    #[test]
    fn a_track_with_unknown_length_is_rejected_instead_of_guessed() {
        let toc = parse_toc(&AUDIO[..28]).unwrap(); // no lead-out
        let err = select_track(&toc, 3).unwrap_err();
        assert!(err.contains("length"), "{err}");
        assert!(select_track(&toc, 2).is_ok());
    }

    #[test]
    fn output_files_are_named_by_two_digit_track_number() {
        assert_eq!(
            pcm_path(Path::new("reports"), 1),
            Path::new("reports").join("track01.pcm")
        );
        assert_eq!(
            pcm_path(Path::new("out"), 12),
            Path::new("out").join("track12.pcm")
        );
    }

    fn summary() -> ReadSummary {
        ReadSummary {
            first_lba: 15000,
            sectors: 15000,
            bytes: 15000 * 2352,
            checksums: PcmChecksums {
                crc32: 0xABCD,
                sha256: [0xAB; 32],
            },
        }
    }

    #[test]
    fn summary_quotes_checksums_with_their_scope_and_the_output_path() {
        let text = render_summary(
            3,
            &summary(),
            Path::new("reports/track03.pcm"),
            Duration::from_secs(10),
        );
        assert!(text.contains("Track 3"), "{text}");
        assert!(text.contains("LBA 15000..29999"), "{text}");
        assert!(text.contains("15000 sectors"), "{text}");
        assert!(text.contains("35280000 bytes"), "{text}");
        assert!(text.contains("CRC32:   0000ABCD"), "{text}");
        assert!(
            text.contains(&format!("SHA-256: {}", "ab".repeat(32))),
            "{text}"
        );
        assert!(text.contains("no offset correction"), "{text}");
        assert!(text.contains("track03.pcm"), "{text}");
    }

    #[test]
    fn summary_reports_speed_as_a_multiple_of_real_time() {
        // 15000 sectors = 200 s of audio, read in 10 s.
        let text = render_summary(3, &summary(), Path::new("x.pcm"), Duration::from_secs(10));
        assert!(text.contains("20.0x"), "{text}");
    }

    fn partial(sectors: u32) -> ReadSummary {
        ReadSummary {
            first_lba: 100,
            sectors,
            bytes: u64::from(sectors) * 2352,
            checksums: PcmChecksums {
                crc32: 0x1234,
                sha256: [0xCD; 32],
            },
        }
    }

    #[test]
    fn partial_report_says_how_much_was_read_and_checksums_exactly_that() {
        let text = render_partial(&partial(12), 100, Path::new("reports/track01.pcm"));
        assert!(text.contains("12 of 100 sectors"), "{text}");
        assert!(text.contains("28224 bytes"), "{text}");
        assert!(text.contains("LBA 100..111"), "{text}");
        assert!(text.contains("CRC32:   00001234"), "{text}");
        assert!(
            text.contains(&format!("SHA-256: {}", "cd".repeat(32))),
            "{text}"
        );
        assert!(text.contains("kept at reports"), "{text}");
    }

    #[test]
    fn partial_report_for_nothing_read_does_not_quote_checksums() {
        let text = render_partial(&partial(0), 100, Path::new("x.pcm"));
        assert!(text.contains("nothing was read"), "{text}");
        assert!(!text.contains("SHA-256"), "{text}");
    }

    #[test]
    fn each_failure_kind_has_its_own_exit_code() {
        assert_eq!(exit_code(&Failure::Usage("x".into())), 2);
        assert_eq!(exit_code(&Failure::Device("x".into())), 3);
        assert_eq!(exit_code(&Failure::Cancelled("x".into())), 130);
    }

    #[test]
    fn partial_report_is_exactly_five_clean_lines() {
        let text = render_partial(&partial(12), 100, Path::new("out.pcm"));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text:?}");
        assert!(
            lines[0].starts_with("Read before stopping: 12 of 100 sectors"),
            "{text:?}"
        );
        assert!(
            lines[1].starts_with("Checksums of the partial data"),
            "{text:?}"
        );
        assert!(lines[2].starts_with("  CRC32:   "), "{text:?}");
        assert!(lines[3].starts_with("  SHA-256: "), "{text:?}");
        assert!(lines[4].starts_with("Partial output kept at "), "{text:?}");
        assert!(text.ends_with('\n') && !text.contains("\n\n"), "{text:?}");
    }

    #[test]
    fn the_sector_limit_never_exceeds_the_track() {
        assert_eq!(limit_sectors(15000, None), 15000);
        assert_eq!(limit_sectors(15000, Some(5000)), 5000);
        assert_eq!(limit_sectors(100, Some(5000)), 100);
    }

    fn repeat_fact(
        identical: bool,
    ) -> drive_discovery::Evidenced<Option<drive_characterization::RepeatReadResult>> {
        use drive_characterization::RepeatReadResult;
        use drive_discovery::{Evidence, Evidenced};
        Evidenced::new(
            Some(RepeatReadResult {
                first_lba: 100,
                sectors: 60,
                passes: 3,
                identical,
                mismatched_sector_count: if identical { 0 } else { 4 },
                mismatched_lbas: if identical {
                    vec![]
                } else {
                    vec![110, 111, 112, 140]
                },
                mismatch_ranges: if identical {
                    vec![]
                } else {
                    vec![[110, 112], [140, 140]]
                },
                lists_truncated: false,
                pass_sha256: vec!["aa".repeat(32), "bb".repeat(32), "aa".repeat(32)],
                media_label: Some("clean CD".into()),
                caveat: "Matching passes do not prove the audio is correct.".into(),
            }),
            Evidence::Confirmed,
            "3 passes over LBA 100..159, compared sector by sector",
        )
    }

    #[test]
    fn identical_repeat_reads_print_the_range_hashes_and_the_limit() {
        let text = render_repeat(&repeat_fact(true));
        assert!(
            text.contains("Repeat read: 3 passes over LBA 100..159"),
            "{text}"
        );
        assert!(text.contains("identical"), "{text}");
        assert!(
            text.contains(&format!("Pass 1 SHA-256: {}", "aa".repeat(32))),
            "{text}"
        );
        assert!(text.contains("do not prove"), "{text}");
        assert!(text.contains("clean CD"), "{text}");
    }

    #[test]
    fn differing_repeat_reads_list_the_mismatching_sectors() {
        let text = render_repeat(&repeat_fact(false));
        assert!(text.contains("4 sector(s) differ"), "{text}");
        assert!(text.contains("LBA 110-112, LBA 140"), "{text}");
    }

    #[test]
    fn an_unknown_repeat_read_prints_its_reason() {
        let fact = drive_discovery::Evidenced::new(
            None,
            drive_discovery::Evidence::Unknown,
            "repeat read could not be completed: pass 2 of 3 failed: example",
        );
        let text = render_repeat(&fact);
        assert!(
            text.contains("unknown (repeat read could not be completed"),
            "{text}"
        );
    }
}
