//! Names of a disc from sources other than MusicBrainz's own service, mapped to the same
//! candidate releases, so that choosing one and writing the album file work the same way.

use ctdb::{parse_metadata_answer, Metadata, ResponseError};
use metadata::parse_metadata;
use musicbrainz::{album_file, release_url, Candidate, CandidateTrack};

/// A candidate, and who the names come from, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sourced {
    pub provider: String,
    pub candidate: Candidate,
}

fn provider_name(source: &str) -> String {
    match source {
        "musicbrainz" => "MusicBrainz",
        "discogs" => "Discogs",
        "freedb" => "freedb",
        "" => "an unnamed source",
        other => other,
    }
    .to_string()
}

fn is_digits(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| b.is_ascii_digit())
}

/// The release's date when it is a whole `YYYY-MM-DD`, else a year from it or from the answer's
/// `year`.
fn date_of(release: &Metadata) -> Option<String> {
    let date = release.date.as_deref().unwrap_or_default();
    let parts: Vec<&str> = date.split('-').collect();
    if matches!(parts[..], [y, m, d] if is_digits(y, 4) && is_digits(m, 2) && is_digits(d, 2)) {
        return Some(date.to_string());
    }
    [parts.first().copied(), release.year.as_deref()]
        .into_iter()
        .flatten()
        .find(|year| is_digits(year, 4))
        .map(str::to_string)
}

fn candidate_of(release: &Metadata, audio_tracks: &[u8]) -> Option<Candidate> {
    let title = release.album.trim();
    let artist = release.artist.trim();
    if title.is_empty() || artist.is_empty() || release.tracks.len() != audio_tracks.len() {
        return None;
    }
    let tracks = audio_tracks
        .iter()
        .zip(&release.tracks)
        .map(|(&number, track)| {
            let name = track.name.trim();
            let by = track.other.trim();
            (!name.is_empty()).then(|| CandidateTrack {
                number,
                title: name.to_string(),
                artist: if by.is_empty() { artist } else { by }.to_string(),
                recording_id: None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    // Only MusicBrainz's identifiers mean anything to the cover lookup and the tags.
    let release_id = (release.source == "musicbrainz" && release_url(&release.id).is_some())
        .then(|| release.id.clone());
    let (disc, disc_total) = if release.disc <= release.disc_total {
        (release.disc, release.disc_total)
    } else {
        (1, 1)
    };
    Some(Candidate {
        index: 0,
        approximate: true,
        release_id,
        release_group_id: None,
        title: title.to_string(),
        artist: artist.to_string(),
        date: date_of(release),
        country: release.country.clone(),
        barcode: release.barcode.clone(),
        labels: release
            .labels
            .iter()
            .filter(|l| !l.name.is_empty())
            .map(|l| match l.other.as_str() {
                "" => l.name.clone(),
                catalogue => format!("{} ({catalogue})", l.name),
            })
            .collect(),
        format: None,
        disc,
        disc_total,
        tracks,
    })
}

/// The releases a CTDB metadata answer names for a disc with these audio tracks, numbered from 1.
/// A release that cannot name the album and every track, or whose album file the rip would
/// refuse, is left out. Every one is marked approximate: the person picks.
pub fn ctdb_candidates(text: &str, audio_tracks: &[u8]) -> Result<Vec<Sourced>, ResponseError> {
    Ok(parse_metadata_answer(text)?
        .iter()
        .filter_map(|release| {
            let candidate = candidate_of(release, audio_tracks)?;
            parse_metadata(&album_file(&candidate), audio_tracks).ok()?;
            Some((provider_name(&release.source), candidate))
        })
        .enumerate()
        .map(|(i, (provider, mut candidate))| {
            candidate.index = i + 1;
            Sourced {
                provider,
                candidate,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use metadata::parse_metadata;
    use musicbrainz::album_file;

    use super::*;

    const REAL: &str = include_str!("../../ctdb/tests/fixtures/metadata-answer.xml");

    fn answer(metadata: &str) -> String {
        format!("<ctdb>{metadata}</ctdb>")
    }

    fn release(attributes: &str, tracks: &[&str]) -> String {
        let tracks: String = tracks
            .iter()
            .map(|t| format!(r#"<track name="{t}" />"#))
            .collect();
        format!("<metadata {attributes}>{tracks}</metadata>")
    }

    #[test]
    fn the_real_answer_gives_candidates_that_write_usable_album_files() {
        let found = ctdb_candidates(REAL, &[1, 2, 3]).unwrap();
        assert_eq!(found.len(), 3);
        for (i, sourced) in found.iter().enumerate() {
            let c = &sourced.candidate;
            assert_eq!(c.index, i + 1);
            assert!(
                c.approximate,
                "a fallback candidate is never taken by itself"
            );
            assert_eq!(sourced.provider, "MusicBrainz");
            parse_metadata(&album_file(c), &[1, 2, 3]).unwrap();
        }
        let first = parse_metadata(&album_file(&found[0].candidate), &[1, 2, 3]).unwrap();
        assert_eq!(first.title, "Violin Concerto");
        assert_eq!(first.date.as_deref(), Some("1985-01-14"));
        assert_eq!(
            first.musicbrainz_release_id.as_deref(),
            Some("ad96923b-54ba-353a-9c22-7703743dbfaf")
        );
        assert_eq!(first.tracks[0].artist, "Ludwig van Beethoven");
        assert_eq!(
            found[0].candidate.labels,
            ["Deutsche Grammophon (413 818-2)"]
        );
    }

    #[test]
    fn a_release_from_elsewhere_has_no_musicbrainz_id_and_falls_back_to_the_year() {
        let text = answer(&release(
            r#"source="discogs" id="12345" album="T" artist="A" year="1999""#,
            &["one", "two"],
        ));
        let found = ctdb_candidates(&text, &[1, 2]).unwrap();
        assert_eq!(found[0].provider, "Discogs");
        assert_eq!(found[0].candidate.release_id, None);
        let album = parse_metadata(&album_file(&found[0].candidate), &[1, 2]).unwrap();
        assert_eq!(album.date.as_deref(), Some("1999"));
        assert_eq!(album.musicbrainz_release_id, None);
        assert_eq!(album.tracks[0].artist, "A", "no track artist: the album's");
    }

    #[test]
    fn releases_that_cannot_name_every_track_are_left_out() {
        let good = r#"source="freedb" album="T" artist="A""#;
        let text = answer(
            &[
                release(good, &["one"]),
                release(good, &["one", "two", "three"]),
                release(good, &["one", ""]),
                release(r#"source="freedb" album="" artist="A""#, &["one", "two"]),
                release(r#"source="freedb" album="T" artist=" ""#, &["one", "two"]),
                release(good, &["one", "bad&#9;tab"]),
                release(good, &["kept", "too"]),
            ]
            .concat(),
        );
        let found = ctdb_candidates(&text, &[1, 2]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].candidate.index, 1);
        assert_eq!(found[0].candidate.tracks[0].title, "kept");
        assert_eq!(found[0].provider, "freedb");
    }

    #[test]
    fn an_impossible_disc_number_and_an_odd_date_are_not_passed_on() {
        let text = answer(
            r#"<metadata source="discogs" album="T" artist="A" year="??" discnumber="5" disccount="2"><track name="one" /><release date="1985-00" /></metadata>"#,
        );
        let c = &ctdb_candidates(&text, &[1]).unwrap()[0].candidate;
        assert_eq!((c.disc, c.disc_total), (1, 1));
        assert_eq!(c.date.as_deref(), Some("1985"));
    }

    #[test]
    fn an_answer_that_is_not_ctdbs_is_an_error() {
        assert!(ctdb_candidates("Invalid type", &[1]).is_err());
    }
}
