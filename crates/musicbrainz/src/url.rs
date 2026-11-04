//! Lookup URLs. Only the disc ID (and, for a fuzzy lookup, the offsets) goes into them.

use drive_discovery::Toc;

use crate::id::IdError;

const SERVICE: &str = "https://musicbrainz.org/ws/2/discid/";

/// The lookup for one disc ID, with the fields the album file needs.
pub fn lookup_url(disc_id: &str) -> String {
    format!(
        "{SERVICE}{disc_id}?fmt=json&cdstubs=no&inc=artist-credits+recordings+release-groups+discids+labels"
    )
}

/// The same lookup with the table of contents added, so that MusicBrainz may match a disc whose
/// ID differs a little (`--fuzzy`): first track, track count, lead-out, then each track's start,
/// every address as sector + 150.
pub fn lookup_url_fuzzy(disc_id: &str, toc: &Toc) -> Result<String, IdError> {
    if !toc.complete {
        return Err(IdError::IncompleteToc);
    }
    let leadout = toc.leadout_lba.ok_or(IdError::NoLeadout)?;
    let first = toc.tracks.first().ok_or(IdError::NoTracks)?;
    let mut url = format!(
        "{}&toc={}+{}+{}",
        lookup_url(disc_id),
        first.number,
        toc.tracks.len(),
        leadout + 150
    );
    for track in &toc.tracks {
        url.push('+');
        url.push_str(&(track.lba_start + 150).to_string());
    }
    Ok(url)
}

/// The page on musicbrainz.org that shows the releases for a disc ID (for the owner to open).
pub fn cdtoc_page(disc_id: &str) -> String {
    format!("https://musicbrainz.org/cdtoc/{disc_id}")
}
