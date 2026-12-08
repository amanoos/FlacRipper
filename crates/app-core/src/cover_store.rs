//! A cover the person gives the window: read and check the dropped file, and keep it as the disc's
//! cover where a fetched one would be. Writing and removing a disc's cover files happens here.

use std::fs;
use std::path::{Path, PathBuf};

use cover_art::{check_image, ImageInfo, MAX_EMBED_BYTES};

use crate::auto_cmd::stored_cover;
use crate::cover_view::{base64, cover_data_url};
use crate::names::cover_path;

/// A dropped picture shown to the person before it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedView {
    pub data_url: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    /// The disc already has a cover, and `current` shows it when it can be shown.
    pub has_current: bool,
    pub current: Option<String>,
}

struct Staged {
    tag: String,
    bytes: Vec<u8>,
    info: ImageInfo,
}

/// What was dropped on the window and not yet kept. The page never sees or names the path.
#[derive(Default)]
pub struct Pending {
    dropped: Vec<PathBuf>,
    staged: Option<Staged>,
}

impl Pending {
    pub fn dropped(&mut self, paths: Vec<PathBuf>) {
        self.dropped = paths;
        self.staged = None;
    }

    /// Read and check what was dropped, for the disc with this tag. Writes nothing.
    pub fn stage(&mut self, folder: &Path, tag: &str) -> Result<StagedView, String> {
        let paths = std::mem::take(&mut self.dropped);
        if paths.is_empty() {
            return Err("no file was dropped".to_string());
        }
        let (bytes, info) = read_dropped(&paths)?;
        let view = StagedView {
            data_url: format!("data:{};base64,{}", info.media_type, base64(&bytes)),
            media_type: info.media_type.clone(),
            width: info.width,
            height: info.height,
            bytes: bytes.len(),
            has_current: stored_cover(folder, tag).is_some(),
            current: cover_data_url(folder, tag),
        };
        self.staged = Some(Staged {
            tag: tag.to_string(),
            bytes,
            info,
        });
        Ok(view)
    }

    /// Keep the staged picture, as it was seen. `replace` says the person agreed to lose the
    /// cover the disc already has.
    pub fn apply(&mut self, folder: &Path, tag: &str, replace: bool) -> Result<(), String> {
        let staged = self
            .staged
            .as_ref()
            .filter(|s| s.tag == tag)
            .ok_or("there is no picture waiting for this disc; drop it again")?;
        if !replace && stored_cover(folder, tag).is_some() {
            return Err("this disc already has a cover".to_string());
        }
        store(folder, tag, &staged.bytes, &staged.info)?;
        self.staged = None;
        Ok(())
    }

    pub fn discard(&mut self) {
        self.staged = None;
    }
}

/// Take the disc's cover from `from` to `to` (the folder its names give it), unless `to` has one.
pub fn move_to(from: &Path, to: &Path, tag: &str) -> Result<(), String> {
    let Some(cover) = stored_cover(from, tag) else {
        return Ok(());
    };
    if from == to || stored_cover(to, tag).is_some() {
        return Ok(());
    }
    let said = |e: std::io::Error| format!("the cover could not be moved: {e}");
    fs::create_dir_all(to).map_err(said)?;
    let name = cover.file_name().ok_or("the cover has no file name")?;
    fs::rename(&cover, to.join(name)).map_err(said)?;
    // Only an emptied folder goes; anything else in it stays where it is.
    let _ = fs::remove_dir(from);
    Ok(())
}

/// Read the one dropped file and check it by its bytes. Nothing is written.
pub fn read_dropped(paths: &[PathBuf]) -> Result<(Vec<u8>, ImageInfo), String> {
    let [path] = paths else {
        return Err("Drop one picture file at a time.".to_string());
    };
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let unreadable = |e: std::io::Error| format!("{name} cannot be read: {e}.");
    let meta = fs::metadata(path).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(format!("{name} is not a file."));
    }
    // Judged by size before it is read, so a huge file is never taken into memory.
    if meta.len() > MAX_EMBED_BYTES as u64 {
        return Err(format!(
            "{name} is larger than {} MB, the most a cover may be.",
            MAX_EMBED_BYTES / (1024 * 1024)
        ));
    }
    let bytes = fs::read(path).map_err(unreadable)?;
    let info = check_image(&bytes).map_err(|e| format!("{name}: {e}."))?;
    Ok((bytes, info))
}

/// Make `bytes` (already checked) the one cover of the disc with this tag in `folder`.
pub fn store(folder: &Path, tag: &str, bytes: &[u8], info: &ImageInfo) -> Result<PathBuf, String> {
    let path = cover_path(folder, tag, info.media_type == "image/png");
    let said = |e: std::io::Error| format!("the cover could not be saved: {e}");
    fs::create_dir_all(folder).map_err(said)?;
    // Written beside it first, so a failed write leaves the old cover as it was.
    let part = path.with_extension("part");
    fs::write(&part, bytes).map_err(said)?;
    remove(folder, tag)?;
    fs::rename(&part, &path).map_err(said)?;
    Ok(path)
}

/// Delete this disc's cover files in `folder`; whether there were any.
pub fn remove(folder: &Path, tag: &str) -> Result<bool, String> {
    let mut removed = false;
    for png in [false, true] {
        match fs::remove_file(cover_path(folder, tag, png)) {
            Ok(()) => removed = true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("the cover could not be removed: {e}")),
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::names::cover_path;

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    const TAG: &str = "tag000000001";

    fn scratch() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("flacripper-cover-store-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png() -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&300u32.to_be_bytes());
        b.extend_from_slice(&200u32.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(b"IEND");
        b.extend_from_slice(&[0, 0, 0, 0]);
        b
    }

    fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_picture_is_judged_by_its_bytes_not_its_name() {
        let dir = scratch();
        let path = file(&dir, "photo.jpg", &png());
        let (bytes, info) = read_dropped(&[path]).unwrap();
        assert_eq!(bytes, png());
        assert_eq!(info.media_type, "image/png");
        assert_eq!((info.width, info.height), (300, 200));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn anything_but_one_small_enough_jpeg_or_png_is_refused() {
        let dir = scratch();
        let good = file(&dir, "good.png", &png());
        let mut big = png();
        big.resize(cover_art::MAX_EMBED_BYTES + 1, 0);
        let cases: [Vec<PathBuf>; 8] = [
            vec![],
            vec![good.clone(), good.clone()],
            vec![dir.clone()],
            vec![dir.join("missing.png")],
            vec![file(&dir, "a.txt", b"not a picture")],
            vec![file(&dir, "a.gif", b"GIF89a\x01\x00\x01\x00\x00\x00\x00;")],
            vec![file(&dir, "cut.png", &png()[..12])],
            vec![file(&dir, "big.png", &big)],
        ];
        for paths in cases {
            let said = read_dropped(&paths).unwrap_err();
            assert!(!said.is_empty(), "{paths:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn storing_leaves_exactly_one_cover_file_named_for_its_type() {
        let dir = scratch();
        let folder = dir.join("Unknown Album - x");
        let (bytes, info) = read_dropped(&[file(&dir, "p.png", &png())]).unwrap();
        // A folder that does not exist yet is made.
        let first = store(&folder, TAG, &bytes, &info).unwrap();
        assert_eq!(first, cover_path(&folder, TAG, true));
        // An older JPEG would be read first, so it has to go.
        fs::write(cover_path(&folder, TAG, false), b"older").unwrap();
        store(&folder, TAG, &bytes, &info).unwrap();
        assert!(!cover_path(&folder, TAG, false).exists());
        assert_eq!(fs::read(&first).unwrap(), bytes);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        // And the other way: a JPEG over the PNG.
        let jpeg = ImageInfo {
            media_type: "image/jpeg".to_string(),
            ..info
        };
        store(&folder, TAG, b"jpeg", &jpeg).unwrap();
        assert!(!first.exists());
        assert!(cover_path(&folder, TAG, false).exists());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dropped_picture_is_staged_then_applied_as_it_was_seen() {
        let dir = scratch();
        let source = file(&dir, "p.png", &png());
        let folder = dir.join("disc");
        let mut pending = Pending::default();
        assert!(pending.stage(&folder, TAG).is_err(), "nothing was dropped");
        pending.dropped(vec![source.clone()]);
        let view = pending.stage(&folder, TAG).unwrap();
        assert!(view.data_url.starts_with("data:image/png;base64,"));
        assert_eq!((view.width, view.height), (300, 200));
        assert!(!view.has_current);
        assert!(!folder.exists(), "staging writes nothing");
        // The file changing afterwards does not change what is stored.
        fs::write(&source, b"changed").unwrap();
        pending.apply(&folder, TAG, false).unwrap();
        assert_eq!(fs::read(cover_path(&folder, TAG, true)).unwrap(), png());
        assert!(pending.apply(&folder, TAG, true).is_err(), "used up");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stored_cover_is_replaced_only_when_told_to() {
        let dir = scratch();
        let old = cover_path(&dir, TAG, false);
        fs::write(&old, b"older").unwrap();
        let mut pending = Pending::default();
        pending.dropped(vec![file(&dir, "p.png", &png())]);
        assert!(pending.stage(&dir, TAG).unwrap().has_current);
        let said = pending.apply(&dir, TAG, false).unwrap_err();
        assert!(said.contains("already"), "{said}");
        assert_eq!(fs::read(&old).unwrap(), b"older");
        pending.apply(&dir, TAG, true).unwrap();
        assert!(!old.exists());
        assert!(cover_path(&dir, TAG, true).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_staged_for_one_disc_is_not_applied_to_another() {
        let dir = scratch();
        let mut pending = Pending::default();
        pending.dropped(vec![file(&dir, "p.png", &png())]);
        pending.stage(&dir, TAG).unwrap();
        assert!(pending.apply(&dir, "another-disc", false).is_err());
        assert!(!cover_path(&dir, "another-disc", true).exists());
        pending.dropped(vec![file(&dir, "q.png", &png())]);
        pending.stage(&dir, TAG).unwrap();
        pending.discard();
        assert!(pending.apply(&dir, TAG, false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cover_follows_the_disc_to_its_named_folder_unless_one_is_there() {
        let dir = scratch();
        let unknown = dir.join("Unknown Album - x");
        let named = dir.join("Band").join("2020 - Album");
        move_to(&unknown, &named, TAG).unwrap();
        assert!(!named.exists(), "nothing to move, nothing made");
        fs::create_dir_all(&unknown).unwrap();
        fs::write(cover_path(&unknown, TAG, true), b"mine").unwrap();
        move_to(&unknown, &named, TAG).unwrap();
        assert_eq!(fs::read(cover_path(&named, TAG, true)).unwrap(), b"mine");
        assert!(!unknown.exists(), "the emptied folder goes");
        fs::create_dir_all(&unknown).unwrap();
        fs::write(cover_path(&unknown, TAG, false), b"other").unwrap();
        move_to(&unknown, &named, TAG).unwrap();
        assert!(!cover_path(&named, TAG, false).exists());
        assert!(cover_path(&unknown, TAG, false).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_takes_only_this_discs_cover() {
        let dir = scratch();
        let other = cover_path(&dir, "some-other-disc", false);
        fs::write(&other, b"x").unwrap();
        assert!(!remove(&dir, TAG).unwrap());
        fs::write(cover_path(&dir, TAG, false), b"x").unwrap();
        fs::write(cover_path(&dir, TAG, true), b"x").unwrap();
        assert!(remove(&dir, TAG).unwrap());
        assert!(other.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
