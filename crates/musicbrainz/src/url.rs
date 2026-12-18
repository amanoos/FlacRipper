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

/// Why a pasted text is not the address of a release. No reason repeats the text: it may be
/// long, and it came from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error(
        "paste the address of a MusicBrainz release, for example \
         https://musicbrainz.org/release/<id>, or just its ID"
    )]
    NotARelease,
    #[error("that is a group of releases; open one release and copy its address")]
    ReleaseGroup,
    #[error(
        "only addresses on musicbrainz.org are accepted: https://musicbrainz.org/release/<id>"
    )]
    OtherHost,
}

/// The longest text looked at; a real address is about 80 characters.
const MAX_ADDRESS: usize = 300;

/// Whether `text` has the shape of a release ID: 8-4-4-4-12 hexadecimal digits.
fn is_release_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The release ID in a pasted release address, or in a bare ID, in lower case. Accepted:
/// `https://musicbrainz.org/release/<id>`, optionally followed by a path of words such as
/// `/disc-ids`, a query and a fragment. Nothing else of the text is used, so only what
/// [`release_url`] builds from the ID can reach the network; the pasted address itself is never
/// fetched.
pub fn release_id_from_address(text: &str) -> Result<String, AddressError> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_ADDRESS
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(AddressError::NotARelease);
    }
    if is_release_id(text) {
        return Ok(text.to_ascii_lowercase());
    }
    let rest = text
        .get(.."https://".len())
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .map(|_| &text["https://".len()..])
        .ok_or(AddressError::NotARelease)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, after) = rest.split_at(end);
    if !host.eq_ignore_ascii_case("musicbrainz.org") {
        return Err(AddressError::OtherHost);
    }
    let path = after.split(['?', '#']).next().unwrap_or_default();
    if path.contains('%') {
        return Err(AddressError::NotARelease);
    }
    let mut segments = path.strip_prefix('/').unwrap_or_default().split('/');
    match segments.next() {
        Some("release") => {}
        Some("release-group") => return Err(AddressError::ReleaseGroup),
        _ => return Err(AddressError::NotARelease),
    }
    let id = segments
        .next()
        .filter(|id| is_release_id(id))
        .ok_or(AddressError::NotARelease)?;
    // What may follow is a page of the release (`disc-ids`), or a closing slash; never another ID
    // or anything that could be a path.
    let tail: Vec<&str> = segments.collect();
    let tail_ok = match tail.as_slice() {
        [] | [""] => true,
        [page] | [page, ""] => {
            !page.is_empty() && page.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        }
        _ => false,
    };
    if !tail_ok {
        return Err(AddressError::NotARelease);
    }
    Ok(id.to_ascii_lowercase())
}
