//! Lookup URLs. Only the disc ID (and, for a fuzzy lookup, the offsets) goes into them.

use drive_discovery::Toc;

use crate::id::IdError;

const SERVICE: &str = "https://musicbrainz.org/ws/2/discid/";

/// The lookup for one disc ID, with the fields the album file needs.
pub fn lookup_url(disc_id: &str) -> String {
    format!(
        "{SERVICE}{disc_id}?fmt=json&cdstubs=no&inc=artist-credits+recordings+release-groups+labels"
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

const SEARCH_SERVICE: &str = "https://musicbrainz.org/ws/2/release/";
const MAX_WORDS: usize = 12;
const MAX_TEXT_CHARS: usize = 120;

/// The words of what the person typed, each made only of letters and digits, so nothing typed can
/// add search syntax (quotes, brackets, field names, wildcards). `AND`, `OR` and `NOT` typed in
/// capitals would be operators; they are lowered to plain words.
fn search_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .map(|w| match w.as_str() {
            "AND" | "OR" | "NOT" => w.to_lowercase(),
            _ => w,
        })
        .collect()
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The search for releases whose title matches what the person typed, as a pattern: every word
/// must be in the title and the last may be only the start of a word (`Symphony No. 5` finds
/// `Symphony No. 5 in C minor`). Only releases with a medium of `track_count` tracks are asked
/// for, so the disc's own length narrows the list. `None` when there is nothing to search for,
/// too much text, or no tracks.
pub fn search_url(text: &str, track_count: usize) -> Option<String> {
    if track_count == 0 || text.chars().count() > MAX_TEXT_CHARS {
        return None;
    }
    let mut words = search_words(text);
    if words.is_empty() || words.len() > MAX_WORDS {
        return None;
    }
    if let Some(last) = words.last_mut() {
        last.push('*');
    }
    let query = format!(
        "release:({}) AND tracksmedium:{track_count}",
        words.join(" AND ")
    );
    Some(format!(
        "{SEARCH_SERVICE}?query={}&fmt=json&limit=25",
        percent_encode(&query)
    ))
}

/// The lookup of one release by its ID, with the same fields as the disc-ID lookup. `None` unless
/// the ID has the shape of one (letters, digits and dashes only), so nothing else can be asked.
pub fn release_url(release_id: &str) -> Option<String> {
    let ok = release_id.len() == 36
        && release_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-');
    ok.then(|| {
        format!("{SEARCH_SERVICE}{release_id}?fmt=json&inc=artist-credits+recordings+release-groups+labels")
    })
}
