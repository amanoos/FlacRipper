//! The Vorbis comments a track gets from the album metadata.

use crate::model::Album;

/// The content tags for `track` (`TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `TRACKNUMBER`,
/// `TRACKTOTAL`, `DISCNUMBER`, `DISCTOTAL`, then the optional `DATE`, `GENRE` and MusicBrainz
/// identifiers that are set), or `None` if the album has no such track. A tag is written only
/// for a fact the metadata has; the text is exactly what the user typed.
pub fn content_tags(album: &Album, track: u8) -> Option<Vec<(String, String)>> {
    let t = album.track(track)?;
    let mut tags = vec![
        ("TITLE".to_string(), t.title.clone()),
        ("ARTIST".to_string(), t.artist.clone()),
        ("ALBUM".to_string(), album.title.clone()),
        ("ALBUMARTIST".to_string(), album.artist.clone()),
        ("TRACKNUMBER".to_string(), t.number.to_string()),
        ("TRACKTOTAL".to_string(), album.tracks.len().to_string()),
        ("DISCNUMBER".to_string(), album.disc.to_string()),
        ("DISCTOTAL".to_string(), album.disc_total.to_string()),
    ];
    let optional = [
        ("DATE", album.date.as_ref()),
        ("GENRE", album.genre.as_ref()),
        ("MUSICBRAINZ_ALBUMID", album.musicbrainz_release_id.as_ref()),
        (
            "MUSICBRAINZ_RELEASEGROUPID",
            album.musicbrainz_release_group_id.as_ref(),
        ),
        ("MUSICBRAINZ_TRACKID", t.musicbrainz_recording_id.as_ref()),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            tags.push((key.to_string(), value.clone()));
        }
    }
    Some(tags)
}
