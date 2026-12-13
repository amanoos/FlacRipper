//! File and folder names that are valid on Windows and cannot leave their folder.
//!
//! The text of a tag stays as the user typed it; only the name on disk is made safe.

use std::path::{Path, PathBuf};

use crate::model::Album;

/// Characters Windows does not allow in a file or folder name.
const FORBIDDEN: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Longest path, in characters, the tool will write. Windows stops at 260; the rest is room for
/// the `.partial` suffix and for the longest sibling file.
pub const MAX_PATH_CHARS: usize = 240;

const ARTIST_FOLDER_CHARS: usize = 80;
const ALBUM_FOLDER_CHARS: usize = 80;
const TITLE_CHARS: usize = 100;
/// The fewest characters of a title worth keeping in a file name that has to be shortened.
const SHORTEST_TITLE_CHARS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NamesError {
    #[error(
        "the path \"{path}\" is {len} characters, more than the {limit} the tool will write; use a \
         shorter output folder"
    )]
    PathTooLong {
        path: String,
        len: usize,
        limit: usize,
    },
}

/// True for the names Windows reserves for devices: `CON`, `PRN`, `AUX`, `NUL`, `COM1` to
/// `COM9` and `LPT1` to `LPT9`, in any case.
fn is_reserved(stem: &str) -> bool {
    let upper = stem.trim_end().to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            upper
                .strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

fn trim_end_dots_and_spaces(text: &str) -> &str {
    text.trim_end_matches(['.', ' '])
}

/// Make `text` usable as one file or folder name: forbidden characters and control characters
/// become `_`, surrounding white space and trailing dots go, a device name gets a `_`, and the
/// result is at most `max_chars` characters. It is never empty and never `.` or `..`.
pub fn safe_component(text: &str, max_chars: usize) -> String {
    let mapped: String = text
        .chars()
        .map(|c| {
            if c.is_control() || FORBIDDEN.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cut: String = mapped.trim().chars().take(max_chars).collect();
    let cut = trim_end_dots_and_spaces(&cut);
    if cut.is_empty() {
        return "_".to_string();
    }
    let (stem, rest) = match cut.find('.') {
        Some(i) => cut.split_at(i),
        None => (cut, ""),
    };
    if is_reserved(stem) {
        format!("{stem}_{rest}")
    } else {
        cut.to_string()
    }
}

/// The name `rip` has always used for a FLAC file: `track02.flac`.
pub fn flat_flac_name(track: u8) -> String {
    format!("track{track:02}.flac")
}

/// The folder one disc of an album lives in, relative to the output folder:
/// `{albumartist}/{year} - {album}/[Disc N]`. The names are made safe for Windows and cannot leave
/// the output folder. There is no year part without a date, and a `Disc N` folder only for an
/// album of more than one disc. Everything made for the disc goes here: the FLAC files, the CUE
/// sheet, the rip logs, the scan, the cover and the disc summary.
pub fn album_folder_relative(album: &Album) -> PathBuf {
    let artist = safe_component(&album.artist, ARTIST_FOLDER_CHARS);
    let title = safe_component(&album.title, ALBUM_FOLDER_CHARS);
    let album_folder = match album.year() {
        Some(year) => format!("{year} - {title}"),
        None => title,
    };
    let mut path = PathBuf::from(artist);
    path.push(album_folder);
    if album.disc_total > 1 {
        path.push(format!("Disc {}", album.disc));
    }
    path
}

/// The folder for a disc whose album name is not known: `Unknown Album - <disc id>`, so two
/// unnamed discs never share a folder.
pub fn unknown_album_folder(tag: &str) -> PathBuf {
    PathBuf::from(format!(
        "Unknown Album - {}",
        safe_component(tag, ALBUM_FOLDER_CHARS)
    ))
}

/// A file name `{start}{title}{extension}` for `folder` inside `out_dir`, with the title made safe
/// and cut to `max_chars`, or further if the full path would pass [`MAX_PATH_CHARS`]. Only the
/// title is cut, so a track number at the start and the extension stay. When the folder leaves no
/// useful room the path stays too long, and [`check_path_length`] refuses it.
pub fn fitted_file_name(
    out_dir: &Path,
    folder: &Path,
    start: &str,
    title: &str,
    max_chars: usize,
    extension: &str,
) -> String {
    // `join("")` ends the folder with a separator, so it is counted.
    let used = out_dir
        .join(folder)
        .join("")
        .display()
        .to_string()
        .chars()
        .count()
        + start.chars().count()
        + extension.chars().count();
    let room = MAX_PATH_CHARS
        .saturating_sub(used)
        .max(SHORTEST_TITLE_CHARS)
        .min(max_chars);
    format!("{start}{}{extension}", safe_component(title, room))
}

/// Where a track's FLAC file goes, relative to `out_dir`:
/// `{albumartist}/{year} - {album}/[Disc N/]{track:02} - {title}.flac`. There is no year part
/// without a date, and a `Disc N` folder only for an album of more than one disc. A long title is
/// cut in the file name so that the full path fits. `None` if the album has no such track.
pub fn flac_relative_path(out_dir: &Path, album: &Album, track: u8) -> Option<PathBuf> {
    let t = album.track(track)?;
    let folder = album_folder_relative(album);
    let name = fitted_file_name(
        out_dir,
        &folder,
        &format!("{:02} - ", t.number),
        &t.title,
        TITLE_CHARS,
        ".flac",
    );
    Some(folder.join(name))
}

/// Refuse a path the tool would not write: `out_dir` joined with `relative` must stay within
/// [`MAX_PATH_CHARS`] characters.
pub fn check_path_length(out_dir: &Path, relative: &Path) -> Result<(), NamesError> {
    let full = out_dir.join(relative);
    let text = full.display().to_string();
    let len = text.chars().count();
    if len > MAX_PATH_CHARS {
        return Err(NamesError::PathTooLong {
            path: text,
            len,
            limit: MAX_PATH_CHARS,
        });
    }
    Ok(())
}
