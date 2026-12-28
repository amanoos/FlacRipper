//! The ripped discs under the output folder, for the export. The page gets ids, never paths, and
//! an id only ever leads to a folder found here.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

/// `Artist\Album\Disc 1` is three levels; more are allowed for folders moved by hand.
const MAX_DEPTH: usize = 6;

/// A folder with FLAC files in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumEntry {
    /// Stands for the folder in messages; the same as long as the folder keeps its place.
    pub id: String,
    /// The folder below the output folder, which names artist and album.
    pub name: String,
    pub path: PathBuf,
    pub tracks: usize,
    /// When it was ripped, as far as the files tell.
    ripped: SystemTime,
    first_file: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumList {
    /// The last ripped one first.
    pub albums: Vec<AlbumEntry>,
    /// Folders Windows would not let us look into.
    pub unreadable: usize,
}

/// The discs that can be offered for an export. Earlier exports are left out, wherever they are.
pub fn list_albums(out_dir: &Path) -> AlbumList {
    let mut list = walk(out_dir);
    // A file that cannot be read stays in the list, so that choosing it says what is wrong.
    list.albums
        .retain(|a| !flac_output::read_info(&a.first_file).is_ok_and(|i| enhance::is_export(&i)));
    list.albums
        .sort_by(|a, b| b.ripped.cmp(&a.ripped).then_with(|| a.name.cmp(&b.name)));
    list
}

/// The folder an id stands for, looked for again so that a moved folder is noticed.
pub fn find_album(out_dir: &Path, id: &str) -> Result<PathBuf, String> {
    walk(out_dir)
        .albums
        .into_iter()
        .find(|a| a.id == id)
        .map(|a| a.path)
        .ok_or_else(|| "that album is no longer in the output folder; look again".to_string())
}

fn walk(out_dir: &Path) -> AlbumList {
    let mut list = AlbumList::default();
    if out_dir.is_dir() {
        visit(out_dir, out_dir, 0, &mut list);
    }
    list
}

fn visit(out_dir: &Path, dir: &Path, depth: usize, list: &mut AlbumList) {
    let Ok(entries) = fs::read_dir(dir) else {
        list.unreadable += 1;
        return;
    };
    let mut flacs = Vec::new();
    let mut summary = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        // The type of the entry itself: links to other folders are not followed.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let ours = depth == 0 && name == enhance::EXPORT_DIR.to_lowercase();
            let unfinished = name.ends_with(".partial") || name.ends_with(".replaced");
            if !ours && !unfinished && depth < MAX_DEPTH {
                visit(out_dir, &entry.path(), depth + 1, list);
            }
        } else if kind.is_file() {
            let time = || entry.metadata().and_then(|m| m.modified()).ok();
            if name.ends_with(".flac") {
                flacs.push((entry.path(), time()));
            } else if name == "disc-summary.json" {
                summary = time();
            }
        }
    }
    // Files lying in the output folder itself are not a disc's folder.
    if depth == 0 || flacs.is_empty() {
        return;
    }
    flacs.sort();
    let name = dir
        .strip_prefix(out_dir)
        .unwrap_or(dir)
        .display()
        .to_string();
    let hash = Sha256::digest(name.as_bytes());
    list.albums.push(AlbumEntry {
        id: hash.iter().take(16).map(|b| format!("{b:02x}")).collect(),
        name,
        path: dir.to_path_buf(),
        tracks: flacs.len(),
        ripped: summary
            .or_else(|| flacs.iter().filter_map(|(_, t)| *t).max())
            .unwrap_or(SystemTime::UNIX_EPOCH),
        first_file: flacs.swap_remove(0).0,
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use super::*;

    pub(crate) struct Folder(pub PathBuf);

    impl Folder {
        pub(crate) fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("albums-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
        /// A ripped disc of short tracks at `name`, below this folder.
        pub(crate) fn disc(&self, name: &str, tracks: u32, tags: &[&str]) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir_all(&dir).unwrap();
            for n in 1..=tracks {
                let options = flac_output::WriteOptions {
                    comments: std::iter::once(format!("TRACKNUMBER={n}"))
                        .chain(tags.iter().map(|t| t.to_string()))
                        .collect(),
                    ..Default::default()
                };
                let samples: Vec<i32> = (0..12_000).map(|i| (i * 37 * n as i32) % 9_000).collect();
                let mut w = flac_output::FlacWriter::create(
                    &dir.join(format!("{n:02} - T.flac")),
                    flac_output::BitDepth::Sixteen,
                    6_000,
                    &options,
                )
                .unwrap();
                w.write(&samples).unwrap();
                w.finish().unwrap();
            }
            dir
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn date(file: &Path, seconds: u64) {
        let f = fs::File::options().append(true).open(file).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    #[test]
    fn discs_are_listed_last_ripped_first_without_exports_and_unfinished_folders() {
        let f = Folder::new("list");
        for (name, time) in [
            ("A\\Old", 1_000),
            ("B\\New\\Disc 1", 3_000),
            ("C\\Mid", 2_000),
        ] {
            let dir = f.disc(name, 2, &[]);
            fs::write(dir.join("disc-summary.json"), "{}").unwrap();
            date(&dir.join("disc-summary.json"), time);
        }
        f.disc("Enhanced\\A\\Old [warm]", 1, &[]);
        f.disc("A\\Copied export", 1, &["DSP_PROCESSED=1"]);
        f.disc("A\\Half.partial", 1, &[]);
        f.disc("A\\Aside.replaced", 1, &[]);
        fs::create_dir_all(f.0.join("A\\Empty")).unwrap();
        fs::copy(f.0.join("A\\Old\\01 - T.flac"), f.0.join("loose.flac")).unwrap();

        let list = list_albums(&f.0);
        let names: Vec<&str> = list.albums.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["B\\New\\Disc 1", "C\\Mid", "A\\Old"]);
        assert_eq!((list.albums[0].tracks, list.unreadable), (2, 0));
        for a in &list.albums {
            assert_eq!(a.id.len(), 32);
            assert_eq!(find_album(&f.0, &a.id).unwrap(), a.path);
        }
    }

    #[test]
    fn an_id_that_is_not_in_the_list_leads_nowhere() {
        let f = Folder::new("ids");
        f.disc("A\\One", 1, &[]);
        for id in ["", "..", "A\\One", "00000000000000000000000000000000"] {
            assert!(find_album(&f.0, id).unwrap_err().contains("no longer"));
        }
        let id = list_albums(&f.0).albums[0].id.clone();
        fs::rename(f.0.join("A\\One"), f.0.join("A\\Two")).unwrap();
        assert!(find_album(&f.0, &id).is_err(), "the folder has moved");
    }

    #[test]
    fn a_missing_output_folder_has_no_albums() {
        assert_eq!(
            list_albums(Path::new("C:\\no such folder")),
            AlbumList::default()
        );
    }
}
