//! `enhance.json`, the record of an export in its own folder. File names only, no full paths.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::profile::Profile;

pub const MANIFEST_FILE: &str = "enhance.json";
const KIND: &str = "flacripper-enhanced-export";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Manifest {
    pub kind: String,
    pub schema_version: u32,
    pub render_id: String,
    pub export_date: String,
    pub tool: String,
    pub engine_version: String,
    pub encoder: String,
    pub decoder: String,
    pub profile: Profile,
    pub config_hash: String,
    /// False when the profile changes nothing and the audio was copied as it is.
    pub processed: bool,
    pub output_bits: u32,
    /// The whole disc's 16-bit PCM as one stream; the dither depends on it.
    pub disc_pcm_sha256: String,
    /// The noise added before rounding; none when the audio is unchanged.
    pub dither: Option<Dither>,
    /// Highest sample peak of the processed disc before the headroom gain; none for digital silence.
    pub peak_dbfs: Option<f64>,
    /// 0 or less: applied to every track so that the peak stays under the ceiling.
    pub headroom_gain_db: f64,
    pub ceiling_dbfs: f64,
    /// Samples limited to full scale when written (expected to be 0).
    pub clipped_samples: u64,
    pub missing_tracks: Vec<u32>,
    pub tracks: Vec<ManifestTrack>,
    /// Files copied unchanged.
    pub copied: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dither {
    pub kind: String,
    /// Hexadecimal: a JSON number cannot hold every seed exactly.
    pub seed: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ManifestTrack {
    pub number: u32,
    pub file: String,
    pub frames: u64,
    pub source_sha256: String,
    pub source_pcm_sha256: String,
    pub output_pcm_sha256: String,
}

impl Manifest {
    pub(crate) fn kind() -> String {
        KIND.to_string()
    }
}

/// The part of a manifest needed to know which files are this tool's own.
#[derive(Deserialize)]
struct Owned {
    kind: String,
    tracks: Vec<OwnedTrack>,
    copied: Vec<String>,
}

#[derive(Deserialize)]
struct OwnedTrack {
    number: u32,
    file: String,
    frames: u64,
}

/// What the manifest of an earlier export says about it.
pub(crate) struct Earlier {
    /// The files the export put there.
    pub files: Vec<String>,
    /// Track numbers and their lengths, which tell one disc from another.
    pub lengths: Vec<(u32, u64)>,
}

/// True when two lists can be of the same disc: every track number in both has one length. A new
/// rip may have more or fewer tracks, but never other lengths.
pub(crate) fn same_disc(a: &[(u32, u64)], b: &[(u32, u64)]) -> bool {
    let mut shared = 0;
    for (number, frames) in a {
        match b.iter().find(|(n, _)| n == number) {
            Some((_, other)) if other != frames => return false,
            Some(_) => shared += 1,
            None => {}
        }
    }
    shared > 0
}

/// The export in `dir`, or `None` when the folder is not one of this tool's exports.
pub(crate) fn earlier_export(dir: &Path) -> Option<Earlier> {
    let text = fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    let owned: Owned = serde_json::from_str(&text).ok()?;
    if owned.kind != KIND {
        return None;
    }
    let lengths = owned.tracks.iter().map(|t| (t.number, t.frames)).collect();
    let mut files: Vec<String> = owned.tracks.into_iter().map(|t| t.file).collect();
    files.extend(owned.copied);
    files.push(MANIFEST_FILE.to_string());
    Some(Earlier { files, lengths })
}
