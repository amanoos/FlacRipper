//! `discovery rip`: read one audio track with the secure-read engine and write the PCM and a rip
//! log. The engine and the log live in the `secure-rip` crate; this file does the command's I/O.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use accuraterip::ChecksumStream;
use cd_extraction::{
    lba_to_frame, plan_read, PcmHasher, ReadPlan, SampleOffset, BYTES_PER_FRAME, FRAMES_PER_SECTOR,
};
use drive_characterization::{format_utc, SystemInfo, ToolInfo, ValidationSet};
use drive_discovery::{probe_disc, probe_toc, read_inquiry, CdText, DriveInfo, Toc};
use flac_output::{encode_and_verify, rip_tags, standard_tags, EncodeOptions, FlacError};
use mmc_transport::{
    cancel_on_ctrl_c, is_elevated, windows_device_info, windows_version, CancelToken,
    SptiTransport, Transport,
};
use secure_rip::{
    flac_check_meaning, render_rip_markdown, secure_read, to_json, FlacRecord, LbaRange,
    OffsetApplied, OutputFile, Progress, RetryPolicy, RipLog, RipLogInput, RunControl, TrackInfo,
};

use crate::accuraterip_cmd::{build_record, load_entry, position_in, require_entry_for};
use crate::events::{text_sink, Event, EventSink};
use crate::read_test::{select_track, Failure};
use crate::report_cmd::tool_info;
use crate::{cover_cmd, ctdb_cmd, cue_cmd, subchannel_cmd};

/// Make a FLAC file from each finished track and check it by decoding it again.
#[derive(Debug, Clone)]
pub struct FlacArgs {
    /// Compression level 0 to 8.
    pub level: u8,
    /// Delete the PCM file once the FLAC has been decoded back and matched.
    pub delete_pcm: bool,
}

#[derive(Debug, Clone)]
pub struct RipArgs {
    pub track: u8,
    pub out_dir: PathBuf,
    pub overwrite: bool,
    /// Samples; `None` applies no offset.
    pub offset: Option<i32>,
    /// Reads of one sector before giving up, counting the two regular passes.
    pub max_reads: u32,
    pub media: Option<String>,
    /// `None` writes the PCM only.
    pub flac: Option<FlacArgs>,
    /// A saved AccurateRip database file for this disc to compare each track with, offline.
    pub entry: Option<PathBuf>,
    /// A saved CTDB response for this disc to compare each track with, offline.
    pub ctdb_response: Option<PathBuf>,
    /// Ask the CTDB server about the disc (one request), keep the answer next to the rip and
    /// compare each track with it.
    pub ctdb_lookup: bool,
    /// Set by `rip --all` after its one request: `ctdb_response` is that downloaded answer.
    pub ctdb_downloaded: bool,
    /// A note about the lookup that `rip --all` made, for every track's log.
    pub ctdb_note: Option<String>,
    /// An album metadata file that tags and names the FLAC files.
    pub metadata: Option<PathBuf>,
    /// Use the disc's own CD-Text as the album metadata instead of a file.
    pub cd_text: bool,
    /// Keep the plain `trackNN.flac` names even with metadata.
    pub flat_layout: bool,
    /// The folder of this one disc. The PCM, the rip logs, the saved database answers and an
    /// unnamed disc's FLAC files go here instead of `out_dir`; named FLAC files and the CUE sheet
    /// keep their place under `out_dir` (which is this folder when it was made from the same
    /// names). `None` writes everything to `out_dir`, as `rip` always has. It must lie under
    /// `out_dir`, because the logs record file names relative to it.
    pub disc_dir: Option<PathBuf>,
    /// With `--all`: write a CUE sheet beside the FLAC files after the last track.
    pub cue: bool,
    /// A JPEG or PNG to store as the front cover of every FLAC file (needs `flac`).
    pub cover: Option<PathBuf>,
    /// A sub-channel scan (from `discovery subchannel --out`) for this disc: its ISRCs become
    /// FLAC tags and, with `--cue`, `INDEX 00`, `ISRC` and `CATALOG` go into the sheet.
    pub subchannel: Option<PathBuf>,
}

/// How the CTDB answer for a disc is fetched: the lookup URL in, the answer text or the reason
/// it could not be had out. Tests give it a fake, so none of them uses the network.
pub type CtdbFetcher = std::sync::Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// The real fetcher: one HTTPS request to the CTDB server (`ctdb-fetch`).
pub fn real_ctdb_fetcher() -> CtdbFetcher {
    std::sync::Arc::new(|url: &str| {
        ctdb_fetch::fetch_lookup(url, &ctdb_fetch::FetchLimits::default())
            .map_err(|e| e.to_string())
    })
}

/// How long one track may take, counted from the moment its first sector is read.
pub const TRACK_TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How long a whole-disc rip may take, counted from the start of `rip_all` (not from the scans and
/// lookups before it, which are bounded by their own limits).
pub const DISC_TIME_LIMIT: Duration = Duration::from_secs(10 * 60 * 60);

/// Where the time comes from. A test hands in a clock it moves by hand.
pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// How long a rip may take before it is given up on. A track that runs out of its time is stopped,
/// kept as a partial file and reported as failed, and the rip goes on with the next track. When the
/// time for the whole disc runs out the track being read is stopped and no further track starts.
///
/// The time is checked between reads, so a read already in progress finishes first.
#[derive(Clone)]
pub struct RipLimits {
    /// Per track; `None` sets no limit.
    pub track: Option<Duration>,
    /// For the whole disc; `None` sets no limit.
    pub disc: Option<Duration>,
    /// When the disc's time runs out. Set by [`rip_all`] from `disc`; a single-track rip has none.
    pub disc_deadline: Option<Instant>,
    pub now: Clock,
}

impl Default for RipLimits {
    fn default() -> Self {
        Self {
            track: Some(TRACK_TIME_LIMIT),
            disc: Some(DISC_TIME_LIMIT),
            disc_deadline: None,
            now: Arc::new(Instant::now),
        }
    }
}

/// A limit in words: "30 minutes", "10 hours".
pub fn limit_text(limit: Duration) -> String {
    let s = limit.as_secs();
    let (n, unit) = if s >= 3600 && s.is_multiple_of(3600) {
        (s / 3600, "hour")
    } else if s >= 60 && s.is_multiple_of(60) {
        (s / 60, "minute")
    } else {
        (s, "second")
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Who and when, supplied by the caller so the same input gives the same log.
#[derive(Clone)]
pub struct RipContext {
    pub drive: DriveInfo,
    pub tool: ToolInfo,
    pub system: SystemInfo,
    pub generated_utc: String,
    pub ctdb_fetch: CtdbFetcher,
    /// The disc's CD-Text, read before the rip when `--cd-text` asks for it.
    pub cd_text: Option<CdText>,
    /// Where progress and notices go; the command line prints them, a window shows them.
    pub events: EventSink,
    /// How long a track and the disc may take.
    pub limits: RipLimits,
}

pub struct RipOutcome {
    pub exit_code: u8,
    pub log: RipLog,
    pub pcm: PathBuf,
    pub json: PathBuf,
    pub markdown: PathBuf,
}

struct Paths {
    pcm: PathBuf,
    flac: PathBuf,
    partial: PathBuf,
    json: PathBuf,
    markdown: PathBuf,
}

fn paths(dir: &Path, track: u8) -> Paths {
    let stem = format!("track{track:02}");
    Paths {
        pcm: dir.join(format!("{stem}.pcm")),
        flac: dir.join(format!("{stem}.flac")),
        partial: dir.join(format!("{stem}.pcm.partial")),
        json: dir.join(format!("{stem}.rip.json")),
        markdown: dir.join(format!("{stem}.rip.md")),
    }
}

/// Exit code for a finished log: 0 secure, 1 uncertain or incomplete, 3 the output could not be
/// written or the FLAC file failed its decode-back check, 130 cancelled.
pub fn exit_code_for(log: &RipLog) -> u8 {
    let flac_failed = log.flac.as_ref().is_some_and(|f| f.decode_back != "passed");
    match log.run_status.as_str() {
        "cancelled" => 130,
        "output_failed" => 3,
        _ if flac_failed => 3,
        _ => u8::from(!matches!(
            log.result.status.as_str(),
            "secure" | "secure_after_retries"
        )),
    }
}

/// Writes only the bytes of the track's own audio out of the raw sectors read: it drops the
/// frames before the first true frame and stops after the last, so an offset never changes the
/// length. Checksums cover exactly what reaches the file.
struct TrackWriter<W: Write> {
    out: W,
    hasher: PcmHasher,
    skip: u64,
    remaining: u64,
    written: u64,
    checksum: ChecksumStream,
    /// The CRC32 as CTDB takes it for this track (trimmed at the ends of the disc).
    ctdb_crc: ctdb::TrackCrc,
}

impl<W: Write> TrackWriter<W> {
    fn write(&mut self, chunk: &[u8]) -> io::Result<()> {
        let drop = self.skip.min(chunk.len() as u64);
        self.skip -= drop;
        let chunk = &chunk[drop as usize..];
        let keep = self.remaining.min(chunk.len() as u64) as usize;
        self.out.write_all(&chunk[..keep])?;
        self.hasher.update(&chunk[..keep]);
        self.checksum.update(&chunk[..keep]);
        self.ctdb_crc.update(&chunk[..keep]);
        self.remaining -= keep as u64;
        self.written += keep as u64;
        Ok(())
    }
}

fn open_new(path: &Path, overwrite: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options.open(path)
}

/// Where a track is and which raw sectors hold its audio at the requested offset.
struct TrackPlan {
    first_lba: u32,
    sectors: u32,
    pre_emphasis: Option<bool>,
    read: ReadPlan,
}

/// Is the track an audio track that the next track on the disc, a data track, follows?
fn before_data_track(toc: &Toc, number: u8) -> bool {
    toc.tracks
        .iter()
        .position(|t| t.number == number)
        .and_then(|i| toc.tracks.get(i + 1))
        .is_some_and(|next| !next.is_audio)
}

/// Locate `args.track` and plan its read. Frames the drive cannot return at this offset are an
/// error, never zero-filled.
fn plan_track(toc: &Toc, leadout: u32, args: &RipArgs) -> Result<TrackPlan, Failure> {
    let (first_lba, sectors) = select_track(toc, args.track).map_err(Failure::Usage)?;
    let pre_emphasis = toc
        .tracks
        .iter()
        .find(|t| t.number == args.track)
        .map(|t| t.pre_emphasis);
    let offset = SampleOffset(args.offset.unwrap_or(0));
    let frames = u64::from(sectors) * u64::from(FRAMES_PER_SECTOR);
    // The audio stops at the lead-out, or, when a data track follows it (an enhanced CD), where
    // the session gap begins: past that the drive refuses every read, so an offset that needs
    // frames there cannot be applied.
    let audio_end = if before_data_track(toc, args.track) {
        first_lba + sectors
    } else {
        leadout
    };
    let read = plan_read(
        lba_to_frame(i64::from(first_lba)),
        u32::try_from(frames).map_err(|_| Failure::Usage("the track is too long".into()))?,
        offset,
        0..i64::from(audio_end) * i64::from(FRAMES_PER_SECTOR),
    )
    .map_err(|e| {
        Failure::Usage(format!(
            "offset {} cannot be applied to track {}: {e}. Omit --offset to rip in the drive's \
             native alignment",
            offset.0, args.track
        ))
    })?;
    Ok(TrackPlan {
        first_lba,
        sectors,
        pre_emphasis,
        read,
    })
}

impl RipArgs {
    /// Where the PCM, the logs and the saved answers go: the disc's own folder when it has one.
    fn work_dir(&self) -> &Path {
        self.disc_dir.as_deref().unwrap_or(&self.out_dir)
    }
}

/// Refuse to replace existing output unless `--overwrite` was given.
fn check_outputs(args: &RipArgs, flac_target: &Path) -> Result<(), Failure> {
    if args.overwrite {
        return Ok(());
    }
    let p = paths(args.work_dir(), args.track);
    let mut outputs: Vec<&Path> = vec![&p.pcm, &p.json, &p.markdown];
    if args.flac.is_some() {
        outputs.push(flac_target);
    }
    for path in outputs {
        if path.exists() {
            return Err(Failure::Usage(format!(
                "{} already exists; pass --overwrite to replace it",
                path.display()
            )));
        }
    }
    Ok(())
}

/// The table of contents and lead-out, or why the disc cannot be ripped.
fn read_disc<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
) -> Result<(Toc, u32), Failure> {
    let disc = probe_toc(transport, cancel);
    let toc = disc.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            disc.toc.source
        ))
    })?;
    let leadout = toc.leadout_lba.ok_or_else(|| {
        Failure::Device("the table of contents has no lead-out, so the disc size is unknown".into())
    })?;
    Ok((toc, leadout))
}

/// Read `args.track` securely and write `trackNN.pcm`, `trackNN.rip.json` and `trackNN.rip.md`.
/// A run that stops early leaves `trackNN.pcm.partial` and a log that says so.
pub fn rip_track<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    args: &RipArgs,
    context: RipContext,
) -> Result<RipOutcome, Failure> {
    let device = |e: &dyn std::fmt::Display| Failure::Device(e.to_string());
    if args.cue {
        return Err(Failure::Usage(
            "--cue applies to --all: a sheet describes the whole disc".to_string(),
        ));
    }

    let (toc, leadout) = read_disc(transport, cancel)?;
    // A bad picture stops the run here, before any sector is read.
    let cover = load_cover(args)?;
    let scan = load_scan(args, &toc)?;
    let TrackPlan {
        first_lba,
        sectors: track_sectors,
        pre_emphasis,
        read: plan,
    } = plan_track(&toc, leadout, args)?;
    let resolved = resolve_metadata(args, &context, &toc)?;
    let flac_path = flac_target(args, resolved.as_ref())?;
    check_outputs(args, &flac_path)?;
    let entry = match &args.entry {
        Some(path) => {
            let entry = load_entry(path)?;
            require_entry_for(&entry, &toc, path)?;
            Some(entry)
        }
        None => None,
    };
    let (response, response_source, lookup_note) = match (&args.ctdb_response, args.ctdb_lookup) {
        (Some(path), _) => (
            Some(ctdb_cmd::load_response(
                path,
                ctdb_cmd::audio_track_count(&toc),
            )?),
            if args.ctdb_downloaded {
                "downloaded"
            } else {
                "file"
            },
            args.ctdb_note.clone(),
        ),
        (None, true) => {
            let lookup = ask_ctdb(&toc, args, &context)?;
            (lookup.response, "downloaded", lookup.note)
        }
        (None, false) => (None, "file", None),
    };
    let mut p = paths(args.work_dir(), args.track);
    p.flac = flac_path;
    fs::create_dir_all(args.work_dir()).map_err(|e| device(&e))?;
    let partial = open_new(&p.partial, true)
        .map_err(|e| Failure::Device(format!("cannot create {}: {e}", p.partial.display())))?;

    let mut writer = TrackWriter {
        out: BufWriter::new(partial),
        hasher: PcmHasher::new(),
        skip: u64::from(plan.skip_frames) * BYTES_PER_FRAME as u64,
        remaining: u64::from(plan.frames) * BYTES_PER_FRAME as u64,
        written: 0,
        checksum: ChecksumStream::new(
            position_in(&toc, args.track),
            track_sectors.saturating_mul(FRAMES_PER_SECTOR),
        ),
        ctdb_crc: {
            let position = position_in(&toc, args.track);
            ctdb::TrackCrc::new(position.is_first, position.is_last)
        },
    };
    let policy = RetryPolicy {
        max_reads: args.max_reads,
        ..RetryPolicy::default()
    };
    let range = LbaRange {
        first: u32::try_from(plan.first_lba).expect("the plan stays inside the readable area"),
        sectors: plan.sector_count,
    };

    (context.events)(&Event::TrackStart {
        track: args.track,
        first_lba,
        last_lba: first_lba + track_sectors - 1,
        sectors: track_sectors,
    });
    // The track's own time starts now, with the first sector; the disc's time started earlier.
    let deadline = [
        context.limits.track.map(|d| (context.limits.now)() + d),
        context.limits.disc_deadline,
    ]
    .into_iter()
    .flatten()
    .min();
    let now = context.limits.now.clone();
    let expired = move || deadline.is_some_and(|d| now() >= d);
    let result = secure_read(
        transport,
        RunControl {
            cancel,
            expired: &expired,
        },
        range,
        leadout,
        &policy,
        &mut |chunk| writer.write(chunk),
        &mut |progress| match progress {
            Progress::Pass { pass, done, total } => (context.events)(&Event::Pass {
                track: args.track,
                pass,
                done,
                total,
            }),
            Progress::Retrying { lba } => (context.events)(&Event::Retry {
                track: args.track,
                lba,
            }),
        },
    );
    let flushed = writer.out.flush();
    let mut result = match result {
        Ok(result) => result,
        Err(e) => {
            // Nothing was read; do not leave an empty working file behind.
            let TrackWriter { out, .. } = writer;
            drop(out);
            let _ = fs::remove_file(&p.partial);
            return Err(match e {
                secure_rip::SecureReadError::NoFlushRegion => Failure::Device(e.to_string()),
                _ => Failure::Usage(e.to_string()),
            });
        }
    };

    // A finished run is renamed into place; one that stopped early stays `.partial`.
    let mut moved = false;
    if result.stopped.is_none() {
        let outcome = flushed.map_err(|e| e.to_string()).and_then(|()| {
            fs::rename(&p.partial, &p.pcm)
                .map_err(|e| format!("cannot move the output into place: {e}"))
        });
        match outcome {
            Ok(()) => moved = true,
            Err(why) => result.stopped = Some(secure_rip::Stop::OutputFailed(why)),
        }
    }
    let output_path = if moved { &p.pcm } else { &p.partial };

    let checksums = writer.hasher.finish();
    let ar_checksum = if moved {
        writer.checksum.finish().map_err(|e| e.to_string())
    } else {
        Err("the run did not finish".to_string())
    };
    // The CTDB CRC32 is usable exactly when the AccurateRip checksum is (the run finished and
    // the track has all its frames).
    let ctdb_crc = ar_checksum
        .as_ref()
        .map(|_| {
            (
                writer.ctdb_crc.finish(),
                writer.ctdb_crc.scope().to_string(),
            )
        })
        .map_err(|why| why.clone());
    let offset = offset_applied(args.offset, &context.drive);
    let mut log = RipLog::build(RipLogInput {
        tool: context.tool,
        system: context.system,
        generated_utc: context.generated_utc,
        media_label: args.media.clone(),
        drive: context.drive,
        track: TrackInfo {
            number: args.track,
            first_lba,
            sectors: track_sectors,
            last_lba: first_lba + track_sectors - 1,
            pre_emphasis,
        },
        offset,
        output: OutputFile {
            file: output_path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            bytes: writer.written,
            checksums,
        },
        result: &result,
    });
    log = log.with_accuraterip(build_record(
        &toc,
        args.track,
        args.offset.unwrap_or(0),
        ar_checksum,
        entry.as_ref(),
    ));
    log = log.with_ctdb(ctdb_cmd::build_record(
        &toc,
        args.track,
        args.offset.unwrap_or(0),
        ctdb_crc,
        response.as_ref(),
        response_source,
    ));
    if let Some(note) = lookup_note {
        log.notes.push(note);
    }
    if let Some(r) = &resolved {
        log = log.with_metadata(metadata_record(r, args));
    }
    if let Some(s) = &scan {
        log = log.with_subchannel(subchannel_cmd::subchannel_record(s, &toc, args.track));
    }
    if let Some(flac) = &args.flac {
        if moved {
            log = make_flac(
                log,
                &p,
                args,
                flac,
                &FlacInputs {
                    resolved: resolved.as_ref(),
                    cover: cover.as_ref(),
                    scan: scan.as_ref(),
                    events: &context.events,
                },
            );
        } else {
            log.notes
                .push("no FLAC file was made: the run did not finish".to_string());
        }
    }

    for (path, text) in [
        (&p.json, to_json(&log)),
        (&p.markdown, render_rip_markdown(&log)),
    ] {
        open_new(path, args.overwrite)
            .and_then(|mut f| f.write_all(text.as_bytes()))
            .map_err(|e| Failure::Device(format!("cannot write {}: {e}", path.display())))?;
    }

    Ok(RipOutcome {
        exit_code: exit_code_for(&log),
        pcm: output_path.clone(),
        json: p.json,
        markdown: p.markdown,
        log,
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// What `make_flac` takes besides the log and the paths.
#[derive(Clone, Copy)]
struct FlacInputs<'a> {
    resolved: Option<&'a Resolved>,
    cover: Option<&'a cover_cmd::CoverImage>,
    scan: Option<&'a subchannel_cmd::LoadedScan>,
    events: &'a EventSink,
}

/// Encode the finished PCM to FLAC, decode it back, and record the result in the log. A failure
/// is recorded, never hidden: the PCM stays, and a half-written file stays as `.flac.partial`.
fn make_flac(
    log: RipLog,
    p: &Paths,
    args: &RipArgs,
    flac: &FlacArgs,
    inputs: &FlacInputs<'_>,
) -> RipLog {
    let FlacInputs {
        resolved,
        cover,
        scan,
        events,
    } = *inputs;
    let tool = format!("{} {}", log.tool.name, log.tool.version);
    let database = log.database_summary();
    let tags = match resolved.and_then(|r| metadata::content_tags(&r.album, args.track)) {
        Some(mut tags) => {
            tags.extend(rip_tags(
                &tool,
                &log.result.status,
                args.offset,
                log.offset.validated_for_physical_drive,
                &database,
            ));
            tags
        }
        None => standard_tags(
            args.track,
            &tool,
            &log.result.status,
            args.offset,
            log.offset.validated_for_physical_drive,
            &database,
        ),
    };
    let mut tags = tags;
    // Only an ISRC the scan found well-formed, agreed by several frames and not shared with
    // another track is tagged.
    if let Some(isrc) = scan.and_then(|s| s.file.isrc(args.track)) {
        tags.push(("ISRC".to_string(), isrc.to_string()));
    }
    let options = EncodeOptions {
        level: flac.level,
        tags,
        overwrite: args.overwrite,
        picture: cover.map(|c| c.bytes.clone()),
    };
    if let Some(parent) = p.flac.parent() {
        // A folder that cannot be made shows up as the encoder's own error, recorded below.
        let _ = fs::create_dir_all(parent);
    }
    events(&Event::Encoding { track: args.track });
    let source_sha256 = log.output.sha256.clone();
    let failed = |file: String, bytes: u64, decoded: Option<String>, error: String| FlacRecord {
        file,
        bytes,
        level: flac.level,
        encoder: flac_output::ENCODER.to_string(),
        decoder: None,
        source_sha256: source_sha256.clone(),
        decoded_sha256: decoded,
        decode_back: "failed".to_string(),
        pcm_kept: true,
        error: Some(error),
        meaning: flac_check_meaning().to_string(),
    };
    let record = match encode_and_verify(&p.pcm, &p.flac, &options) {
        Ok(report) if report.source.sha256 != source_sha256 => failed(
            relative_name(&p.flac, &args.out_dir),
            report.flac_bytes,
            Some(report.decoded.sha256),
            "the PCM file changed between the secure read and the encoding".to_string(),
        ),
        Ok(report) => {
            let mut pcm_kept = true;
            if flac.delete_pcm {
                pcm_kept = fs::remove_file(&p.pcm).is_err();
            }
            FlacRecord {
                file: relative_name(&p.flac, &args.out_dir),
                bytes: report.flac_bytes,
                level: report.level,
                encoder: report.encoder,
                decoder: Some(report.decoder),
                source_sha256,
                decoded_sha256: Some(report.decoded.sha256),
                decode_back: "passed".to_string(),
                pcm_kept,
                error: None,
                meaning: flac_check_meaning().to_string(),
            }
        }
        Err(e) => {
            let partial = p.flac.with_extension("flac.partial");
            let bytes = fs::metadata(&partial).map_or(0, |m| m.len());
            let decoded = match &e {
                FlacError::Mismatch { decoded, .. } => Some(decoded.sha256.clone()),
                _ => None,
            };
            failed(
                relative_name(&partial, &args.out_dir),
                bytes,
                decoded,
                e.to_string(),
            )
        }
    };
    // The picture counts as stored only if the FLAC file passed its checks, which include reading
    // the picture back.
    let stored = record.decode_back == "passed";
    let log = log.with_flac(record);
    match cover {
        Some(c) if stored => log.with_cover(cover_cmd::record(c)),
        _ => log,
    }
}

/// Read, validate and match to the disc the `--subchannel` scan, if one was given.
fn load_scan(args: &RipArgs, toc: &Toc) -> Result<Option<subchannel_cmd::LoadedScan>, Failure> {
    match &args.subchannel {
        None => Ok(None),
        Some(path) => {
            if args.flac.is_none() {
                return Err(Failure::Usage(
                    "--subchannel needs --flac: the ISRCs go into the FLAC files".to_string(),
                ));
            }
            subchannel_cmd::load_scan(path, toc).map(Some)
        }
    }
}

/// Read and check the `--cover` picture, if one was given.
fn load_cover(args: &RipArgs) -> Result<Option<cover_cmd::CoverImage>, Failure> {
    match &args.cover {
        None => Ok(None),
        Some(path) => {
            if args.flac.is_none() {
                return Err(Failure::Usage(
                    "--cover needs --flac: the picture is stored in the FLAC files".to_string(),
                ));
            }
            cover_cmd::load(path).map(Some)
        }
    }
}

/// Write the sheet once every track has its FLAC file, and record it in the last track's log.
/// Returns what to tell the user. A run that stopped early, or a track whose FLAC check did not
/// pass, gets no sheet: one that names files that are not there would mislead.
fn finish_cue(
    path: &Path,
    sheet: &cue::Sheet,
    ripped: &mut [(u8, RipOutcome)],
    not_started: &[u8],
    audio_count: usize,
    args: &RipArgs,
) -> String {
    let complete = not_started.is_empty()
        && ripped.len() == audio_count
        && ripped.iter().all(|(_, o)| {
            o.log.run_status == "completed"
                && o.log
                    .flac
                    .as_ref()
                    .is_some_and(|f| f.decode_back == "passed")
        });
    if !complete {
        return "No CUE sheet was written: not every track was ripped and encoded, and a sheet \
                for files that are not there would mislead."
            .to_string();
    }
    let written = match cue_cmd::write_sheet(path, sheet, &args.out_dir, args.overwrite) {
        Ok(written) => written,
        Err(e) => return format!("No CUE sheet was written: {e}"),
    };
    let record = cue_cmd::cue_record(&written);
    if let Some((_, last)) = ripped.last_mut() {
        last.log = last.log.clone().with_cue(record);
        // The last track's log files were written before the sheet existed: write them again.
        for (file, text) in [
            (&last.json, to_json(&last.log)),
            (&last.markdown, render_rip_markdown(&last.log)),
        ] {
            if let Err(e) = fs::write(file, text) {
                return format!(
                    "CUE sheet: {} (the log {} could not be updated: {e})",
                    written.path.display(),
                    file.display()
                );
            }
        }
    }
    format!(
        "CUE sheet: {} ({} audio tracks; {}).",
        written.path.display(),
        written.tracks,
        cue_cmd::extras_text(&written)
    )
}

/// A track that did not come out, and why, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedTrack {
    pub number: u8,
    pub reason: String,
}

/// What `rip --all` did.
pub struct AllOutcome {
    pub ripped: Vec<(u8, RipOutcome)>,
    /// Data tracks on the disc, not ripped.
    pub skipped_data: Vec<u8>,
    /// Audio tracks never started because the run stopped first.
    pub not_started: Vec<u8>,
    /// Audio tracks that could not be started or finished for a reason of their own (the output
    /// file could not be made, say): they have no outcome in `ripped`, and the run went on.
    pub errored: Vec<u8>,
    /// The tracks that did not come out, each with why: given up on for time, sectors that could
    /// not be read, a FLAC file that failed its check, an error, or not started because the
    /// disc's time ran out. A track the person cancelled is not a failure, and neither is one
    /// that was read but only `uncertain`.
    pub failed: Vec<FailedTrack>,
    /// The worst result: 130 cancelled, then 3, then 1, else 0.
    pub exit_code: u8,
    /// What happened to the CUE sheet, when one was asked for.
    pub cue_note: Option<String>,
}

/// Rip every audio track of the disc, one after another, each with its own PCM file and log.
///
/// Everything that can be known in advance is checked before the first sector is read: that
/// the disc has audio, that no output would be replaced, and that the offset (if any) is
/// reachable for every track. A track that comes out `uncertain` or `incomplete` does not stop
/// the others; a cancel or a failure to write output does.
pub fn rip_all<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    base: &RipArgs,
    mut context: RipContext,
) -> Result<AllOutcome, Failure> {
    let (toc, leadout) = read_disc(transport, cancel)?;
    let audio: Vec<u8> = toc
        .tracks
        .iter()
        .filter(|t| t.is_audio)
        .map(|t| t.number)
        .collect();
    let skipped_data: Vec<u8> = toc
        .tracks
        .iter()
        .filter(|t| !t.is_audio)
        .map(|t| t.number)
        .collect();
    if audio.is_empty() {
        return Err(Failure::Usage("the disc has no audio track to rip".into()));
    }
    if let Some(path) = &base.entry {
        let entry = load_entry(path)?;
        require_entry_for(&entry, &toc, path)?;
    }
    if let Some(path) = &base.ctdb_response {
        ctdb_cmd::load_response(path, ctdb_cmd::audio_track_count(&toc))?;
    }
    let resolved = resolve_metadata(base, &context, &toc)?;
    load_cover(base)?;
    let scan = load_scan(base, &toc)?;
    // The sheet is planned, and its target checked, before the first sector is read.
    let cue_plan = if base.cue {
        if base.flac.is_none() {
            return Err(Failure::Usage(
                "--cue needs --flac: the sheet names the FLAC files".to_string(),
            ));
        }
        let r = resolved.as_ref().ok_or_else(|| {
            Failure::Usage(
                "--cue needs --metadata or --cd-text: a sheet without titles is not useful"
                    .to_string(),
            )
        })?;
        let t = tool_info();
        let (path, mut sheet) = cue_cmd::sheet_plan(
            &r.album,
            &toc,
            &base.out_dir,
            base.flat_layout,
            &format!("{} {}", t.name, t.version),
            base.overwrite,
        )?;
        if let Some(s) = &scan {
            cue_cmd::apply_scan(&mut sheet, &toc, s);
        }
        Some((path, sheet))
    } else {
        None
    };
    // One request for the whole disc, before the first sector is read; every track then compares
    // with the saved answer.
    let mut base = base.clone();
    base.cue = false;
    if base.ctdb_lookup && base.ctdb_response.is_none() {
        let lookup = ask_ctdb(&toc, &base, &context)?;
        base.ctdb_lookup = false;
        base.ctdb_note = lookup.note;
        match (lookup.response, lookup.saved) {
            (Some(_), Some(saved)) => {
                base.ctdb_response = Some(saved);
                base.ctdb_downloaded = true;
            }
            (Some(_), None) => {
                let why = base.ctdb_note.take().unwrap_or_default();
                base.ctdb_note = Some(format!(
                    "{why}; the tracks of this run were not compared with it"
                ));
            }
            _ => {}
        }
    }
    let per_track = |track: u8| RipArgs {
        track,
        ..base.clone()
    };
    for &track in &audio {
        let args = per_track(track);
        plan_track(&toc, leadout, &args)?;
        let flac_path = flac_target(&args, resolved.as_ref())?;
        check_outputs(&args, &flac_path)?;
    }

    // The disc's time starts here, when the first sector is about to be read.
    let now = context.limits.now.clone();
    let disc_deadline = context.limits.disc.map(|d| now() + d);
    context.limits.disc_deadline = disc_deadline;
    let disc_over = || disc_deadline.is_some_and(|d| now() >= d);
    let disc_limit = context.limits.disc.map_or_else(String::new, limit_text);
    let track_limit = context.limits.track.map_or_else(String::new, limit_text);
    let note = |text: String| (context.events)(&Event::Note(text));

    let mut ripped = Vec::new();
    let mut not_started = Vec::new();
    let mut errors: Vec<(u8, Failure)> = Vec::new();
    let mut failed: Vec<FailedTrack> = Vec::new();
    for (i, &track) in audio.iter().enumerate() {
        if disc_over() {
            not_started = audio[i..].to_vec();
            note(format!(
                "The time allowed for the whole disc ({disc_limit}) has run out; track(s) {} will not be ripped.",
                join_numbers(&not_started)
            ));
            for &t in &not_started {
                failed.push(FailedTrack {
                    number: t,
                    reason: format!(
                        "not started: the time allowed for the disc ({disc_limit}) ran out"
                    ),
                });
            }
            break;
        }
        let outcome = match rip_track(transport, cancel, &per_track(track), context.clone()) {
            Ok(outcome) => outcome,
            // One track that cannot be ripped does not end the others, and the tracks already
            // ripped keep their files, their logs and their place in the summary.
            Err(f) => {
                note(format!("Track {track} could not be ripped: {f}"));
                failed.push(FailedTrack {
                    number: track,
                    reason: f.to_string(),
                });
                errors.push((track, f));
                if cancel.is_cancelled() {
                    not_started = audio[i + 1..].to_vec();
                    break;
                }
                continue;
            }
        };
        // Only a cancel or an output that cannot be written ends the run; a FLAC file that
        // failed its check does not, because the disc is the part that is costly to read again.
        // A track that ran out of time does not either: it is reported and the next one starts.
        let stop = matches!(
            outcome.log.run_status.as_str(),
            "cancelled" | "output_failed"
        );
        if let Some(reason) = failure_of(&outcome, disc_over(), &track_limit, &disc_limit) {
            if outcome.log.run_status == "timed_out" {
                note(format!("Track {track} was given up on: {reason}."));
            }
            failed.push(FailedTrack {
                number: track,
                reason,
            });
        }
        (context.events)(&Event::TrackDone {
            track,
            status: outcome.log.result.status.clone(),
        });
        ripped.push((track, outcome));
        if stop || cancel.is_cancelled() {
            not_started = audio[i + 1..].to_vec();
            break;
        }
    }
    if ripped.is_empty() && !errors.is_empty() {
        return Err(errors.swap_remove(0).1);
    }
    failed.sort_by_key(|f| f.number);

    let cue_note = cue_plan.map(|(path, sheet)| {
        finish_cue(&path, &sheet, &mut ripped, &not_started, audio.len(), &base)
    });
    let codes: Vec<u8> = ripped.iter().map(|(_, o)| o.exit_code).collect();
    let mut exit_code = [130u8, 3, 1]
        .into_iter()
        .find(|c| codes.contains(c))
        .unwrap_or(0);
    if exit_code != 130 && !errors.is_empty() {
        exit_code = 3;
    }
    if exit_code == 0 && !failed.is_empty() {
        exit_code = 1;
    }
    Ok(AllOutcome {
        ripped,
        skipped_data,
        not_started,
        errored: errors.iter().map(|(t, _)| *t).collect(),
        failed,
        exit_code,
        cue_note,
    })
}

/// Why a track that was ripped still counts as failed, or `None` when it did not fail: it ran out
/// of time, some sectors could not be read, or its FLAC file did not pass the check. A cancelled
/// track is the person's doing, and `uncertain` (reads that disagreed) is a caution, not a failure.
fn failure_of(
    outcome: &RipOutcome,
    disc_over: bool,
    track_limit: &str,
    disc_limit: &str,
) -> Option<String> {
    let log = &outcome.log;
    match log.run_status.as_str() {
        "timed_out" if disc_over => Some(format!(
            "the time allowed for the disc ({disc_limit}) ran out while this track was being read"
        )),
        "timed_out" => Some(format!(
            "it did not finish within the time allowed for a track ({track_limit})"
        )),
        "output_failed" => Some("the output file could not be written".to_string()),
        "completed" => {
            let c = &log.result.counts;
            let lost = c.unreadable + c.unconfirmed;
            if lost > 0 {
                Some(format!(
                    "{lost} sector(s) could not be read and were written as silence"
                ))
            } else if log.flac.as_ref().is_some_and(|f| f.decode_back != "passed") {
                Some("the FLAC file did not pass its check".to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Delete the PCM working files of a whole-disc rip, but only once every audio track was ripped,
/// finished and has a FLAC file that decoded back to the same audio. Nothing is deleted when any
/// track falls short, so a re-encode or a closer look stays possible. The logs of the tracks
/// whose PCM went are written again so that they say so. Returns a line for the person, or
/// `None` when there was nothing to decide.
pub fn delete_pcm_after_album(all: &mut AllOutcome) -> Option<String> {
    if all.ripped.is_empty() {
        return None;
    }
    let complete = all.not_started.is_empty()
        && all.errored.is_empty()
        && all.ripped.iter().all(|(_, o)| {
            o.log.run_status == "completed"
                && o.log
                    .flac
                    .as_ref()
                    .is_some_and(|f| f.decode_back == "passed")
        });
    if !complete {
        return Some(
            "The .pcm files were kept: not every track was ripped and encoded with a passed \
             check."
                .to_string(),
        );
    }
    let mut kept = 0usize;
    for (_, o) in &mut all.ripped {
        if fs::remove_file(&o.pcm).is_err() {
            kept += 1;
            continue;
        }
        if let Some(f) = o.log.flac.as_mut() {
            f.pcm_kept = false;
        }
        for (file, text) in [
            (&o.json, to_json(&o.log)),
            (&o.markdown, render_rip_markdown(&o.log)),
        ] {
            if fs::write(file, text).is_err() {
                kept += 1;
            }
        }
    }
    Some(if kept == 0 {
        "The .pcm files were deleted after every FLAC file passed its check.".to_string()
    } else {
        "Some .pcm files or their logs could not be removed or updated; check the folder."
            .to_string()
    })
}

/// A short account of a whole-disc rip for the terminal.
pub fn render_all(all: &AllOutcome) -> String {
    let mut text = String::new();
    for (track, outcome) in &all.ripped {
        let c = &outcome.log.result.counts;
        let mut line = format!(
            "Track {track}: {} ({} sectors",
            outcome.log.result.status, c.expected
        );
        for (n, what) in [
            (c.verified_after_retries, "after retries"),
            (c.inconsistent, "inconsistent"),
            (c.unconfirmed, "unconfirmed"),
            (c.unreadable, "unreadable"),
        ] {
            if n > 0 {
                line.push_str(&format!(", {n} {what}"));
            }
        }
        if outcome.log.run_status != "completed" {
            line.push_str(&format!(", {}", outcome.log.run_status));
        }
        if let Some(a) = &outcome.log.accuraterip {
            if a.entry_source != "none" {
                line.push_str(&format!(", AccurateRip {}", a.result));
            }
        }
        if let Some(c) = &outcome.log.ctdb {
            if c.response_source != "none" {
                line.push_str(&format!(", CTDB {}", c.result));
            }
        }
        if let Some(f) = &outcome.log.flac {
            line.push_str(&format!(", FLAC {}", f.decode_back));
        }
        line.push_str(")\n");
        text.push_str(&line);
    }
    if !all.skipped_data.is_empty() {
        text.push_str(&format!(
            "Skipped data track(s): {}\n",
            join_numbers(&all.skipped_data)
        ));
    }
    if !all.not_started.is_empty() {
        text.push_str(&format!(
            "Not started: track(s) {}\n",
            join_numbers(&all.not_started)
        ));
    }
    if !all.failed.is_empty() {
        text.push_str("Failed track(s):\n");
        for f in &all.failed {
            text.push_str(&format!("  Track {}: {}\n", f.number, f.reason));
        }
    }
    if let Some(note) = &all.cue_note {
        text.push_str(note);
        text.push('\n');
    }
    text.push_str("Each track has its own .pcm and .rip.json/.rip.md; see the log for details.\n");
    text
}

fn join_numbers(numbers: &[u8]) -> String {
    numbers
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A short account of a finished rip for the terminal.
/// The album metadata that tags and names the files of a run, and where it came from.
struct Resolved {
    album: metadata::Album,
    source: MetadataSource,
}

enum MetadataSource {
    File { path: String, sha256: String },
    CdText,
}

/// Album metadata from the file or the disc's CD-Text, checked against the disc's audio tracks.
/// Any problem stops the run here, before a sector is read.
fn resolve_metadata(
    args: &RipArgs,
    context: &RipContext,
    toc: &Toc,
) -> Result<Option<Resolved>, Failure> {
    let audio = crate::metadata_cmd::audio_tracks_of(toc);
    match (&args.metadata, args.cd_text) {
        (Some(_), true) => Err(Failure::Usage(
            "--metadata and --cd-text cannot be combined".to_string(),
        )),
        (Some(path), false) => {
            let (album, sha256) = crate::metadata_cmd::load_album(path, Some(&audio))?;
            Ok(Some(Resolved {
                album,
                source: MetadataSource::File {
                    path: path.display().to_string(),
                    sha256,
                },
            }))
        }
        (None, true) => {
            let cd = context.cd_text.as_ref().ok_or_else(|| {
                Failure::Usage(
                    "the disc has no CD-Text, or it could not be read; write a metadata file \
                     instead (discovery metadata-template) and use --metadata"
                        .to_string(),
                )
            })?;
            let album = metadata::album_from_cdtext(cd, &audio)
                .map_err(|e| Failure::Usage(e.to_string()))?;
            Ok(Some(Resolved {
                album,
                source: MetadataSource::CdText,
            }))
        }
        (None, false) => Ok(None),
    }
}

/// Where this track's FLAC file goes: the album layout under the output folder when there is
/// metadata (and `--layout flat` was not given), otherwise `trackNN.flac`.
fn flac_target(args: &RipArgs, resolved: Option<&Resolved>) -> Result<PathBuf, Failure> {
    match resolved {
        Some(r) if !args.flat_layout => {
            let relative = metadata::flac_relative_path(&args.out_dir, &r.album, args.track)
                .ok_or_else(|| {
                    Failure::Usage(format!(
                        "the metadata has no entry for track {}",
                        args.track
                    ))
                })?;
            metadata::check_path_length(&args.out_dir, &relative)
                .map_err(|e| Failure::Usage(e.to_string()))?;
            Ok(args.out_dir.join(relative))
        }
        _ => Ok(args.work_dir().join(metadata::flat_flac_name(args.track))),
    }
}

/// `path` relative to `dir`, with `/` between the parts, as the log records file names.
fn relative_name(path: &Path, dir: &Path) -> String {
    match path.strip_prefix(dir) {
        Ok(rest) => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => file_name(path),
    }
}

/// The log's account of where the tags and the name came from.
fn metadata_record(r: &Resolved, args: &RipArgs) -> secure_rip::MetadataRecord {
    let a = &r.album;
    let t = a
        .track(args.track)
        .expect("the metadata was checked against this track");
    let (source, evidence, file, file_sha256) = match &r.source {
        MetadataSource::File { path, sha256 } => (
            "file",
            "user_supplied",
            Some(path.clone()),
            Some(sha256.clone()),
        ),
        MetadataSource::CdText => ("cd-text", "advertised", None, None),
    };
    secure_rip::MetadataRecord {
        source: source.to_string(),
        evidence: evidence.to_string(),
        file,
        file_sha256,
        layout: if args.flat_layout { "flat" } else { "album" }.to_string(),
        album: secure_rip::MetadataAlbumRecord {
            title: a.title.clone(),
            artist: a.artist.clone(),
            date: a.date.clone(),
            genre: a.genre.clone(),
            disc: a.disc,
            disc_total: a.disc_total,
            musicbrainz_release_id: a.musicbrainz_release_id.clone(),
            musicbrainz_release_group_id: a.musicbrainz_release_group_id.clone(),
        },
        track: secure_rip::MetadataTrackRecord {
            number: t.number,
            title: t.title.clone(),
            artist: t.artist.clone(),
            musicbrainz_recording_id: t.musicbrainz_recording_id.clone(),
        },
    }
}

/// The disc's CD-Text, if `--cd-text` asked for it and the disc has it (reading it can take
/// several seconds on some drives).
fn read_cd_text<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    wanted: bool,
) -> Option<CdText> {
    if !wanted {
        return None;
    }
    eprintln!("Reading the disc's CD-Text (this can take several seconds)...");
    probe_disc(transport, cancel).cd_text.value
}

/// What asking CTDB about the disc produced.
struct CtdbLookup {
    /// The usable answer, if there was one.
    response: Option<ctdb::Response>,
    /// Where it was saved next to the rip.
    saved: Option<PathBuf>,
    /// Why there is no answer, or another thing worth recording, for the log.
    note: Option<String>,
}

/// Ask CTDB about the disc: one request, announced on the terminal, whose answer is kept next to
/// the rip. Nothing that goes wrong here may cost the rip, because the disc is the part that is
/// costly to read again: a failed request or an unusable answer is reported and recorded in the
/// log, and the rip goes on without it. Only a file that would be overwritten stops the run,
/// before any request or sector read.
fn ask_ctdb(toc: &Toc, args: &RipArgs, context: &RipContext) -> Result<CtdbLookup, Failure> {
    let skipped = |note: String| {
        (context.events)(&Event::Note(note.clone()));
        Ok(CtdbLookup {
            response: None,
            saved: None,
            note: Some(note),
        })
    };
    let (id, url) = match (ctdb::ctdb_id(toc), ctdb::lookup_url(toc, false)) {
        (Ok(id), Ok(url)) => (id, url),
        (Err(e), _) | (_, Err(e)) => {
            return skipped(format!("CTDB lookup skipped: {e}"));
        }
    };
    let saved = args.work_dir().join(format!("ctdb-{id}.xml"));
    if saved.exists() && !args.overwrite {
        return Err(Failure::Usage(format!(
            "{} already exists; use --overwrite to replace it",
            saved.display()
        )));
    }
    (context.events)(&Event::Note(
        "Asking CTDB about this disc: one request to db.cue.tools; only the table of contents \
         is sent."
            .to_string(),
    ));
    let text = match (context.ctdb_fetch)(&url) {
        Ok(text) => text,
        Err(why) => {
            return skipped(format!(
                "CTDB lookup failed: {why}; no database response was used"
            ));
        }
    };
    let response = match ctdb::parse_response(&text, ctdb_cmd::audio_track_count(toc)) {
        Ok(response) => response,
        Err(e) => {
            return skipped(format!(
                "CTDB answer was not usable: {e}; no database response was used"
            ));
        }
    };
    let mut note = None;
    let saved = match fs::create_dir_all(args.work_dir())
        .and_then(|()| open_new(&saved, args.overwrite))
        .and_then(|mut f| f.write_all(text.as_bytes()))
    {
        Ok(()) => Some(saved),
        Err(e) => {
            note = Some(format!(
                "the CTDB answer could not be saved ({e}); it was still used"
            ));
            None
        }
    };
    Ok(CtdbLookup {
        response: Some(response),
        saved,
        note,
    })
}

/// The offset record for the log. An offset counts as validated only when a recorded
/// measurement covers exactly this drive model, firmware revision and offset value; anything
/// else the user passes is recorded as given and unvalidated.
fn offset_applied(offset: Option<i32>, drive: &DriveInfo) -> OffsetApplied {
    let Some(samples) = offset else {
        return OffsetApplied::none();
    };
    let covered = drive.identity.value.as_ref().and_then(|inquiry| {
        ValidationSet::bundled()
            .lookup(
                &inquiry.vendor,
                &inquiry.product,
                &inquiry.revision,
                samples,
            )
            .cloned()
    });
    match covered {
        Some(validation) => OffsetApplied::validated(samples, &validation),
        None => OffsetApplied::user_supplied(samples),
    }
}

pub fn render_outcome(outcome: &RipOutcome) -> String {
    let log = &outcome.log;
    let c = &log.result.counts;
    let mut text = format!(
        "Track {}: {}\n{}\n",
        log.track.number, log.result.status, log.result.status_meaning
    );
    text.push_str(&format!(
        "Sectors: {} verified by the first two reads, {} after extra reads, {} inconsistent, \
         {} unconfirmed, {} unreadable (of {}).\n",
        c.verified_clean,
        c.verified_after_retries,
        c.inconsistent,
        c.unconfirmed,
        c.unreadable,
        c.expected
    ));
    if let Some(m) = &log.metadata {
        let from = match (&m.file, m.source.as_str()) {
            (Some(file), _) => format!("the file {file}"),
            _ => "the disc's CD-Text".to_string(),
        };
        text.push_str(&format!(
            "Metadata: {} - {} / {}, from {from}.\n",
            m.album.artist, m.album.title, m.track.title
        ));
    }
    if let Some(s) = &log.subchannel {
        text.push_str(&format!(
            "Sub-channel scan {}: pre-gap {}, ISRC {}, catalogue number {}; what the disc advertises, not compared with any database.\n",
            s.file,
            match (s.pregap_start_lba, s.pregap_sectors) {
                (Some(lba), Some(n)) => format!("from sector {lba} ({n} sectors)"),
                _ => "none found".to_string(),
            },
            s.isrc.as_deref().unwrap_or("not used"),
            s.mcn.as_deref().unwrap_or("none"),
        ));
    }
    if let Some(c) = &log.cover {
        text.push_str(&format!(
            "Cover picture: {} ({} {}x{}), stored in the FLAC file as the front cover; decoration only, it says nothing about the rip.
",
            c.file, c.media_type, c.width, c.height
        ));
        if c.note.contains(cover_art::PROGRESSIVE_JPEG_NOTE) {
            text.push_str(&format!("Note: {}.\n", cover_art::PROGRESSIVE_JPEG_NOTE));
        }
    }
    if let (true, Some(v)) = (
        log.offset.validated_for_physical_drive,
        &log.offset.validation,
    ) {
        text.push_str(&format!(
            "Offset {:+}: validated for this drive by a recorded measurement (see {}; the \
             record lists its limits).\n",
            log.offset.samples, v.record
        ));
    }
    for issue in log.result.issues.iter().take(10) {
        text.push_str(&format!("  LBA {}: {}\n", issue.lba, issue.outcome));
    }
    if log.result.issues.len() > 10 {
        text.push_str(&format!(
            "  ... and {} more (see the log)\n",
            log.result.issues.len() - 10
        ));
    }
    if let Some(why) = &log.stop_reason {
        text.push_str(&format!("The run did not finish: {why}\n"));
    }
    if let Some(a) = &log.accuraterip {
        let sums = a
            .checksum
            .as_ref()
            .map(|c| format!(" (v1 {}, v2 {})", c.v1, c.v2))
            .unwrap_or_default();
        text.push_str(&match a.result.as_str() {
            "not_looked_up" => {
                format!("AccurateRip checksums{sums}; no database entry was consulted.\n")
            }
            "not_computed" => format!(
                "AccurateRip: not computed ({}).\n",
                a.reason.as_deref().unwrap_or("no reason given")
            ),
            "no_match" | "disc_not_in_database" => format!(
                "AccurateRip: {}{sums}. This shows nothing either way.\n",
                a.result
            ),
            _ => format!("AccurateRip: {}{sums}.\n", a.result),
        });
    }
    if let Some(c) = &log.ctdb {
        text.push_str(&ctdb_cmd::terminal_line(c));
    }
    if let Some(f) = &log.flac {
        if f.decode_back == "passed" {
            text.push_str(&format!(
                "FLAC: {} ({} bytes). Decoded again, the audio is identical to the PCM that was \
                 read; this does not show the PCM matches the disc as pressed.\n",
                f.file, f.bytes
            ));
        } else {
            text.push_str(&format!(
                "FLAC FAILED: {}\nThe PCM was kept; {} may be incomplete.\n",
                f.error.as_deref().unwrap_or("the check did not pass"),
                f.file
            ));
        }
    }
    text.push_str(&format!(
        "Output: {} ({} bytes, SHA-256 {})\nLog: {} and {}\n",
        outcome.pcm.display(),
        log.output.bytes,
        log.output.sha256,
        outcome.json.display(),
        outcome.markdown.display()
    ));
    text
}

pub fn run(drive: char, args: &RipArgs) -> Result<RipOutcome, Failure> {
    let device = |e: &dyn std::fmt::Display| Failure::Device(e.to_string());
    let windows = windows_device_info(drive).map_err(|e| e.to_string());
    let transport = SptiTransport::open(drive).map_err(|e| device(&e))?;
    let cancel = CancelToken::new();
    if let Err(e) = cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the rip cleanly: {e}");
    }
    let inquiry = read_inquiry(&transport, &cancel).map_err(|e| e.to_string());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let cd_text = read_cd_text(&transport, &cancel, args.cd_text);
    let context = RipContext {
        drive: DriveInfo::from_parts(drive, inquiry, windows),
        tool: tool_info(),
        system: SystemInfo {
            windows_version: windows_version(),
            architecture: std::env::consts::ARCH.to_string(),
            elevated: is_elevated(),
        },
        generated_utc: format_utc(now),
        ctdb_fetch: real_ctdb_fetcher(),
        cd_text,
        events: text_sink(),
        limits: RipLimits::default(),
    };
    let outcome = rip_track(&transport, &cancel, args, context)?;
    print!("{}", render_outcome(&outcome));
    Ok(outcome)
}

pub fn run_all(drive: char, args: &RipArgs) -> Result<AllOutcome, Failure> {
    let cancel = CancelToken::new();
    if let Err(e) = cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the rip cleanly: {e}");
    }
    let all = run_all_with(drive, args, text_sink(), &cancel)?;
    print!("{}", render_all(&all));
    Ok(all)
}

/// `rip --all` with the events and the cancel token supplied by the caller (a window, a test),
/// and nothing printed.
pub fn run_all_with(
    drive: char,
    args: &RipArgs,
    events: EventSink,
    cancel: &CancelToken,
) -> Result<AllOutcome, Failure> {
    let device = |e: &dyn std::fmt::Display| Failure::Device(e.to_string());
    let windows = windows_device_info(drive).map_err(|e| e.to_string());
    let transport = SptiTransport::open(drive).map_err(|e| device(&e))?;
    let inquiry = read_inquiry(&transport, cancel).map_err(|e| e.to_string());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let cd_text = read_cd_text(&transport, cancel, args.cd_text);
    let context = RipContext {
        drive: DriveInfo::from_parts(drive, inquiry, windows),
        tool: tool_info(),
        system: SystemInfo {
            windows_version: windows_version(),
            architecture: std::env::consts::ARCH.to_string(),
            elevated: is_elevated(),
        },
        generated_utc: format_utc(now),
        ctdb_fetch: real_ctdb_fetcher(),
        cd_text,
        events,
        limits: RipLimits::default(),
    };
    rip_all(&transport, cancel, args, context)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    use std::sync::Mutex;

    use drive_discovery::parse_inquiry;
    use mmc_transport::{BusType, Command, Response, Sense, TransportError, WindowsDeviceInfo};
    use secure_rip::validate_rip_log_json;

    use super::*;

    const INQUIRY: &[u8] =
        include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");
    const MEDIUM_ERROR: &[u8] =
        include_bytes!("../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin");
    const READ_TOC: u8 = 0x43;
    const READ_CD: u8 = 0xBE;
    const LEADOUT: u32 = 7000;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("flacripper-rip-test-{}-{n}", std::process::id()))
    }

    /// A formatted TOC: `(track, control, lba)` entries plus the lead-out.
    fn toc_bytes(tracks: &[(u8, u8, u32)], leadout: u32) -> Vec<u8> {
        let len = 2 + 8 * (tracks.len() + 1);
        let mut out = vec![
            (len >> 8) as u8,
            len as u8,
            tracks[0].0,
            tracks.last().unwrap().0,
        ];
        for &(number, control, lba) in tracks {
            out.extend([0, 0x10 | control, number, 0]);
            out.extend(lba.to_be_bytes());
        }
        out.extend([0, 0x10, 0xAA, 0]);
        out.extend(leadout.to_be_bytes());
        out
    }

    fn audio_disc() -> Vec<u8> {
        toc_bytes(&[(1, 0, 0), (2, 0, 3000), (3, 0, 4000)], LEADOUT)
    }

    /// The true audio of a sector: a fixed pattern stamped with the LBA, cheap to build.
    fn sector(lba: u32) -> Vec<u8> {
        static BASE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let mut s = BASE
            .get_or_init(|| (0..2352usize).map(|i| (i * 7 % 251) as u8).collect())
            .clone();
        s[..4].copy_from_slice(&lba.to_be_bytes());
        s
    }

    fn expected(first: u32, sectors: u32) -> Vec<u8> {
        (first..first + sectors).flat_map(sector).collect()
    }

    struct SimDisc {
        toc: Vec<u8>,
        bad: HashSet<u32>,
        state: Mutex<(usize, Vec<(u32, u32)>)>,
        cancel_after: Option<(usize, CancelToken)>,
        /// The clock a test hands to the rip: it only moves when a read below makes it.
        elapsed: Arc<AtomicU64>,
        /// At the n-th READ CD, the clock moves forward by this many seconds.
        slow_at: Vec<(usize, u64)>,
    }

    impl SimDisc {
        fn new(toc: Vec<u8>) -> Self {
            Self {
                toc,
                bad: HashSet::new(),
                state: Mutex::default(),
                cancel_after: None,
                elapsed: Arc::new(AtomicU64::new(0)),
                slow_at: Vec::new(),
            }
        }

        /// A context whose clock is this disc's: time passes only where `slow_at` says.
        fn timed_context(&self, track: Option<Duration>, disc: Option<Duration>) -> RipContext {
            let base = Instant::now();
            let elapsed = self.elapsed.clone();
            RipContext {
                limits: RipLimits {
                    track,
                    disc,
                    disc_deadline: None,
                    now: Arc::new(move || {
                        base + Duration::from_secs(elapsed.load(Ordering::SeqCst))
                    }),
                },
                ..context()
            }
        }

        fn reads(&self) -> Vec<(u32, u32)> {
            self.state.lock().unwrap().1.clone()
        }
    }

    impl Transport for SimDisc {
        fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError> {
            if cancel.is_cancelled() {
                return Err(TransportError::Cancelled);
            }
            let good = |data: Vec<u8>| {
                Ok(Response {
                    data,
                    scsi_status: 0,
                    sense: None,
                })
            };
            match cmd.cdb.opcode() {
                READ_TOC => good(self.toc.clone()),
                READ_CD => {
                    let b = cmd.cdb.as_bytes();
                    let lba = u32::from_be_bytes([b[2], b[3], b[4], b[5]]);
                    let count = u32::from_be_bytes([0, b[6], b[7], b[8]]);
                    let mut st = self.state.lock().unwrap();
                    st.0 += 1;
                    st.1.push((lba, count));
                    for (n, seconds) in &self.slow_at {
                        if st.0 == *n {
                            self.elapsed.fetch_add(*seconds, Ordering::SeqCst);
                        }
                    }
                    if let Some((n, token)) = &self.cancel_after {
                        if st.0 >= *n {
                            token.cancel();
                        }
                    }
                    if (lba..lba + count).any(|l| self.bad.contains(&l)) {
                        return Ok(Response {
                            data: vec![],
                            scsi_status: 0x02,
                            sense: Some(Sense::parse(MEDIUM_ERROR).unwrap()),
                        });
                    }
                    good((lba..lba + count).flat_map(sector).collect())
                }
                other => Err(TransportError::Rejected { opcode: other }),
            }
        }
    }

    fn context() -> RipContext {
        RipContext {
            drive: DriveInfo::from_parts(
                'G',
                Ok(parse_inquiry(INQUIRY).unwrap()),
                Ok(WindowsDeviceInfo {
                    letter: 'G',
                    instance_id: None,
                    friendly_name: None,
                    bus_type: BusType::Sata,
                    driver_version: Some("1.0".into()),
                    driver_provider: None,
                    driver_date: None,
                }),
            ),
            tool: tool_info(),
            system: SystemInfo {
                windows_version: None,
                architecture: "x86_64".into(),
                elevated: false,
            },
            generated_utc: "2026-11-03T12:00:00Z".into(),
            // A test that does not mean to ask CTDB must not reach it.
            ctdb_fetch: std::sync::Arc::new(|url: &str| {
                Err(format!("unexpected request to {url} in a test"))
            }),
            cd_text: None,
            events: crate::events::discard_sink(),
            limits: RipLimits::default(),
        }
    }

    fn args(dir: &Path, track: u8) -> RipArgs {
        RipArgs {
            track,
            out_dir: dir.to_path_buf(),
            overwrite: false,
            offset: None,
            max_reads: 8,
            media: Some("fake disc".into()),
            flac: None,
            entry: None,
            ctdb_response: None,
            ctdb_lookup: false,
            ctdb_downloaded: false,
            ctdb_note: None,
            metadata: None,
            cd_text: false,
            flat_layout: false,
            disc_dir: None,
            cue: false,
            cover: None,
            subchannel: None,
        }
    }

    fn rip(disc: &SimDisc, cancel: &CancelToken, a: &RipArgs) -> Result<RipOutcome, Failure> {
        rip_track(disc, cancel, a, context())
    }

    fn log_json(dir: &Path, name: &str) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(dir.join(name)).unwrap()).unwrap()
    }

    #[test]
    fn a_clean_track_is_written_exactly_with_a_valid_log_and_exit_zero() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap();

        assert_eq!(outcome.exit_code, 0);
        assert_eq!(
            fs::read(dir.join("track02.pcm")).unwrap(),
            expected(3000, 1000)
        );
        assert!(!dir.join("track02.pcm.partial").exists());
        assert_eq!(outcome.log.result.status, "secure");
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        assert!(fs::read_to_string(dir.join("track02.rip.md"))
            .unwrap()
            .contains("Track 2: secure"));
        assert_eq!(outcome.log.output.bytes, 1000 * 2352);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_folder_takes_the_pcm_the_logs_and_the_unnamed_flac_and_the_output_folder_gets_none() {
        let dir = scratch_dir();
        let folder = dir.join("Unknown Album - tag000000001");
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            disc_dir: Some(folder.clone()),
            ..with_flac(&dir, 2, false)
        };
        let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();
        assert_eq!(outcome.exit_code, 0);
        for name in [
            "track02.pcm",
            "track02.rip.json",
            "track02.rip.md",
            "track02.flac",
        ] {
            assert!(
                folder.join(name).is_file(),
                "{name} belongs in the disc folder"
            );
            assert!(
                !dir.join(name).exists(),
                "{name} must not be in the output folder"
            );
        }
        assert_eq!(
            validate_rip_log_json(&log_json(&folder, "track02.rip.json")),
            Ok(())
        );
        let logged = outcome.log.flac.as_ref().unwrap().file.clone();
        assert_eq!(logged, "Unknown Album - tag000000001/track02.flac");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_disc_in_its_own_folder_does_not_collide_with_the_first() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        for name in ["Unknown Album - aaa", "Unknown Album - bbb"] {
            let a = RipArgs {
                disc_dir: Some(dir.join(name)),
                ..args(&dir, 2)
            };
            let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();
            assert_eq!(outcome.exit_code, 0, "{name}");
            assert!(dir.join(name).join("track02.rip.json").is_file());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_output_is_never_replaced_without_overwrite() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("track02.pcm"), b"keep me").unwrap();
        let disc = SimDisc::new(audio_disc());

        let err = rip(&disc, &CancelToken::new(), &args(&dir, 2))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("--overwrite")),
            "{err}"
        );
        assert_eq!(fs::read(dir.join("track02.pcm")).unwrap(), b"keep me");
        assert!(
            disc.reads().is_empty(),
            "nothing is read when the output is refused"
        );

        let outcome = rip(
            &disc,
            &CancelToken::new(),
            &RipArgs {
                overwrite: true,
                ..args(&dir, 2)
            },
        )
        .unwrap();
        assert_eq!(outcome.exit_code, 0);
        assert_eq!(
            fs::read(dir.join("track02.pcm")).unwrap(),
            expected(3000, 1000)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_data_track_or_a_missing_track_is_a_usage_error() {
        let dir = scratch_dir();
        let mixed = SimDisc::new(toc_bytes(&[(1, 0, 0), (2, 4, 3000)], LEADOUT));
        let err = rip(&mixed, &CancelToken::new(), &args(&dir, 2))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("data track")),
            "{err}"
        );
        let err = rip(&mixed, &CancelToken::new(), &args(&dir, 9))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("no track 9")),
            "{err}"
        );
        assert!(mixed.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_that_cannot_be_read_is_a_device_error_and_leaves_no_files() {
        let dir = scratch_dir();
        let disc = SimDisc::new(vec![0, 0]); // not a TOC
        let err = rip(&disc, &CancelToken::new(), &args(&dir, 1))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Device(m) if m.contains("table of contents")),
            "{err}"
        );
        assert!(!dir.exists());
    }

    #[test]
    fn an_offset_shifts_the_window_and_is_logged_as_unvalidated() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            offset: Some(6),
            ..args(&dir, 2)
        };
        let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();

        // True frame j is at raw frame j + 6: drop six frames from the front of the raw audio
        // and take the same number of frames as the track has.
        let raw = expected(3000, 1001);
        let want = &raw[6 * 4..6 * 4 + 1000 * 2352];
        assert_eq!(fs::read(dir.join("track02.pcm")).unwrap(), want);
        assert_eq!(outcome.log.offset.source, "user-supplied");
        assert!(!outcome.log.offset.validated_for_physical_drive);
        assert_eq!(outcome.log.settings.read_sectors, 1001);
        assert_eq!(outcome.log.track.sectors, 1000);
        assert_eq!(outcome.exit_code, 0);
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// The test drive, but reporting the given firmware revision.
    fn context_with_revision(revision: &[u8; 4]) -> RipContext {
        let mut data = INQUIRY.to_vec();
        data[32..36].copy_from_slice(revision);
        let mut c = context();
        c.drive = DriveInfo::from_parts(
            'G',
            Ok(parse_inquiry(&data).unwrap()),
            Ok(WindowsDeviceInfo {
                letter: 'G',
                instance_id: None,
                friendly_name: None,
                bus_type: BusType::Sata,
                driver_version: Some("1.0".into()),
                driver_provider: None,
                driver_date: None,
            }),
        );
        c
    }

    #[test]
    fn the_recorded_offset_on_the_recorded_drive_is_logged_as_validated() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            offset: Some(6),
            ..args(&dir, 2)
        };
        let outcome = rip_track(
            &disc,
            &CancelToken::new(),
            &a,
            context_with_revision(b"MDM2"),
        )
        .unwrap();
        let offset = &outcome.log.offset;
        assert!(offset.validated_for_physical_drive);
        assert_eq!(offset.source, "user-supplied");
        assert_eq!(
            offset.validation.as_ref().unwrap().record,
            "docs/offset-validation.md"
        );
        let json = log_json(&dir, "track02.rip.json");
        assert_eq!(json["schema_version"], "1.4");
        assert_eq!(validate_rip_log_json(&json), Ok(()));
        assert!(render_outcome(&outcome).contains("validated for this drive"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_revision_another_offset_or_no_offset_is_never_validated() {
        for (revision, offset) in [
            (b"T001", Some(6)),
            (b"MDM3", Some(6)),
            (b"MDM2", Some(7)),
            (b"MDM2", None),
        ] {
            let dir = scratch_dir();
            let disc = SimDisc::new(audio_disc());
            let a = RipArgs {
                offset,
                ..args(&dir, 2)
            };
            let outcome = rip_track(
                &disc,
                &CancelToken::new(),
                &a,
                context_with_revision(revision),
            )
            .unwrap();
            assert!(
                !outcome.log.offset.validated_for_physical_drive,
                "{:?} {offset:?}",
                std::str::from_utf8(revision)
            );
            assert!(outcome.log.offset.validation.is_none());
            assert!(!render_outcome(&outcome).contains("validated for this drive"));
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_validated_offset_is_described_as_validated_in_the_flac_comment() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            offset: Some(6),
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..args(&dir, 2)
        };
        rip_track(
            &disc,
            &CancelToken::new(),
            &a,
            context_with_revision(b"MDM2"),
        )
        .unwrap();
        let text = fs::read(dir.join("track02.flac")).unwrap();
        let text = String::from_utf8_lossy(&text);
        assert!(
            text.contains("validated for this drive"),
            "no validated comment in the FLAC"
        );
        assert!(!text.contains("not validated"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_flac_comment_states_what_the_databases_said() {
        // No database consulted.
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..args(&dir, 2)
        };
        rip(&disc, &CancelToken::new(), &a).unwrap();
        let bytes = fs::read(dir.join("track02.flac")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("no database was consulted"),
            "no phrase in the FLAC"
        );
        let _ = fs::remove_dir_all(&dir);

        // A CTDB match is stated, and the old claim of no check is gone.
        let dir = scratch_dir();
        let crcs = track_crcs();
        let a = RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..with_response(&dir, 2, &response_xml(&[(9, [1, crcs[1], 3])]))
        };
        let disc = SimDisc::new(audio_disc());
        rip(&disc, &CancelToken::new(), &a).unwrap();
        let bytes = fs::read(dir.join("track02.flac")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("CTDB matched (confidence 9)"),
            "no CTDB phrase in the FLAC"
        );
        assert!(
            !text.contains("no database"),
            "the FLAC still says no database was used"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_negative_offset_shifts_the_other_way() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            offset: Some(-30),
            ..args(&dir, 2)
        };
        rip(&disc, &CancelToken::new(), &a).unwrap();
        let raw = expected(2999, 1001);
        let skip = (588 - 30) * 4;
        assert_eq!(
            fs::read(dir.join("track02.pcm")).unwrap(),
            &raw[skip..skip + 1000 * 2352]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_offset_that_reaches_outside_the_disc_is_refused_not_zero_filled() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        // Track 1 starts at LBA 0, so a negative offset needs frames before the disc.
        let a = RipArgs {
            offset: Some(-1),
            ..args(&dir, 1)
        };
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("cannot be applied")),
            "{err}"
        );
        // The last track ends at the lead-out, so a positive offset needs frames past it.
        let a = RipArgs {
            offset: Some(6),
            ..args(&dir, 3)
        };
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("native alignment")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.exists());
    }

    #[test]
    fn an_unreadable_sector_gives_exit_one_a_full_length_file_and_a_log_that_says_so() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        disc.bad.insert(3500);
        let outcome = rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap();

        assert_eq!(outcome.exit_code, 1);
        assert_eq!(outcome.log.result.status, "incomplete");
        let pcm = fs::read(dir.join("track02.pcm")).unwrap();
        assert_eq!(pcm.len(), 1000 * 2352);
        let at = 500 * 2352;
        assert!(
            pcm[at..at + 2352].iter().all(|&b| b == 0),
            "silence, listed as unreadable"
        );
        let issue = outcome
            .log
            .result
            .issues
            .iter()
            .find(|i| i.lba == 3500)
            .unwrap();
        assert_eq!(issue.outcome, "unreadable");
        let text = render_outcome(&outcome);
        assert!(
            text.contains("incomplete") && text.contains("LBA 3500: unreadable"),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_leaves_a_partial_file_and_a_log_that_says_so() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        // 1000 sectors = 39 commands per pass and the flush between them is 2500 sectors = 97
        // commands; stop 10 commands into pass 2.
        disc.cancel_after = Some((39 + 97 + 10, cancel.clone()));
        let outcome = rip(&disc, &cancel, &args(&dir, 2)).unwrap();

        assert_eq!(outcome.exit_code, 130);
        assert_eq!(outcome.log.run_status, "cancelled");
        assert!(!dir.join("track02.pcm").exists());
        let partial = fs::read(dir.join("track02.pcm.partial")).unwrap();
        assert!(!partial.is_empty() && partial.len() < 1000 * 2352);
        assert_eq!(partial, expected(3000, (partial.len() / 2352) as u32));
        assert_eq!(outcome.log.output.file, "track02.pcm.partial");
        assert_eq!(outcome.log.output.bytes, partial.len() as u64);
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_exit_code_follows_the_run_and_the_status() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let mut log = rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap().log;
        assert_eq!(exit_code_for(&log), 0);
        log.result.status = "secure_after_retries".into();
        assert_eq!(exit_code_for(&log), 0);
        log.result.status = "uncertain".into();
        assert_eq!(exit_code_for(&log), 1);
        log.result.status = "incomplete".into();
        assert_eq!(exit_code_for(&log), 1);
        log.run_status = "output_failed".into();
        assert_eq!(exit_code_for(&log), 3);
        log.run_status = "cancelled".into();
        assert_eq!(exit_code_for(&log), 130);
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- rip --all ----

    fn all_args(dir: &Path) -> RipArgs {
        args(dir, 0)
    }

    fn rip_everything(
        disc: &SimDisc,
        cancel: &CancelToken,
        a: &RipArgs,
    ) -> Result<AllOutcome, Failure> {
        rip_all(disc, cancel, a, context())
    }

    #[test]
    fn all_audio_tracks_are_ripped_each_with_its_own_log() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();

        assert_eq!(all.exit_code, 0);
        assert_eq!(all.ripped.len(), 3);
        for (track, first, sectors) in [(1u8, 0u32, 3000u32), (2, 3000, 1000), (3, 4000, 3000)] {
            assert_eq!(
                fs::read(dir.join(format!("track{track:02}.pcm"))).unwrap(),
                expected(first, sectors),
                "track {track}"
            );
            assert!(dir.join(format!("track{track:02}.rip.json")).exists());
        }
        assert!(all.skipped_data.is_empty() && all.not_started.is_empty());
        let text = render_all(&all);
        assert!(
            text.contains("Track 1: secure") || text.contains("1  secure"),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_tracks_are_skipped_and_named() {
        let dir = scratch_dir();
        let disc = SimDisc::new(toc_bytes(&[(1, 0, 0), (2, 4, 3000), (3, 0, 4000)], LEADOUT));
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();
        assert_eq!(all.skipped_data, vec![2]);
        assert_eq!(
            all.ripped.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert!(!dir.join("track02.pcm").exists());
        assert!(
            render_all(&all).contains("data track"),
            "{}",
            render_all(&all)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_with_no_audio_track_is_a_usage_error() {
        let dir = scratch_dir();
        let disc = SimDisc::new(toc_bytes(&[(1, 4, 0)], 4000));
        let err = rip_everything(&disc, &CancelToken::new(), &all_args(&dir))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("no audio track")),
            "{err}"
        );
    }

    #[test]
    fn an_existing_output_for_any_track_stops_everything_before_a_sector_is_read() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("track03.pcm"), b"keep me").unwrap();
        let disc = SimDisc::new(audio_disc());
        let err = rip_everything(&disc, &CancelToken::new(), &all_args(&dir))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track03.pcm") && m.contains("--overwrite")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track01.pcm").exists(), "nothing is half-ripped");
        assert_eq!(fs::read(dir.join("track03.pcm")).unwrap(), b"keep me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_offset_that_one_track_cannot_take_stops_everything_up_front() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            offset: Some(6),
            ..all_args(&dir)
        };
        // The last track ends at the lead-out, so +6 needs frames past it.
        let err = rip_everything(&disc, &CancelToken::new(), &a)
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track 3")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.exists());
    }

    /// An enhanced CD: audio tracks 1 and 2 (track 2 ends where the session gap starts, 11400
    /// sectors before the data track), then data track 3.
    fn enhanced_disc() -> Vec<u8> {
        toc_bytes(&[(1, 0, 0), (2, 0, 20_000), (3, 4, 40_000)], 45_000)
    }

    #[test]
    fn an_offset_the_last_audio_track_cannot_take_is_refused_before_any_read_on_an_enhanced_disc() {
        let dir = scratch_dir();
        let disc = SimDisc::new(enhanced_disc());
        let a = RipArgs {
            offset: Some(6),
            ..all_args(&dir)
        };
        // Track 2's audio ends at 28600; +6 needs frames past it, which lie in the unreadable gap
        // and not in the lead-out at 45000, which is where the check used to stop.
        let err = rip_everything(&disc, &CancelToken::new(), &a)
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track 2")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.exists());
        let single = rip(&disc, &CancelToken::new(), &RipArgs { track: 2, ..a });
        assert!(matches!(&single, Err(Failure::Usage(m)) if m.contains("track 2")));
        assert!(disc.reads().is_empty());
    }

    #[test]
    fn an_offset_that_fits_is_still_applied_on_an_enhanced_disc() {
        let dir = scratch_dir();
        let disc = SimDisc::new(enhanced_disc());
        // Track 1 has the rest of the disc behind it, so +6 is fine; and -6 only needs frames
        // before the last track's start.
        for (track, offset) in [(1u8, 6), (2, -6)] {
            let a = RipArgs {
                track,
                offset: Some(offset),
                out_dir: dir.join(format!("t{track}")),
                ..all_args(&dir)
            };
            assert!(rip(&disc, &CancelToken::new(), &a).is_ok(), "track {track}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_sector_in_one_track_does_not_stop_the_others() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        disc.bad.insert(3500);
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();
        assert_eq!(all.ripped.len(), 3);
        assert_eq!(all.exit_code, 1);
        let statuses: Vec<&str> = all
            .ripped
            .iter()
            .map(|(_, o)| o.log.result.status.as_str())
            .collect();
        assert_eq!(statuses, vec!["secure", "incomplete", "secure"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_stops_the_run_and_lists_the_tracks_not_started() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        // Track 1 = 3000 sectors = 116 commands per pass plus 97 for the flush. Track 2 = 39 per
        // pass: cancel 10 commands into its second pass.
        disc.cancel_after = Some((2 * 116 + 97 + 39 + 97 + 10, cancel.clone()));
        let all = rip_everything(&disc, &cancel, &all_args(&dir)).unwrap();

        assert_eq!(all.exit_code, 130);
        assert_eq!(
            all.ripped.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(all.not_started, vec![3]);
        assert_eq!(all.ripped[0].1.log.run_status, "completed");
        assert_eq!(all.ripped[1].1.log.run_status, "cancelled");
        assert!(dir.join("track01.pcm").exists());
        assert!(dir.join("track02.pcm.partial").exists());
        assert!(!dir.join("track03.pcm").exists() && !dir.join("track03.rip.json").exists());
        assert!(
            render_all(&all).contains("Not started"),
            "{}",
            render_all(&all)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- time limits ----

    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;

    /// Track 1 is 3000 sectors = 116 commands per pass plus 97 for the flush: commands 1 to 329.
    /// Track 2 is 1000 sectors = 39 per pass plus 97: commands 330 to 502. Track 3 follows.
    const TRACK_2_FIRST_COMMAND: usize = 330;
    const TRACK_2_PASS_2: usize = TRACK_2_FIRST_COMMAND + 39 + 97;

    #[test]
    fn a_track_that_runs_out_of_time_is_given_up_on_and_the_next_track_is_ripped() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        // Track 2 stalls: 31 minutes pass in the middle of its second pass.
        disc.slow_at = vec![(TRACK_2_PASS_2 + 5, 31 * MINUTE)];
        let context = disc.timed_context(Some(Duration::from_secs(30 * MINUTE)), None);
        let all = rip_all(&disc, &CancelToken::new(), &all_args(&dir), context).unwrap();

        let run: Vec<(u8, &str)> = all
            .ripped
            .iter()
            .map(|(t, o)| (*t, o.log.run_status.as_str()))
            .collect();
        assert_eq!(
            run,
            vec![(1, "completed"), (2, "timed_out"), (3, "completed")]
        );
        assert!(all.not_started.is_empty(), "the rip went on to track 3");
        assert_eq!(
            fs::read(dir.join("track03.pcm")).unwrap(),
            expected(4000, 3000)
        );
        assert!(dir.join("track02.pcm.partial").exists() && !dir.join("track02.pcm").exists());
        assert_eq!(all.failed.len(), 1);
        assert_eq!(all.failed[0].number, 2);
        assert!(
            all.failed[0].reason.contains("30 minutes"),
            "{:?}",
            all.failed
        );
        assert_eq!(all.exit_code, 1);
        let log = log_json(&dir, "track02.rip.json");
        assert_eq!(log["run_status"], "timed_out");
        assert_eq!(validate_rip_log_json(&log), Ok(()));
        let text = render_all(&all);
        assert!(
            text.contains("Failed track(s):") && text.contains("Track 2:"),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_has_all_of_its_time_even_when_the_disc_has_used_a_lot_of_its_own() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        // 29 minutes pass inside each of the first two tracks: each is inside its 30 minutes,
        // together they are not, and that must not matter with no limit on the disc.
        disc.slow_at = vec![
            (100, 29 * MINUTE),
            (TRACK_2_FIRST_COMMAND + 10, 29 * MINUTE),
        ];
        let context = disc.timed_context(Some(Duration::from_secs(30 * MINUTE)), None);
        let all = rip_all(&disc, &CancelToken::new(), &all_args(&dir), context).unwrap();
        assert!(all.failed.is_empty(), "{:?}", all.failed);
        assert_eq!(all.exit_code, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_time_for_the_whole_disc_stops_the_track_being_read_and_starts_no_other() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        // Track 1 stalls: 10 hours and a minute pass in its first pass.
        disc.slow_at = vec![(50, 10 * HOUR + MINUTE)];
        let context = disc.timed_context(
            Some(Duration::from_secs(30 * MINUTE)),
            Some(Duration::from_secs(10 * HOUR)),
        );
        let all = rip_all(&disc, &CancelToken::new(), &all_args(&dir), context).unwrap();

        assert_eq!(all.ripped.len(), 1);
        assert_eq!(all.ripped[0].1.log.run_status, "timed_out");
        assert_eq!(all.not_started, vec![2, 3]);
        assert!(
            !dir.join("track02.pcm.partial").exists() && !dir.join("track03.rip.json").exists()
        );
        let failed: Vec<u8> = all.failed.iter().map(|f| f.number).collect();
        assert_eq!(failed, vec![1, 2, 3]);
        assert!(
            all.failed[0].reason.contains("10 hours"),
            "{:?}",
            all.failed
        );
        assert!(
            all.failed[1].reason.contains("not started"),
            "{:?}",
            all.failed
        );
        assert_eq!(all.exit_code, 1);
        let text = render_all(&all);
        assert!(
            text.contains("Failed track(s):") && text.contains("Not started"),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_limit_means_no_time_out() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        disc.slow_at = vec![(50, 100 * HOUR)];
        let context = disc.timed_context(None, None);
        let all = rip_all(&disc, &CancelToken::new(), &all_args(&dir), context).unwrap();
        assert!(all.failed.is_empty() && all.exit_code == 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_with_unreadable_sectors_is_listed_as_failed_and_an_uncertain_one_is_not() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        disc.bad.insert(3500);
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();
        assert_eq!(all.failed.len(), 1);
        assert_eq!(all.failed[0].number, 2);
        assert!(
            all.failed[0].reason.contains("could not be read"),
            "{:?}",
            all.failed
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_run_reports_no_failed_track() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        disc.cancel_after = Some((2 * 116 + 97 + 39 + 97 + 10, cancel.clone()));
        let all = rip_everything(&disc, &cancel, &all_args(&dir)).unwrap();
        assert!(all.failed.is_empty(), "{:?}", all.failed);
        assert_eq!(all.exit_code, 130);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_that_cannot_be_started_is_reported_and_the_others_are_still_ripped() {
        let dir = scratch_dir();
        // A folder where track 2's working file must go: only that track cannot be started.
        fs::create_dir_all(dir.join("track02.pcm.partial")).unwrap();
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();

        assert_eq!(
            all.ripped.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(all.errored, vec![2]);
        assert_eq!(all.failed.len(), 1);
        assert!(
            all.failed[0].reason.contains("cannot create"),
            "{:?}",
            all.failed
        );
        assert_eq!(all.exit_code, 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_deleted_after_the_album_when_a_track_could_not_be_started() {
        let dir = scratch_dir();
        fs::create_dir_all(dir.join("track02.pcm.partial")).unwrap();
        let disc = SimDisc::new(audio_disc());
        let mut all =
            rip_everything(&disc, &CancelToken::new(), &with_flac(&dir, 0, false)).unwrap();
        let line = delete_pcm_after_album(&mut all).unwrap();
        assert!(line.contains("kept"), "{line}");
        assert!(dir.join("track01.pcm").exists() && dir.join("track03.pcm").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_that_fails_every_time_ends_the_run_with_its_error() {
        let dir = scratch_dir();
        let disc = SimDisc::new(toc_bytes(&[(1, 0, 0)], 3000));
        fs::create_dir_all(dir.join("track01.pcm.partial")).unwrap();
        let err = rip_everything(&disc, &CancelToken::new(), &all_args(&dir))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Device(m) if m.contains("cannot create")),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn limits_are_said_in_words() {
        assert_eq!(limit_text(TRACK_TIME_LIMIT), "30 minutes");
        assert_eq!(limit_text(DISC_TIME_LIMIT), "10 hours");
        assert_eq!(limit_text(Duration::from_secs(3600)), "1 hour");
        assert_eq!(limit_text(Duration::from_secs(90 * 60)), "90 minutes");
        assert_eq!(limit_text(Duration::from_secs(45)), "45 seconds");
    }

    // ---- FLAC output ----

    fn with_flac(dir: &Path, track: u8, delete_pcm: bool) -> RipArgs {
        RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm,
            }),
            ..args(dir, track)
        }
    }

    fn sha_of(bytes: &[u8]) -> String {
        let mut h = PcmHasher::new();
        h.update(bytes);
        h.finish().sha256_hex()
    }

    #[test]
    fn a_flac_file_is_made_checked_and_logged() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_flac(&dir, 2, false)).unwrap();

        assert_eq!(outcome.exit_code, 0);
        let decoded = flac_output::decode_digest(&dir.join("track02.flac")).unwrap();
        assert_eq!(decoded.digest.sha256, sha_of(&expected(3000, 1000)));
        let flac = outcome.log.flac.as_ref().expect("the log has a flac block");
        assert_eq!(flac.decode_back, "passed");
        assert_eq!(flac.source_sha256, outcome.log.output.sha256);
        assert!(flac.pcm_kept && dir.join("track02.pcm").exists());
        let json = log_json(&dir, "track02.rip.json");
        assert_eq!(json["schema_version"], "1.3");
        assert_eq!(validate_rip_log_json(&json), Ok(()));
        assert!(fs::read_to_string(dir.join("track02.rip.md"))
            .unwrap()
            .contains("## FLAC file"));
        let text = render_outcome(&outcome);
        assert!(text.contains("FLAC: track02.flac"), "{text}");
        assert!(!dir.join("track02.flac.partial").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_the_flag_no_flac_file_or_block_appears() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap();
        assert!(outcome.log.flac.is_none());
        assert!(!dir.join("track02.flac").exists());
        let json = log_json(&dir, "track02.rip.json");
        assert_eq!(
            json["schema_version"], "1.3",
            "the accuraterip and ctdb blocks are always there"
        );
        assert!(json.get("flac").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_pcm_removes_the_pcm_only_after_the_check_passed_and_says_so() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_flac(&dir, 2, true)).unwrap();

        assert_eq!(outcome.exit_code, 0);
        assert!(!dir.join("track02.pcm").exists());
        assert!(dir.join("track02.flac").exists());
        assert!(!outcome.log.flac.as_ref().unwrap().pcm_kept);
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        assert!(fs::read_to_string(dir.join("track02.rip.md"))
            .unwrap()
            .contains("deleted after the check passed"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_flac_file_stops_the_rip_before_a_sector_is_read() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("track02.flac"), b"keep me").unwrap();
        let disc = SimDisc::new(audio_disc());
        let err = rip(&disc, &CancelToken::new(), &with_flac(&dir, 2, false))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track02.flac") && m.contains("--overwrite")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert_eq!(fs::read(dir.join("track02.flac")).unwrap(), b"keep me");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_that_did_not_finish_makes_no_flac() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        disc.cancel_after = Some((39 + 97 + 10, cancel.clone()));
        let outcome = rip(&disc, &cancel, &with_flac(&dir, 2, false)).unwrap();

        assert_eq!(outcome.exit_code, 130);
        assert!(outcome.log.flac.is_none());
        assert!(!dir.join("track02.flac").exists());
        assert!(outcome
            .log
            .notes
            .iter()
            .any(|n| n.contains("no FLAC file was made")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flac_that_cannot_be_written_is_recorded_as_failed_with_exit_three_and_the_pcm_kept() {
        let dir = scratch_dir();
        // A directory where the working file must go makes the encoder fail.
        fs::create_dir_all(dir.join("track02.flac.partial")).unwrap();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_flac(&dir, 2, true)).unwrap();

        assert_eq!(outcome.exit_code, 3);
        assert_eq!(
            outcome.log.result.status, "secure",
            "the read itself was fine"
        );
        let flac = outcome.log.flac.as_ref().unwrap();
        assert_eq!(flac.decode_back, "failed");
        assert!(flac.error.is_some());
        assert!(flac.pcm_kept, "a failed check must never delete the PCM");
        assert_eq!(
            fs::read(dir.join("track02.pcm")).unwrap(),
            expected(3000, 1000)
        );
        assert!(!dir.join("track02.flac").exists());
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        assert!(render_outcome(&outcome).contains("FLAC FAILED"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_makes_a_flac_per_track_and_a_failed_one_does_not_stop_the_others() {
        let dir = scratch_dir();
        fs::create_dir_all(dir.join("track02.flac.partial")).unwrap();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..all_args(&dir)
        };
        let all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();

        assert_eq!(all.ripped.len(), 3, "every track is still ripped");
        assert_eq!(all.exit_code, 3);
        assert!(all.not_started.is_empty());
        assert!(dir.join("track01.flac").exists() && dir.join("track03.flac").exists());
        assert!(!dir.join("track02.flac").exists());
        let text = render_all(&all);
        assert!(
            text.contains("FLAC passed") && text.contains("FLAC failed"),
            "{text}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_album_pcm_files_go_only_after_every_flac_passed_and_the_logs_say_so() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..all_args(&dir)
        };
        let mut all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        assert!(dir.join("track01.pcm").exists());

        let note = delete_pcm_after_album(&mut all).unwrap();

        assert!(note.contains("deleted"), "{note}");
        for n in 1..=3 {
            assert!(!dir.join(format!("track0{n}.pcm")).exists());
            assert!(dir.join(format!("track0{n}.flac")).exists());
            let log = fs::read_to_string(dir.join(format!("track0{n}.rip.json"))).unwrap();
            assert!(log.contains("\"pcm_kept\": false"), "{log}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_album_pcm_file_is_deleted_when_one_track_failed_its_flac_check() {
        let dir = scratch_dir();
        fs::create_dir_all(dir.join("track02.flac.partial")).unwrap();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..all_args(&dir)
        };
        let mut all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();

        let note = delete_pcm_after_album(&mut all).unwrap();

        assert!(note.contains("kept"), "{note}");
        for n in 1..=3 {
            assert!(dir.join(format!("track0{n}.pcm")).exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_flac_check_gives_exit_three_whatever_the_read_status() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let mut log = rip(&disc, &CancelToken::new(), &with_flac(&dir, 2, false))
            .unwrap()
            .log;
        assert_eq!(exit_code_for(&log), 0);
        log.flac.as_mut().unwrap().decode_back = "failed".into();
        assert_eq!(exit_code_for(&log), 3);
        log.run_status = "cancelled".into();
        assert_eq!(exit_code_for(&log), 130);
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- AccurateRip (offline) ----

    fn disc_ids() -> accuraterip::DiscIds {
        accuraterip::DiscIds::from_starts(&[0, 3000, 4000], LEADOUT).unwrap()
    }

    /// The checksums of the three simulated tracks, computed in one pass over the whole data.
    fn track_sums() -> [accuraterip::TrackChecksum; 3] {
        let mk = |track: u8, first: u32, sectors: u32| {
            accuraterip::checksum(
                accuraterip::TrackPosition::of(track, 3),
                &expected(first, sectors),
            )
            .unwrap()
        };
        [mk(1, 0, 3000), mk(2, 3000, 1000), mk(3, 4000, 3000)]
    }

    /// A database file for the simulated disc with the given (confidence, checksum) per track.
    fn entry_bytes(ids: &accuraterip::DiscIds, tracks: [(u8, u32); 3]) -> Vec<u8> {
        let mut out = vec![ids.track_count];
        out.extend(ids.id1.to_le_bytes());
        out.extend(ids.id2.to_le_bytes());
        out.extend(ids.cddb.to_le_bytes());
        for (confidence, crc) in tracks {
            out.push(confidence);
            out.extend(crc.to_le_bytes());
            out.extend(0u32.to_le_bytes());
        }
        out
    }

    fn with_entry(dir: &Path, track: u8, bytes: &[u8]) -> RipArgs {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join("dBAR.bin");
        fs::write(&path, bytes).unwrap();
        RipArgs {
            entry: Some(path),
            ..args(dir, track)
        }
    }

    #[test]
    fn every_rip_records_the_track_checksums_and_the_disc_ids_without_a_lookup() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();
        let sums = track_sums();
        for (i, (track, outcome)) in all.ripped.iter().enumerate() {
            let a = outcome.log.accuraterip.as_ref().expect("accuraterip block");
            assert_eq!(a.result, "not_looked_up", "track {track}");
            let c = a.checksum.as_ref().unwrap();
            assert_eq!(c.v1, format!("{:08x}", sums[i].v1), "track {track} v1");
            assert_eq!(c.v2, format!("{:08x}", sums[i].v2), "track {track} v2");
            assert_eq!(a.disc.as_ref().unwrap().file_name, disc_ids().file_name());
            assert_eq!(
                outcome.log.external_verification.evidence.as_str(),
                "not_tested"
            );
            let json = log_json(&dir, &format!("track{track:02}.rip.json"));
            assert_eq!(json["schema_version"], "1.3");
            assert_eq!(validate_rip_log_json(&json), Ok(()), "track {track}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_entry_with_our_checksum_gives_a_match_and_database_evidence() {
        let dir = scratch_dir();
        let sums = track_sums();
        let bytes = entry_bytes(&disc_ids(), [(1, 1), (7, sums[1].v2), (1, 3)]);
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_entry(&dir, 2, &bytes)).unwrap();

        let a = outcome.log.accuraterip.as_ref().unwrap();
        assert_eq!(a.result, "matched_v2");
        assert_eq!(a.v2_confidence, Some(7));
        assert_eq!(a.entry_source, "file");
        assert_eq!(
            outcome.log.external_verification.evidence.as_str(),
            "database"
        );
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let text = render_outcome(&outcome);
        assert!(text.contains("AccurateRip: matched_v2"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_entry_without_our_checksum_is_no_match_and_changes_nothing_else() {
        let dir = scratch_dir();
        let bytes = entry_bytes(&disc_ids(), [(1, 1), (7, 12345), (1, 3)]);
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_entry(&dir, 2, &bytes)).unwrap();
        assert_eq!(outcome.exit_code, 0, "a miss does not make the rip worse");
        assert_eq!(outcome.log.result.status, "secure");
        assert_eq!(outcome.log.accuraterip.as_ref().unwrap().result, "no_match");
        assert!(outcome.log.external_verification.value.is_none());
        assert!(render_outcome(&outcome).contains("shows nothing either way"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_for_another_disc_stops_the_rip_before_a_sector_is_read() {
        let dir = scratch_dir();
        let other = accuraterip::DiscIds::from_starts(&[0, 3100, 4000], LEADOUT).unwrap();
        let bytes = entry_bytes(&other, [(1, 1), (1, 2), (1, 3)]);
        let disc = SimDisc::new(audio_disc());
        let err = rip(&disc, &CancelToken::new(), &with_entry(&dir, 2, &bytes))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("not the entry for this disc")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track02.pcm").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_entry_file_stops_the_rip_up_front() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = with_entry(&dir, 2, &[1, 2, 3]);
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("not a database entry")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_that_did_not_finish_has_no_checksum_and_says_why() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        disc.cancel_after = Some((39 + 97 + 10, cancel.clone()));
        let outcome = rip(&disc, &cancel, &args(&dir, 2)).unwrap();
        let a = outcome.log.accuraterip.as_ref().unwrap();
        assert_eq!(a.result, "not_computed");
        assert!(a.checksum.is_none() && a.reason.as_deref().unwrap().contains("did not finish"));
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_compares_every_track_with_one_entry_file() {
        let dir = scratch_dir();
        let sums = track_sums();
        let bytes = entry_bytes(&disc_ids(), [(2, sums[0].v1), (3, sums[1].v2), (4, 999)]);
        let disc = SimDisc::new(audio_disc());
        let a = {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("dBAR.bin"), &bytes).unwrap();
            RipArgs {
                entry: Some(dir.join("dBAR.bin")),
                ..all_args(&dir)
            }
        };
        let all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        let results: Vec<&str> = all
            .ripped
            .iter()
            .map(|(_, o)| o.log.accuraterip.as_ref().unwrap().result.as_str())
            .collect();
        assert_eq!(results, vec!["matched_v1", "matched_v2", "no_match"]);
        assert_eq!(all.exit_code, 0);
        assert!(render_all(&all).contains("AccurateRip matched_v1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_check_command_compares_a_finished_log_with_an_entry_file() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap();
        let sums = track_sums();
        fs::write(
            dir.join("hit.bin"),
            entry_bytes(&disc_ids(), [(1, 1), (6, sums[1].v1), (1, 3)]),
        )
        .unwrap();
        fs::write(
            dir.join("miss.bin"),
            entry_bytes(&disc_ids(), [(1, 1), (6, 4242), (1, 3)]),
        )
        .unwrap();
        let log = dir.join("track02.rip.json");
        let hit = crate::accuraterip_cmd::run_check(&crate::accuraterip_cmd::CheckArgs {
            log: log.clone(),
            entry: dir.join("hit.bin"),
        })
        .unwrap();
        assert!(hit.contains("matched (v1 checksum, confidence 6)"), "{hit}");
        let miss = crate::accuraterip_cmd::run_check(&crate::accuraterip_cmd::CheckArgs {
            log,
            entry: dir.join("miss.bin"),
        })
        .unwrap();
        assert!(miss.contains("shows nothing either way"), "{miss}");
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- CTDB (offline) ----

    /// The CTDB CRC32 of each of the three simulated tracks: the first leaves out the first
    /// 5880 frames of the disc and the last the last 5880 frames, the middle one is plain.
    fn track_crcs() -> [u32; 3] {
        let crc = |first: bool, last: bool, start: u32, sectors: u32| {
            let mut c = ctdb::TrackCrc::new(first, last);
            c.update(&expected(start, sectors));
            c.finish()
        };
        [
            crc(true, false, 0, 3000),
            crc(false, false, 3000, 1000),
            crc(false, true, 4000, 3000),
        ]
    }

    /// A CTDB answer for the simulated disc: one entry per (confidence, CRC of each track).
    fn response_xml(entries: &[(u32, [u32; 3])]) -> String {
        let mut out = String::from(
            "<?xml version=\"1.0\"?>\n<ctdb xmlns=\"http://db.cuetools.net/ns/mmd-1.0#\">\n",
        );
        for (confidence, crcs) in entries {
            let list: Vec<String> = crcs.iter().map(|c| format!("{c:08x}")).collect();
            out.push_str(&format!(
                "<entry crc32=\"11058cde\" confidence=\"{confidence}\" trackcrcs=\"{}\"/>\n",
                list.join(" ")
            ));
        }
        out.push_str("</ctdb>\n");
        out
    }

    fn with_response(dir: &Path, track: u8, text: &str) -> RipArgs {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join("ctdb.xml");
        fs::write(&path, text).unwrap();
        RipArgs {
            ctdb_response: Some(path),
            ..args(dir, track)
        }
    }

    #[test]
    fn every_rip_records_the_ctdb_id_and_track_crc_without_a_lookup() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &all_args(&dir)).unwrap();
        let crcs = track_crcs();
        let id = ctdb::ctdb_id_from_starts(&[0, 3000, 4000], LEADOUT).unwrap();
        for (i, (track, outcome)) in all.ripped.iter().enumerate() {
            let c = outcome.log.ctdb.as_ref().expect("ctdb block");
            assert_eq!(c.result, "not_looked_up", "track {track}");
            assert_eq!(c.crc32.as_deref(), Some(&*format!("{:08x}", crcs[i])));
            assert_eq!(c.toc_id.as_deref(), Some(id.as_str()));
            assert_eq!(c.response_source, "none");
            let scope = [
                "without the first 5880 frames of the disc",
                "all frames of the track",
                "without the last 5880 frames of the disc",
            ][i];
            assert_eq!(c.crc32_scope.as_deref(), Some(scope), "track {track}");
            let json = log_json(&dir, &format!("track{track:02}.rip.json"));
            assert_eq!(json["schema_version"], "1.3");
            assert_eq!(validate_rip_log_json(&json), Ok(()), "track {track}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_response_with_our_crc_gives_a_ctdb_match_and_database_evidence() {
        let dir = scratch_dir();
        let crcs = track_crcs();
        let text = response_xml(&[(1, [1, 2, 3]), (7, [4, crcs[1], 6])]);
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_response(&dir, 2, &text)).unwrap();

        let c = outcome.log.ctdb.as_ref().unwrap();
        assert_eq!(c.result, "matched");
        assert_eq!(c.confidence, Some(7));
        assert_eq!(c.response_source, "file");
        let ev = &outcome.log.external_verification;
        assert_eq!(ev.evidence.as_str(), "database");
        assert!(ev.value.as_deref().unwrap().contains("CTDB"));
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        assert!(render_outcome(&outcome).contains("CTDB: matched"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_response_without_our_crc_is_no_match_and_changes_nothing_else() {
        let dir = scratch_dir();
        let text = response_xml(&[(7, [1, 2, 3])]);
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(&disc, &CancelToken::new(), &with_response(&dir, 2, &text)).unwrap();
        assert_eq!(outcome.exit_code, 0, "a miss does not make the rip worse");
        assert_eq!(outcome.log.result.status, "secure");
        assert_eq!(outcome.log.ctdb.as_ref().unwrap().result, "no_match");
        assert!(outcome.log.external_verification.value.is_none());
        assert!(render_outcome(&outcome).contains("shows nothing either way"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_response_without_entries_means_the_disc_is_not_in_the_database() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let outcome = rip(
            &disc,
            &CancelToken::new(),
            &with_response(&dir, 2, &response_xml(&[])),
        )
        .unwrap();
        let c = outcome.log.ctdb.as_ref().unwrap();
        assert_eq!(c.result, "disc_not_in_database");
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_response_for_another_disc_or_a_bad_file_stops_the_rip_before_a_sector_is_read() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let wrong_count =
            "<ctdb><entry confidence=\"3\" trackcrcs=\"00000001 00000002\"/></ctdb>".to_string();
        for text in [wrong_count.as_str(), "this is not a ctdb answer"] {
            let err = rip(&disc, &CancelToken::new(), &with_response(&dir, 2, text))
                .err()
                .unwrap();
            assert!(
                matches!(&err, Failure::Usage(m) if m.contains("not a usable CTDB response")),
                "{err}"
            );
        }
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track02.pcm").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_that_did_not_finish_has_no_ctdb_crc_and_says_why() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        disc.cancel_after = Some((39 + 97 + 10, cancel.clone()));
        let outcome = rip(&disc, &cancel, &args(&dir, 2)).unwrap();
        let c = outcome.log.ctdb.as_ref().unwrap();
        assert_eq!(c.result, "not_computed");
        assert!(c.crc32.is_none() && c.reason.as_deref().unwrap().contains("did not finish"));
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_compares_every_track_with_one_ctdb_response() {
        let dir = scratch_dir();
        let crcs = track_crcs();
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("ctdb.xml"),
            response_xml(&[(2, [crcs[0], 0, 5]), (3, [9, crcs[1], 6])]),
        )
        .unwrap();
        let a = RipArgs {
            ctdb_response: Some(dir.join("ctdb.xml")),
            ..all_args(&dir)
        };
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        let results: Vec<&str> = all
            .ripped
            .iter()
            .map(|(_, o)| o.log.ctdb.as_ref().unwrap().result.as_str())
            .collect();
        assert_eq!(results, vec!["matched", "matched", "no_match"]);
        assert_eq!(all.exit_code, 0);
        assert!(render_all(&all).contains("CTDB matched"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ctdb_check_command_compares_a_finished_log_with_a_response() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        rip(&disc, &CancelToken::new(), &args(&dir, 2)).unwrap();
        let crcs = track_crcs();
        fs::write(dir.join("hit.xml"), response_xml(&[(6, [1, crcs[1], 3])])).unwrap();
        fs::write(dir.join("miss.xml"), response_xml(&[(6, [1, 4242, 3])])).unwrap();
        fs::write(dir.join("none.xml"), response_xml(&[])).unwrap();
        let log = dir.join("track02.rip.json");
        let run = |name: &str| {
            crate::ctdb_cmd::run_check(&crate::ctdb_cmd::CheckArgs {
                log: log.clone(),
                response: dir.join(name),
            })
            .unwrap()
        };
        assert!(run("hit.xml").contains("matched (CRC32, confidence 6)"));
        assert!(run("miss.xml").contains("shows nothing either way"));
        assert!(run("none.xml").contains("disc_not_in_database"));
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- CTDB lookup (a fake fetcher: no network in tests) ----

    type Calls = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

    /// A fetcher that records the URLs it is asked for and gives the same answer every time.
    fn recording_fetcher(answer: Result<String, String>) -> (CtdbFetcher, Calls) {
        let calls: Calls = Default::default();
        let seen = calls.clone();
        let fetcher: CtdbFetcher = std::sync::Arc::new(move |url: &str| {
            seen.lock().unwrap().push(url.to_string());
            answer.clone()
        });
        (fetcher, calls)
    }

    fn with_lookup(dir: &Path, track: u8) -> RipArgs {
        RipArgs {
            ctdb_lookup: true,
            ..args(dir, track)
        }
    }

    fn lookup_context(fetcher: CtdbFetcher) -> RipContext {
        RipContext {
            ctdb_fetch: fetcher,
            ..context()
        }
    }

    fn saved_answer(dir: &Path) -> PathBuf {
        let id = ctdb::ctdb_id_from_starts(&[0, 3000, 4000], LEADOUT).unwrap();
        dir.join(format!("ctdb-{id}.xml"))
    }

    #[test]
    fn without_the_flag_no_request_is_made() {
        let dir = scratch_dir();
        let (fetcher, calls) = recording_fetcher(Ok(response_xml(&[])));
        let disc = SimDisc::new(audio_disc());
        let outcome = rip_track(
            &disc,
            &CancelToken::new(),
            &args(&dir, 2),
            lookup_context(fetcher),
        )
        .unwrap();
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!(outcome.log.ctdb.as_ref().unwrap().result, "not_looked_up");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_flag_makes_one_request_for_the_toc_and_records_a_downloaded_match() {
        let dir = scratch_dir();
        let crcs = track_crcs();
        let (fetcher, calls) = recording_fetcher(Ok(response_xml(&[(9, [1, crcs[1], 3])])));
        let disc = SimDisc::new(audio_disc());
        let outcome = rip_track(
            &disc,
            &CancelToken::new(),
            &with_lookup(&dir, 2),
            lookup_context(fetcher),
        )
        .unwrap();

        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0],
            ctdb::lookup_url_from_starts(&[0, 3000, 4000], LEADOUT, false).unwrap()
        );
        let c = outcome.log.ctdb.as_ref().unwrap();
        assert_eq!(c.result, "matched");
        assert_eq!(c.confidence, Some(9));
        assert_eq!(c.response_source, "downloaded");
        assert_eq!(
            outcome.log.external_verification.evidence.as_str(),
            "database"
        );
        // The answer is kept next to the rip, so the check can be repeated offline.
        let saved = fs::read_to_string(saved_answer(&dir)).unwrap();
        assert_eq!(saved, response_xml(&[(9, [1, crcs[1], 3])]));
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        assert!(render_outcome(&outcome).contains("CTDB: matched"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_asks_once_for_the_whole_disc() {
        let dir = scratch_dir();
        let crcs = track_crcs();
        let (fetcher, calls) = recording_fetcher(Ok(response_xml(&[
            (4, [crcs[0], 0, 5]),
            (3, [9, crcs[1], 6]),
        ])));
        let a = RipArgs {
            ctdb_lookup: true,
            ..all_args(&dir)
        };
        let disc = SimDisc::new(audio_disc());
        let all = rip_all(&disc, &CancelToken::new(), &a, lookup_context(fetcher)).unwrap();
        assert_eq!(calls.lock().unwrap().len(), 1, "one request for the disc");
        let results: Vec<(&str, &str)> = all
            .ripped
            .iter()
            .map(|(_, o)| {
                let c = o.log.ctdb.as_ref().unwrap();
                (c.result.as_str(), c.response_source.as_str())
            })
            .collect();
        assert_eq!(
            results,
            vec![
                ("matched", "downloaded"),
                ("matched", "downloaded"),
                ("no_match", "downloaded")
            ]
        );
        assert!(saved_answer(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_request_never_stops_the_rip_and_is_recorded() {
        let dir = scratch_dir();
        let (fetcher, calls) = recording_fetcher(Err("the server timed out".into()));
        let disc = SimDisc::new(audio_disc());
        let outcome = rip_track(
            &disc,
            &CancelToken::new(),
            &with_lookup(&dir, 2),
            lookup_context(fetcher),
        )
        .unwrap();
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(outcome.exit_code, 0);
        assert_eq!(outcome.log.result.status, "secure");
        let c = outcome.log.ctdb.as_ref().unwrap();
        assert_eq!(c.result, "not_looked_up");
        assert_eq!(c.response_source, "none");
        assert!(
            outcome
                .log
                .notes
                .iter()
                .any(|n| n.contains("CTDB lookup failed") && n.contains("timed out")),
            "{:?}",
            outcome.log.notes
        );
        assert!(!saved_answer(&dir).exists());
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unusable_answer_never_stops_the_rip_and_is_not_saved() {
        let dir = scratch_dir();
        let (fetcher, _calls) = recording_fetcher(Ok("<html>not a ctdb answer</html>".into()));
        let disc = SimDisc::new(audio_disc());
        let outcome = rip_track(
            &disc,
            &CancelToken::new(),
            &with_lookup(&dir, 2),
            lookup_context(fetcher),
        )
        .unwrap();
        assert_eq!(outcome.exit_code, 0);
        assert_eq!(outcome.log.ctdb.as_ref().unwrap().result, "not_looked_up");
        assert!(
            outcome
                .log
                .notes
                .iter()
                .any(|n| n.contains("CTDB answer was not usable")),
            "{:?}",
            outcome.log.notes
        );
        assert!(!saved_answer(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_saved_answer_stops_the_run_before_any_request_or_read() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(saved_answer(&dir), "older answer").unwrap();
        let (fetcher, calls) = recording_fetcher(Ok(response_xml(&[])));
        let disc = SimDisc::new(audio_disc());
        let err = rip_track(
            &disc,
            &CancelToken::new(),
            &with_lookup(&dir, 2),
            lookup_context(fetcher),
        )
        .err()
        .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("already exists")),
            "{err}"
        );
        assert!(calls.lock().unwrap().is_empty());
        assert!(disc.reads().is_empty());
        assert_eq!(
            fs::read_to_string(saved_answer(&dir)).unwrap(),
            "older answer"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- Metadata: tags and names ----

    const ALBUM_JSON: &str = r#"{"title":"Album","artist":"Band","date":"1999","genre":"Blues",
        "tracks":[{"number":1,"title":"One"},{"number":2,"title":"Two","artist":"Guest"},
                  {"number":3,"title":"Three"}]}"#;

    fn with_metadata(dir: &Path, track: u8, json: &str) -> RipArgs {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join("album.json");
        fs::write(&path, json).unwrap();
        RipArgs {
            metadata: Some(path),
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..args(dir, track)
        }
    }

    fn album_flac(dir: &Path, name: &str) -> PathBuf {
        dir.join("Band").join("1999 - Album").join(name)
    }

    fn cd_text_of_the_disc() -> drive_discovery::CdText {
        let track =
            |number: u8, title: &str, performer: Option<&str>| drive_discovery::CdTextTrack {
                number,
                title: Some(title.to_string()),
                performer: performer.map(str::to_string),
            };
        drive_discovery::CdText {
            album_title: Some("Album".into()),
            album_artist: Some("Band".into()),
            tracks: vec![
                track(1, "One", None),
                track(2, "Two", Some("Guest")),
                track(3, "Three", None),
            ],
            raw: vec![],
        }
    }

    fn flac_text(path: &Path) -> String {
        String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
    }

    #[test]
    fn a_metadata_file_names_and_tags_the_flac_and_is_recorded() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = with_metadata(&dir, 2, ALBUM_JSON);
        let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();

        let flac = album_flac(&dir, "02 - Two.flac");
        assert!(flac.exists(), "the FLAC is in the album folder");
        assert!(!dir.join("track02.flac").exists());
        // The PCM and the logs stay in the output folder as working files.
        assert!(dir.join("track02.pcm").exists() && dir.join("track02.rip.json").exists());
        let text = flac_text(&flac);
        for tag in [
            "TITLE=Two",
            "ARTIST=Guest",
            "ALBUM=Album",
            "ALBUMARTIST=Band",
            "TRACKNUMBER=2",
            "TRACKTOTAL=3",
            "DATE=1999",
            "GENRE=Blues",
            "no database was consulted",
        ] {
            assert!(text.contains(tag), "the FLAC has no {tag}");
        }
        let log = &outcome.log;
        assert_eq!(
            log.flac.as_ref().unwrap().file,
            "Band/1999 - Album/02 - Two.flac"
        );
        let m = log.metadata.as_ref().unwrap();
        assert_eq!(m.source, "file");
        assert_eq!(m.evidence, "user_supplied");
        assert_eq!(m.layout, "album");
        assert_eq!(
            m.file_sha256.as_deref(),
            Some(metadata::sha256_hex(ALBUM_JSON.as_bytes()).as_str())
        );
        assert_eq!((m.track.number, m.track.title.as_str()), (2, "Two"));
        let json = log_json(&dir, "track02.rip.json");
        assert_eq!(json["schema_version"], "1.5");
        assert_eq!(validate_rip_log_json(&json), Ok(()));
        assert!(render_outcome(&outcome).contains("Metadata:"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_flat_layout_keeps_the_old_name_but_still_tags() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flat_layout: true,
            ..with_metadata(&dir, 2, ALBUM_JSON)
        };
        let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();
        assert!(dir.join("track02.flac").exists());
        assert!(!dir.join("Band").exists());
        assert!(flac_text(&dir.join("track02.flac")).contains("TITLE=Two"));
        assert_eq!(outcome.log.flac.as_ref().unwrap().file, "track02.flac");
        assert_eq!(outcome.log.metadata.as_ref().unwrap().layout, "flat");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cd_text_from_the_disc_names_and_tags_the_same_way_and_says_it_is_advertised() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            cd_text: true,
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..args(&dir, 2)
        };
        let ctx = RipContext {
            cd_text: Some(cd_text_of_the_disc()),
            ..context()
        };
        let outcome = rip_track(&disc, &CancelToken::new(), &a, ctx).unwrap();
        let flac = dir.join("Band").join("Album").join("02 - Two.flac");
        assert!(
            flac.exists(),
            "no date in CD-Text, so no year in the folder"
        );
        assert!(flac_text(&flac).contains("ARTIST=Guest"));
        let m = outcome.log.metadata.as_ref().unwrap();
        assert_eq!(
            (m.source.as_str(), m.evidence.as_str()),
            ("cd-text", "advertised")
        );
        assert!(m.file.is_none() && m.file_sha256.is_none());
        assert_eq!(
            validate_rip_log_json(&log_json(&dir, "track02.rip.json")),
            Ok(())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cd_text_that_is_not_there_stops_the_run_before_any_read() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            cd_text: true,
            ..args(&dir, 2)
        };
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("metadata-template")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track02.pcm").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_metadata_file_stops_the_run_before_any_read() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        // Track 3 has no entry.
        let missing = r#"{"title":"A","artist":"B","tracks":[{"number":1,"title":"x"},{"number":2,"title":"y"}]}"#;
        let err = rip(&disc, &CancelToken::new(), &with_metadata(&dir, 2, missing))
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track 3")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track02.pcm").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_and_cd_text_together_are_refused() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            cd_text: true,
            ..with_metadata(&dir, 2, ALBUM_JSON)
        };
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("cannot be combined")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_album_file_stops_the_run_before_any_read_unless_overwrite() {
        let dir = scratch_dir();
        let target = album_flac(&dir, "02 - Two.flac");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "older file").unwrap();
        let disc = SimDisc::new(audio_disc());
        let a = with_metadata(&dir, 2, ALBUM_JSON);
        let err = rip(&disc, &CancelToken::new(), &a).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("already exists")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert_eq!(fs::read_to_string(&target).unwrap(), "older file");

        let a = RipArgs {
            overwrite: true,
            ..a
        };
        rip(&disc, &CancelToken::new(), &a).unwrap();
        assert_ne!(fs::read(&target).unwrap(), b"older file");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_that_would_be_too_long_stops_the_run_before_any_read() {
        let disc = SimDisc::new(audio_disc());
        let dir = scratch_dir();
        let json_dir = dir.clone();
        let a = with_metadata(&json_dir, 2, ALBUM_JSON);
        let long = RipArgs {
            out_dir: PathBuf::from(format!("E:\\{}", "d".repeat(230))),
            ..a
        };
        let err = rip(&disc, &CancelToken::new(), &long).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("240")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_tags_every_track_and_checks_every_target_before_the_first_read() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            metadata: Some({
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("album.json"), ALBUM_JSON).unwrap();
                dir.join("album.json")
            }),
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            ..all_args(&dir)
        };
        // Track 3's file already exists: nothing is read, not even track 1.
        let blocked = album_flac(&dir, "03 - Three.flac");
        fs::create_dir_all(blocked.parent().unwrap()).unwrap();
        fs::write(&blocked, "older file").unwrap();
        let err = rip_all(&disc, &CancelToken::new(), &a, context())
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("already exists")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert!(!dir.join("track01.pcm").exists());

        fs::remove_file(&blocked).unwrap();
        let all = rip_all(&disc, &CancelToken::new(), &a, context()).unwrap();
        assert_eq!(all.exit_code, 0);
        for (name, title) in [
            ("01 - One.flac", "One"),
            ("02 - Two.flac", "Two"),
            ("03 - Three.flac", "Three"),
        ] {
            assert!(
                flac_text(&album_flac(&dir, name)).contains(&format!("TITLE={title}")),
                "{name}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- CUE sheet ----

    fn all_with_cue(dir: &Path) -> RipArgs {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("album.json"), ALBUM_JSON).unwrap();
        RipArgs {
            metadata: Some(dir.join("album.json")),
            flac: Some(FlacArgs {
                level: 5,
                delete_pcm: false,
            }),
            cue: true,
            ..all_args(dir)
        }
    }

    fn album_folder(dir: &Path) -> PathBuf {
        dir.join("Band").join("1999 - Album")
    }

    #[test]
    fn rip_all_with_cue_writes_a_sheet_beside_the_flac_files_and_records_it_in_the_last_log() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &all_with_cue(&dir)).unwrap();
        assert_eq!(all.exit_code, 0);

        let sheet_path = album_folder(&dir).join("Album.cue");
        let bytes = fs::read(&sheet_path).expect("the sheet is in the album folder");
        assert!(
            !bytes.starts_with(&[0xef, 0xbb, 0xbf]),
            "no byte-order mark"
        );
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\r\n") && !text.replace("\r\n", "").contains('\n'));
        let parsed = cue::parse(&text).unwrap();
        assert_eq!(parsed.tracks.len(), 3);
        let titles: Vec<&str> = parsed
            .tracks
            .iter()
            .filter_map(|t| t.title.as_deref())
            .collect();
        assert_eq!(titles, ["One", "Two", "Three"]);
        let performers: Vec<&str> = parsed
            .tracks
            .iter()
            .filter_map(|t| t.performer.as_deref())
            .collect();
        assert_eq!(performers, ["Band", "Guest", "Band"]);
        for t in &parsed.tracks {
            assert!(album_folder(&dir).join(&t.file).exists(), "{}", t.file);
            assert_eq!(t.indexes, [(1, 0)]);
        }
        let cddb = accuraterip::DiscIds::from_starts(&[0, 3000, 4000], LEADOUT)
            .unwrap()
            .cddb;
        assert_eq!(parsed.rem("DISCID"), Some(format!("{cddb:08X}").as_str()));
        for forbidden in ["INDEX 00", "ISRC ", "CATALOG "] {
            assert!(
                !text.lines().any(|l| l.trim_start().starts_with(forbidden)),
                "{forbidden}"
            );
        }

        // Only the last track's log carries the block, and it describes this very file.
        let last = log_json(&dir, "track03.rip.json");
        assert_eq!(last["schema_version"], "1.6");
        assert_eq!(last["cue"]["file"], "Band/1999 - Album/Album.cue");
        assert_eq!(last["cue"]["sha256"], metadata::sha256_hex(&bytes));
        assert_eq!(last["cue"]["tracks"], 3);
        assert_eq!(validate_rip_log_json(&last), Ok(()));
        assert!(fs::read_to_string(dir.join("track03.rip.md"))
            .unwrap()
            .contains("## CUE sheet"));
        for first in ["track01.rip.json", "track02.rip.json"] {
            let j = log_json(&dir, first);
            assert!(j.get("cue").is_none(), "{first}");
            assert_eq!(j["schema_version"], "1.5");
        }
        assert!(all.ripped[2].1.log.cue.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_the_flat_layout_the_sheet_is_disc_cue_in_the_output_folder() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flat_layout: true,
            ..all_with_cue(&dir)
        };
        rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        let text = fs::read_to_string(dir.join("disc.cue")).unwrap();
        let parsed = cue::parse(&text).unwrap();
        let files: Vec<&str> = parsed.tracks.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["track01.flac", "track02.flac", "track03.flac"]);
        assert_eq!(
            log_json(&dir, "track03.rip.json")["cue"]["file"],
            "disc.cue"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sheet_that_cannot_make_sense_is_refused_before_any_read() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        for (a, expect) in [
            (
                RipArgs {
                    flac: None,
                    ..all_with_cue(&dir)
                },
                "--flac",
            ),
            (
                RipArgs {
                    metadata: None,
                    ..all_with_cue(&dir)
                },
                "--metadata",
            ),
        ] {
            let err = rip_everything(&disc, &CancelToken::new(), &a)
                .err()
                .unwrap();
            assert!(
                matches!(&err, Failure::Usage(m) if m.contains(expect)),
                "{expect}: {err}"
            );
        }
        // A single track has no whole disc to describe.
        let single = RipArgs {
            cue: true,
            ..with_metadata(&dir, 2, ALBUM_JSON)
        };
        let err = rip(&disc, &CancelToken::new(), &single).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("--all")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_sheet_stops_the_run_before_any_read_unless_overwrite() {
        let dir = scratch_dir();
        let a = all_with_cue(&dir);
        let sheet = album_folder(&dir).join("Album.cue");
        fs::create_dir_all(sheet.parent().unwrap()).unwrap();
        fs::write(&sheet, "older sheet").unwrap();
        let disc = SimDisc::new(audio_disc());
        let err = rip_everything(&disc, &CancelToken::new(), &a)
            .err()
            .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("already exists")),
            "{err}"
        );
        assert!(disc.reads().is_empty());
        assert_eq!(fs::read_to_string(&sheet).unwrap(), "older sheet");

        let a = RipArgs {
            overwrite: true,
            ..a
        };
        rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        assert!(fs::read_to_string(&sheet)
            .unwrap()
            .contains("TRACK 03 AUDIO"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_that_did_not_finish_writes_no_sheet_and_says_so() {
        let dir = scratch_dir();
        let cancel = CancelToken::new();
        let mut disc = SimDisc::new(audio_disc());
        disc.cancel_after = Some((2 * 116 + 97 + 39 + 97 + 10, cancel.clone()));
        let all = rip_everything(&disc, &cancel, &all_with_cue(&dir)).unwrap();
        assert_eq!(all.exit_code, 130);
        assert!(!album_folder(&dir).join("Album.cue").exists());
        assert!(all.ripped.iter().all(|(_, o)| o.log.cue.is_none()));
        assert!(
            render_all(&all).contains("No CUE sheet was written"),
            "{}",
            render_all(&all)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn png_bytes() -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&64u32.to_be_bytes());
        b.extend_from_slice(&48u32.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(b"IEND");
        b.extend_from_slice(&[0, 0, 0, 0]);
        b
    }

    fn flac_args() -> Option<FlacArgs> {
        Some(FlacArgs {
            level: 5,
            delete_pcm: false,
        })
    }

    #[test]
    fn a_cover_is_stored_in_the_flac_file_and_recorded_in_the_log() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        let image = png_bytes();
        let cover = dir.join("cover.png");
        fs::write(&cover, &image).unwrap();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: flac_args(),
            cover: Some(cover),
            ..args(&dir, 2)
        };
        let outcome = rip(&disc, &CancelToken::new(), &a).unwrap();
        let flac = fs::read(dir.join("track02.flac")).unwrap();
        assert!(flac.windows(image.len()).any(|w| w == image.as_slice()));
        let log = log_json(&dir, "track02.rip.json");
        assert_eq!(log["schema_version"], "1.7");
        assert_eq!(log["cover"]["embedded"], true);
        assert_eq!(log["cover"]["source"], "user_supplied_file");
        assert_eq!(log["cover"]["width"], 64);
        assert_eq!(log["flac"]["decode_back"], "passed");
        assert_eq!(secure_rip::validate_rip_log_json(&log), Ok(()));
        let text = render_outcome(&outcome);
        assert!(text.contains("Cover picture:"), "{text}");
        assert!(text.contains("decoration"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_cover_nothing_about_pictures_is_written() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            flac: flac_args(),
            ..args(&dir, 2)
        };
        rip(&disc, &CancelToken::new(), &a).unwrap();
        let log = log_json(&dir, "track02.rip.json");
        assert!(log.get("cover").is_none());
        assert_ne!(log["schema_version"], "1.7");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_cover_or_no_flac_stops_the_rip_before_any_sector_is_read() {
        let dir = scratch_dir();
        fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("cover.png");
        fs::write(&bad, b"this is not a picture").unwrap();
        let good = dir.join("good.png");
        fs::write(&good, png_bytes()).unwrap();
        for (cover, flac) in [(bad, flac_args()), (good, None)] {
            let disc = SimDisc::new(audio_disc());
            let a = RipArgs {
                flac,
                cover: Some(cover),
                ..args(&dir, 2)
            };
            match rip(&disc, &CancelToken::new(), &a) {
                Err(Failure::Usage(_)) => {}
                _ => panic!("expected a usage error"),
            }
            assert!(disc.reads().is_empty(), "a sector was read");
            assert!(!dir.join("track02.pcm").exists());
            assert!(!dir.join("track02.pcm.partial").exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- sub-channel scan ----

    /// A scan of the simulated disc (tracks at 0, 3000, 4000; lead-out 7000): a pre-gap of 100
    /// sectors before track 2 and 50 before track 3, an ISRC on track 2 and a catalogue number.
    fn write_scan(dir: &Path, leadout: u32) -> PathBuf {
        use subchannel::{
            DiscLayout, Found, Pregap, Scan, ScanFile, ScanSource, TrackScan, TrackStart,
        };
        let layout = DiscLayout {
            tracks: vec![
                TrackStart { number: 1, lba: 0 },
                TrackStart {
                    number: 2,
                    lba: 3000,
                },
                TrackStart {
                    number: 3,
                    lba: 4000,
                },
            ],
            leadout,
        };
        let scan = Scan {
            tracks: vec![
                TrackScan {
                    number: 1,
                    pregap: Pregap::None,
                    isrc: Found::Absent,
                },
                TrackScan {
                    number: 2,
                    pregap: Pregap::Starts(2900),
                    isrc: Found::Present {
                        value: "USRC17607839".into(),
                        frames: 3,
                    },
                },
                TrackScan {
                    number: 3,
                    pregap: Pregap::Starts(3950),
                    isrc: Found::Absent,
                },
            ],
            mcn: Found::Present {
                value: "5901234123457".into(),
                frames: 4,
            },
            reads: 10,
        };
        let source = ScanSource {
            tool_name: "discovery".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-04T07:00:00Z".into(),
            drive_vendor: "SIM".into(),
            drive_product: "DISC".into(),
            drive_revision: "0".into(),
            layout: "sub_only".into(),
        };
        let path = dir.join("scan.json");
        fs::write(&path, ScanFile::new(&scan, &layout, &source).to_json()).unwrap();
        path
    }

    #[test]
    fn rip_all_with_a_scan_tags_the_isrc_and_writes_catalog_and_pre_gap_comments_but_no_index_00() {
        let dir = scratch_dir();
        let a = RipArgs {
            subchannel: None,
            ..all_with_cue(&dir)
        };
        let scan = write_scan(&dir, LEADOUT);
        let a = RipArgs {
            subchannel: Some(scan.clone()),
            ..a
        };
        let disc = SimDisc::new(audio_disc());
        let all = rip_everything(&disc, &CancelToken::new(), &a).unwrap();
        assert_eq!(all.exit_code, 0);

        let sheet = fs::read_to_string(album_folder(&dir).join("Album.cue")).unwrap();
        // Track 2's pre-gap starts 2900 sectors into track 1's file, track 3's 950 into track 2's.
        // foobar2000 rejects an INDEX 00 in another file than its INDEX 01, so the default sheet
        // keeps the pre-gaps as comments.
        assert!(
            sheet
                .lines()
                .all(|l| !l.trim_start().starts_with("INDEX 00")),
            "{sheet}"
        );
        assert!(
            sheet.contains("    REM PREGAP 00:38:50 into the previous file"),
            "{sheet}"
        );
        assert!(
            sheet.contains("    REM PREGAP 00:12:50 into the previous file"),
            "{sheet}"
        );
        assert!(sheet.contains("CATALOG 5901234123457\r\n"), "{sheet}");
        assert!(sheet.contains("    ISRC USRC17607839\r\n"), "{sheet}");
        let parsed = cue::parse(&sheet).unwrap();
        assert_eq!(parsed.tracks[1].indexes, [(1, 0)]);
        assert_eq!(parsed.tracks[2].indexes, [(1, 0)]);
        assert_eq!(parsed.catalog.as_deref(), Some("5901234123457"));

        // Only track 2 has an ISRC to tag.
        let flac_of = |n: u8| {
            let name = format!("0{n} - ");
            let entry = fs::read_dir(album_folder(&dir))
                .unwrap()
                .map(|e| e.unwrap().path())
                .find(|p| {
                    p.file_name()
                        .is_some_and(|f| f.to_string_lossy().starts_with(&name))
                        && p.extension().is_some_and(|e| e == "flac")
                })
                .unwrap();
            String::from_utf8_lossy(&fs::read(entry).unwrap()).into_owned()
        };
        assert!(flac_of(2).contains("ISRC=USRC17607839"));
        assert!(!flac_of(1).contains("ISRC="));
        assert!(!flac_of(3).contains("ISRC="));

        for n in 1..=3u8 {
            let log = log_json(&dir, &format!("track0{n}.rip.json"));
            assert_eq!(log["schema_version"], "1.8", "track {n}");
            assert_eq!(log["subchannel"]["mcn"], "5901234123457");
            assert_eq!(
                log["subchannel"]["evidence"],
                "advertised_by_disc_crc_checked"
            );
            assert_eq!(secure_rip::validate_rip_log_json(&log), Ok(()), "track {n}");
        }
        let two = log_json(&dir, "track02.rip.json");
        assert_eq!(two["subchannel"]["isrc"], "USRC17607839");
        assert_eq!(two["subchannel"]["pregap_start_lba"], 2900);
        assert_eq!(two["subchannel"]["pregap_sectors"], 100);
        let last = log_json(&dir, "track03.rip.json");
        assert_eq!(last["cue"]["index_00"], false);
        assert_eq!(last["cue"]["isrc"], true);
        assert_eq!(last["cue"]["catalog"], true);
        assert!(all
            .cue_note
            .as_deref()
            .unwrap_or("")
            .contains("ISRC, CATALOG, PREGAP comments"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scan_of_another_disc_or_a_bad_setup_stops_the_run_before_any_read() {
        let dir = scratch_dir();
        let base = all_with_cue(&dir);
        // The lead-out differs: a scan of a different disc.
        let wrong = write_scan(&dir, LEADOUT + 1);
        let disc = SimDisc::new(audio_disc());
        let a = RipArgs {
            subchannel: Some(wrong),
            ..base.clone()
        };
        match rip_everything(&disc, &CancelToken::new(), &a) {
            Err(Failure::Usage(m)) => assert!(m.contains("different disc"), "{m}"),
            _ => panic!("expected a usage error"),
        }
        assert!(disc.reads().is_empty());
        // Not a scan at all.
        fs::write(dir.join("junk.json"), "{}").unwrap();
        let a = RipArgs {
            subchannel: Some(dir.join("junk.json")),
            ..base.clone()
        };
        assert!(matches!(
            rip_everything(&disc, &CancelToken::new(), &a),
            Err(Failure::Usage(_))
        ));
        // A scan without --flac.
        let a = RipArgs {
            subchannel: Some(write_scan(&dir, LEADOUT)),
            flac: None,
            cue: false,
            ..base
        };
        match rip_everything(&disc, &CancelToken::new(), &a) {
            Err(Failure::Usage(m)) => assert!(m.contains("--flac"), "{m}"),
            _ => panic!("expected a usage error"),
        }
        assert!(disc.reads().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- events ----

    #[test]
    fn a_rip_reports_its_progress_as_events_in_order() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let (sink, events) = crate::events::collecting_sink();
        let context = RipContext {
            events: sink,
            ..context()
        };
        let a = RipArgs {
            flac: flac_args(),
            ..args(&dir, 2)
        };
        let out = rip_track(&disc, &CancelToken::new(), &a, context).unwrap();
        assert_eq!(out.exit_code, 0);

        let got = events.lock().unwrap().clone();
        assert_eq!(
            got.first(),
            Some(&Event::TrackStart {
                track: 2,
                first_lba: 3000,
                last_lba: 3999,
                sectors: 1000
            }),
            "{got:?}"
        );
        assert_eq!(got.last(), Some(&Event::Encoding { track: 2 }), "{got:?}");
        for pass in [1u8, 2] {
            let done: Vec<u32> = got
                .iter()
                .filter_map(|e| match e {
                    Event::Pass {
                        track: 2,
                        pass: p,
                        done,
                        total: 1000,
                    } if *p == pass => Some(*done),
                    _ => None,
                })
                .collect();
            assert!(!done.is_empty(), "pass {pass} reported nothing");
            assert!(done.windows(2).all(|w| w[0] <= w[1]), "{done:?}");
            assert_eq!(
                done.last(),
                Some(&1000),
                "pass {pass} did not reach the end"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_sector_is_reported_as_a_retry_event() {
        let dir = scratch_dir();
        let mut disc = SimDisc::new(audio_disc());
        disc.bad.insert(3500);
        let (sink, events) = crate::events::collecting_sink();
        let context = RipContext {
            events: sink,
            ..context()
        };
        let _ = rip_track(&disc, &CancelToken::new(), &args(&dir, 2), context).unwrap();
        let got = events.lock().unwrap().clone();
        assert!(
            got.iter()
                .any(|e| matches!(e, Event::Retry { track: 2, .. })),
            "{got:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rip_all_reports_each_track_when_it_is_done() {
        let dir = scratch_dir();
        let disc = SimDisc::new(audio_disc());
        let (sink, events) = crate::events::collecting_sink();
        let context = RipContext {
            events: sink,
            ..context()
        };
        let all = rip_all(&disc, &CancelToken::new(), &args(&dir, 0), context).unwrap();
        assert_eq!(all.exit_code, 0);
        let done: Vec<(u8, String)> = events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                Event::TrackDone { track, status } => Some((*track, status.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            done,
            vec![
                (1, "secure".to_string()),
                (2, "secure".to_string()),
                (3, "secure".to_string())
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
