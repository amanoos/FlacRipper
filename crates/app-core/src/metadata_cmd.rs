//! `metadata-template` and `metadata-check`: prepare and check the metadata file that tags and
//! names the FLAC files. Neither uses the network; `metadata-check` does not even need a drive.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use drive_discovery::{probe_disc, probe_toc, CdText, Toc};
use metadata::{
    check_path_length, content_tags, flac_relative_path, parse_metadata, template_json, Album,
};
use mmc_transport::{CancelToken, SptiTransport};

use crate::read_test::Failure;

/// The numbers of the disc's audio tracks, in order.
pub fn audio_tracks_of(toc: &Toc) -> Vec<u8> {
    toc.tracks
        .iter()
        .filter(|t| t.is_audio)
        .map(|t| t.number)
        .collect()
}

// ---- metadata-template ----

pub struct TemplateArgs {
    pub drive: char,
    pub out: PathBuf,
    pub cd_text: bool,
    pub overwrite: bool,
}

/// What the disc gave: the audio tracks and, if it was asked for and the disc has it, CD-Text.
struct DiscFacts {
    audio: Vec<u8>,
    cd_text: Option<CdText>,
    cd_text_note: Option<String>,
}

fn read_disc_facts(drive: char, want_cd_text: bool) -> Result<DiscFacts, Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let cancel = CancelToken::new();
    let (toc, cd_text, note) = if want_cd_text {
        let info = probe_disc(&transport, &cancel);
        let note = if info.cd_text.value.is_none() {
            Some(format!(
                "the disc has no CD-Text, or it could not be read ({})",
                info.cd_text.source
            ))
        } else {
            None
        };
        (info.toc, info.cd_text.value, note)
    } else {
        (probe_toc(&transport, &cancel).toc, None, None)
    };
    let toc_source = toc.source.clone();
    let toc = toc.value.ok_or_else(|| {
        Failure::Device(format!("cannot read the table of contents: {toc_source}"))
    })?;
    let audio = audio_tracks_of(&toc);
    if audio.is_empty() {
        return Err(Failure::Usage("the disc has no audio tracks".into()));
    }
    Ok(DiscFacts {
        audio,
        cd_text,
        cd_text_note: note,
    })
}

/// Write `text` to `path`, refusing to replace a file unless `overwrite`.
fn write_new(path: &Path, text: &str, overwrite: bool) -> Result<(), Failure> {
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
        .map_err(|e| Failure::Device(format!("cannot write {}: {e}", path.display())))
}

pub fn run_template(args: &TemplateArgs) -> Result<String, Failure> {
    if args.out.exists() && !args.overwrite {
        return Err(Failure::Usage(format!(
            "{} already exists; use --overwrite to replace it",
            args.out.display()
        )));
    }
    let facts = read_disc_facts(args.drive, args.cd_text)?;
    let text = template_json(&facts.audio, facts.cd_text.as_ref());
    write_new(&args.out, &text, args.overwrite)?;
    let mut message = format!(
        "Wrote {} for {} audio track(s){}.\n",
        args.out.display(),
        facts.audio.len(),
        if facts.cd_text.is_some() {
            ", filled in from the disc's CD-Text"
        } else {
            ""
        }
    );
    if let Some(note) = facts.cd_text_note {
        message.push_str(&format!("Note: {note}.\n"));
    }
    message.push_str(&format!(
        "Fill in the blanks, then check it with: discovery metadata-check --metadata {}\n",
        args.out.display()
    ));
    Ok(message)
}

// ---- metadata-check ----

pub struct CheckArgs {
    pub metadata: PathBuf,
    /// The disc has audio tracks 1 to this number. Without it, the tracks the file lists.
    pub tracks: Option<u8>,
    /// The output folder the paths are checked against.
    pub out_dir: PathBuf,
}

/// The track numbers a metadata file lists, for a check without a disc.
fn tracks_in_file(text: &str) -> Result<Vec<u8>, Failure> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| Failure::Usage(format!("the metadata file is not valid: {e}")))?;
    let numbers = value["tracks"]
        .as_array()
        .map(|tracks| {
            tracks
                .iter()
                .filter_map(|t| t["number"].as_u64().and_then(|n| u8::try_from(n).ok()))
                .collect::<Vec<u8>>()
        })
        .unwrap_or_default();
    Ok(numbers)
}

/// Read a metadata file the way `rip` will: the same checks, before anything is read from a disc.
/// Returns the album and the SHA-256 of the file's text.
pub fn load_album(path: &Path, audio_tracks: Option<&[u8]>) -> Result<(Album, String), Failure> {
    let bytes = fs::read(path)
        .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Failure::Usage(format!("{} is not UTF-8 text", path.display())))?;
    let audio: Vec<u8> = match audio_tracks {
        Some(tracks) => tracks.to_vec(),
        None => tracks_in_file(&text)?,
    };
    let album = parse_metadata(&text, &audio)
        .map_err(|e| Failure::Usage(format!("{}: {e}", path.display())))?;
    let hash = metadata::sha256_hex(text.as_bytes());
    Ok((album, hash))
}

/// What the file would give: the album, and for every track the path and the tags.
pub fn render_check(album: &Album, out_dir: &Path) -> Result<String, Failure> {
    let mut text = format!(
        "{} - {}{}; disc {} of {}; {} audio track(s)\n",
        album.artist,
        album.title,
        album
            .date
            .as_deref()
            .map(|d| format!(" ({d})"))
            .unwrap_or_default(),
        album.disc,
        album.disc_total,
        album.tracks.len()
    );
    for track in &album.tracks {
        let relative =
            flac_relative_path(out_dir, album, track.number).expect("a track of the album");
        check_path_length(out_dir, &relative).map_err(|e| Failure::Usage(e.to_string()))?;
        text.push_str(&format!(
            "\nTrack {} -> {}\n",
            track.number,
            relative.display()
        ));
        for (key, value) in content_tags(album, track.number).expect("a track of the album") {
            text.push_str(&format!("  {key}={value}\n"));
        }
    }
    text.push_str(
        "\nENCODER and COMMENT are added when a track is ripped: the comment states how the \
         audio was read and what the databases said.\n",
    );
    Ok(text)
}

pub fn run_check(args: &CheckArgs) -> Result<String, Failure> {
    let tracks: Option<Vec<u8>> = args.tracks.map(|n| (1..=n).collect());
    let (album, _hash) = load_album(&args.metadata, tracks.as_deref())?;
    render_check(&album, &args.out_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("flacripper-metadata-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const GOOD: &str = r#"{"title":"Album","artist":"Band","date":"1999",
        "tracks":[{"number":1,"title":"One"},{"number":2,"title":"Two","artist":"Guest"}]}"#;

    #[test]
    fn a_good_file_shows_every_path_and_tag() {
        let dir = scratch("good");
        let file = dir.join("album.json");
        fs::write(&file, GOOD).unwrap();
        let text = run_check(&CheckArgs {
            metadata: file,
            tracks: Some(2),
            out_dir: dir.clone(),
        })
        .unwrap();
        assert!(
            text.contains("Band - Album (1999); disc 1 of 1; 2 audio track(s)"),
            "{text}"
        );
        assert!(text.contains("Track 1 -> Band"), "{text}");
        assert!(text.contains("01 - One.flac"), "{text}");
        assert!(text.contains("  TITLE=Two"), "{text}");
        assert!(text.contains("  ARTIST=Guest"), "{text}");
        assert!(text.contains("  ALBUMARTIST=Band"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_track_count_the_tracks_in_the_file_are_the_disc() {
        let dir = scratch("infer");
        let file = dir.join("album.json");
        fs::write(&file, GOOD).unwrap();
        let text = run_check(&CheckArgs {
            metadata: file,
            tracks: None,
            out_dir: dir.clone(),
        })
        .unwrap();
        assert!(text.contains("2 audio track(s)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_with_more_tracks_than_the_file_is_refused_naming_the_track() {
        let dir = scratch("short");
        let file = dir.join("album.json");
        fs::write(&file, GOOD).unwrap();
        let err = run_check(&CheckArgs {
            metadata: file,
            tracks: Some(3),
            out_dir: dir.clone(),
        })
        .err()
        .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("track 3")),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_or_missing_file_is_a_usage_error_with_the_reason() {
        let dir = scratch("bad");
        for (name, body, expect) in [
            ("notjson.json", "not json", "not valid"),
            (
                "unknown.json",
                r#"{"title":"A","artist":"B","gnere":"x","tracks":[{"number":1,"title":"x"}]}"#,
                "gnere",
            ),
            (
                "empty.json",
                r#"{"title":"","artist":"B","tracks":[{"number":1,"title":"x"}]}"#,
                "some text",
            ),
        ] {
            let file = dir.join(name);
            fs::write(&file, body).unwrap();
            let err = run_check(&CheckArgs {
                metadata: file,
                tracks: Some(1),
                out_dir: dir.clone(),
            })
            .err()
            .unwrap();
            assert!(
                matches!(&err, Failure::Usage(m) if m.contains(expect)),
                "{name}: {err}"
            );
        }
        let err = run_check(&CheckArgs {
            metadata: dir.join("missing.json"),
            tracks: None,
            out_dir: dir.clone(),
        })
        .err()
        .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("cannot read")),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_that_would_be_too_long_is_refused_by_the_check() {
        let dir = scratch("long");
        let file = dir.join("album.json");
        fs::write(&file, GOOD).unwrap();
        let long_out = PathBuf::from(format!("E:\\{}", "d".repeat(230)));
        let err = run_check(&CheckArgs {
            metadata: file,
            tracks: Some(2),
            out_dir: long_out,
        })
        .err()
        .unwrap();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("240")),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_template_is_never_written_over_a_file_without_overwrite() {
        let dir = scratch("template");
        let file = dir.join("album.json");
        write_new(&file, "first", false).unwrap();
        let err = write_new(&file, "second", false).err().unwrap();
        assert!(
            matches!(&err, Failure::Device(m) if m.contains("cannot write")),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "first");
        write_new(&file, "second", true).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "second");
        let _ = fs::remove_dir_all(&dir);
    }
}
