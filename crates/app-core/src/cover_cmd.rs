//! `cover-check`, `cover-fetch` and the picture that `rip --cover` stores in the FLAC files.
//!
//! `cover-check` and `rip --cover` use no network. `cover-fetch` makes one announced lookup at the
//! Cover Art Archive (its redirects are followed under `cover-art`'s rules) and needs a contact
//! given at run time, which is never written to any file.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use cover_art::{check_image, front_url, ImageInfo, Size, PROGRESSIVE_JPEG_NOTE};
use cover_art_fetch::{fetch_front, Limits, Outcome};
use metadata::sha256_hex;
use musicbrainz_fetch::Contact;
use secure_rip::CoverRecord;

use crate::metadata_cmd::load_album;
use crate::read_test::Failure;

/// A picture that has been read and checked, ready to be stored in the FLAC files.
#[derive(Debug, Clone)]
pub struct CoverImage {
    /// The file as the user gave it.
    pub file: String,
    pub bytes: Vec<u8>,
    pub info: ImageInfo,
    pub sha256: String,
}

/// Read a picture file and check it by its bytes. Used before any sector is read.
pub fn load(path: &Path) -> Result<CoverImage, Failure> {
    let bytes = fs::read(path)
        .map_err(|e| Failure::Usage(format!("cannot read the cover {}: {e}", path.display())))?;
    let info = check_image(&bytes)
        .map_err(|e| Failure::Usage(format!("the cover {}: {e}", path.display())))?;
    Ok(CoverImage {
        file: path.display().to_string(),
        sha256: sha256_hex(&bytes),
        bytes,
        info,
    })
}

/// The record `rip` stores once the FLAC file has been read back with this picture in it.
pub fn record(cover: &CoverImage) -> CoverRecord {
    CoverRecord {
        file: cover.file.clone(),
        sha256: cover.sha256.clone(),
        media_type: cover.info.media_type.clone(),
        width: cover.info.width,
        height: cover.info.height,
        bytes: cover.info.bytes as u64,
        embedded: true,
        source: "user_supplied_file".to_string(),
        note: {
            let mut note = "decoration only: the picture says nothing about the rip or the disc, \
                            and the log cannot know where the file came from"
                .to_string();
            if cover.info.progressive {
                note.push_str("; ");
                note.push_str(PROGRESSIVE_JPEG_NOTE);
            }
            note
        },
    }
}

/// The sentence added to a check or a fetch when the picture is a progressive JPEG; empty
/// otherwise. The picture is still embedded exactly as it is.
fn progressive_line(info: &ImageInfo) -> String {
    if info.progressive {
        format!("Note: {PROGRESSIVE_JPEG_NOTE}. It will still be embedded as it is.\n")
    } else {
        String::new()
    }
}

// ---- cover-check ----

pub fn run_check(path: &Path) -> Result<String, Failure> {
    let cover = load(path)?;
    Ok(format!(
        "{}: {} {}x{}, {} bytes, SHA-256 {}\nrip --cover would store it as the front cover of every \
         FLAC file. No network request was made.\n{}",
        cover.file,
        cover.info.media_type,
        cover.info.width,
        cover.info.height,
        cover.info.bytes,
        cover.sha256,
        progressive_line(&cover.info)
    ))
}

// ---- cover-fetch ----

pub struct FetchArgs {
    pub metadata: PathBuf,
    pub contact: Option<String>,
    pub size: Size,
    pub out: PathBuf,
    pub overwrite: bool,
}

/// The contact in the request: the one given, else the built-in project page. A contact that is
/// given but unusable is refused, never replaced.
fn contact_of(args: &FetchArgs) -> Result<Contact, Failure> {
    match args.contact.as_deref() {
        None => Ok(Contact::project()),
        Some(given) => Contact::new(given)
            .map_err(|e| Failure::Usage(format!("--contact: {e}. Nothing was sent."))),
    }
}

/// The lookup with the network supplied, so tests need none.
pub fn fetch(
    args: &FetchArgs,
    ask: &mut dyn FnMut(&str, &Contact) -> Result<Outcome, String>,
) -> Result<String, Failure> {
    let (album, _hash) = load_album(&args.metadata, None)?;
    let release = album.musicbrainz_release_id.as_deref().ok_or_else(|| {
        Failure::Usage(format!(
            "{} has no musicbrainz_release_id, so there is no release to ask about. \
             `discovery musicbrainz-lookup` fills it in. Nothing was sent.",
            args.metadata.display()
        ))
    })?;
    let contact = contact_of(args)?;
    if !args.overwrite && args.out.exists() {
        return Err(Failure::Usage(format!(
            "{} already exists; nothing was sent. Use --overwrite to replace it.",
            args.out.display()
        )));
    }
    let url = front_url(release, args.size).map_err(|e| Failure::Usage(e.to_string()))?;
    print!(
        "Asking the Cover Art Archive for the front cover of release {release} (one lookup, \
         redirects to archive.org followed):\n  {url}\nThe requests carry a User-Agent with your \
         contact and nothing else about you.\n"
    );
    let outcome = ask(&url, &contact)
        .map_err(|e| Failure::Device(format!("could not ask the Cover Art Archive: {e}")))?;
    let (bytes, final_url) = match outcome {
        Outcome::NoCover => {
            return Ok(
                "The Cover Art Archive has no front cover for this release. Nothing was \
                       written.\n"
                    .to_string(),
            )
        }
        Outcome::Image {
            bytes, final_url, ..
        } => (bytes, final_url),
    };
    let info = check_image(&bytes).map_err(|e| {
        Failure::Usage(format!(
            "the answer is not a picture rip --cover can use: {e}. Nothing was written. A smaller \
             --size (500) gives a smaller picture."
        ))
    })?;
    if let Some(parent) = args.out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| Failure::Usage(format!("cannot create {}: {e}", parent.display())))?;
    }
    let written = if args.overwrite {
        fs::write(&args.out, &bytes)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args.out)
            .and_then(|mut f| f.write_all(&bytes))
    };
    written.map_err(|e| Failure::Usage(format!("cannot write {}: {e}", args.out.display())))?;
    Ok(format!(
        "Saved {} ({} {}x{}, {} bytes) from {final_url}.\nLook at it: the Archive's picture is \
         someone's artwork for a release you chose, not a check of your disc. Then \
         `discovery rip ... --flac --cover {}`.\n{}",
        args.out.display(),
        info.media_type,
        info.width,
        info.height,
        info.bytes,
        args.out.display(),
        progressive_line(&info)
    ))
}

pub fn run_fetch(args: &FetchArgs) -> Result<String, Failure> {
    fetch(args, &mut |url, contact| {
        fetch_front(url, contact, &Limits::default()).map_err(|e| e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("flacripper-cover-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&width.to_be_bytes());
        b.extend_from_slice(&height.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(b"IEND");
        b.extend_from_slice(&[0, 0, 0, 0]);
        b
    }

    const RELEASE: &str = "ad96923b-54ba-353a-9c22-7703743dbfaf";
    const CONTACT: &str = "Test User, https://example.org/test";

    fn album(dir: &Path, release: Option<&str>) -> PathBuf {
        let id = release.map_or("null".to_string(), |r| format!("\"{r}\""));
        let text = format!(
            r#"{{"title":"Album","artist":"Band","musicbrainz_release_id":{id},
            "tracks":[{{"number":1,"title":"One"}}]}}"#
        );
        let path = dir.join("album.json");
        fs::write(&path, text).unwrap();
        path
    }

    fn args(dir: &Path, release: Option<&str>) -> FetchArgs {
        FetchArgs {
            metadata: album(dir, release),
            contact: Some(CONTACT.to_string()),
            size: Size::P500,
            out: dir.join("cover.png"),
            overwrite: false,
        }
    }

    fn never(_: &str, _: &Contact) -> Result<Outcome, String> {
        panic!("no request may be made");
    }

    #[test]
    fn a_picture_file_is_checked_by_its_bytes_and_described() {
        let dir = scratch("check");
        fs::write(dir.join("c.png"), png(500, 480)).unwrap();
        let text = run_check(&dir.join("c.png")).unwrap();
        assert!(text.contains("image/png 500x480"), "{text}");
        assert!(text.contains("No network request was made."), "{text}");
        fs::write(dir.join("c.jpg"), b"not a picture").unwrap();
        assert!(run_check(&dir.join("c.jpg")).is_err());
        assert!(run_check(&dir.join("missing.png")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    fn jpeg(width: u16, height: u16, progressive: bool) -> Vec<u8> {
        let mut b = vec![
            0xFF,
            0xD8,
            0xFF,
            if progressive { 0xC2 } else { 0xC0 },
            0x00,
            0x11,
            8,
        ];
        b.extend_from_slice(&height.to_be_bytes());
        b.extend_from_slice(&width.to_be_bytes());
        b.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
        b.extend_from_slice(&[0xFF, 0xD9]);
        b
    }

    #[test]
    fn a_progressive_jpeg_is_flagged_in_the_check_and_the_record_and_a_baseline_one_is_not() {
        let dir = scratch("jpegflags");
        fs::write(dir.join("p.jpg"), jpeg(500, 500, true)).unwrap();
        fs::write(dir.join("b.jpg"), jpeg(500, 500, false)).unwrap();
        let text = run_check(&dir.join("p.jpg")).unwrap();
        assert!(text.contains("progressive JPEG"), "{text}");
        assert!(text.contains("still be embedded"), "{text}");
        let r = record(&load(&dir.join("p.jpg")).unwrap());
        assert!(r.note.contains("progressive JPEG"), "{}", r.note);
        assert!(
            r.note.contains("decoration"),
            "the log must still call it decoration"
        );
        assert!(r.embedded, "the picture is embedded as it is");
        let text = run_check(&dir.join("b.jpg")).unwrap();
        assert!(!text.contains("progressive"), "{text}");
        let r = record(&load(&dir.join("b.jpg")).unwrap());
        assert!(!r.note.contains("progressive"), "{}", r.note);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fetched_progressive_jpeg_is_saved_and_the_warning_is_in_the_text() {
        let dir = scratch("fetchjpegflags");
        let a = FetchArgs {
            out: dir.join("cover.jpg"),
            ..args(&dir, Some(RELEASE))
        };
        let image = jpeg(500, 500, true);
        let text = fetch(&a, &mut |_, _| {
            Ok(Outcome::Image {
                bytes: image.clone(),
                final_url: "https://archive.org/x.jpg".to_string(),
                hops: 1,
            })
        })
        .unwrap();
        assert!(text.contains("progressive JPEG"), "{text}");
        assert_eq!(
            fs::read(dir.join("cover.jpg")).unwrap(),
            image,
            "saved unchanged"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_record_says_user_supplied_and_decoration() {
        let dir = scratch("record");
        fs::write(dir.join("c.png"), png(10, 10)).unwrap();
        let cover = load(&dir.join("c.png")).unwrap();
        let r = record(&cover);
        assert_eq!(r.source, "user_supplied_file");
        assert!(r.embedded);
        assert_eq!(r.sha256.len(), 64);
        assert!(r.note.contains("decoration"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_lookup_saves_a_valid_picture_and_keeps_the_contact_out_of_files() {
        let dir = scratch("fetch");
        let a = args(&dir, Some(RELEASE));
        let image = png(500, 500);
        let mut asked = Vec::new();
        let text = fetch(&a, &mut |url, contact| {
            asked.push((url.to_string(), contact.as_str().to_string()));
            Ok(Outcome::Image {
                bytes: image.clone(),
                final_url: "https://archive.org/x.png".to_string(),
                hops: 2,
            })
        })
        .unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(
            asked[0].0,
            format!("https://coverartarchive.org/release/{RELEASE}/front-500")
        );
        assert_eq!(asked[0].1, CONTACT);
        assert_eq!(fs::read(&a.out).unwrap(), image);
        assert!(!text.contains("example.org"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_sent_with_a_bad_contact_without_a_release_or_with_an_existing_target() {
        let dir = scratch("refuse");
        let mut a = args(&dir, Some(RELEASE));
        a.contact = None;
        assert_eq!(contact_of(&a).unwrap(), Contact::project());
        a.contact = Some("just a name".to_string());
        assert!(fetch(&a, &mut never).is_err());
        let a = args(&dir, None);
        let err = fetch(&a, &mut never).unwrap_err().to_string();
        assert!(err.contains("musicbrainz_release_id"), "{err}");
        let a = args(&dir, Some(RELEASE));
        fs::write(&a.out, "mine").unwrap();
        assert!(fetch(&a, &mut never).is_err());
        assert_eq!(fs::read_to_string(&a.out).unwrap(), "mine");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_cover_and_a_non_picture_answer_write_nothing() {
        let dir = scratch("nothing");
        let a = args(&dir, Some(RELEASE));
        let text = fetch(&a, &mut |_, _| Ok(Outcome::NoCover)).unwrap();
        assert!(text.contains("no front cover"), "{text}");
        assert!(!a.out.exists());
        let err = fetch(&a, &mut |_, _| {
            Ok(Outcome::Image {
                bytes: b"<html>not a picture</html>".to_vec(),
                final_url: "https://archive.org/x".to_string(),
                hops: 1,
            })
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains("Nothing was written"), "{err}");
        assert!(!a.out.exists());
        let err = fetch(&a, &mut |_, _| Err("HTTP status 503".to_string()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("could not ask"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
