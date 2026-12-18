//! Finding the names of a disc from MusicBrainz for the desktop app, and keeping the one the
//! person chooses. It is the structured twin of `musicbrainz-lookup`: the same URL, the same
//! parsing, the same album file, but candidates come back as data instead of text.
//!
//! One request per disc: the raw answer is saved in the output folder, and a later lookup or
//! choice reads that file instead of asking again. The contact goes in the request header only;
//! it is never written to the answer, the album file or anywhere else here.

use std::fs;
use std::path::{Path, PathBuf};

use drive_discovery::Toc;
use metadata::{parse_metadata, sha256_hex};
use musicbrainz::{
    album_file, lookup_url, parse_answer, parse_release, parse_search, release_url, search_url,
    Candidate, SearchHit,
};
use musicbrainz_fetch::Contact;

use crate::musicbrainz_cmd::Disc;
use crate::sources::{ctdb_candidates, Sourced};

/// A short name for one particular disc, from its own table of contents (twelve hex digits). The
/// files that belong to a disc (its chosen names, its cover, its sub-channel scan) carry it in
/// their names, so one output folder can hold many discs and a disc never picks up another's.
pub fn disc_tag(toc: &Toc) -> String {
    sha256_hex(&toc.raw)[..12].to_string()
}

/// The metadata file the chosen release is written to, for the disc with this tag.
pub fn album_path(out_dir: &Path, tag: &str) -> PathBuf {
    out_dir.join(format!("album-{tag}.json"))
}

/// The cover picture stored for the disc with this tag (`cover-<tag>.jpg` or `.png`).
pub fn cover_path(out_dir: &Path, tag: &str, png: bool) -> PathBuf {
    out_dir.join(format!("cover-{tag}.{}", if png { "png" } else { "jpg" }))
}

/// The sub-channel scan stored for the disc with this tag.
pub fn scan_path(out_dir: &Path, tag: &str) -> PathBuf {
    out_dir.join(format!("subchannel-scan-{tag}.json"))
}

/// The folder everything made for this disc goes in (the FLAC files, the CUE sheet, the rip
/// logs, the scan, the cover and the disc summary), made before any of it is written. With names
/// it is `<artist>/<year> - <album>`, plus a `Disc N` sub-folder for an album of several discs,
/// each part made safe for Windows; without names `Unknown Album - <disc id>`. The names come
/// from `metadata` when a file is given, otherwise from the disc's saved names file in `out_dir`.
/// The names file and the saved MusicBrainz answer stay in `out_dir`: they are what the lookup
/// found, and the folder cannot be known before they exist.
pub fn disc_dir(out_dir: &Path, tag: &str, metadata: Option<&Path>) -> PathBuf {
    let path = metadata.map_or_else(|| album_path(out_dir, tag), Path::to_path_buf);
    match crate::metadata_cmd::load_album(&path, None) {
        Ok((album, _)) => out_dir.join(metadata::album_folder_relative(&album)),
        Err(_) => out_dir.join(metadata::unknown_album_folder(tag)),
    }
}

fn saved_answer(out_dir: &Path, disc: &Disc) -> PathBuf {
    out_dir.join(format!("musicbrainz-{}.json", disc.id))
}

/// The answer standing in for "MusicBrainz does not know this disc ID".
const NO_RELEASES: &str = r#"{"releases":[]}"#;

/// The disc-ID lookup's answer from a fetch. MusicBrainz answers HTTP 404 for a disc ID it has
/// no release for; that is an answer (no releases), not a failure, so the person can go on to
/// search by album name. Every other error stays an error.
pub fn unknown_disc_is_no_releases(
    fetched: Result<String, musicbrainz_fetch::FetchError>,
) -> Result<String, String> {
    match fetched {
        Err(musicbrainz_fetch::FetchError::Status { status: 404, .. }) => {
            Ok(NO_RELEASES.to_string())
        }
        other => other.map_err(|e| e.to_string()),
    }
}

/// What a lookup came to: the candidates, and whether a request was sent to get them.
pub struct Lookup {
    pub candidates: Vec<Candidate>,
    pub request_sent: bool,
}

/// The releases MusicBrainz lists for the disc. Uses the answer saved by an earlier lookup when
/// there is one (no request); otherwise sends exactly one request through `fetch` and saves the
/// answer.
pub fn lookup(
    disc: &Disc,
    out_dir: &Path,
    contact: &Contact,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<Lookup, String> {
    lookup_again(disc, out_dir, false, contact, fetch)
}

/// Like [`lookup`], but `ask_again` sends the request even when an answer is saved.
pub fn lookup_again(
    disc: &Disc,
    out_dir: &Path,
    ask_again: bool,
    contact: &Contact,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<Lookup, String> {
    let saved = saved_answer(out_dir, disc);
    let held = if ask_again {
        Err(std::io::ErrorKind::NotFound.into())
    } else {
        fs::read_to_string(&saved)
    };
    let (answer, request_sent) = match held {
        Ok(text) => (text, false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = fetch(&lookup_url(&disc.id), contact)
                .map_err(|e| format!("could not ask MusicBrainz: {e}"))?;
            // A disc MusicBrainz does not know is not saved: it may be added later, and the
            // next lookup should ask again.
            if text != NO_RELEASES {
                fs::create_dir_all(out_dir)
                    .and_then(|()| fs::write(&saved, &text))
                    .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
            }
            (text, true)
        }
        Err(e) => return Err(format!("cannot read {}: {e}", saved.display())),
    };
    let candidates =
        parse_answer(&answer, &disc.id, &disc.audio_tracks).map_err(|e| e.to_string())?;
    Ok(Lookup {
        candidates,
        request_sent,
    })
}

/// Write the chosen release (`index`, counting from 1, as in the candidate list) as the album
/// file of the disc with this tag. It is a draft from MusicBrainz data, checked to be a file the rip accepts, not checked
/// against the disc. An album file that was changed by hand is never replaced.
pub fn choose(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    index: usize,
) -> Result<(PathBuf, Candidate), String> {
    choose_over(disc, tag, out_dir, index, false)
}

/// Like [`choose`]; `overwrite` replaces an album file that no lookup wrote.
pub fn choose_over(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    index: usize,
    overwrite: bool,
) -> Result<(PathBuf, Candidate), String> {
    let saved = saved_answer(out_dir, disc);
    let answer = fs::read_to_string(&saved)
        .map_err(|_| "look the disc up first: there is no saved answer for it".to_string())?;
    let candidates =
        parse_answer(&answer, &disc.id, &disc.audio_tracks).map_err(|e| e.to_string())?;
    let chosen = index
        .checked_sub(1)
        .and_then(|i| candidates.get(i))
        .ok_or_else(|| {
            format!(
                "there is no candidate {index}; the list has {}",
                candidates.len()
            )
        })?;
    let text = album_file(chosen);
    parse_metadata(&text, &disc.audio_tracks).map_err(|e| {
        let which = chosen.release_id.as_deref().unwrap_or(&chosen.title);
        format!("release {which} cannot be used as it is: {e}")
    })?;
    let path = write_draft(out_dir, disc, tag, &text, overwrite)?;
    Ok((path, chosen.clone()))
}

fn ctdb_path(out_dir: &Path, tag: &str) -> PathBuf {
    out_dir.join(format!("ctdb-metadata-{tag}.xml"))
}

/// Whether the disc already has names that are not `candidate`'s, so that taking `candidate`
/// without being asked would undo a choice.
pub fn has_other_names(out_dir: &Path, tag: &str, candidate: &Candidate) -> bool {
    fs::read_to_string(album_path(out_dir, tag))
        .is_ok_and(|existing| existing != album_file(candidate))
}

/// Write `text` as the disc's album file. A file that no lookup wrote (it may have been edited
/// by hand) is only replaced when `overwrite` says so.
fn write_draft(
    out_dir: &Path,
    disc: &Disc,
    tag: &str,
    text: &str,
    overwrite: bool,
) -> Result<PathBuf, String> {
    let path = album_path(out_dir, tag);
    if let Ok(existing) = fs::read_to_string(&path) {
        if !overwrite && existing != text && !is_our_draft(out_dir, disc, tag, &existing) {
            return Err(format!(
                "{} already exists and was not written by a lookup (it may have been edited by \
                 hand), so it is not replaced",
                path.display()
            ));
        }
    }
    fs::create_dir_all(out_dir)
        .and_then(|()| fs::write(&path, text))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The releases CTDB names for the disc. A saved answer is read instead of asking again, unless
/// `ask_again`; otherwise exactly one request goes through `fetch`. An answer that names nothing
/// usable is not saved, so it is asked again next time.
pub fn ctdb_lookup(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    ask_again: bool,
    fetch: &mut dyn FnMut(&str) -> Result<String, String>,
) -> Result<Vec<Sourced>, String> {
    let saved = ctdb_path(out_dir, tag);
    if !ask_again {
        match fs::read_to_string(&saved) {
            Ok(text) => {
                return ctdb_candidates(&text, &disc.audio_tracks).map_err(|e| e.to_string())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot read {}: {e}", saved.display())),
        }
    }
    let toc = disc
        .toc
        .as_ref()
        .ok_or("the disc has no table of contents")?;
    let url = ctdb::metadata_url(toc).map_err(|e| e.to_string())?;
    let text = fetch(&url).map_err(|e| format!("could not ask CTDB: {e}"))?;
    let found = ctdb_candidates(&text, &disc.audio_tracks).map_err(|e| e.to_string())?;
    if !found.is_empty() {
        fs::create_dir_all(out_dir)
            .and_then(|()| fs::write(&saved, &text))
            .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
    }
    Ok(found)
}

/// Whether an earlier CTDB lookup saved an answer for the disc, so its list has been shown.
pub fn has_ctdb_answer(out_dir: &Path, tag: &str) -> bool {
    ctdb_path(out_dir, tag).is_file()
}

/// Write candidate `index` of the saved CTDB answer as the disc's album file.
pub fn choose_ctdb(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    index: usize,
    overwrite: bool,
) -> Result<(PathBuf, Candidate), String> {
    let saved = ctdb_path(out_dir, tag);
    let answer = fs::read_to_string(&saved)
        .map_err(|_| "look the disc up first: there is no saved CTDB answer for it".to_string())?;
    let found = ctdb_candidates(&answer, &disc.audio_tracks).map_err(|e| e.to_string())?;
    let chosen = index
        .checked_sub(1)
        .and_then(|i| found.get(i))
        .ok_or_else(|| {
            format!(
                "there is no CTDB candidate {index}; the list has {}",
                found.len()
            )
        })?
        .candidate
        .clone();
    let path = write_draft(out_dir, disc, tag, &album_file(&chosen), overwrite)?;
    Ok((path, chosen))
}

fn search_path(out_dir: &Path, tag: &str) -> PathBuf {
    out_dir.join(format!("musicbrainz-search-{tag}.json"))
}

fn release_path(out_dir: &Path, release_id: &str) -> PathBuf {
    out_dir.join(format!("musicbrainz-release-{release_id}.json"))
}

/// The releases whose title matches `text` as a pattern (every word, the last as a start) and
/// that have a medium with as many tracks as the disc. Sends exactly one request through `fetch`
/// and saves the answer for [`choose_found`]; the request holds only the typed words and the
/// disc's track count. Used when the lookup by disc ID found nothing.
pub fn search(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    text: &str,
    contact: &Contact,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<Vec<SearchHit>, String> {
    let count = disc.audio_tracks.len();
    let url = search_url(text, count).ok_or_else(|| {
        "type an album name: some letters or digits, at most 12 words".to_string()
    })?;
    let answer = fetch(&url, contact).map_err(|e| format!("could not ask MusicBrainz: {e}"))?;
    let hits = parse_search(&answer, count).map_err(|e| e.to_string())?;
    let saved = search_path(out_dir, tag);
    fs::create_dir_all(out_dir)
        .and_then(|()| fs::write(&saved, &answer))
        .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
    Ok(hits)
}

/// Whether `existing` is an album file one of our lookups wrote: a draft of a candidate from the
/// saved disc-ID answer or of a release saved by [`choose_found`]. A file changed by hand is not.
fn is_our_draft(out_dir: &Path, disc: &Disc, tag: &str, existing: &str) -> bool {
    let from_disc = fs::read_to_string(saved_answer(out_dir, disc))
        .ok()
        .and_then(|a| parse_answer(&a, &disc.id, &disc.audio_tracks).ok())
        .is_some_and(|list| list.iter().any(|c| album_file(c) == existing));
    let from_ctdb = fs::read_to_string(ctdb_path(out_dir, tag))
        .ok()
        .and_then(|a| ctdb_candidates(&a, &disc.audio_tracks).ok())
        .is_some_and(|list| list.iter().any(|s| album_file(&s.candidate) == existing));
    from_disc
        || from_ctdb
        || fs::read_dir(out_dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("musicbrainz-release-")
                    && fs::read_to_string(entry.path())
                        .ok()
                        .and_then(|a| parse_release(&a, &disc.audio_tracks).ok())
                        .is_some_and(|c| album_file(&c) == existing)
            })
}

/// A release lookup's failure in words for the person: HTTP 404 means MusicBrainz has no release
/// with that ID, which is a different thing from the service being down.
pub fn release_fetch_error(error: musicbrainz_fetch::FetchError) -> String {
    match error {
        musicbrainz_fetch::FetchError::Status { status: 404, .. } => {
            "no release has that ID (HTTP 404)".to_string()
        }
        other => other.to_string(),
    }
}

/// The saved answer for one release, after checking that `release_id` is only what a release ID
/// can be: it becomes part of a file name, so nothing else may get that far.
fn release_answer_path(out_dir: &Path, release_id: &str) -> Result<(String, PathBuf), String> {
    let url = release_url(release_id)
        .ok_or_else(|| "that is not a release ID (36 letters, digits and dashes)".to_string())?;
    Ok((url, release_path(out_dir, release_id)))
}

/// The candidate a saved release answer makes for the disc, if the file it would write is one
/// the rip accepts.
fn usable_release(answer: &str, disc: &Disc) -> Result<Candidate, String> {
    let chosen = parse_release(answer, &disc.audio_tracks).map_err(|e| e.to_string())?;
    parse_metadata(&album_file(&chosen), &disc.audio_tracks).map_err(|e| {
        let which = chosen.release_id.as_deref().unwrap_or(&chosen.title);
        format!("release {which} cannot be used as it is: {e}")
    })?;
    Ok(chosen)
}

/// One release by its ID, as a candidate for the disc, from the person's pasted address. Uses the
/// answer saved by an earlier lookup of it when there is one (no request); otherwise sends exactly
/// one request through `fetch`, for that release only. The answer is saved only when the release
/// fits the disc, so a refusal leaves nothing behind. The candidate is marked approximate: it was
/// named by the person, not found by the disc's ID.
pub fn lookup_release(
    disc: &Disc,
    out_dir: &Path,
    release_id: &str,
    contact: &Contact,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<Candidate, String> {
    let (url, saved) = release_answer_path(out_dir, release_id)?;
    match fs::read_to_string(&saved) {
        Ok(text) => usable_release(&text, disc),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text =
                fetch(&url, contact).map_err(|e| format!("could not ask MusicBrainz: {e}"))?;
            let chosen = usable_release(&text, disc)?;
            fs::create_dir_all(out_dir)
                .and_then(|()| fs::write(&saved, &text))
                .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
            Ok(chosen)
        }
        Err(e) => Err(format!("cannot read {}: {e}", saved.display())),
    }
}

/// Write the release looked up by [`lookup_release`] as the album file of the disc with this tag.
/// Sends nothing: the answer is the saved one. An album file changed by hand is never replaced.
pub fn choose_release(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    release_id: &str,
) -> Result<(PathBuf, Candidate), String> {
    let (_, saved) = release_answer_path(out_dir, release_id)?;
    let answer = fs::read_to_string(&saved)
        .map_err(|_| "look the release up first: there is no saved answer for it".to_string())?;
    let chosen = usable_release(&answer, disc)?;
    let path = write_draft(out_dir, disc, tag, &album_file(&chosen), false)?;
    Ok((path, chosen))
}

/// Write the release the person chose from the saved search (`index` as in the hit list) as the
/// album file of the disc with this tag. Asks MusicBrainz once for that release's track list
/// through `fetch`, unless the answer for it is already saved. The result is marked approximate:
/// it was found by name, not by the disc's ID. An album file changed by hand is never replaced.
pub fn choose_found(
    disc: &Disc,
    tag: &str,
    out_dir: &Path,
    index: usize,
    contact: &Contact,
    fetch: &mut dyn FnMut(&str, &Contact) -> Result<String, String>,
) -> Result<(PathBuf, Candidate), String> {
    let searched = fs::read_to_string(search_path(out_dir, tag)).map_err(|_| {
        "search for the album first: there is no saved search for this disc".to_string()
    })?;
    let hits = parse_search(&searched, disc.audio_tracks.len()).map_err(|e| e.to_string())?;
    let hit = index
        .checked_sub(1)
        .and_then(|i| hits.get(i))
        .ok_or_else(|| format!("there is no result {index}; the list has {}", hits.len()))?;
    let url = release_url(&hit.release_id)
        .ok_or_else(|| format!("{} is not a release ID", hit.release_id))?;
    let saved = release_path(out_dir, &hit.release_id);
    let answer = match fs::read_to_string(&saved) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text =
                fetch(&url, contact).map_err(|e| format!("could not ask MusicBrainz: {e}"))?;
            fs::create_dir_all(out_dir)
                .and_then(|()| fs::write(&saved, &text))
                .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
            text
        }
        Err(e) => return Err(format!("cannot read {}: {e}", saved.display())),
    };
    let chosen = parse_release(&answer, &disc.audio_tracks).map_err(|e| e.to_string())?;
    let text = album_file(&chosen);
    parse_metadata(&text, &disc.audio_tracks).map_err(|e| {
        let which = chosen.release_id.as_deref().unwrap_or(&chosen.title);
        format!("release {which} cannot be used as it is: {e}")
    })?;
    let path = write_draft(out_dir, disc, tag, &text, false)?;
    Ok((path, chosen))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    const FIXTURE: &str = include_str!("../../musicbrainz/tests/fixtures/synthetic-answer.json");
    const ID: &str = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
    const CONTACT: &str = "Test User, https://example.org/test";
    const TAG: &str = "tag000000001";

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("flacripper-names-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn disc() -> Disc {
        Disc {
            id: ID.to_string(),
            audio_tracks: vec![1, 2, 3],
            toc: None,
        }
    }

    fn contact() -> Contact {
        Contact::new(CONTACT).unwrap()
    }

    fn named(dir: &Path, extra: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let path = album_path(dir, TAG);
        fs::write(
            &path,
            format!(
                r#"{{"title":"Violin: Concerto?","artist":"Beethoven","date":"1985-06-01",{extra}
                "tracks":[{{"number":1,"title":"One"}}]}}"#
            ),
        )
        .unwrap();
        path
    }

    #[test]
    fn a_disc_with_names_gets_artist_then_year_and_album_normalized() {
        let dir = scratch();
        named(&dir, "");
        assert_eq!(
            disc_dir(&dir, TAG, None),
            dir.join("Beethoven").join("1985 - Violin_ Concerto_")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_multi_disc_album_gets_a_disc_sub_folder() {
        let dir = scratch();
        named(&dir, r#""disc":2,"disc_total":3,"#);
        assert_eq!(
            disc_dir(&dir, TAG, None),
            dir.join("Beethoven")
                .join("1985 - Violin_ Concerto_")
                .join("Disc 2")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_without_names_gets_an_unknown_album_folder_with_its_disc_id() {
        let dir = scratch();
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            disc_dir(&dir, TAG, None),
            dir.join(format!("Unknown Album - {TAG}"))
        );
        // A names file that cannot be read gives the same folder, not a panic.
        fs::write(album_path(&dir, TAG), "not json").unwrap();
        assert_eq!(
            disc_dir(&dir, TAG, None),
            dir.join(format!("Unknown Album - {TAG}"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_metadata_file_given_by_path_decides_the_folder_not_the_saved_one() {
        let dir = scratch();
        named(&dir, "");
        let other = dir.join("mine.json");
        fs::write(
            &other,
            r#"{"title":"Mine","artist":"Me","tracks":[{"number":1,"title":"One"}]}"#,
        )
        .unwrap();
        assert_eq!(
            disc_dir(&dir, TAG, Some(&other)),
            dir.join("Me").join("Mine")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_lookup_sends_one_request_and_saves_the_answer() {
        let dir = scratch();
        let mut calls = 0;
        let got = lookup(&disc(), &dir, &contact(), &mut |url, _| {
            calls += 1;
            assert!(url.contains(ID), "{url}");
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert!(got.request_sent);
        assert_eq!(got.candidates.len(), 2);
        assert!(dir.join(format!("musicbrainz-{ID}.json")).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_lookup_reads_the_saved_answer_and_sends_nothing() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        let got = lookup(&disc(), &dir, &contact(), &mut |_, _| {
            panic!("no second request may be sent")
        })
        .unwrap();
        assert!(!got.request_sent);
        assert_eq!(got.candidates.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_404_for_the_disc_id_is_no_releases_not_an_error_and_is_not_saved() {
        let dir = scratch();
        let got = lookup(&disc(), &dir, &contact(), &mut |_, _| {
            unknown_disc_is_no_releases(Err(musicbrainz_fetch::FetchError::Status {
                status: 404,
                message: r#"{"error":"Not Found"}"#.into(),
            }))
        })
        .unwrap();
        assert!(got.candidates.is_empty());
        assert!(got.request_sent);
        assert!(
            !dir.exists(),
            "an unknown disc is asked about again next time"
        );
        for status in [500u16, 503, 403] {
            let err = unknown_disc_is_no_releases(Err(musicbrainz_fetch::FetchError::Status {
                status,
                message: String::new(),
            }))
            .err()
            .unwrap();
            assert!(err.contains(&status.to_string()), "{err}");
        }
    }

    #[test]
    fn a_failed_request_saves_nothing() {
        let dir = scratch();
        let err = lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Err("HTTP 503".to_string())
        })
        .err()
        .unwrap();
        assert!(err.contains("503"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn an_unusable_answer_is_an_error() {
        let dir = scratch();
        let err = lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok("nonsense".to_string())
        })
        .err()
        .unwrap();
        assert!(!err.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    const CTDB_ANSWER: &str = r#"<ctdb><metadata source="discogs" id="1" album="From CTDB"
        artist="Band"><track name="A"/><track name="B"/><track name="C"/></metadata></ctdb>"#;

    /// The test disc with a table of contents of three audio tracks.
    fn disc_with_toc() -> Disc {
        let len = 2 + 8 * 4;
        let mut out = vec![0u8, len as u8, 1, 3];
        for (number, lba) in [(1u8, 33u32), (2, 119_773), (3, 171_105), (0xAA, 217_340)] {
            out.extend([0, 0x10, number, 0]);
            out.extend(lba.to_be_bytes());
        }
        Disc {
            toc: Some(drive_discovery::parse_toc(&out).unwrap()),
            ..disc()
        }
    }

    #[test]
    fn a_ctdb_lookup_sends_one_request_saves_the_answer_and_then_reads_it() {
        let dir = scratch();
        let mut asked = Vec::new();
        let found = ctdb_lookup(&disc_with_toc(), TAG, &dir, false, &mut |url| {
            asked.push(url.to_string());
            Ok(CTDB_ANSWER.to_string())
        })
        .unwrap();
        assert_eq!(asked.len(), 1);
        assert!(
            asked[0].ends_with("toc=33:119773:171105:217340"),
            "{}",
            asked[0]
        );
        assert_eq!(found.len(), 1);
        assert!(has_ctdb_answer(&dir, TAG));
        ctdb_lookup(&disc(), TAG, &dir, false, &mut |_| {
            panic!("no second request")
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_ctdb_answer_that_names_nothing_is_not_saved_and_a_failure_saves_nothing() {
        let dir = scratch();
        let found = ctdb_lookup(&disc_with_toc(), TAG, &dir, false, &mut |_| {
            Ok("<ctdb><entry /></ctdb>".to_string())
        })
        .unwrap();
        assert!(found.is_empty());
        let err = ctdb_lookup(&disc_with_toc(), TAG, &dir, false, &mut |_| {
            Err("HTTP status 502".to_string())
        })
        .err()
        .unwrap();
        assert!(err.contains("502"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn a_ctdb_draft_can_be_swapped_and_a_hand_edited_file_is_kept() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        ctdb_lookup(&disc_with_toc(), TAG, &dir, false, &mut |_| {
            Ok(CTDB_ANSWER.to_string())
        })
        .unwrap();
        let (path, chosen) = choose_ctdb(&disc(), TAG, &dir, 1, false).unwrap();
        assert_eq!(chosen.title, "From CTDB");
        assert!(fs::read_to_string(&path).unwrap().contains("From CTDB"));
        // From one source's draft to the other's and back.
        choose(&disc(), TAG, &dir, 1).unwrap();
        choose_ctdb(&disc(), TAG, &dir, 1, false).unwrap();
        fs::write(&path, "my own notes").unwrap();
        let err = choose_ctdb(&disc(), TAG, &dir, 1, false).err().unwrap();
        assert!(err.contains("not replaced"), "{err}");
        choose_ctdb(&disc(), TAG, &dir, 1, true).unwrap();
        assert!(choose_ctdb(&disc(), TAG, &dir, 2, false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_already_chosen_are_told_apart_from_the_release_about_to_be_kept() {
        let dir = scratch();
        let listed = lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap()
        .candidates;
        assert!(
            !has_other_names(&dir, TAG, &listed[0]),
            "nothing chosen yet"
        );
        choose(&disc(), TAG, &dir, 1).unwrap();
        assert!(!has_other_names(&dir, TAG, &listed[0]), "the same release");
        choose(&disc(), TAG, &dir, 2).unwrap();
        assert!(has_other_names(&dir, TAG, &listed[0]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn choosing_writes_an_album_file_the_rip_accepts() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        let (path, chosen) = choose(&disc(), TAG, &dir, 2).unwrap();
        assert_eq!(chosen.title, "Test Disc Two (Deluxe)");
        let album = parse_metadata(&fs::read_to_string(&path).unwrap(), &[1, 2, 3]).unwrap();
        assert_eq!(album.title, "Test Disc Two (Deluxe)");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_person_can_change_their_mind_while_the_file_is_still_our_draft() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        choose(&disc(), TAG, &dir, 1).unwrap();
        let (path, chosen) = choose(&disc(), TAG, &dir, 2).unwrap();
        assert_eq!(chosen.index, 2);
        assert!(fs::read_to_string(path).unwrap().contains("Deluxe"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hand_edited_album_file_is_never_replaced() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        fs::write(album_path(&dir, TAG), "my own notes").unwrap();
        let err = choose(&disc(), TAG, &dir, 1).err().unwrap();
        assert!(err.contains("not replaced"), "{err}");
        assert_eq!(
            fs::read_to_string(album_path(&dir, TAG)).unwrap(),
            "my own notes"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    const SEARCH_ANSWER: &str = r#"{"count":1,"releases":[{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "title":"Found By Name","artist-credit":[{"name":"Some Band","artist":{"name":"Some Band"}}],
        "media":[{"format":"CD","track-count":3}]}]}"#;
    const RELEASE_ANSWER: &str = r#"{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","title":"Found By Name",
        "artist-credit":[{"name":"Some Band","artist":{"name":"Some Band"}}],
        "media":[{"format":"CD","tracks":[{"title":"One"},{"title":"Two"},{"title":"Three"}]}]}"#;

    fn searched(dir: &Path, answer: &str) {
        search(&disc(), TAG, dir, "found", &contact(), &mut |_, _| {
            Ok(answer.to_string())
        })
        .unwrap();
    }

    #[test]
    fn a_search_sends_one_request_with_the_words_and_no_disc_id_and_saves_the_answer() {
        let dir = scratch();
        let mut asked = Vec::new();
        let hits = search(&disc(), TAG, &dir, "Found by", &contact(), &mut |url, _| {
            asked.push(url.to_string());
            Ok(SEARCH_ANSWER.to_string())
        })
        .unwrap();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].starts_with("https://musicbrainz.org/ws/2/release/?query="));
        assert!(!asked[0].contains(ID), "the disc ID is not sent");
        assert_eq!(hits.len(), 1);
        assert!(dir.join(format!("musicbrainz-search-{TAG}.json")).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_search_with_nothing_to_search_for_sends_nothing() {
        let dir = scratch();
        let err = search(&disc(), TAG, &dir, " \" ( ) ", &contact(), &mut |_, _| {
            panic!("nothing may be sent")
        })
        .err()
        .unwrap();
        assert!(err.contains("album name"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn a_failed_search_saves_nothing() {
        let dir = scratch();
        let err = search(&disc(), TAG, &dir, "x", &contact(), &mut |_, _| {
            Err("HTTP 503".to_string())
        })
        .err()
        .unwrap();
        assert!(err.contains("503"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn choosing_a_hit_asks_once_for_the_release_and_writes_an_album_file_the_rip_accepts() {
        let dir = scratch();
        searched(&dir, SEARCH_ANSWER);
        let mut asked = Vec::new();
        let (path, chosen) = choose_found(&disc(), TAG, &dir, 1, &contact(), &mut |url, _| {
            asked.push(url.to_string());
            Ok(RELEASE_ANSWER.to_string())
        })
        .unwrap();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains("/release/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa?"));
        assert!(chosen.approximate);
        let album = parse_metadata(&fs::read_to_string(&path).unwrap(), &[1, 2, 3]).unwrap();
        assert_eq!(album.title, "Found By Name");
        // The same hit again reads the saved release answer and sends nothing.
        choose_found(&disc(), TAG, &dir, 1, &contact(), &mut |_, _| {
            panic!("no second request")
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn choosing_a_hit_needs_a_saved_search_and_a_hit_that_exists() {
        let dir = scratch();
        let err = choose_found(&disc(), TAG, &dir, 1, &contact(), &mut |_, _| {
            panic!("nothing sent")
        })
        .err()
        .unwrap();
        assert!(err.contains("search for the album first"), "{err}");
        searched(&dir, SEARCH_ANSWER);
        let err = choose_found(&disc(), TAG, &dir, 2, &contact(), &mut |_, _| {
            panic!("nothing sent")
        })
        .err()
        .unwrap();
        assert!(err.contains("no result 2"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hand_edited_album_file_is_not_replaced_by_a_found_release() {
        let dir = scratch();
        searched(&dir, SEARCH_ANSWER);
        fs::write(album_path(&dir, TAG), "my own notes").unwrap();
        let err = choose_found(&disc(), TAG, &dir, 1, &contact(), &mut |_, _| {
            Ok(RELEASE_ANSWER.to_string())
        })
        .err()
        .unwrap();
        assert!(err.contains("not replaced"), "{err}");
        assert_eq!(
            fs::read_to_string(album_path(&dir, TAG)).unwrap(),
            "my own notes"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_found_release_can_be_swapped_for_another_while_the_file_is_still_our_draft() {
        let dir = scratch();
        let two = SEARCH_ANSWER.replace(
            "]}]}",
            r#"]},{"id":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb","title":"Other",
            "artist-credit":[{"name":"Some Band","artist":{"name":"Some Band"}}],
            "media":[{"track-count":3}]}]}"#,
        );
        searched(&dir, &two);
        choose_found(&disc(), TAG, &dir, 1, &contact(), &mut |_, _| {
            Ok(RELEASE_ANSWER.to_string())
        })
        .unwrap();
        let other = RELEASE_ANSWER.replace("Found By Name", "Other").replace(
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        );
        let (path, _) = choose_found(&disc(), TAG, &dir, 2, &contact(), &mut |_, _| {
            Ok(other.clone())
        })
        .unwrap();
        assert!(fs::read_to_string(path).unwrap().contains("Other"));
        let _ = fs::remove_dir_all(&dir);
    }

    const RELEASE_ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

    #[test]
    fn a_release_by_id_sends_one_request_for_that_release_only_and_saves_the_answer() {
        let dir = scratch();
        let mut asked = Vec::new();
        let found = lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |url, _| {
            asked.push(url.to_string());
            Ok(RELEASE_ANSWER.to_string())
        })
        .unwrap();
        assert_eq!(asked.len(), 1);
        assert!(asked[0].starts_with("https://musicbrainz.org/ws/2/release/aaaaaaaa-"));
        assert!(!asked[0].contains(ID), "the disc ID is not sent");
        assert!(found.approximate);
        assert_eq!(found.release_id.as_deref(), Some(RELEASE_ID));
        assert!(dir
            .join(format!("musicbrainz-release-{RELEASE_ID}.json"))
            .exists());
        // Asked again, the saved answer is read: no second request.
        lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |_, _| {
            panic!("no second request")
        })
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_that_cannot_be_used_or_fetched_is_refused_and_saves_nothing() {
        let dir = scratch();
        let err = lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |_, _| {
            Err("no release has that ID (HTTP 404)".to_string())
        })
        .unwrap_err();
        assert!(err.contains("404"), "{err}");
        let four = RELEASE_ANSWER.replace(
            r#"{"title":"Three"}"#,
            r#"{"title":"Three"},{"title":"Four"}"#,
        );
        let err = lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |_, _| {
            Ok(four.clone())
        })
        .unwrap_err();
        assert!(err.contains("3 tracks"), "{err}");
        for bad in ["../x", "not-an-id", "", &"a".repeat(40)] {
            assert!(
                lookup_release(&disc(), &dir, bad, &contact(), &mut |_, _| panic!(
                    "nothing sent"
                ))
                .is_err(),
                "{bad}"
            );
        }
        assert!(!dir.exists(), "nothing was saved");
    }

    #[test]
    fn choosing_a_looked_up_release_writes_a_draft_with_no_request() {
        let dir = scratch();
        let err = choose_release(&disc(), TAG, &dir, RELEASE_ID).unwrap_err();
        assert!(err.contains("look the release up first"), "{err}");
        lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |_, _| {
            Ok(RELEASE_ANSWER.to_string())
        })
        .unwrap();
        let (path, chosen) = choose_release(&disc(), TAG, &dir, RELEASE_ID).unwrap();
        assert_eq!(chosen.title, "Found By Name");
        let album = parse_metadata(&fs::read_to_string(&path).unwrap(), &[1, 2, 3]).unwrap();
        assert_eq!(album.title, "Found By Name");
        // A hand-edited file is kept; one of our own drafts is swapped.
        fs::write(album_path(&dir, TAG), "my own notes").unwrap();
        let err = choose_release(&disc(), TAG, &dir, RELEASE_ID).unwrap_err();
        assert!(err.contains("not replaced"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_by_address_may_replace_names_chosen_from_the_disc_lookup() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        choose(&disc(), TAG, &dir, 1).unwrap();
        lookup_release(&disc(), &dir, RELEASE_ID, &contact(), &mut |_, _| {
            Ok(RELEASE_ANSWER.to_string())
        })
        .unwrap();
        let (path, _) = choose_release(&disc(), TAG, &dir, RELEASE_ID).unwrap();
        assert!(fs::read_to_string(path).unwrap().contains("Found By Name"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_release_is_worded_for_the_person() {
        let gone = musicbrainz_fetch::FetchError::Status {
            status: 404,
            message: String::new(),
        };
        let message = release_fetch_error(gone);
        assert!(message.contains("no release has that ID"), "{message}");
    }

    #[test]
    fn a_bad_index_or_a_missing_lookup_is_refused() {
        let dir = scratch();
        let err = choose(&disc(), TAG, &dir, 1).err().unwrap();
        assert!(err.contains("look the disc up first"), "{err}");
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        for bad in [0usize, 3, 99] {
            assert!(choose(&disc(), TAG, &dir, bad).is_err(), "{bad}");
        }
        assert!(!album_path(&dir, TAG).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_contact_reaches_the_request_and_no_file() {
        let dir = scratch();
        let mut seen = String::new();
        lookup(&disc(), &dir, &contact(), &mut |_, c| {
            seen = c.user_agent();
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        assert!(
            seen.contains("example.org"),
            "the header carries the contact"
        );
        choose(&disc(), TAG, &dir, 1).unwrap();
        for entry in fs::read_dir(&dir).unwrap() {
            let body = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(
                !body.contains("Test User"),
                "the contact leaked into a file"
            );
            assert!(
                !body.contains("example.org/test"),
                "the contact leaked into a file"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn toc_with_leadout(leadout: u32) -> Toc {
        let tracks = [(1u8, 0u8, 33u32), (2, 0, 119_773)];
        let len = 2 + 8 * (tracks.len() + 1);
        let mut out = vec![(len >> 8) as u8, len as u8, 1, 2];
        for (number, control, lba) in tracks {
            out.extend([0, 0x10 | control, number, 0]);
            out.extend(lba.to_be_bytes());
        }
        out.extend([0, 0x10, 0xAA, 0]);
        out.extend(leadout.to_be_bytes());
        drive_discovery::parse_toc(&out).unwrap()
    }

    #[test]
    fn a_disc_tag_is_stable_per_disc_and_differs_between_discs() {
        let a = disc_tag(&toc_with_leadout(200_000));
        assert_eq!(a, disc_tag(&toc_with_leadout(200_000)));
        assert_ne!(a, disc_tag(&toc_with_leadout(200_001)));
        assert_eq!(a.len(), 12);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn the_files_of_two_discs_never_share_a_name() {
        let dir = std::path::Path::new("D:\\Rips");
        for (x, y) in [
            (album_path(dir, "aaa"), album_path(dir, "bbb")),
            (cover_path(dir, "aaa", false), cover_path(dir, "bbb", false)),
            (cover_path(dir, "aaa", true), cover_path(dir, "bbb", true)),
            (scan_path(dir, "aaa"), scan_path(dir, "bbb")),
        ] {
            assert_ne!(x, y);
        }
        assert_ne!(cover_path(dir, "aaa", false), cover_path(dir, "aaa", true));
    }

    #[test]
    fn names_chosen_for_one_disc_are_not_the_names_of_another() {
        let dir = scratch();
        lookup(&disc(), &dir, &contact(), &mut |_, _| {
            Ok(FIXTURE.to_string())
        })
        .unwrap();
        choose(&disc(), "disc-a", &dir, 1).unwrap();
        assert!(album_path(&dir, "disc-a").exists());
        assert!(!album_path(&dir, "disc-b").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
