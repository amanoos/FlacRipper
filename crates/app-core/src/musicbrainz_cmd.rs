//! `musicbrainz-id` and `musicbrainz-lookup`: find the releases MusicBrainz lists for the disc
//! and write the chosen one as a metadata file (`docs/metadata-file.md`) to review.
//!
//! `musicbrainz-id` and the `--response` form of `musicbrainz-lookup` use no network. The online
//! form makes one request, announces it first, needs a contact given at run time, and never
//! writes that contact to any file.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use drive_discovery::{probe_toc, Toc};
use metadata::parse_metadata;
use mmc_transport::{CancelToken, SptiTransport};
use musicbrainz::{
    album_file, cdtoc_page, lookup_url, lookup_url_fuzzy, musicbrainz_id, parse_answer,
    parse_answer_fuzzy, Candidate,
};
use musicbrainz_fetch::{fetch_lookup, Contact, FetchLimits};
use serde_json::Value;

use crate::metadata_cmd::audio_tracks_of;
use crate::read_test::Failure;

/// What a lookup needs to know about the disc.
pub struct Disc {
    pub id: String,
    pub audio_tracks: Vec<u8>,
    /// Needed only for a fuzzy lookup, which sends the track offsets.
    pub toc: Option<Toc>,
}

pub fn disc_from_toc(toc: Toc) -> Result<Disc, Failure> {
    let id = musicbrainz_id(&toc).map_err(|e| Failure::Usage(e.to_string()))?;
    Ok(Disc {
        id,
        audio_tracks: audio_tracks_of(&toc),
        toc: Some(toc),
    })
}

/// The disc for a release the person named. The release is checked against the disc's audio
/// tracks only, so a disc whose MusicBrainz ID this tool does not compute (one with a data track)
/// is still usable; its `id` is then empty, and nothing that needs the ID (the saved disc-ID
/// answer) is looked for. Any other reason the ID cannot be made still refuses the disc.
pub fn disc_for_release(toc: Toc) -> Result<Disc, Failure> {
    let audio_tracks = audio_tracks_of(&toc);
    match musicbrainz_id(&toc) {
        Ok(id) => Ok(Disc {
            id,
            audio_tracks,
            toc: Some(toc),
        }),
        Err(musicbrainz::IdError::DataTrack(_)) if !audio_tracks.is_empty() => Ok(Disc {
            id: String::new(),
            audio_tracks,
            toc: Some(toc),
        }),
        Err(e) => Err(Failure::Usage(e.to_string())),
    }
}

fn read_disc(drive: char) -> Result<Disc, Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let info = probe_toc(&transport, &CancelToken::new());
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    disc_from_toc(toc)
}

/// The disc a saved answer is for: its own `id` and the number of `offsets` it lists.
pub fn disc_from_answer(text: &str) -> Result<Disc, Failure> {
    let value: Value = serde_json::from_str(text)
        .map_err(|e| Failure::Usage(format!("the saved answer is not JSON: {e}")))?;
    let id = value["id"].as_str().filter(|s| !s.is_empty());
    let count = value["offsets"].as_array().map(Vec::len).unwrap_or(0);
    match (id, u8::try_from(count)) {
        (Some(id), Ok(count)) if (1..=99).contains(&count) => Ok(Disc {
            id: id.to_string(),
            audio_tracks: (1..=count).collect(),
            toc: None,
        }),
        _ => Err(Failure::Usage(
            "the saved answer does not say which disc it is for (no id and offsets); give \
             --drive to read the disc's table of contents instead"
                .to_string(),
        )),
    }
}

// ---- musicbrainz-id ----

pub fn render_ids(id: &str, url: &str) -> String {
    format!(
        "MusicBrainz disc ID: {id}\nLookup URL: {url}\nPage for this disc ID: {}\n\
         No network request was made.\n",
        cdtoc_page(id)
    )
}

pub fn run_ids(drive: char) -> Result<(), Failure> {
    let disc = read_disc(drive)?;
    print!("{}", render_ids(&disc.id, &lookup_url(&disc.id)));
    Ok(())
}

// ---- musicbrainz-lookup ----

pub struct LookupArgs {
    pub drive: Option<char>,
    pub response: Option<PathBuf>,
    pub contact: Option<String>,
    pub fuzzy: bool,
    pub pick: Option<usize>,
    pub out: PathBuf,
    pub overwrite: bool,
}

/// The contact in the request: the one given, else the built-in project page (MusicBrainz needs
/// no registration, only a User-Agent it can use to reach the maintainers). A contact that is
/// given but unusable is refused, never replaced.
fn contact_of(args: &LookupArgs) -> Result<Contact, Failure> {
    match args.contact.as_deref() {
        None => Ok(Contact::project()),
        Some(given) => Contact::new(given)
            .map_err(|e| Failure::Usage(format!("--contact: {e}. Nothing was sent."))),
    }
}

/// The raw answer is saved beside the output file, named after the disc ID.
pub fn answer_path(out: &Path, disc_id: &str) -> PathBuf {
    out.parent()
        .unwrap_or_else(|| Path::new(""))
        .join(format!("musicbrainz-{disc_id}.json"))
}

fn refuse_existing(path: &Path, overwrite: bool) -> Result<(), Failure> {
    if !overwrite && path.exists() {
        return Err(Failure::Usage(format!(
            "{} already exists; nothing was sent or written. Use --overwrite to replace it.",
            path.display()
        )));
    }
    Ok(())
}

fn write_file(path: &Path, text: &str, overwrite: bool) -> Result<(), Failure> {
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

pub fn render_candidates(list: &[Candidate]) -> String {
    let mut out = String::new();
    for c in list {
        let labels = if c.labels.is_empty() {
            "no label listed".to_string()
        } else {
            c.labels.join(", ")
        };
        out.push_str(&format!(
            "{}. {} - {}\n   {}; {}; {}; barcode {}; {} {} of {}\n",
            c.index,
            c.artist,
            c.title,
            c.date.as_deref().unwrap_or("no date"),
            c.country.as_deref().unwrap_or("no country"),
            labels,
            c.barcode.as_deref().unwrap_or("none"),
            c.format.as_deref().unwrap_or("medium"),
            c.disc,
            c.disc_total
        ));
        if let Some(id) = &c.release_id {
            out.push_str(&format!("   https://musicbrainz.org/release/{id}\n"));
        }
        if c.approximate {
            out.push_str(
                "   APPROXIMATE: no medium carries this disc's ID; matched by track count only.\n",
            );
        }
    }
    out
}

/// Take the answer, show the candidates and, when one is chosen, write the metadata file.
fn finish(args: &LookupArgs, disc: &Disc, answer: &str) -> Result<String, Failure> {
    let parsed = if args.fuzzy {
        parse_answer_fuzzy(answer, &disc.id, &disc.audio_tracks)
    } else {
        parse_answer(answer, &disc.id, &disc.audio_tracks)
    };
    let list = parsed.map_err(|e| Failure::Usage(e.to_string()))?;
    if list.is_empty() {
        return Ok(
            "MusicBrainz lists no release for this disc. A disc with no entry is normal: \
                   nobody may have added it yet. `discovery metadata-template` makes a file to \
                   fill in by hand.\n"
                .to_string(),
        );
    }
    let mut text = render_candidates(&list);
    let chosen = match (args.pick, list.len()) {
        (Some(n), len) if (1..=len).contains(&n) => &list[n - 1],
        (Some(n), len) => {
            return Err(Failure::Usage(format!(
                "--pick {n}: there are {len} candidate(s), numbered 1 to {len}"
            )))
        }
        (None, 1) => &list[0],
        (None, len) => {
            text.push_str(&format!(
                "{len} releases match. Nothing was written: choose one with --pick N (1 to {len}).\n"
            ));
            return Ok(text);
        }
    };
    let file = album_file(chosen);
    // The file must be one `rip --metadata` accepts; a title the format cannot hold is reported
    // rather than written.
    parse_metadata(&file, &disc.audio_tracks).map_err(|e| {
        Failure::Usage(format!(
            "release {} cannot be used as it is: {e}. Nothing was written.",
            chosen.release_id.as_deref().unwrap_or(&chosen.title)
        ))
    })?;
    write_file(&args.out, &file, args.overwrite)?;
    text.push_str(&format!(
        "Wrote {} for candidate {}. It is a draft built from MusicBrainz data, not checked \
         against the disc: read it, then `discovery metadata-check --metadata {}`.\n",
        args.out.display(),
        chosen.index,
        args.out.display()
    ));
    Ok(text)
}

/// The lookup with the disc and the network request supplied, so that tests need neither.
pub fn lookup(
    args: &LookupArgs,
    disc: &Disc,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<String, Failure> {
    if let Some(path) = &args.response {
        let answer = fs::read_to_string(path)
            .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
        refuse_existing(&args.out, args.overwrite)?;
        return finish(args, disc, &answer);
    }
    let contact = contact_of(args)?;
    let saved = answer_path(&args.out, &disc.id);
    refuse_existing(&args.out, args.overwrite)?;
    refuse_existing(&saved, args.overwrite)?;
    let url = if args.fuzzy {
        let toc = disc.toc.as_ref().ok_or_else(|| {
            Failure::Usage("--fuzzy needs the disc's table of contents (--drive)".to_string())
        })?;
        lookup_url_fuzzy(&disc.id, toc).map_err(|e| Failure::Usage(e.to_string()))?
    } else {
        lookup_url(&disc.id)
    };
    print!(
        "Asking MusicBrainz about disc {} (one request):\n  {url}\nThe request carries a \
         User-Agent with your contact and nothing else about you or the disc.\n",
        disc.id
    );
    let answer = fetch(&url, &contact)
        .map_err(|e| Failure::Device(format!("could not ask MusicBrainz: {e}")))?;
    write_file(&saved, &answer, args.overwrite)?;
    let mut text = format!("Saved the answer as {}.\n", saved.display());
    text.push_str(&finish(args, disc, &answer)?);
    Ok(text)
}

pub fn run_lookup(args: &LookupArgs) -> Result<String, Failure> {
    let disc = match (&args.response, args.drive) {
        (_, Some(drive)) => {
            if args.response.is_none() {
                // Fail on a missing contact before touching the drive.
                contact_of(args)?;
            }
            read_disc(drive)?
        }
        (Some(path), None) => {
            let text = fs::read_to_string(path)
                .map_err(|e| Failure::Usage(format!("cannot read {}: {e}", path.display())))?;
            disc_from_answer(&text)?
        }
        (None, None) => {
            return Err(Failure::Usage(
                "give --drive to look the disc up, or --response FILE to read a saved answer"
                    .to_string(),
            ))
        }
    };
    lookup(args, &disc, &mut |url, contact| {
        fetch_lookup(url, contact, &FetchLimits::default()).map_err(|e| e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../musicbrainz/tests/fixtures/synthetic-answer.json");
    const ID: &str = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
    const CONTACT: &str = "Test User, https://example.org/test";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flacripper-musicbrainz-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An enhanced CD: twelve audio tracks and a data track 13.
    fn enhanced_toc() -> Toc {
        let mut out = vec![0, 0, 1, 13];
        for number in 1u8..=13 {
            let control = if number == 13 { 4 } else { 0 };
            out.extend([0, 0x10 | control, number, 0]);
            out.extend((u32::from(number) * 10_000).to_be_bytes());
        }
        out.extend([0, 0x10, 0xAA, 0]);
        out.extend(150_000u32.to_be_bytes());
        let len = out.len() - 2;
        out[0] = (len >> 8) as u8;
        out[1] = len as u8;
        drive_discovery::parse_toc(&out).unwrap()
    }

    #[test]
    fn a_disc_with_a_data_track_has_no_id_but_can_still_be_used_for_a_named_release() {
        let toc = enhanced_toc();
        assert!(disc_from_toc(toc.clone()).is_err(), "no ID for such a disc");
        let disc = disc_for_release(toc).unwrap();
        assert_eq!(disc.audio_tracks.len(), 12, "the data track is not counted");
        assert_eq!(disc.id, "");
    }

    #[test]
    fn a_disc_that_has_an_id_keeps_it_for_a_named_release() {
        let toc = enhanced_toc();
        let plain = drive_discovery::Toc {
            tracks: toc.tracks[..12].to_vec(),
            ..toc
        };
        assert_eq!(
            disc_for_release(plain.clone()).unwrap().id,
            disc_from_toc(plain).unwrap().id
        );
    }

    fn disc() -> Disc {
        Disc {
            id: ID.to_string(),
            audio_tracks: vec![1, 2, 3],
            toc: None,
        }
    }

    fn args(out: PathBuf) -> LookupArgs {
        LookupArgs {
            drive: None,
            response: None,
            contact: None,
            fuzzy: false,
            pick: None,
            out,
            overwrite: false,
        }
    }

    fn offline(dir: &Path, pick: Option<usize>) -> LookupArgs {
        let saved = dir.join("answer.json");
        fs::write(&saved, FIXTURE).unwrap();
        LookupArgs {
            response: Some(saved),
            pick,
            ..args(dir.join("album.json"))
        }
    }

    fn never(_: &str, _: &Contact) -> Result<String, String> {
        panic!("no request may be made");
    }

    #[test]
    fn a_saved_answer_names_its_own_disc() {
        let disc = disc_from_answer(FIXTURE).unwrap();
        assert_eq!(disc.id, ID);
        assert_eq!(disc.audio_tracks, [1, 2, 3]);
        assert!(disc_from_answer(r#"{"releases": []}"#).is_err());
        assert!(disc_from_answer("nonsense").is_err());
    }

    #[test]
    fn several_candidates_are_listed_and_nothing_is_written_without_pick() {
        let dir = scratch("list");
        let a = offline(&dir, None);
        let text = lookup(&a, &disc(), &mut never).unwrap();
        assert!(text.contains("1. Test Artist - Test Disc Two"), "{text}");
        assert!(
            text.contains("2. Test Artist - Test Disc Two (Deluxe)"),
            "{text}"
        );
        assert!(text.contains("Test Label (TST-1)"), "{text}");
        assert!(text.contains("CD 1 of 1"), "{text}");
        assert!(
            text.contains("medium 2 of 2") || text.contains("2 of 2"),
            "{text}"
        );
        assert!(text.contains("--pick"), "{text}");
        assert!(
            text.contains("https://musicbrainz.org/release/11111111-"),
            "{text}"
        );
        assert!(!a.out.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pick_writes_a_file_the_metadata_reader_accepts() {
        let dir = scratch("pick");
        let a = offline(&dir, Some(2));
        let text = lookup(&a, &disc(), &mut never).unwrap();
        assert!(text.contains("Wrote"), "{text}");
        assert!(text.contains("not checked against the disc"), "{text}");
        let written = fs::read_to_string(&a.out).unwrap();
        let album = parse_metadata(&written, &[1, 2, 3]).unwrap();
        assert_eq!(album.title, "Test Disc Two (Deluxe)");
        assert_eq!((album.disc, album.disc_total), (2, 2));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pick_out_of_range_is_refused_and_writes_nothing() {
        let dir = scratch("range");
        for pick in [0, 3] {
            let a = offline(&dir, Some(pick));
            assert!(lookup(&a, &disc(), &mut never).is_err());
            assert!(!a.out.exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_candidate_is_written_directly() {
        let dir = scratch("one");
        let one = r#"{"id":"TpR_G7JiCujOrukJb2G0ZszWBbE-","offsets":[33,119773,171105],
          "releases":[{"id":"77777777-7777-4777-8777-777777777777","title":"Solo",
          "artist-credit":[{"name":"Solo Artist","joinphrase":""}],
          "media":[{"position":1,"discs":[{"id":"TpR_G7JiCujOrukJb2G0ZszWBbE-"}],
          "tracks":[{"position":1,"title":"A"},{"position":2,"title":"B"},{"position":3,"title":"C"}]}]}]}"#;
        let saved = dir.join("one.json");
        fs::write(&saved, one).unwrap();
        let a = LookupArgs {
            response: Some(saved),
            ..args(dir.join("album.json"))
        };
        lookup(&a, &disc(), &mut never).unwrap();
        let album = parse_metadata(&fs::read_to_string(&a.out).unwrap(), &[1, 2, 3]).unwrap();
        assert_eq!(album.title, "Solo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_candidate_says_so_and_points_to_the_template() {
        let dir = scratch("none");
        let saved = dir.join("none.json");
        fs::write(&saved, r#"{"id":"x","releases":[]}"#).unwrap();
        let a = LookupArgs {
            response: Some(saved),
            ..args(dir.join("album.json"))
        };
        let text = lookup(&a, &disc(), &mut never).unwrap();
        assert!(text.contains("no release"), "{text}");
        assert!(text.contains("metadata-template"), "{text}");
        assert!(!a.out.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_output_file_is_kept_unless_overwrite_is_given() {
        let dir = scratch("exists");
        let mut a = offline(&dir, Some(1));
        fs::write(&a.out, "mine").unwrap();
        assert!(lookup(&a, &disc(), &mut never).is_err());
        assert_eq!(fs::read_to_string(&a.out).unwrap(), "mine");
        a.overwrite = true;
        lookup(&a, &disc(), &mut never).unwrap();
        assert_ne!(fs::read_to_string(&a.out).unwrap(), "mine");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_title_the_format_cannot_hold_is_reported_not_written() {
        let dir = scratch("bad");
        let bad = r#"{"id":"TpR_G7JiCujOrukJb2G0ZszWBbE-","offsets":[33,119773,171105],
          "releases":[{"id":"88888888-8888-4888-8888-888888888888","title":"Bad\tTitle",
          "artist-credit":[{"name":"X","joinphrase":""}],
          "media":[{"position":1,"discs":[{"id":"TpR_G7JiCujOrukJb2G0ZszWBbE-"}],
          "tracks":[{"position":1,"title":"A"},{"position":2,"title":"B"},{"position":3,"title":"C"}]}]}]}"#;
        let saved = dir.join("bad.json");
        fs::write(&saved, bad).unwrap();
        let a = LookupArgs {
            response: Some(saved),
            ..args(dir.join("album.json"))
        };
        let err = lookup(&a, &disc(), &mut never).unwrap_err().to_string();
        assert!(err.contains("Nothing was written"), "{err}");
        assert!(!a.out.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_given_contact_the_projects_page_is_used() {
        let dir = scratch("projectcontact");
        let a = LookupArgs {
            contact: None,
            ..args(dir.join("album.json"))
        };
        assert_eq!(contact_of(&a).unwrap(), Contact::project());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_an_unusable_given_contact_nothing_is_sent() {
        let dir = scratch("nocontact");
        for contact in [Some("".to_string()), Some("just a name".to_string())] {
            let a = LookupArgs {
                contact,
                ..args(dir.join("album.json"))
            };
            let err = lookup(&a, &disc(), &mut never).unwrap_err().to_string();
            assert!(err.contains("Nothing was sent"), "{err}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_online_lookup_sends_one_request_saves_the_answer_and_keeps_the_contact_out_of_files() {
        let dir = scratch("online");
        let a = LookupArgs {
            contact: Some(CONTACT.to_string()),
            pick: Some(1),
            ..args(dir.join("album.json"))
        };
        let mut calls = Vec::new();
        let text = lookup(&a, &disc(), &mut |url, contact| {
            calls.push((url.to_string(), contact.as_str().to_string()));
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, lookup_url(ID));
        assert_eq!(calls[0].1, CONTACT);
        let saved = dir.join(format!("musicbrainz-{ID}.json"));
        assert_eq!(fs::read_to_string(&saved).unwrap(), FIXTURE);
        assert!(!fs::read_to_string(&a.out).unwrap().contains("example.org"));
        assert!(!text.contains("example.org"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_files_stop_an_online_lookup_before_the_request() {
        let dir = scratch("online-exists");
        fs::write(dir.join(format!("musicbrainz-{ID}.json")), "old").unwrap();
        let a = LookupArgs {
            contact: Some(CONTACT.to_string()),
            ..args(dir.join("album.json"))
        };
        assert!(lookup(&a, &disc(), &mut never).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_request_writes_nothing() {
        let dir = scratch("online-fails");
        let a = LookupArgs {
            contact: Some(CONTACT.to_string()),
            ..args(dir.join("album.json"))
        };
        let err = lookup(&a, &disc(), &mut |_, _| Err("HTTP status 503".to_string()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("could not ask MusicBrainz"), "{err}");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fuzzy_lookup_needs_the_table_of_contents() {
        let dir = scratch("fuzzy");
        let a = LookupArgs {
            contact: Some(CONTACT.to_string()),
            fuzzy: true,
            ..args(dir.join("album.json"))
        };
        assert!(lookup(&a, &disc(), &mut never).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_id_report_says_no_request_was_made() {
        let text = render_ids(ID, &lookup_url(ID));
        assert!(text.contains(ID));
        assert!(text.contains("No network request was made."));
        assert!(text.contains("https://musicbrainz.org/cdtoc/"));
    }
}
