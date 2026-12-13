//! The CUE sheet for the FLAC files a run wrote: planning it from the table of contents and the
//! album metadata, writing it beside the files, and the `cue` command for files already ripped.
//! Nothing here uses the network.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use cue::{Sheet, SheetTrack};
use drive_discovery::{probe_toc, Toc};
use metadata::{check_path_length, fitted_file_name, flac_relative_path, flat_flac_name, Album};
use mmc_transport::{CancelToken, SptiTransport};
use secure_rip::CueRecord;

use crate::metadata_cmd::{audio_tracks_of, load_album};
use crate::read_test::Failure;
use crate::subchannel_cmd::{load_scan, LoadedScan};

/// What the log says a sheet from this tool leaves out.
const LEAVES_OUT: &str = "no INDEX 00, ISRC or CATALOG lines: the sub-channel is not read";

/// Where a track's FLAC file is, relative to the output folder.
fn flac_relative(out_dir: &Path, album: &Album, track: u8, flat: bool) -> Option<PathBuf> {
    if flat {
        Some(PathBuf::from(flat_flac_name(track)))
    } else {
        flac_relative_path(out_dir, album, track)
    }
}

/// The sheet and the path it goes to: beside the FLAC files, `<album>.cue` in the album folder
/// or `disc.cue` in the output folder with the flat layout. Refuses an existing sheet unless
/// `overwrite`, and a path that is too long.
pub fn sheet_plan(
    album: &Album,
    toc: &Toc,
    out_dir: &Path,
    flat: bool,
    tool: &str,
    overwrite: bool,
) -> Result<(PathBuf, Sheet), Failure> {
    let no_entry = |n: u8| Failure::Usage(format!("the metadata has no entry for track {n}"));
    let audio = audio_tracks_of(toc);
    let first = *audio
        .first()
        .ok_or_else(|| Failure::Usage("the disc has no audio tracks".into()))?;
    let first_relative =
        flac_relative(out_dir, album, first, flat).ok_or_else(|| no_entry(first))?;
    let folder_relative = first_relative
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let name = if flat {
        "disc.cue".to_string()
    } else {
        fitted_file_name(out_dir, &folder_relative, "", &album.title, 80, ".cue")
    };
    let relative = folder_relative.join(name);
    check_path_length(out_dir, &relative).map_err(|e| Failure::Usage(e.to_string()))?;
    let path = out_dir.join(&relative);
    if path.exists() && !overwrite {
        return Err(Failure::Usage(format!(
            "{} already exists; use --overwrite to replace it",
            path.display()
        )));
    }

    let mut tracks = Vec::with_capacity(audio.len());
    for &number in &audio {
        let relative =
            flac_relative(out_dir, album, number, flat).ok_or_else(|| no_entry(number))?;
        let entry = album.track(number).ok_or_else(|| no_entry(number))?;
        let pre_emphasis = toc
            .tracks
            .iter()
            .find(|t| t.number == number)
            .is_some_and(|t| t.pre_emphasis);
        tracks.push(SheetTrack {
            number,
            file: relative
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            title: entry.title.clone(),
            performer: entry.artist.clone(),
            pre_emphasis,
            isrc: None,
            pregap_offset: None,
        });
    }
    let sheet = Sheet {
        title: album.title.clone(),
        performer: album.artist.clone(),
        genre: album.genre.clone(),
        date: album.date.clone(),
        disc: (album.disc_total > 1).then_some((album.disc, album.disc_total)),
        disc_id: accuraterip::DiscIds::from_toc(toc)
            .ok()
            .map(|ids| format!("{:08x}", ids.cddb)),
        tool: tool.to_string(),
        hidden_start_sectors: toc
            .tracks
            .iter()
            .find(|t| t.number == 1 && t.is_audio)
            .map_or(0, |t| t.lba_start),
        data_tracks: toc
            .tracks
            .iter()
            .filter(|t| !t.is_audio)
            .map(|t| t.number)
            .collect(),
        tracks,
        catalog: None,
        subchannel: false,
        eac_index00: false,
    };
    Ok((path, sheet))
}

/// Put what a scan found into a sheet: the catalogue number, each track's ISRC and, where the
/// track follows the previous audio track directly, where its pre-gap starts inside that track's
/// file.
pub fn apply_scan(sheet: &mut Sheet, toc: &Toc, scan: &LoadedScan) {
    let start_of = |number: u8| {
        toc.tracks
            .iter()
            .find(|t| t.number == number)
            .map(|t| t.lba_start)
    };
    sheet.catalog = scan.file.mcn().map(str::to_string);
    sheet.subchannel = true;
    let numbers: Vec<u8> = sheet.tracks.iter().map(|t| t.number).collect();
    for (i, track) in sheet.tracks.iter_mut().enumerate() {
        track.isrc = scan.file.isrc(track.number).map(str::to_string);
        track.pregap_offset = if i == 0 || numbers[i - 1] + 1 != track.number {
            None
        } else {
            scan.file
                .pregap_start(track.number)
                .zip(start_of(numbers[i - 1]))
                .and_then(|(pregap, previous)| pregap.checked_sub(previous))
                .filter(|offset| *offset > 0)
        };
    }
}

/// A sheet that was written.
pub struct Written {
    pub path: PathBuf,
    /// Relative to the output folder, with `/` between the parts.
    pub relative: String,
    pub sha256: String,
    pub tracks: u32,
    /// The sheet has `INDEX 00` lines (only in the EAC layout; foobar2000 rejects them).
    pub index_00: bool,
    /// The sheet has `REM PREGAP` comment lines: the pre-gaps, without an `INDEX 00`.
    pub pregap_notes: bool,
    pub isrc: bool,
    pub catalog: bool,
}

/// What the sheet has beyond the plain layout, in words.
pub fn extras_text(w: &Written) -> String {
    let mut parts = Vec::new();
    if w.index_00 {
        parts.push("INDEX 00");
    }
    if w.isrc {
        parts.push("ISRC");
    }
    if w.catalog {
        parts.push("CATALOG");
    }
    if w.pregap_notes {
        parts.push("PREGAP comments");
    }
    if parts.is_empty() {
        "no INDEX 00, ISRC or CATALOG".to_string()
    } else {
        format!("with {} from the sub-channel scan", parts.join(", "))
    }
}

/// Render the sheet, check that the reader gets the same tracks back, and write it. An existing
/// file is replaced only with `overwrite`.
pub fn write_sheet(
    path: &Path,
    sheet: &Sheet,
    out_dir: &Path,
    overwrite: bool,
) -> Result<Written, Failure> {
    let text = cue::render(sheet);
    let read_back = cue::parse(&text).map_err(|e| {
        Failure::Device(format!("internal error: the sheet does not read back: {e}"))
    })?;
    if read_back.tracks.len() != sheet.tracks.len() {
        return Err(Failure::Device(
            "internal error: the sheet does not read back to the same tracks".into(),
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| Failure::Device(format!("cannot create {}: {e}", parent.display())))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| Failure::Device(format!("cannot write {}: {e}", path.display())))?;
    let relative = path
        .strip_prefix(out_dir)
        .map(|rest| {
            rest.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_else(|_| path.display().to_string());
    let has_gaps = sheet
        .tracks
        .iter()
        .skip(1)
        .any(|t| t.pregap_offset.is_some());
    Ok(Written {
        path: path.to_path_buf(),
        relative,
        sha256: metadata::sha256_hex(text.as_bytes()),
        tracks: sheet.tracks.len() as u32,
        index_00: has_gaps && sheet.eac_index00,
        pregap_notes: has_gaps && !sheet.eac_index00,
        isrc: sheet.tracks.iter().any(|t| t.isrc.is_some()),
        catalog: sheet.catalog.is_some(),
    })
}

/// The log's record of a sheet.
pub fn cue_record(written: &Written) -> CueRecord {
    CueRecord {
        file: written.relative.clone(),
        sha256: written.sha256.clone(),
        tracks: written.tracks,
        index_00: written.index_00,
        isrc: written.isrc,
        catalog: written.catalog,
        note: if written.index_00 || written.pregap_notes || written.isrc || written.catalog {
            "ISRC, CATALOG, PREGAP comments and (only with the EAC layout) INDEX 00 lines come \
             from the sub-channel scan named in the subchannel block: what the disc advertises, \
             not compared with any database"
                .to_string()
        } else {
            LEAVES_OUT.to_string()
        },
    }
}

/// The FLAC files a sheet would name that are not in the output folder.
pub fn missing_files(album: &Album, toc: &Toc, out_dir: &Path, flat: bool) -> Vec<PathBuf> {
    audio_tracks_of(toc)
        .into_iter()
        .filter_map(|n| flac_relative(out_dir, album, n, flat))
        .map(|relative| out_dir.join(relative))
        .filter(|path| !path.exists())
        .collect()
}

// ---- the `cue` command ----

pub struct CueArgs {
    pub drive: char,
    pub metadata: PathBuf,
    pub out_dir: PathBuf,
    pub flat: bool,
    pub overwrite: bool,
    /// A sub-channel scan to take the pre-gaps, `ISRC` and `CATALOG` from.
    pub subchannel: Option<PathBuf>,
    /// Write the pre-gaps as `INDEX 00` in the layout EAC and CUETools use (foobar2000 rejects
    /// it) instead of as `REM PREGAP` comments.
    pub eac_index00: bool,
}

/// Write the sheet for FLAC files that already exist. Reads the TOC only.
pub fn run_cue(args: &CueArgs) -> Result<String, Failure> {
    let transport = SptiTransport::open(args.drive).map_err(|e| Failure::Device(e.to_string()))?;
    let info = probe_toc(&transport, &CancelToken::new());
    let source = info.toc.source.clone();
    let toc = info
        .toc
        .value
        .ok_or_else(|| Failure::Device(format!("cannot read the table of contents: {source}")))?;
    sheet_for_existing_files(&toc, args)
}

/// The part of the command that needs no drive.
pub fn sheet_for_existing_files(toc: &Toc, args: &CueArgs) -> Result<String, Failure> {
    let audio = audio_tracks_of(toc);
    let (album, _hash) = load_album(&args.metadata, Some(&audio))?;
    let missing = missing_files(&album, toc, &args.out_dir, args.flat);
    if !missing.is_empty() {
        let list: Vec<String> = missing.iter().map(|p| p.display().to_string()).collect();
        return Err(Failure::Usage(format!(
            "these FLAC files are not in {}: {}; a sheet for files that are not there would mislead",
            args.out_dir.display(),
            list.join(", ")
        )));
    }
    let tool = format!("discovery {}", env!("CARGO_PKG_VERSION"));
    let (path, mut sheet) =
        sheet_plan(&album, toc, &args.out_dir, args.flat, &tool, args.overwrite)?;
    if let Some(scan_path) = &args.subchannel {
        apply_scan(&mut sheet, toc, &load_scan(scan_path, toc)?);
        sheet.eac_index00 = args.eac_index00;
    }
    let written = write_sheet(&path, &sheet, &args.out_dir, args.overwrite)?;
    Ok(format!(
        "Wrote {} ({} audio tracks; {}).\n",
        written.path.display(),
        written.tracks,
        extras_text(&written)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_discovery::TocTrack;

    fn track(number: u8, lba: u32, audio: bool, pre: bool) -> TocTrack {
        TocTrack {
            number,
            adr: 1,
            control: 0,
            lba_start: lba,
            length_sectors: None,
            is_audio: audio,
            pre_emphasis: pre,
            copy_permitted: false,
            four_channel: false,
        }
    }

    /// Three audio tracks, the first starting at sector 33, the second with pre-emphasis, and a
    /// data track after them.
    fn toc() -> Toc {
        let tracks = vec![
            track(1, 33, true, false),
            track(2, 30_000, true, true),
            track(3, 50_000, true, false),
            track(4, 70_000, false, false),
        ];
        Toc {
            first_track: 1,
            last_track: 4,
            tracks,
            leadout_lba: Some(90_000),
            complete: true,
            raw: vec![],
        }
    }

    const JSON: &str = r#"{"title":"Album","artist":"Band","date":"1999","genre":"Blues",
        "disc":2,"disc_total":3,
        "tracks":[{"number":1,"title":"One"},{"number":2,"title":"Two \"Q\"","artist":"Guest"},
                  {"number":3,"title":"Three"}]}"#;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("flacripper-cue-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn album() -> Album {
        metadata::parse_metadata(JSON, &[1, 2, 3]).unwrap()
    }

    #[test]
    fn the_plan_holds_what_the_toc_and_the_metadata_know() {
        let (path, sheet) = sheet_plan(
            &album(),
            &toc(),
            Path::new("out"),
            false,
            "discovery 0.1.0",
            false,
        )
        .unwrap();
        assert_eq!(
            path,
            PathBuf::from("out")
                .join("Band")
                .join("1999 - Album")
                .join("Disc 2")
                .join("Album.cue")
        );
        assert_eq!(sheet.hidden_start_sectors, 33);
        assert_eq!(sheet.data_tracks, [4]);
        assert_eq!(sheet.disc, Some((2, 3)));
        assert_eq!(sheet.genre.as_deref(), Some("Blues"));
        let pre: Vec<bool> = sheet.tracks.iter().map(|t| t.pre_emphasis).collect();
        assert_eq!(pre, [false, true, false]);
        assert_eq!(sheet.tracks[1].file, "02 - Two _Q_.flac");
        assert_eq!(sheet.tracks[1].performer, "Guest");
        assert!(sheet.disc_id.is_some());
    }

    /// A real disc whose names each pass their own limit but together passed 240 characters.
    #[test]
    fn long_names_are_cut_so_the_sheet_and_its_files_fit_the_path_limit() {
        let album = metadata::parse_metadata(
            r#"{"title":"Smetana: The Moldau / Liszt: Les Preludes / Sibelius: Finlandia, Pelleas et Melisande",
                "artist":"Smetana, Liszt, Sibelius; Berliner Philharmoniker, Herbert von Karajan",
                "date":"1995","tracks":[
                {"number":1,"title":"Ma Vlast: No. 2 The Moldau"},
                {"number":2,"title":"Pelleas et Melisande, Op. 46: VII. Entr'acte - Allegretto"},
                {"number":3,"title":"Finlandia"}]}"#,
            &[1, 2, 3],
        )
        .unwrap();
        let out = Path::new("E:\\RIPS");
        // `overwrite`, so that a sheet really in that folder on the machine cannot fail the test.
        let (path, sheet) = sheet_plan(&album, &toc(), out, false, "t", true).unwrap();

        let length = |p: &Path| p.display().to_string().chars().count();
        assert!(length(&path) <= metadata::MAX_PATH_CHARS, "{path:?}");
        assert_eq!(path.extension().unwrap(), "cue");
        let folder = path.parent().unwrap();
        assert_eq!(folder, out.join(metadata::album_folder_relative(&album)));
        for (track, start) in sheet.tracks.iter().zip(["01 - ", "02 - ", "03 - "]) {
            assert!(
                length(&folder.join(&track.file)) <= metadata::MAX_PATH_CHARS,
                "{}",
                track.file
            );
            assert!(track.file.starts_with(start) && track.file.ends_with(".flac"));
        }
        // Only the names on disk are cut, never the text in the sheet.
        assert_eq!(
            sheet.tracks[1].title,
            "Pelleas et Melisande, Op. 46: VII. Entr'acte - Allegretto"
        );
    }

    #[test]
    fn the_flat_layout_names_the_sheet_disc_cue_and_the_files_by_track_number() {
        let (path, sheet) =
            sheet_plan(&album(), &toc(), Path::new("out"), true, "t", false).unwrap();
        assert_eq!(path, PathBuf::from("out").join("disc.cue"));
        let files: Vec<&str> = sheet.tracks.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["track01.flac", "track02.flac", "track03.flac"]);
    }

    #[test]
    fn a_sheet_is_written_read_back_and_never_replaced_without_overwrite() {
        let dir = scratch("write");
        let (path, sheet) = sheet_plan(&album(), &toc(), &dir, true, "t", false).unwrap();
        let written = write_sheet(&path, &sheet, &dir, false).unwrap();
        assert_eq!(written.relative, "disc.cue");
        assert_eq!(written.tracks, 3);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(written.sha256, metadata::sha256_hex(text.as_bytes()));
        assert_eq!(cue::parse(&text).unwrap().tracks.len(), 3);
        // A double quote in a title became a single quote, in the sheet only.
        assert!(text.contains("TITLE \"Two 'Q'\""), "{text}");
        let again = sheet_plan(&album(), &toc(), &dir, true, "t", false)
            .err()
            .unwrap();
        assert!(
            matches!(&again, Failure::Usage(m) if m.contains("already exists")),
            "{again}"
        );
        assert!(write_sheet(&path, &sheet, &dir, false).is_err());
        write_sheet(&path, &sheet, &dir, true).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cue_command_refuses_files_that_are_not_there_and_names_them() {
        let dir = scratch("missing");
        let metadata = dir.join("album.json");
        fs::write(&metadata, JSON).unwrap();
        let args = CueArgs {
            drive: 'G',
            metadata,
            out_dir: dir.clone(),
            flat: true,
            overwrite: false,
            subchannel: None,
            eac_index00: false,
        };
        fs::write(dir.join("track01.flac"), "x").unwrap();
        let err = sheet_for_existing_files(&toc(), &args).err().unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track02.flac")
                && m.contains("track03.flac") && !m.contains("track01.flac")),
            "{err}"
        );
        assert!(!dir.join("disc.cue").exists());
        fs::write(dir.join("track02.flac"), "x").unwrap();
        fs::write(dir.join("track03.flac"), "x").unwrap();
        let message = sheet_for_existing_files(&toc(), &args).unwrap();
        assert!(message.contains("3 audio tracks"), "{message}");
        assert!(dir.join("disc.cue").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_record_states_what_the_sheet_leaves_out() {
        let w = Written {
            path: PathBuf::from("x/a.cue"),
            relative: "a.cue".into(),
            sha256: "ab".repeat(32),
            tracks: 3,
            index_00: false,
            pregap_notes: false,
            isrc: false,
            catalog: false,
        };
        let r = cue_record(&w);
        assert!(!r.index_00 && !r.isrc && !r.catalog);
        assert!(r.note.contains("no INDEX 00, ISRC or CATALOG"));
    }
}
