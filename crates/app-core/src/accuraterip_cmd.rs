//! The offline AccurateRip commands: `accuraterip-ids`, `checksum` and `check`, and the record
//! that `rip` stores in its log. Nothing here uses the network.

use std::fs;
use std::path::{Path, PathBuf};

use accuraterip::{
    checksum, compare_track, CompareError, DatabaseEntry, DiscIds, TrackChecksum, TrackPosition,
    TrackResult,
};
use drive_discovery::{probe_toc, Toc};
use mmc_transport::{CancelToken, SptiTransport};
use secure_rip::{accuraterip_meaning, AccurateRipChecksum, AccurateRipDisc, AccurateRipRecord};
use serde_json::Value;

use crate::read_test::Failure;

fn hex8(v: u32) -> String {
    format!("{v:08x}")
}

/// Where `track` sits among the disc's audio tracks, for the first/last-track rules.
pub fn position_in(toc: &Toc, track: u8) -> TrackPosition {
    let last_audio = toc.audio_tracks().map(|t| t.number).max().unwrap_or(0);
    TrackPosition::of(track, last_audio)
}

fn disc_record(ids: &DiscIds) -> AccurateRipDisc {
    AccurateRipDisc {
        track_count: ids.track_count,
        id1: hex8(ids.id1),
        id2: hex8(ids.id2),
        cddb: hex8(ids.cddb),
        file_name: ids.file_name(),
    }
}

fn not_computed(
    disc: Option<AccurateRipDisc>,
    reason: String,
    offset_samples: i32,
) -> AccurateRipRecord {
    AccurateRipRecord {
        disc,
        checksum: None,
        result: "not_computed".to_string(),
        v1_confidence: None,
        v2_confidence: None,
        entry_source: "none".to_string(),
        reason: Some(reason),
        offset_samples,
        meaning: accuraterip_meaning().to_string(),
    }
}

/// The record `rip` stores: IDs from the TOC, the track's checksums (or why there are none), and
/// the comparison when a saved database entry was given.
pub fn build_record(
    toc: &Toc,
    track: u8,
    offset_samples: i32,
    checksum: Result<TrackChecksum, String>,
    entry: Option<&DatabaseEntry>,
) -> AccurateRipRecord {
    let ids = match DiscIds::from_toc(toc) {
        Ok(ids) => ids,
        Err(e) => return not_computed(None, e.to_string(), offset_samples),
    };
    let disc = disc_record(&ids);
    let ours = match checksum {
        Ok(c) => c,
        Err(why) => return not_computed(Some(disc), why, offset_samples),
    };
    let mut record = AccurateRipRecord {
        disc: Some(disc),
        checksum: Some(AccurateRipChecksum {
            v1: hex8(ours.v1),
            v2: hex8(ours.v2),
        }),
        result: "not_looked_up".to_string(),
        v1_confidence: None,
        v2_confidence: None,
        entry_source: "none".to_string(),
        reason: None,
        offset_samples,
        meaning: accuraterip_meaning().to_string(),
    };
    let Some(entry) = entry else {
        return record;
    };
    record.entry_source = "file".to_string();
    match compare_track(entry, &ids, track, ours) {
        Ok(TrackResult::Matched {
            v1_confidence,
            v2_confidence,
        }) => {
            record.result = match (v1_confidence, v2_confidence) {
                (Some(_), Some(_)) => "matched_v1_and_v2",
                (Some(_), None) => "matched_v1",
                _ => "matched_v2",
            }
            .to_string();
            record.v1_confidence = v1_confidence;
            record.v2_confidence = v2_confidence;
        }
        Ok(TrackResult::NoMatch) => record.result = "no_match".to_string(),
        Err(CompareError::DiscNotInEntry) => record.result = "disc_not_in_database".to_string(),
        Err(e @ CompareError::TrackOutOfRange { .. }) => {
            return not_computed(record.disc, e.to_string(), offset_samples)
        }
    }
    record
}

/// Read and parse a saved database entry file.
pub fn load_entry(path: &Path) -> Result<DatabaseEntry, Failure> {
    let bytes = fs::read(path)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
    DatabaseEntry::parse(&bytes)
        .map_err(|e| Failure::Usage(format!("{} is not a database entry: {e}", path.display())))
}

/// An entry file for another disc is a mistake, not a "no match": refuse it before any sector
/// is read.
pub fn require_entry_for(entry: &DatabaseEntry, toc: &Toc, path: &Path) -> Result<(), Failure> {
    let ids = DiscIds::from_toc(toc)
        .map_err(|e| Failure::Usage(format!("cannot compare with {}: {e}", path.display())))?;
    if entry.chunks.iter().any(|c| c.ids == ids) {
        Ok(())
    } else {
        Err(Failure::Usage(format!(
            "{} is not the entry for this disc (this disc is {ids}, file name {})",
            path.display(),
            ids.file_name()
        )))
    }
}

// ---- accuraterip-ids ----

pub fn render_ids(ids: &DiscIds) -> String {
    format!(
        "Disc IDs: {ids}\n  id1  {:08x}\n  id2  {:08x}\n  CDDB {:08x}\nDatabase file: {}\n\
         Path on the server: {}\nNo network request was made.\n",
        ids.id1,
        ids.id2,
        ids.cddb,
        ids.file_name(),
        ids.relative_path()
    )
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
    let ids = DiscIds::from_toc(&toc).map_err(|e| Failure::Device(e.to_string()))?;
    print!("{}", render_ids(&ids));
    Ok(())
}

// ---- checksum ----

/// Where the audio of the track comes from.
pub enum Audio {
    Pcm(PathBuf),
    Flac(PathBuf),
}

pub struct ChecksumArgs {
    pub audio: Audio,
    pub track: u8,
    /// How many audio tracks the disc has.
    pub of: u8,
}

pub fn render_checksum(c: &TrackChecksum, crc32: u32, track: u8, of: u8) -> String {
    format!(
        "Track {track} of {of}: v1 {:08x}, v2 {:08x}, crc32 {crc32:08x}\n",
        c.v1, c.v2
    )
}

pub fn run_checksum(args: &ChecksumArgs) -> Result<TrackChecksum, Failure> {
    if args.track == 0 || args.track > args.of {
        return Err(Failure::Usage(format!(
            "track {} is not on a disc of {} audio tracks",
            args.track, args.of
        )));
    }
    let (path, pcm) = match &args.audio {
        Audio::Pcm(path) => (
            path,
            fs::read(path)
                .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?,
        ),
        Audio::Flac(path) => (
            path,
            flac_output::decode_pcm(path)
                .map_err(|e| Failure::Usage(format!("{}: {e}", path.display())))?,
        ),
    };
    let c = checksum(TrackPosition::of(args.track, args.of), &pcm)
        .map_err(|e| Failure::Usage(format!("{}: {e}", path.display())))?;
    print!(
        "{}",
        render_checksum(&c, ctdb::crc32(&pcm), args.track, args.of)
    );
    Ok(c)
}

// ---- check ----

pub struct CheckArgs {
    pub log: PathBuf,
    pub entry: PathBuf,
}

fn hex_field(v: &Value, what: &str) -> Result<u32, Failure> {
    v.as_str()
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .ok_or_else(|| Failure::Usage(format!("the rip log has no usable {what}")))
}

/// Compare a finished rip's recorded checksums with a saved database entry. Reads only.
pub fn run_check(args: &CheckArgs) -> Result<String, Failure> {
    let text = fs::read_to_string(&args.log)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", args.log.display())))?;
    let log: Value = serde_json::from_str(&text)
        .map_err(|e| Failure::Usage(format!("{} is not a rip log: {e}", args.log.display())))?;
    let ar = &log["accuraterip"];
    if ar.is_null() {
        return Err(Failure::Usage(
            "this rip log has no accuraterip block (it was made before schema 1.2)".into(),
        ));
    }
    let disc = &ar["disc"];
    let checksum_block = &ar["checksum"];
    if disc.is_null() || checksum_block.is_null() {
        return Err(Failure::Usage(format!(
            "this rip has no checksum to compare: {}",
            ar["reason"].as_str().unwrap_or("not computed")
        )));
    }
    let ids = DiscIds {
        track_count: disc["track_count"]
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| Failure::Usage("the rip log has no usable track count".into()))?,
        id1: hex_field(&disc["id1"], "id1")?,
        id2: hex_field(&disc["id2"], "id2")?,
        cddb: hex_field(&disc["cddb"], "CDDB id")?,
    };
    let ours = TrackChecksum {
        v1: hex_field(&checksum_block["v1"], "v1 checksum")?,
        v2: hex_field(&checksum_block["v2"], "v2 checksum")?,
    };
    let track = log["track"]["number"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| Failure::Usage("the rip log has no usable track number".into()))?;
    let entry = load_entry(&args.entry)?;
    let outcome = match compare_track(&entry, &ids, track, ours) {
        Ok(TrackResult::Matched {
            v1_confidence,
            v2_confidence,
        }) => {
            let mut parts = Vec::new();
            if let Some(c) = v1_confidence {
                parts.push(format!("v1 checksum, confidence {c}"));
            }
            if let Some(c) = v2_confidence {
                parts.push(format!("v2 checksum, confidence {c}"));
            }
            format!("matched ({})", parts.join("; "))
        }
        Ok(TrackResult::NoMatch) => "no match: the disc is in the entry, but no submission has \
            this track's checksum. This shows nothing either way."
            .to_string(),
        Err(CompareError::DiscNotInEntry) => {
            return Err(Failure::Usage(format!(
                "{} is not the entry for this disc (file name should be {})",
                args.entry.display(),
                ids.file_name()
            )))
        }
        Err(e) => return Err(Failure::Usage(e.to_string())),
    };
    let offset = log["offset"]["samples"].as_i64().unwrap_or(0);
    let out = format!(
        "Track {track}, offset {offset} samples: {outcome}\n{}\n",
        accuraterip_meaning()
    );
    print!("{out}");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use drive_discovery::TocTrack;

    use super::*;

    fn track(number: u8, lba: u32, audio: bool) -> TocTrack {
        TocTrack {
            number,
            adr: 1,
            control: if audio { 0 } else { 4 },
            lba_start: lba,
            length_sectors: None,
            is_audio: audio,
            pre_emphasis: false,
            copy_permitted: false,
            four_channel: false,
        }
    }

    fn toc(tracks: Vec<TocTrack>) -> Toc {
        Toc {
            first_track: 1,
            last_track: tracks.len() as u8,
            tracks,
            leadout_lba: Some(7000),
            complete: true,
            raw: vec![],
        }
    }

    fn three_tracks() -> Toc {
        toc(vec![
            track(1, 0, true),
            track(2, 3000, true),
            track(3, 4000, true),
        ])
    }

    fn entry_with(toc: &Toc, tracks: &[(u8, u32)]) -> DatabaseEntry {
        let ids = DiscIds::from_toc(toc).unwrap();
        let mut bytes = vec![ids.track_count];
        bytes.extend(ids.id1.to_le_bytes());
        bytes.extend(ids.id2.to_le_bytes());
        bytes.extend(ids.cddb.to_le_bytes());
        for &(confidence, crc) in tracks {
            bytes.push(confidence);
            bytes.extend(crc.to_le_bytes());
            bytes.extend(0u32.to_le_bytes());
        }
        DatabaseEntry::parse(&bytes).unwrap()
    }

    const OURS: TrackChecksum = TrackChecksum { v1: 11, v2: 22 };

    #[test]
    fn without_an_entry_the_record_has_checksums_and_was_not_looked_up() {
        let r = build_record(&three_tracks(), 2, 0, Ok(OURS), None);
        assert_eq!(r.result, "not_looked_up");
        assert_eq!(r.entry_source, "none");
        let c = r.checksum.unwrap();
        assert_eq!((c.v1.as_str(), c.v2.as_str()), ("0000000b", "00000016"));
        assert!(r.disc.unwrap().file_name.starts_with("dBAR-003-"));
    }

    #[test]
    fn an_entry_with_our_checksum_matches_that_version() {
        let t = three_tracks();
        let e = entry_with(&t, &[(1, 1), (9, 22), (1, 3)]);
        let r = build_record(&t, 2, 6, Ok(OURS), Some(&e));
        assert_eq!(r.result, "matched_v2");
        assert_eq!((r.v1_confidence, r.v2_confidence), (None, Some(9)));
        assert_eq!(r.entry_source, "file");
        assert_eq!(r.offset_samples, 6);
    }

    #[test]
    fn an_entry_without_our_checksum_is_no_match() {
        let t = three_tracks();
        let e = entry_with(&t, &[(1, 1), (9, 99), (1, 3)]);
        assert_eq!(
            build_record(&t, 2, 0, Ok(OURS), Some(&e)).result,
            "no_match"
        );
    }

    #[test]
    fn a_missing_checksum_or_unusable_toc_is_not_computed_with_a_reason() {
        let r = build_record(
            &three_tracks(),
            2,
            0,
            Err("the run did not finish".into()),
            None,
        );
        assert_eq!(r.result, "not_computed");
        assert!(r.checksum.is_none() && r.disc.is_some());
        assert_eq!(r.reason.as_deref(), Some("the run did not finish"));

        let data_first = toc(vec![track(1, 0, false), track(2, 3000, true)]);
        let r = build_record(&data_first, 2, 0, Ok(OURS), None);
        assert_eq!(r.result, "not_computed");
        assert!(r.disc.is_none() && r.reason.is_some());
    }

    #[test]
    fn an_entry_for_another_disc_is_refused_up_front() {
        let t = three_tracks();
        let other = toc(vec![
            track(1, 0, true),
            track(2, 3100, true),
            track(3, 4000, true),
        ]);
        let e = entry_with(&other, &[(1, 1), (1, 2), (1, 3)]);
        assert!(require_entry_for(&e, &t, Path::new("x.bin")).is_err());
        let good = entry_with(&t, &[(1, 1), (1, 2), (1, 3)]);
        assert!(require_entry_for(&good, &t, Path::new("x.bin")).is_ok());
    }

    #[test]
    fn the_first_and_last_audio_tracks_are_found_even_with_a_trailing_data_track() {
        let t = toc(vec![
            track(1, 0, true),
            track(2, 3000, true),
            track(3, 5000, false),
        ]);
        let first = position_in(&t, 1);
        let last = position_in(&t, 2);
        assert!(first.is_first && !first.is_last);
        assert!(last.is_last && !last.is_first);
    }

    #[test]
    fn the_ids_text_names_the_file_and_says_no_request_was_made() {
        let ids = DiscIds::from_toc(&three_tracks()).unwrap();
        let text = render_ids(&ids);
        assert!(text.contains(&ids.file_name()) && text.contains("No network request"));
    }
}
