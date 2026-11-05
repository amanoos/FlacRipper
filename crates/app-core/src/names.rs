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
use musicbrainz::{album_file, lookup_url, parse_answer, Candidate};
use musicbrainz_fetch::Contact;

use crate::musicbrainz_cmd::Disc;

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

fn saved_answer(out_dir: &Path, disc: &Disc) -> PathBuf {
    out_dir.join(format!("musicbrainz-{}.json", disc.id))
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
    let saved = saved_answer(out_dir, disc);
    let (answer, request_sent) = match fs::read_to_string(&saved) {
        Ok(text) => (text, false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = fetch(&lookup_url(&disc.id), contact)
                .map_err(|e| format!("could not ask MusicBrainz: {e}"))?;
            fs::create_dir_all(out_dir)
                .and_then(|()| fs::write(&saved, &text))
                .map_err(|e| format!("cannot save {}: {e}", saved.display()))?;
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
    parse_metadata(&text, &disc.audio_tracks)
        .map_err(|e| format!("release {} cannot be used as it is: {e}", chosen.release_id))?;
    let path = album_path(out_dir, tag);
    if let Ok(existing) = fs::read_to_string(&path) {
        let is_a_draft_of_ours = candidates.iter().any(|c| album_file(c) == existing);
        if !is_a_draft_of_ours {
            return Err(format!(
                "{} already exists and was not written by a lookup (it may have been edited by \
                 hand), so it is not replaced",
                path.display()
            ));
        }
    }
    fs::create_dir_all(out_dir)
        .and_then(|()| fs::write(&path, &text))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok((path, chosen.clone()))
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
