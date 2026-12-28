//! The source: one disc's folder of ripped FLAC files. Opened and described here, never written.

use std::fs;
use std::path::{Path, PathBuf};

use flac_output::{read_info, FlacInfo};

use crate::error::{refused, EnhanceError};

/// One FLAC file of the disc.
#[derive(Debug, Clone)]
pub struct Track {
    pub number: u32,
    pub path: PathBuf,
    pub file: String,
    /// Samples per channel.
    pub frames: u64,
    pub info: FlacInfo,
}

/// A disc folder whose files can all be exported.
#[derive(Debug, Clone)]
pub struct Album {
    /// The folder, with links and `..` resolved.
    pub dir: PathBuf,
    /// In track number order.
    pub tracks: Vec<Track>,
    /// Cover pictures and CUE sheets, copied as they are.
    pub extras: Vec<PathBuf>,
}

impl Album {
    /// Read the folder and check that every FLAC file in it is a ripped CD track.
    pub fn open(dir: &Path) -> Result<Album, EnhanceError> {
        let shown = dir.display();
        let dir = dir
            .canonicalize()
            .map_err(|e| EnhanceError::Refused(format!("cannot open the folder {shown}: {e}")))?;
        let entries = fs::read_dir(&dir)
            .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
            .map_err(|e| EnhanceError::Refused(format!("cannot read the folder {shown}: {e}")))?;
        let mut tracks = Vec::new();
        let mut extras = Vec::new();
        for entry in entries {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            match extension(&path).as_str() {
                "flac" => tracks.push(open_track(path)?),
                "jpg" | "jpeg" | "png" | "cue" => extras.push(path),
                _ => {}
            }
        }
        if tracks.is_empty() {
            return refused(format!("there are no FLAC files in {shown}"));
        }
        tracks.sort_by_key(|t| t.number);
        if let Some(pair) = tracks.windows(2).find(|w| w[0].number == w[1].number) {
            return refused(format!(
                "{} and {} are both track {}, so their order is not known",
                pair[0].file, pair[1].file, pair[0].number
            ));
        }
        extras.sort();
        Ok(Album {
            dir,
            tracks,
            extras,
        })
    }

    /// Whether the audio of track `index` continues from the track before it. The first track,
    /// and one after a gap in the numbers, does not.
    pub fn follows_on(&self, index: usize) -> bool {
        index > 0 && self.tracks[index].number == self.tracks[index - 1].number + 1
    }

    /// Track numbers missing between the first and the last track.
    pub fn missing(&self) -> Vec<u32> {
        self.tracks
            .windows(2)
            .flat_map(|w| w[0].number + 1..w[1].number)
            .collect()
    }

    pub fn frames(&self) -> u64 {
        self.tracks.iter().map(|t| t.frames).sum()
    }
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The name of a comment, in capitals; `None` when it has no `=`.
pub(crate) fn field_of(comment: &str) -> Option<String> {
    comment
        .split_once('=')
        .map(|(field, _)| field.to_ascii_uppercase())
}

/// True for a file made by this export, which must not be processed a second time.
pub fn is_export(info: &FlacInfo) -> bool {
    info.comments
        .iter()
        .filter_map(|c| field_of(c))
        .any(|f| f.starts_with("DSP_"))
}

fn open_track(path: PathBuf) -> Result<Track, EnhanceError> {
    let file = file_name(&path);
    let info = read_info(&path)
        .map_err(|e| EnhanceError::Refused(format!("{file} cannot be read: {e}")))?;
    if (info.sample_rate, info.channels, info.bits_per_sample) != (44_100, 2, 16) {
        return refused(format!(
            "{file} has {} channels, {} bits, {} Hz; only ripped CD audio (2 channels, 16 bits, \
             44100 Hz) can be exported",
            info.channels, info.bits_per_sample, info.sample_rate
        ));
    }
    if is_export(&info) {
        return refused(format!(
            "{file} is already an export; choose the folder of the original rip"
        ));
    }
    let Some(frames) = info.frames else {
        return refused(format!("{file} does not say how long it is"));
    };
    // "3", "03" and "3/12" are all in use.
    let number = info
        .comments
        .iter()
        .filter_map(|c| c.split_once('='))
        .find(|(field, _)| field.eq_ignore_ascii_case("TRACKNUMBER"))
        .and_then(|(_, value)| value.split('/').next())
        .and_then(|n| n.trim().parse::<u32>().ok())
        .filter(|n| *n <= 999);
    let Some(number) = number else {
        return refused(format!("{file} has no usable TRACKNUMBER tag"));
    };
    Ok(Track {
        number,
        path,
        file,
        frames,
        info,
    })
}
