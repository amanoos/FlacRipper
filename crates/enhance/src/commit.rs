//! Where an export goes and how its folder comes into being: everything is written to
//! `<folder>.partial`, which is renamed only when all of it is good. Whatever ends the export
//! before that, the partial folder goes away and the final one never appears.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use crate::album::{file_name, Album};
use crate::error::{refused, EnhanceError};
use crate::manifest::{earlier_export, same_disc, MANIFEST_FILE};

/// The folder under the output folder that holds every export.
pub const EXPORT_DIR: &str = "Enhanced";

/// Longest path, in characters, that is written. The same limit as the ripper's
/// (`metadata::MAX_PATH_CHARS`; a test in `app-core` compares them).
pub const MAX_PATH_CHARS: usize = 240;

/// Marks a partial folder as this tool's, and is held open while an export writes to it.
const MARKER_FILE: &str = "export-in-progress.txt";
const PARTIAL: &str = ".partial";
const REPLACED: &str = ".replaced";

/// `<output folder>\Enhanced\<album path> [<profile id>]`. An album outside the output folder has
/// no path under it, so its own folder name is used.
pub fn destination(output_folder: &Path, album: &Path, profile_id: &str) -> PathBuf {
    let resolved = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let album = resolved(album);
    let relative = album
        .strip_prefix(resolved(output_folder))
        .ok()
        .filter(|r| !r.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(file_name(&album)));
    let mut path = output_folder
        .join(EXPORT_DIR)
        .join(relative)
        .into_os_string();
    path.push(format!(" [{profile_id}]"));
    PathBuf::from(path)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// `path` with links resolved in the part that exists; the rest is appended as it is.
fn resolve(path: &Path) -> Result<PathBuf, EnhanceError> {
    if path.components().any(|c| c == Component::ParentDir) {
        return refused(format!("{}: `..` is not allowed here", path.display()));
    }
    let full = std::path::absolute(path)
        .map_err(|e| EnhanceError::io(format!("cannot resolve {}", path.display()), e))?;
    let mut existing = full.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return Ok(rest.iter().rev().fold(real, |p, part| p.join(part)));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                existing = parent;
            }
            _ => return refused(format!("{} does not exist", existing.display())),
        }
    }
}

/// Everything that can be refused about the destination, before anything is written.
pub(crate) fn check_destination(
    album: &Album,
    dest: &Path,
    overwrite: bool,
) -> Result<(), EnhanceError> {
    let real = resolve(dest)?;
    if real.starts_with(&album.dir) || album.dir.starts_with(&real) {
        return refused(format!(
            "{} overlaps the folder of the original rip; choose another output folder",
            dest.display()
        ));
    }

    let partial = with_suffix(dest, PARTIAL);
    let files = album
        .tracks
        .iter()
        .map(|t| t.file.clone())
        .chain(album.extras.iter().map(|p| file_name(p)))
        .chain([MANIFEST_FILE.to_string(), MARKER_FILE.to_string()]);
    for file in files {
        let chars = partial.join(file).display().to_string().chars().count();
        if chars > MAX_PATH_CHARS {
            return refused(format!(
                "the paths under {} would be too long for Windows ({chars} characters, at most \
                 {MAX_PATH_CHARS}); choose an output folder with a shorter path",
                dest.display()
            ));
        }
    }

    if dest.exists() {
        if !overwrite {
            return refused(format!(
                "{} already exists; choose to overwrite it, or another output folder",
                dest.display()
            ));
        }
        let lengths: Vec<_> = album.tracks.iter().map(|t| (t.number, t.frames)).collect();
        check_replaceable(dest, &lengths)?;
    }
    if partial.exists() {
        check_leftover(&partial)?;
    }
    Ok(())
}

/// Only this tool's export of the same disc, with nothing of the person's own added to it, may be
/// replaced. Discs from different folders can get the same destination, `Disc 1` for example.
fn check_replaceable(dest: &Path, lengths: &[(u32, u64)]) -> Result<(), EnhanceError> {
    let Some(earlier) = earlier_export(dest) else {
        return refused(format!(
            "{} was not made by this export, so it is not replaced",
            dest.display()
        ));
    };
    if !same_disc(&earlier.lengths, lengths) {
        return refused(format!(
            "{} holds the export of another disc, so it is not replaced; choose another output \
             folder",
            dest.display()
        ));
    }
    let entries = fs::read_dir(dest)
        .map_err(|e| EnhanceError::io(format!("cannot read {}", dest.display()), e))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| EnhanceError::io(format!("cannot read {}", dest.display()), e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // Files Windows makes by itself.
        let system = ["desktop.ini", "thumbs.db"].contains(&name.to_ascii_lowercase().as_str());
        if !system && !earlier.files.contains(&name) {
            return refused(format!(
                "{} holds something the export did not put there ({name}), so it is not replaced",
                dest.display()
            ));
        }
    }
    Ok(())
}

/// A partial folder left by a crash may go; one in use or not this tool's may not.
fn check_leftover(partial: &Path) -> Result<(), EnhanceError> {
    let marker = partial.join(MARKER_FILE);
    let empty = fs::read_dir(partial).is_ok_and(|mut d| d.next().is_none());
    if marker.exists() {
        return match lock(&marker, false) {
            Ok(_) => Ok(()),
            Err(_) => refused(format!(
                "another export is writing to {}",
                partial.display()
            )),
        };
    }
    if empty || earlier_export(partial).is_some() {
        return Ok(());
    }
    refused(format!(
        "{} is in the way and was not made by this export",
        partial.display()
    ))
}

/// Open the marker so that no other program can open it meanwhile.
fn lock(marker: &Path, create: bool) -> std::io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(create)
        .share_mode(0)
        .open(marker)
}

/// The partial folder of a running export. Dropped without [`Staging::commit`], it is deleted.
pub(crate) struct Staging {
    partial: PathBuf,
    dest: PathBuf,
    marker: Option<File>,
    /// Folders made on the way, outermost first; removed again if they stay empty.
    parents: Vec<PathBuf>,
    committed: bool,
}

impl Staging {
    /// Make the partial folder. [`check_destination`] has already said this is allowed.
    pub fn create(dest: &Path) -> Result<Staging, EnhanceError> {
        let partial = with_suffix(dest, PARTIAL);
        if partial.exists() {
            check_leftover(&partial)?;
            fs::remove_dir_all(&partial).map_err(|e| {
                EnhanceError::io(
                    format!("cannot remove the unfinished {}", partial.display()),
                    e,
                )
            })?;
        }
        let mut parents: Vec<PathBuf> = partial
            .ancestors()
            .skip(1)
            .take_while(|p| !p.as_os_str().is_empty() && !p.exists())
            .map(Path::to_path_buf)
            .collect();
        parents.reverse();
        let mut staging = Staging {
            partial,
            dest: dest.to_path_buf(),
            marker: None,
            parents,
            committed: false,
        };
        let made = fs::create_dir_all(&staging.partial)
            .and_then(|()| lock(&staging.partial.join(MARKER_FILE), true));
        match made {
            Ok(marker) => staging.marker = Some(marker),
            Err(e) => {
                let context = format!("cannot make the folder {}", staging.partial.display());
                return Err(EnhanceError::io(context, e));
            }
        }
        Ok(staging)
    }

    pub fn dir(&self) -> &Path {
        &self.partial
    }

    /// Give the finished folder its name. An earlier export there is moved aside first and
    /// deleted last, so there is always one whole folder. Returns something worth telling the
    /// person, if anything.
    pub fn commit(mut self, overwrite: bool) -> Result<Option<String>, EnhanceError> {
        drop(self.marker.take());
        let marker = self.partial.join(MARKER_FILE);
        fs::remove_file(&marker)
            .map_err(|e| EnhanceError::io(format!("cannot remove {}", marker.display()), e))?;

        let in_use = |path: &Path, e| {
            EnhanceError::io(
                format!(
                    "cannot rename {} (is one of its files open in another program?)",
                    path.display()
                ),
                e,
            )
        };
        let old = with_suffix(&self.dest, REPLACED);
        let replacing = self.dest.exists();
        if replacing {
            let lengths = earlier_export(&self.partial).map_or(Vec::new(), |e| e.lengths);
            check_replaceable(&self.dest, &lengths)?;
            // It was not there when the export started, so nobody agreed to replacing it.
            if !overwrite {
                return refused(format!("{} was made meanwhile", self.dest.display()));
            }
            if old.exists() {
                check_replaceable(&old, &lengths)?;
                fs::remove_dir_all(&old)
                    .map_err(|e| EnhanceError::io(format!("cannot remove {}", old.display()), e))?;
            }
            fs::rename(&self.dest, &old).map_err(|e| in_use(&self.dest, e))?;
        }
        if let Err(e) = fs::rename(&self.partial, &self.dest) {
            if replacing {
                if let Err(back) = fs::rename(&old, &self.dest) {
                    return Err(EnhanceError::io(
                        format!("the earlier export is now in {} ({back})", old.display()),
                        e,
                    ));
                }
            }
            return Err(in_use(&self.partial, e));
        }
        self.committed = true;
        if replacing {
            if let Err(e) = fs::remove_dir_all(&old) {
                return Ok(Some(format!(
                    "the earlier export could not be deleted and is in {} ({e})",
                    old.display()
                )));
            }
        }
        Ok(None)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        drop(self.marker.take());
        let _ = fs::remove_dir_all(&self.partial);
        for parent in self.parents.iter().rev() {
            // Fails, as it should, for a folder that is no longer empty.
            let _ = fs::remove_dir(parent);
        }
    }
}
