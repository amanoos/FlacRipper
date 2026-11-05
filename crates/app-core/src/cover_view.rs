//! Handing the saved cover picture to the window. The page loads nothing from the network, so the
//! engine reads the picture the rip stored in the output folder, checks it is a JPEG or PNG of
//! sensible size, and gives it to the page as a `data:` URL. The picture is decoration: it says
//! nothing about the rip.

use std::fs;
use std::path::Path;

use cover_art::check_image;

/// The largest picture shown in the window. Bigger ones are kept on disk but not displayed (they
/// would be slow to hand over); the Cover Art Archive's 500 px pictures are far below this.
pub const MAX_DISPLAY_BYTES: usize = 2 * 1024 * 1024;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The cover stored for the disc with this tag in `out_dir` (`cover-<tag>.jpg` or `.png`) as a
/// `data:` URL, or `None` when there is none or it cannot be shown (not a JPEG or PNG, empty, too
/// large). A cover that belongs to another disc is never found.
pub fn cover_data_url(out_dir: &Path, tag: &str) -> Option<String> {
    for png in [false, true] {
        let Ok(bytes) = fs::read(crate::names::cover_path(out_dir, tag, png)) else {
            continue;
        };
        if bytes.len() > MAX_DISPLAY_BYTES {
            continue;
        }
        // What matters is what the bytes are, not what the file is called.
        match check_image(&bytes) {
            Ok(info) if info.media_type == "image/jpeg" || info.media_type == "image/png" => {
                return Some(format!(
                    "data:{};base64,{}",
                    info.media_type,
                    base64(&bytes)
                ));
            }
            _ => continue,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    const TAG: &str = "tag000000001";

    fn scratch() -> std::path::PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("flacripper-cover-view-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The smallest thing `check_image` accepts as a PNG: signature and a header chunk.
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

    #[test]
    fn base64_matches_the_standard_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected, "{input:?}");
        }
        assert_eq!(base64(&[0xFB, 0xFF, 0xFE]), "+//+");
    }

    #[test]
    fn a_stored_cover_becomes_a_data_url_of_its_real_type() {
        let dir = scratch();
        fs::write(crate::names::cover_path(&dir, TAG, false), png(500, 500)).unwrap(); // named .jpg but is a PNG
        let url = cover_data_url(&dir, TAG).unwrap();
        assert!(url.starts_with("data:image/png;base64,"), "{url}");
        assert!(url.len() > 30);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_stored_means_no_cover() {
        let dir = scratch();
        assert_eq!(cover_data_url(&dir, TAG), None);
        assert_eq!(cover_data_url(&dir.join("missing"), TAG), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn things_that_are_not_pictures_are_not_shown() {
        let dir = scratch();
        fs::write(
            crate::names::cover_path(&dir, TAG, false),
            b"<html>not a picture</html>",
        )
        .unwrap();
        fs::write(crate::names::cover_path(&dir, TAG, true), b"").unwrap();
        assert_eq!(cover_data_url(&dir, TAG), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_that_is_too_big_to_hand_over_is_not_shown() {
        let dir = scratch();
        let mut big = png(500, 500);
        big.extend(vec![0u8; MAX_DISPLAY_BYTES]);
        fs::write(crate::names::cover_path(&dir, TAG, false), big).unwrap();
        assert_eq!(cover_data_url(&dir, TAG), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_usable_file_wins() {
        let dir = scratch();
        fs::write(crate::names::cover_path(&dir, TAG, false), b"junk").unwrap();
        fs::write(crate::names::cover_path(&dir, TAG, true), png(300, 300)).unwrap();
        assert!(cover_data_url(&dir, TAG)
            .unwrap()
            .starts_with("data:image/png"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_discs_cover_is_never_shown() {
        let dir = scratch();
        fs::write(
            crate::names::cover_path(&dir, "some-other-disc", false),
            png(500, 500),
        )
        .unwrap();
        assert_eq!(cover_data_url(&dir, TAG), None);
        assert!(cover_data_url(&dir, "some-other-disc").is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
