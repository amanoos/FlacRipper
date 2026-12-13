//! Album and track metadata for the FLAC files: the model, the metadata file the user edits,
//! and (in later modules of this crate) the tags and the file names.
//!
//! Nothing here uses the network, and the user's text is kept exactly as typed. It only ever
//! goes into tags and into file names (after they are made safe for Windows), never into a
//! command, a URL or a format string.

mod cdtext;
mod file;
mod model;
mod names;
mod tags;

pub use cdtext::{album_from_cdtext, template_json};
pub use file::{parse_metadata, sha256_hex, MetadataError};
pub use model::{Album, Track};
pub use names::{
    album_folder_relative, check_path_length, fitted_file_name, flac_relative_path, flat_flac_name,
    safe_component, unknown_album_folder, NamesError, MAX_PATH_CHARS,
};
pub use tags::content_tags;
