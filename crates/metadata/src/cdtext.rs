//! The disc's own CD-Text as a source of metadata, and the template for a metadata file.

use drive_discovery::CdText;
use serde::Serialize;

use crate::file::{check_text, MetadataError};
use crate::model::{Album, Track};

const WRITE_A_FILE: &str = "write a metadata file instead (discovery metadata-template)";

fn missing(what: &str) -> MetadataError {
    MetadataError::CdText(format!("the disc's CD-Text has no {what}; {WRITE_A_FILE}"))
}

/// The album that the disc's CD-Text describes, for a disc whose audio tracks are
/// `audio_tracks`. Only what the disc carries is used: a missing album title, album artist or
/// track title is an error, because a tool must not guess. A track without a performer takes
/// the album artist. CD-Text for tracks the disc will not rip is ignored. The text goes through
/// the same checks as a metadata file.
pub fn album_from_cdtext(cd: &CdText, audio_tracks: &[u8]) -> Result<Album, MetadataError> {
    if audio_tracks.is_empty() {
        return Err(MetadataError::NoAudioTracks);
    }
    if cd.is_empty() {
        return Err(MetadataError::CdText(format!(
            "the disc has no CD-Text; {WRITE_A_FILE}"
        )));
    }
    let title = cd
        .album_title
        .clone()
        .ok_or_else(|| missing("album title"))?;
    let artist = cd
        .album_artist
        .clone()
        .ok_or_else(|| missing("album artist"))?;
    check_text("the album title", &title)?;
    check_text("the album artist", &artist)?;

    let mut tracks = Vec::with_capacity(audio_tracks.len());
    for &number in audio_tracks {
        let entry = cd.tracks.iter().find(|t| t.number == number);
        let track_title = entry
            .and_then(|t| t.title.clone())
            .ok_or_else(|| missing(&format!("title for track {number}")))?;
        check_text(&format!("the title of track {number}"), &track_title)?;
        let track_artist = match entry.and_then(|t| t.performer.clone()) {
            Some(performer) => {
                check_text(&format!("the artist of track {number}"), &performer)?;
                performer
            }
            None => artist.clone(),
        };
        tracks.push(Track {
            number,
            title: track_title,
            artist: track_artist,
            musicbrainz_recording_id: None,
        });
    }
    tracks.sort_by_key(|t| t.number);
    Ok(Album {
        title,
        artist,
        date: None,
        genre: None,
        disc: 1,
        disc_total: 1,
        musicbrainz_release_id: None,
        musicbrainz_release_group_id: None,
        tracks,
    })
}

#[derive(Serialize)]
struct TemplateAlbum {
    title: String,
    artist: String,
    date: Option<String>,
    genre: Option<String>,
    disc: u32,
    disc_total: u32,
    musicbrainz_release_id: Option<String>,
    musicbrainz_release_group_id: Option<String>,
    tracks: Vec<TemplateTrack>,
}

#[derive(Serialize)]
struct TemplateTrack {
    number: u8,
    title: String,
    artist: Option<String>,
    musicbrainz_recording_id: Option<String>,
}

/// A metadata file to fill in: every field the tool knows, every audio track listed, text fields
/// empty, optional ones `null`. With CD-Text, what the disc carries is filled in; the rest is
/// left for the user, and an unfilled file is refused by [`crate::parse_metadata`] with the
/// first thing that is missing.
pub fn template_json(audio_tracks: &[u8], cd: Option<&CdText>) -> String {
    let album_artist = cd.and_then(|c| c.album_artist.clone()).unwrap_or_default();
    let tracks = audio_tracks
        .iter()
        .map(|&number| {
            let entry = cd.and_then(|c| c.tracks.iter().find(|t| t.number == number));
            TemplateTrack {
                number,
                title: entry.and_then(|t| t.title.clone()).unwrap_or_default(),
                // A performer is only written when it differs from the album artist.
                artist: entry
                    .and_then(|t| t.performer.clone())
                    .filter(|p| *p != album_artist),
                musicbrainz_recording_id: None,
            }
        })
        .collect();
    let album = TemplateAlbum {
        title: cd.and_then(|c| c.album_title.clone()).unwrap_or_default(),
        artist: album_artist,
        date: None,
        genre: None,
        disc: 1,
        disc_total: 1,
        musicbrainz_release_id: None,
        musicbrainz_release_group_id: None,
        tracks,
    };
    let mut text = serde_json::to_string_pretty(&album).expect("the template serializes");
    text.push('\n');
    text
}
