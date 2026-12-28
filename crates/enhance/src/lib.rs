//! Makes a processed copy of a ripped disc: a chosen sound profile applied to every track and
//! written to a folder of its own. The ripped files are only ever read.
//!
//! "Enhanced" means processed, not better. No `unsafe`, no network, no drive.

mod album;
mod commit;
mod error;
mod manifest;
mod profile;
mod render;
mod tags;
mod time;

pub use album::{is_export, Album, Track};
pub use commit::{destination, EXPORT_DIR, MAX_PATH_CHARS};
pub use error::EnhanceError;
pub use manifest::{Dither, Manifest, ManifestTrack, MANIFEST_FILE};
pub use profile::{
    built_in_profiles, config_hash, list_profiles, Band, Filter, ListedProfile, Profile,
    ProfileError, CEILING_DBFS, MAX_BANDS, PROFILE_SCHEMA_VERSION,
};
pub use render::{check, export, Export, ExportRequest, Hooks, Progress, Stage};

/// Goes up whenever the same profile would give different audio than before.
pub const ENGINE_VERSION: &str = "1";
