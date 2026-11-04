use serde::Serialize;

/// One audio track. `artist` is always filled in: a track without its own artist takes the
/// album artist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Track {
    pub number: u8,
    pub title: String,
    pub artist: String,
    pub musicbrainz_recording_id: Option<String>,
}

/// An album as the metadata file describes it, checked against the disc's audio tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Album {
    pub title: String,
    /// The album artist.
    pub artist: String,
    /// A year (`1999`) or a full date (`1999-05-04`).
    pub date: Option<String>,
    pub genre: Option<String>,
    pub disc: u32,
    pub disc_total: u32,
    pub musicbrainz_release_id: Option<String>,
    pub musicbrainz_release_group_id: Option<String>,
    /// In track-number order, one per audio track of the disc.
    pub tracks: Vec<Track>,
}

impl Album {
    /// The track with this number, if the album has it.
    pub fn track(&self, number: u8) -> Option<&Track> {
        self.tracks.iter().find(|t| t.number == number)
    }

    /// The four-digit year of `date`, if there is a date.
    pub fn year(&self) -> Option<&str> {
        self.date.as_deref().map(|d| &d[..4])
    }
}
