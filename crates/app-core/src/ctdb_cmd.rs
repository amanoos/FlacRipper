//! The offline CTDB commands: `ctdb-id` and `ctdb-check`, and the record that `rip` stores in its
//! log. Nothing here uses the network.

use std::fs;
use std::path::{Path, PathBuf};

use ctdb::{compare_track, ctdb_id, lookup_url, parse_response, Response, TrackResult};
use drive_discovery::{probe_toc, Toc};
use mmc_transport::{CancelToken, SptiTransport};
use secure_rip::{ctdb_meaning, CtdbRecord};
use serde_json::Value;

use crate::read_test::Failure;

fn hex8(v: u32) -> String {
    format!("{v:08x}")
}

/// How many audio tracks the disc has.
pub fn audio_track_count(toc: &Toc) -> usize {
    toc.audio_tracks().count()
}

/// Read and parse a saved CTDB response for a disc of `audio_tracks` audio tracks. A response
/// that does not fit the disc is a mistake, not a "no match": `rip` refuses it before any sector
/// is read.
pub fn load_response(path: &Path, audio_tracks: usize) -> Result<Response, Failure> {
    let text = fs::read_to_string(path)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
    parse_response(&text, audio_tracks).map_err(|e| {
        Failure::Usage(format!(
            "{} is not a usable CTDB response for a disc of {audio_tracks} audio tracks: {e}",
            path.display()
        ))
    })
}

fn not_computed(
    toc_id: Option<String>,
    lookup_url: Option<String>,
    reason: String,
    offset_samples: i32,
) -> CtdbRecord {
    CtdbRecord {
        toc_id,
        lookup_url,
        crc32: None,
        crc32_scope: None,
        result: "not_computed".to_string(),
        confidence: None,
        response_source: "none".to_string(),
        reason: Some(reason),
        offset_samples,
        meaning: ctdb_meaning().to_string(),
    }
}

/// The record `rip` stores: the ID and lookup URL from the TOC, the track's CRC32 (or why there
/// is none), and the comparison when a saved response was given.
pub fn build_record(
    toc: &Toc,
    track: u8,
    offset_samples: i32,
    crc: Result<(u32, String), String>,
    response: Option<&Response>,
    response_source: &str,
) -> CtdbRecord {
    let (id, url) = match (ctdb_id(toc), lookup_url(toc, false)) {
        (Ok(id), Ok(url)) => (id, url),
        (Err(e), _) | (_, Err(e)) => {
            return not_computed(None, None, e.to_string(), offset_samples);
        }
    };
    let (ours, scope) = match crc {
        Ok(found) => found,
        Err(why) => return not_computed(Some(id), Some(url), why, offset_samples),
    };
    let mut record = CtdbRecord {
        toc_id: Some(id),
        lookup_url: Some(url),
        crc32: Some(hex8(ours)),
        crc32_scope: Some(scope),
        result: "not_looked_up".to_string(),
        confidence: None,
        response_source: "none".to_string(),
        reason: None,
        offset_samples,
        meaning: ctdb_meaning().to_string(),
    };
    let Some(response) = response else {
        return record;
    };
    match compare_track(response, usize::from(track), ours) {
        Ok(TrackResult::Matched { confidence }) => {
            record.result = "matched".to_string();
            record.confidence = Some(confidence);
        }
        Ok(TrackResult::NoMatch) => record.result = "no_match".to_string(),
        Ok(TrackResult::DiscNotInDatabase) => record.result = "disc_not_in_database".to_string(),
        Err(e) => {
            return not_computed(
                record.toc_id,
                record.lookup_url,
                e.to_string(),
                offset_samples,
            )
        }
    }
    record.response_source = response_source.to_string();
    record
}

/// The terminal line for a finished rip.
pub fn terminal_line(c: &CtdbRecord) -> String {
    let crc = c.crc32.as_deref().unwrap_or("none");
    match c.result.as_str() {
        "not_looked_up" => format!("CTDB CRC32 {crc}; no database response was consulted.\n"),
        "not_computed" => format!(
            "CTDB: not computed ({}).\n",
            c.reason.as_deref().unwrap_or("no reason given")
        ),
        "matched" => format!(
            "CTDB: matched (CRC32 {crc}, confidence {}).\n",
            c.confidence.unwrap_or(0)
        ),
        other => format!("CTDB: {other} (CRC32 {crc}). This shows nothing either way.\n"),
    }
}

// ---- ctdb-id ----

pub fn render_ids(id: &str, url: &str) -> String {
    format!("CTDB ID: {id}\nLookup URL: {url}\nNo network request was made.\n")
}

pub fn run_ids(drive: char) -> Result<(), Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let info = probe_toc(&transport, &CancelToken::new());
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    let id = ctdb_id(&toc).map_err(|e| Failure::Device(e.to_string()))?;
    let url = lookup_url(&toc, false).map_err(|e| Failure::Device(e.to_string()))?;
    print!("{}", render_ids(&id, &url));
    Ok(())
}

// ---- ctdb-crc ----

/// The CTDB whole-disc CRC32 of FLAC track files given in disc order.
pub fn run_disc_crc(files: &[PathBuf]) -> Result<String, Failure> {
    let mut disc = ctdb::DiscCrc::new();
    for path in files {
        let pcm = flac_output::decode_pcm(path)
            .map_err(|e| Failure::Usage(format!("{}: {e}", path.display())))?;
        disc.update(&pcm);
    }
    Ok(format!(
        "Whole-disc CRC32 (the CTDB rule: the first and last {} frames are left out): {:08x}\n\
         Over {} frames from {} track file(s), in the order given. It can only match a database \
         entry if these are all the disc's audio tracks, in disc order, at the entry's alignment.\n",
        ctdb::DISC_SKIP_FRAMES,
        disc.finish(),
        disc.frames(),
        files.len()
    ))
}

// ---- ctdb-check ----

pub struct CheckArgs {
    pub log: PathBuf,
    pub response: PathBuf,
}

/// The number of audio tracks a lookup URL describes: its `toc=` list holds every track start and
/// the lead-out.
fn tracks_in_url(url: &str) -> Option<usize> {
    let list = url.split("toc=").nth(1)?;
    let entries = list.split(':').count();
    entries.checked_sub(1).filter(|n| *n > 0)
}

/// Compare a finished rip's recorded CRC32 with a saved response. Reads files only.
pub fn run_check(args: &CheckArgs) -> Result<String, Failure> {
    let text = fs::read_to_string(&args.log)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", args.log.display())))?;
    let log: Value = serde_json::from_str(&text)
        .map_err(|e| Failure::Usage(format!("{} is not a rip log: {e}", args.log.display())))?;
    let block = &log["ctdb"];
    if block.is_null() {
        return Err(Failure::Usage(
            "this rip log has no ctdb block (it was made before schema 1.3)".into(),
        ));
    }
    let (Some(crc_text), Some(url)) = (block["crc32"].as_str(), block["lookup_url"].as_str())
    else {
        return Err(Failure::Usage(format!(
            "this rip has no CRC to compare: {}",
            block["reason"].as_str().unwrap_or("not computed")
        )));
    };
    let crc = u32::from_str_radix(crc_text, 16)
        .map_err(|_| Failure::Usage("the rip log has no usable CRC32".into()))?;
    let track = log["track"]["number"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| Failure::Usage("the rip log has no track number".into()))?;
    let count = tracks_in_url(url)
        .ok_or_else(|| Failure::Usage("the rip log has no usable lookup URL".into()))?;
    let response = load_response(&args.response, count)?;
    let offset = block["offset_samples"].as_i64().unwrap_or(0);
    let result = compare_track(&response, track, crc)
        .map_err(|e| Failure::Usage(format!("cannot compare: {e}")))?;
    Ok(match result {
        TrackResult::Matched { confidence } => format!(
            "Track {track}: CTDB matched (CRC32, confidence {confidence}). Other people's rips of \
             this disc produced the same CRC32 at offset {offset}; this is a database result, \
             not a check of this tool's reads.\n"
        ),
        TrackResult::NoMatch => format!(
            "Track {track}: CTDB no_match (CRC32 {crc_text}). This shows nothing either way: the \
             pressing or the alignment may differ.\n"
        ),
        TrackResult::DiscNotInDatabase => {
            format!("Track {track}: CTDB disc_not_in_database. This shows nothing either way.\n")
        }
    })
}
