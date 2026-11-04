use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::model::{Album, Track};

/// Longest text accepted in any one field, in bytes.
const MAX_TEXT_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetadataError {
    #[error("the metadata file is not valid: {0}")]
    Json(String),
    #[error("the disc has no audio tracks to tag")]
    NoAudioTracks,
    #[error("{0}")]
    CdText(String),
    #[error("track {0} has no entry in the metadata file")]
    MissingTrack(u8),
    #[error("track {0} is in the metadata file but is not an audio track of this disc")]
    ExtraTrack(u8),
    #[error("track {0} appears twice in the metadata file")]
    DuplicateTrack(u8),
    #[error("{0} must have some text")]
    Empty(String),
    #[error("{0} contains a control character")]
    Control(String),
    #[error("{field} is {len} bytes, longer than the {MAX_TEXT_BYTES} allowed")]
    TooLong { field: String, len: usize },
    #[error("date {0:?} is not a year (1999) or a date (1999-05-04)")]
    BadDate(String),
    #[error("{0}")]
    BadDisc(String),
    #[error("{field} {value:?} is not a MusicBrainz identifier (a UUID such as 0d5a8c3e-6c1b-4b8e-9a52-1f3c2b7d4e10)")]
    BadId { field: String, value: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAlbum {
    title: String,
    artist: String,
    date: Option<String>,
    genre: Option<String>,
    disc: Option<u32>,
    disc_total: Option<u32>,
    musicbrainz_release_id: Option<String>,
    musicbrainz_release_group_id: Option<String>,
    tracks: Vec<RawTrack>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrack {
    number: u8,
    title: String,
    artist: Option<String>,
    musicbrainz_recording_id: Option<String>,
}

/// Text that goes into a tag: not empty, no control characters, not absurdly long.
pub(crate) fn check_text(field: &str, value: &str) -> Result<(), MetadataError> {
    if value.trim().is_empty() {
        return Err(MetadataError::Empty(field.to_string()));
    }
    if value.chars().any(char::is_control) {
        return Err(MetadataError::Control(field.to_string()));
    }
    if value.len() > MAX_TEXT_BYTES {
        return Err(MetadataError::TooLong {
            field: field.to_string(),
            len: value.len(),
        });
    }
    Ok(())
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `1999` or `1999-05-04`, the forms Vorbis `DATE` tags are usually written in.
fn check_date(value: &str) -> Result<(), MetadataError> {
    let bad = || MetadataError::BadDate(value.to_string());
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = value.split('-').collect();
    match parts.as_slice() {
        [y] if digits(y, 4) => {
            if y.parse::<u32>().map_err(|_| bad())? == 0 {
                return Err(bad());
            }
            Ok(())
        }
        [y, m, d] if digits(y, 4) && digits(m, 2) && digits(d, 2) => {
            let (y, m, d) = (
                y.parse::<u32>().map_err(|_| bad())?,
                m.parse::<u32>().map_err(|_| bad())?,
                d.parse::<u32>().map_err(|_| bad())?,
            );
            if y == 0 || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
                return Err(bad());
            }
            Ok(())
        }
        _ => Err(bad()),
    }
}

/// A UUID in the usual 8-4-4-4-12 form, returned in lower case.
fn check_id(field: &str, value: &str) -> Result<String, MetadataError> {
    let bad = || MetadataError::BadId {
        field: field.to_string(),
        value: value.to_string(),
    };
    let ok = value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    if ok {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(bad())
    }
}

fn check_discs(disc: Option<u32>, total: Option<u32>) -> Result<(u32, u32), MetadataError> {
    match (disc, total) {
        (None, None) => Ok((1, 1)),
        (Some(d), Some(t)) if d >= 1 && t >= 1 && d <= t => Ok((d, t)),
        (Some(d), Some(t)) => Err(MetadataError::BadDisc(format!(
            "disc {d} of {t} does not make sense: disc must be at least 1 and not above disc_total"
        ))),
        _ => Err(MetadataError::BadDisc(
            "disc and disc_total go together: give both or neither".to_string(),
        )),
    }
}

/// Read and check a metadata file for a disc whose audio tracks are `audio_tracks`.
///
/// The whole file is checked: every field the tool does not know is an error (a typo must not
/// silently drop a tag), every audio track has exactly one entry, and nothing is tagged for a
/// track the disc does not have.
pub fn parse_metadata(text: &str, audio_tracks: &[u8]) -> Result<Album, MetadataError> {
    if audio_tracks.is_empty() {
        return Err(MetadataError::NoAudioTracks);
    }
    let raw: RawAlbum =
        serde_json::from_str(text).map_err(|e| MetadataError::Json(e.to_string()))?;

    check_text("title", &raw.title)?;
    check_text("artist", &raw.artist)?;
    if let Some(date) = &raw.date {
        check_date(date)?;
    }
    if let Some(genre) = &raw.genre {
        check_text("genre", genre)?;
    }
    let (disc, disc_total) = check_discs(raw.disc, raw.disc_total)?;
    let release_id = raw
        .musicbrainz_release_id
        .as_deref()
        .map(|v| check_id("musicbrainz_release_id", v))
        .transpose()?;
    let group_id = raw
        .musicbrainz_release_group_id
        .as_deref()
        .map(|v| check_id("musicbrainz_release_group_id", v))
        .transpose()?;

    let mut tracks = Vec::with_capacity(raw.tracks.len());
    for t in &raw.tracks {
        let which = format!("the title of track {}", t.number);
        check_text(&which, &t.title)?;
        if let Some(artist) = &t.artist {
            check_text(&format!("the artist of track {}", t.number), artist)?;
        }
        let recording_id = t
            .musicbrainz_recording_id
            .as_deref()
            .map(|v| check_id("musicbrainz_recording_id", v))
            .transpose()?;
        if tracks.iter().any(|x: &Track| x.number == t.number) {
            return Err(MetadataError::DuplicateTrack(t.number));
        }
        if !audio_tracks.contains(&t.number) {
            return Err(MetadataError::ExtraTrack(t.number));
        }
        tracks.push(Track {
            number: t.number,
            title: t.title.clone(),
            artist: t.artist.clone().unwrap_or_else(|| raw.artist.clone()),
            musicbrainz_recording_id: recording_id,
        });
    }
    if let Some(&missing) = audio_tracks
        .iter()
        .find(|n| !tracks.iter().any(|t| t.number == **n))
    {
        return Err(MetadataError::MissingTrack(missing));
    }
    tracks.sort_by_key(|t| t.number);

    Ok(Album {
        title: raw.title,
        artist: raw.artist,
        date: raw.date,
        genre: raw.genre,
        disc,
        disc_total,
        musicbrainz_release_id: release_id,
        musicbrainz_release_group_id: group_id,
        tracks,
    })
}

/// Lower-case hexadecimal SHA-256 of `bytes`, for recording which file the metadata came from.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
