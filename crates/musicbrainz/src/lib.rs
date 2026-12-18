//! MusicBrainz: the disc ID and the lookup URL.
//!
//! Nothing here touches the network. The disc ID is computed from the table of contents and the
//! URL is only built; fetching is the job of another crate.

mod answer;
mod id;
mod url;

pub use answer::{
    album_file, parse_answer, parse_answer_fuzzy, parse_release, parse_search, AnswerError,
    Candidate, CandidateTrack, SearchHit,
};
pub use id::{musicbrainz_id, musicbrainz_id_from_starts, IdError};
pub use url::{
    cdtoc_page, lookup_url, lookup_url_fuzzy, release_id_from_address, release_url, search_url,
    AddressError,
};
