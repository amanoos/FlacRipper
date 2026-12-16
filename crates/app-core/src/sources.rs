//! Names of a disc from sources other than MusicBrainz's own service, mapped to the same
//! candidate releases, so that choosing one and writing the album file work the same way.

use ctdb::{parse_metadata_answer, Metadata, ResponseError};
use metadata::parse_metadata;
use musicbrainz::{album_file, release_url, Candidate, CandidateTrack};

/// Where a disc's names can be asked for, in the order they are tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    MusicBrainz,
    Ctdb,
}

pub const ORDER: [Source; 2] = [Source::MusicBrainz, Source::Ctdb];

impl Source {
    /// The name in commands and messages between the page and the engine.
    pub fn key(self) -> &'static str {
        match self {
            Source::MusicBrainz => "musicbrainz",
            Source::Ctdb => "ctdb",
        }
    }

    /// The name for the person.
    pub fn label(self) -> &'static str {
        match self {
            Source::MusicBrainz => "MusicBrainz",
            Source::Ctdb => "CTDB",
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Source::MusicBrainz => "musicbrainz.org",
            Source::Ctdb => "db.cue.tools",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ORDER.into_iter().find(|s| s.key() == key)
    }
}

/// A candidate chosen on the command line: `2` (MusicBrainz) or `ctdb:2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub source: Source,
    pub index: usize,
}

impl std::str::FromStr for Pick {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (source, number) = match text.split_once(':') {
            Some((key, number)) => (Source::from_key(key), number),
            None => (Some(Source::MusicBrainz), text),
        };
        let index = number.parse().ok().filter(|n| *n > 0);
        match (source, index) {
            (Some(source), Some(index)) => Ok(Pick { source, index }),
            _ => Err(format!(
                "{text:?} is not a candidate: give a number, or ctdb:N"
            )),
        }
    }
}

/// What asking the sources in turn came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain<T> {
    /// The first source with a usable candidate, and its candidates.
    pub found: Option<(Source, Vec<T>)>,
    /// The sources that could not help, and why.
    pub misses: Vec<(Source, String)>,
    /// The sources that could not be asked, or gave an answer that could not be read.
    pub failed: Vec<Source>,
}

impl<T> Chain<T> {
    /// Nothing was found and MusicBrainz, which may well know the disc, could not be asked. That
    /// is a failure to report, not an unknown disc, whatever the other sources said.
    pub fn is_outage(&self) -> bool {
        self.found.is_none() && self.failed.contains(&Source::MusicBrainz)
    }

    /// Each source that could not help, with its reason, one to a line.
    pub fn reasons(&self) -> String {
        self.misses
            .iter()
            .map(|(source, why)| format!("{}: {why}", source.label()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Ask each of `order` once until one gives a candidate. An error or an empty list moves on.
pub fn lookup_chain<T>(
    order: &[Source],
    ask: &mut dyn FnMut(Source) -> Result<Vec<T>, String>,
) -> Chain<T> {
    let mut chain = Chain {
        found: None,
        misses: Vec::new(),
        failed: Vec::new(),
    };
    for &source in order {
        match ask(source) {
            Ok(list) if !list.is_empty() => {
                chain.found = Some((source, list));
                break;
            }
            Ok(_) => chain
                .misses
                .push((source, "no release for this disc".to_string())),
            Err(why) => {
                chain.failed.push(source);
                chain.misses.push((source, why));
            }
        }
    }
    chain
}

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

/// The CTDB candidates as a person reads them on the command line.
pub fn render_sourced(list: &[Sourced]) -> String {
    let mut out = String::new();
    for sourced in list {
        let c = &sourced.candidate;
        let labels = if c.labels.is_empty() {
            "no label listed".to_string()
        } else {
            c.labels.join(", ")
        };
        out.push_str(&format!(
            "ctdb:{}. {} - {}\n   {}; {}; {}; barcode {}; disc {} of {}; from CTDB ({})\n",
            c.index,
            c.artist,
            c.title,
            c.date.as_deref().unwrap_or("no date"),
            c.country.as_deref().unwrap_or("no country"),
            labels,
            c.barcode.as_deref().unwrap_or("none"),
            c.disc,
            c.disc_total,
            sourced.provider,
        ));
        if let Some(id) = &c.release_id {
            out.push_str(&format!("   https://musicbrainz.org/release/{id}\n"));
        }
    }
    out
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
    fn a_usable_answer_stops_the_chain() {
        let mut asked = Vec::new();
        let chain = lookup_chain(&ORDER, &mut |s| {
            asked.push(s);
            Ok(vec![1])
        });
        assert_eq!(asked, [Source::MusicBrainz]);
        assert_eq!(chain.found, Some((Source::MusicBrainz, vec![1])));
        assert!(chain.misses.is_empty() && !chain.is_outage());
    }

    #[test]
    fn nothing_found_and_a_failure_both_move_on_and_are_told_apart() {
        let chain = lookup_chain(&ORDER, &mut |s| match s {
            Source::MusicBrainz => Ok(vec![]),
            Source::Ctdb => Ok(vec![2]),
        });
        assert_eq!(chain.found, Some((Source::Ctdb, vec![2])));
        assert!(!chain.is_outage());

        let chain = lookup_chain::<u8>(&ORDER, &mut |s| match s {
            Source::MusicBrainz => Err("HTTP status 503".to_string()),
            Source::Ctdb => Ok(vec![]),
        });
        assert_eq!(chain.found, None);
        assert!(
            chain.is_outage(),
            "CTDB knowing nothing does not make up for it"
        );
        let ctdb_down = lookup_chain::<u8>(&ORDER, &mut |s| match s {
            Source::MusicBrainz => Ok(vec![]),
            Source::Ctdb => Err("down".to_string()),
        });
        assert!(!ctdb_down.is_outage(), "MusicBrainz answered");
        assert_eq!(
            chain.reasons(),
            "MusicBrainz: HTTP status 503\nCTDB: no release for this disc"
        );
    }

    #[test]
    fn a_pick_names_its_source_and_a_bare_number_is_musicbrainz() {
        let pick = |t: &str| t.parse::<Pick>();
        assert_eq!(pick("2").unwrap().source, Source::MusicBrainz);
        assert_eq!(
            pick("ctdb:3").unwrap(),
            Pick {
                source: Source::Ctdb,
                index: 3
            }
        );
        for bad in ["0", "ctdb:0", "ctdb:", "other:1", "x", ""] {
            assert!(pick(bad).is_err(), "{bad}");
        }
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
