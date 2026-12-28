//! Makes a processed copy of a ripped disc: a chosen sound profile applied to every track and
//! written to a folder of its own. The ripped files are only ever read.
//!
//! "Enhanced" means processed, not better. No `unsafe`, no network, no drive.

mod profile;

pub use profile::{
    built_in_profiles, config_hash, list_profiles, Band, Filter, ListedProfile, Profile,
    ProfileError, CEILING_DBFS, MAX_BANDS, PROFILE_SCHEMA_VERSION,
};
