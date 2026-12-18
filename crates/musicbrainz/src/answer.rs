//! Reading a disc-ID answer into candidate releases, and writing one as an album file.
//!
//! The reader looks at a few named fields of the JSON and ignores the rest, so a field the
//! service adds later does not break it. What it needs and does not find, it does not invent:
//! a release without a title, an artist or a track list is left out of the candidates.

use serde::Serialize;
use serde_json::Value;

/// Why an answer could not be read at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    #[error("the answer is not JSON: {0}")]
    NotJson(String),
    #[error("the answer does not have the expected shape: {0}")]
    Shape(String),
    #[error("MusicBrainz answered with an error: {0}")]
    Service(String),
    /// The release was read, but none of its discs fits this disc.
    #[error("that release does not fit this disc: {0}")]
    NoFit(String),
}

/// One release that has a medium carrying this disc ID and as many tracks as the disc has audio
/// tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// 1, 2, ... in the order of the answer; what `--pick` takes.
    pub index: usize,
    /// True when the release was returned for a fuzzy (offsets) lookup and no medium carries
    /// this exact disc ID: it matches by track count and approximate layout only.
    pub approximate: bool,
    /// None when the source of the names has no MusicBrainz release for them.
    pub release_id: Option<String>,
    pub release_group_id: Option<String>,
    pub title: String,
    pub artist: String,
    /// A year or a full date; a partial date is reduced to its year.
    pub date: Option<String>,
    pub country: Option<String>,
    pub barcode: Option<String>,
    /// Each label with its catalogue number in brackets when there is one.
    pub labels: Vec<String>,
    /// The format of the matching medium (`CD`, `HDCD`, ...), if the answer says.
    pub format: Option<String>,
    /// The position of the matching medium and the number of media in the release.
    pub disc: u32,
    pub disc_total: u32,
    /// In disc order, numbered like the disc's audio tracks.
    pub tracks: Vec<CandidateTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateTrack {
    pub number: u8,
    pub title: String,
    pub artist: String,
    pub recording_id: Option<String>,
}

/// The candidates for the disc `disc_id` whose audio tracks are numbered `audio_tracks`.
///
/// An answer with no releases gives an empty list. Fuzzy answers, which list releases for other
/// disc IDs, give candidates only where a medium really carries `disc_id`.
pub fn parse_answer(
    json: &str,
    disc_id: &str,
    audio_tracks: &[u8],
) -> Result<Vec<Candidate>, AnswerError> {
    parse(json, disc_id, audio_tracks, false)
}

/// Like [`parse_answer`] for the answer to a fuzzy lookup: a release with no medium carrying
/// `disc_id` but a medium of the right track count is a candidate too, marked `approximate`.
pub fn parse_answer_fuzzy(
    json: &str,
    disc_id: &str,
    audio_tracks: &[u8],
) -> Result<Vec<Candidate>, AnswerError> {
    parse(json, disc_id, audio_tracks, true)
}

fn parse(
    json: &str,
    disc_id: &str,
    audio_tracks: &[u8],
    fuzzy: bool,
) -> Result<Vec<Candidate>, AnswerError> {
    let root: Value =
        serde_json::from_str(json).map_err(|e| AnswerError::NotJson(e.to_string()))?;
    let object = root
        .as_object()
        .ok_or_else(|| AnswerError::Shape("the top level is not an object".to_string()))?;
    if let Some(message) = object.get("error").and_then(Value::as_str) {
        return Err(AnswerError::Service(message.to_string()));
    }
    let releases = match object.get("releases") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(AnswerError::Shape("releases is not a list".to_string())),
    };
    let mut found = Vec::new();
    for release in releases {
        if let Some(mut candidate) = candidate_from(release, disc_id, audio_tracks, fuzzy) {
            candidate.index = found.len() + 1;
            found.push(candidate);
        }
    }
    Ok(found)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// The credited name: each name followed by its join phrase.
fn credit(value: &Value) -> Option<String> {
    let parts = value.as_array()?;
    let mut out = String::new();
    for part in parts {
        let name =
            text(part, "name").or_else(|| part.get("artist").and_then(|a| text(a, "name")))?;
        out.push_str(name);
        if let Some(join) = part.get("joinphrase").and_then(Value::as_str) {
            out.push_str(join);
        }
    }
    let trimmed = out.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// `2024` and `2024-11-04` stay, `2024-11` becomes `2024`, anything else is dropped.
fn date_of(release: &Value) -> Option<String> {
    let date = text(release, "date")?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = date.split('-').collect();
    match parts.as_slice() {
        [y] | [y, _] if digits(y, 4) && (parts.len() == 1 || digits(parts[1], 2)) => {
            Some((*y).to_string())
        }
        [y, m, d] if digits(y, 4) && digits(m, 2) && digits(d, 2) => Some(date.to_string()),
        _ => None,
    }
}

fn candidate_from(
    release: &Value,
    disc_id: &str,
    audio_tracks: &[u8],
    fuzzy: bool,
) -> Option<Candidate> {
    let release_id = text(release, "id")?.to_string();
    let title = text(release, "title")?.to_string();
    let artist = credit(release.get("artist-credit")?)?;
    let media = release.get("media")?.as_array()?;
    let exact = media.iter().enumerate().find_map(|(i, m)| {
        let carries = m
            .get("discs")?
            .as_array()?
            .iter()
            .any(|d| text(d, "id") == Some(disc_id));
        carries.then_some((i, m))
    });
    // Media that do not list discs at all (the request does not ask for them) cannot be told
    // apart by disc ID; the service returned this release for the ID, so the medium with the
    // right number of tracks is taken.
    let lists_discs = media.iter().any(|m| m.get("discs").is_some());
    let by_count = || {
        media.iter().enumerate().find(|(_, m)| {
            m.get("tracks")
                .and_then(Value::as_array)
                .is_some_and(|t| t.len() == audio_tracks.len())
        })
    };
    let approximate = exact.is_none() && lists_discs;
    let (position, medium) = match exact {
        Some(found) => found,
        None if !lists_discs => by_count()?,
        None if fuzzy => media.iter().enumerate().find(|(_, m)| {
            m.get("tracks")
                .and_then(Value::as_array)
                .is_some_and(|t| t.len() == audio_tracks.len())
        })?,
        None => return None,
    };
    let listed = medium.get("tracks")?.as_array()?;
    if listed.len() != audio_tracks.len() {
        return None;
    }
    let mut tracks = Vec::with_capacity(listed.len());
    for (i, track) in listed.iter().enumerate() {
        let recording = track.get("recording");
        let track_artist = track
            .get("artist-credit")
            .and_then(credit)
            .or_else(|| {
                recording
                    .and_then(|r| r.get("artist-credit"))
                    .and_then(credit)
            })
            .unwrap_or_else(|| artist.clone());
        tracks.push(CandidateTrack {
            number: audio_tracks[i],
            title: text(track, "title")
                .or_else(|| recording.and_then(|r| text(r, "title")))?
                .to_string(),
            artist: track_artist,
            recording_id: recording.and_then(|r| text(r, "id")).map(str::to_string),
        });
    }
    let labels = release
        .get("label-info")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|l| {
                    let name = l.get("label").and_then(|x| text(x, "name"))?;
                    Some(match text(l, "catalog-number") {
                        Some(number) => format!("{name} ({number})"),
                        None => name.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Candidate {
        index: 0,
        approximate,
        release_id: Some(release_id),
        release_group_id: release
            .get("release-group")
            .and_then(|g| text(g, "id"))
            .map(str::to_string),
        title,
        artist,
        date: date_of(release),
        country: text(release, "country").map(str::to_string),
        barcode: text(release, "barcode").map(str::to_string),
        labels,
        format: text(medium, "format").map(str::to_string),
        disc: u32::try_from(position + 1).ok()?,
        disc_total: u32::try_from(media.len()).ok()?,
        tracks,
    })
}

#[derive(Serialize)]
struct FileTrack<'a> {
    number: u8,
    title: &'a str,
    artist: Option<&'a str>,
    musicbrainz_recording_id: Option<&'a str>,
}

#[derive(Serialize)]
struct FileAlbum<'a> {
    title: &'a str,
    artist: &'a str,
    date: Option<&'a str>,
    genre: Option<&'a str>,
    disc: u32,
    disc_total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    musicbrainz_release_id: Option<&'a str>,
    musicbrainz_release_group_id: Option<&'a str>,
    tracks: Vec<FileTrack<'a>>,
}

/// The candidate as a metadata file (`docs/metadata-file.md`). The genre is left empty: genres
/// are not part of the CC0 core data this module uses.
pub fn album_file(candidate: &Candidate) -> String {
    let tracks = candidate
        .tracks
        .iter()
        .map(|t| FileTrack {
            number: t.number,
            title: &t.title,
            artist: (t.artist != candidate.artist).then_some(t.artist.as_str()),
            musicbrainz_recording_id: t.recording_id.as_deref(),
        })
        .collect();
    let file = FileAlbum {
        title: &candidate.title,
        artist: &candidate.artist,
        date: candidate.date.as_deref(),
        genre: None,
        disc: candidate.disc,
        disc_total: candidate.disc_total,
        musicbrainz_release_id: candidate.release_id.as_deref(),
        musicbrainz_release_group_id: candidate.release_group_id.as_deref(),
        tracks,
    };
    let mut text = serde_json::to_string_pretty(&file).unwrap_or_default();
    text.push('\n');
    text
}

/// One release a search by name found, before its track list is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// 1, 2, ... in the order of the answer.
    pub index: usize,
    pub release_id: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub country: Option<String>,
    pub barcode: Option<String>,
    pub labels: Vec<String>,
    pub format: Option<String>,
    pub disc_total: u32,
    /// The track count of the medium that has as many tracks as the disc.
    pub track_count: usize,
}

/// The releases of a search answer that have a medium of `audio_track_count` tracks. A release
/// without a title or an artist is left out, as in [`parse_answer`].
pub fn parse_search(json: &str, audio_track_count: usize) -> Result<Vec<SearchHit>, AnswerError> {
    let root: Value =
        serde_json::from_str(json).map_err(|e| AnswerError::NotJson(e.to_string()))?;
    let object = root
        .as_object()
        .ok_or_else(|| AnswerError::Shape("the top level is not an object".to_string()))?;
    if let Some(message) = object.get("error").and_then(Value::as_str) {
        return Err(AnswerError::Service(message.to_string()));
    }
    let releases = match object.get("releases") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(AnswerError::Shape("releases is not a list".to_string())),
    };
    let mut hits = Vec::new();
    for release in releases {
        if let Some(mut hit) = hit_from(release, audio_track_count) {
            hit.index = hits.len() + 1;
            hits.push(hit);
        }
    }
    Ok(hits)
}

fn hit_from(release: &Value, audio_track_count: usize) -> Option<SearchHit> {
    let media = release.get("media")?.as_array()?;
    let medium = media.iter().find(|m| {
        m.get("track-count").and_then(Value::as_u64) == u64::try_from(audio_track_count).ok()
    })?;
    let labels = release
        .get("label-info")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|l| {
                    let name = l.get("label").and_then(|x| text(x, "name"))?;
                    Some(match text(l, "catalog-number") {
                        Some(number) => format!("{name} ({number})"),
                        None => name.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SearchHit {
        index: 0,
        release_id: text(release, "id")?.to_string(),
        title: text(release, "title")?.to_string(),
        artist: credit(release.get("artist-credit")?)?,
        date: date_of(release),
        country: text(release, "country").map(str::to_string),
        barcode: text(release, "barcode").map(str::to_string),
        labels,
        format: text(medium, "format").map(str::to_string),
        disc_total: u32::try_from(media.len()).ok()?,
        track_count: audio_track_count,
    })
}

/// Why no medium of the release fits: the disc's length and the lengths the release has.
fn no_matching_medium(release: &Value, wanted: usize) -> String {
    let mut sizes: Vec<usize> = release
        .get("media")
        .and_then(Value::as_array)
        .map(|media| {
            media
                .iter()
                .filter_map(|m| m.get("tracks").and_then(Value::as_array).map(Vec::len))
                .collect()
        })
        .unwrap_or_default();
    sizes.dedup();
    if sizes.contains(&wanted) {
        return format!("the release has no medium with {wanted} tracks and titles");
    }
    let has = match sizes.as_slice() {
        [] => "the release lists no tracks".to_string(),
        [one] => format!("its disc has {one} tracks"),
        [rest @ .., last] => {
            let rest: Vec<String> = rest.iter().map(usize::to_string).collect();
            format!("its discs have {} and {last} tracks", rest.join(", "))
        }
    };
    format!("this disc has {wanted} tracks, but {has}")
}

/// The answer to the lookup of one release, as a candidate for a disc with these audio tracks.
/// It was found by name, not by the disc's ID, so it is marked `approximate`: nothing says this
/// release's medium is this disc. The medium taken is the first with as many tracks as the disc.
pub fn parse_release(json: &str, audio_tracks: &[u8]) -> Result<Candidate, AnswerError> {
    let root: Value =
        serde_json::from_str(json).map_err(|e| AnswerError::NotJson(e.to_string()))?;
    if let Some(message) = root.get("error").and_then(Value::as_str) {
        return Err(AnswerError::Service(message.to_string()));
    }
    let mut candidate = candidate_from(&root, "", audio_tracks, true)
        .ok_or_else(|| AnswerError::NoFit(no_matching_medium(&root, audio_tracks.len())))?;
    candidate.index = 1;
    candidate.approximate = true;
    Ok(candidate)
}
