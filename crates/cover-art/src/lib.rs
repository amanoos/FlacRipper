//! Cover art: which address to ask, which redirects to follow, which images to accept.
//!
//! Everything here is a decision on strings and bytes. Nothing touches the network or the disk;
//! the request itself is the job of `cover-art-fetch`.

use flac_codec::metadata::{Picture, PictureType};
use thiserror::Error;

/// The largest picture that is put into every FLAC file.
pub const MAX_EMBED_BYTES: usize = 5 * 1024 * 1024;
/// The largest answer accepted from the server.
pub const MAX_DOWNLOAD_BYTES: u64 = 20 * 1024 * 1024;
/// How many redirects one request may follow.
pub const MAX_HOPS: usize = 3;

/// Which rendition of the front cover to ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    P250,
    P500,
    P1200,
    Original,
}

impl Size {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "250" => Some(Self::P250),
            "500" => Some(Self::P500),
            "1200" => Some(Self::P1200),
            "original" => Some(Self::Original),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UrlError {
    #[error("the MusicBrainz release ID is not a UUID")]
    NotAUuid,
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The address of a release's front cover.
pub fn front_url(release_id: &str, size: Size) -> Result<String, UrlError> {
    if !is_uuid(release_id) {
        return Err(UrlError::NotAUuid);
    }
    let suffix = match size {
        Size::P250 => "-250",
        Size::P500 => "-500",
        Size::P1200 => "-1200",
        Size::Original => "",
    };
    Ok(format!(
        "https://coverartarchive.org/release/{release_id}/front{suffix}"
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RedirectError {
    #[error("refusing to follow the redirect to {0:?}: only https addresses at coverartarchive.org or archive.org are followed")]
    Refused(String),
    #[error("more than {MAX_HOPS} redirects")]
    TooMany,
}

fn host_allowed(host: &str) -> bool {
    host == "coverartarchive.org" || host == "archive.org" || host.ends_with(".archive.org")
}

/// Decide whether the `hop`-th redirect (1 for the first) to `location` may be followed, and
/// return the address to ask next. Only absolute https addresses on the allowed hosts pass: no
/// credentials, no port, no look-alike names, no relative addresses.
pub fn check_redirect(location: &str, hop: usize) -> Result<String, RedirectError> {
    let refused = || RedirectError::Refused(location.to_string());
    if hop > MAX_HOPS {
        return Err(RedirectError::TooMany);
    }
    if !location.is_ascii() || location.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err(refused());
    }
    let rest = location
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .map(|_| &location[8..])
        .ok_or_else(refused)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.is_empty() || authority.contains(['@', ':']) {
        return Err(refused());
    }
    let host = authority.to_ascii_lowercase();
    if !host_allowed(&host) {
        return Err(refused());
    }
    Ok(format!("https://{host}{tail}"))
}

/// What the tool knows about a picture it has checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub color_depth: u32,
    pub bytes: usize,
    /// A JPEG coded progressively (start-of-frame type 2). Some players show only baseline JPEGs.
    pub progressive: bool,
}

/// What to say about a progressive JPEG. It is a warning about some players, not a verdict on the
/// picture: the file is valid and the tool embeds it as it is.
pub const PROGRESSIVE_JPEG_NOTE: &str = "this is a progressive JPEG; some players (Sony Walkman \
     models among them) show only baseline JPEGs, so the artwork may not appear on them";

/// Whether `bytes` are a JPEG whose frame header is progressive. Walks the segments up to the
/// frame header; anything it cannot read is "not progressive" (the picture was already checked).
fn is_progressive_jpeg(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return false;
    }
    let mut i = 2;
    while i + 3 < bytes.len() {
        if bytes[i] != 0xFF {
            return false;
        }
        let marker = bytes[i + 1];
        match marker {
            0xFF => {
                i += 1; // fill byte
                continue;
            }
            0x01 | 0xD0..=0xD7 => {
                i += 2; // markers without a length
                continue;
            }
            0xC2 | 0xC6 | 0xCA | 0xCE => return true,
            0xC0 | 0xC1 | 0xC3 | 0xC5 | 0xC7 | 0xC9 | 0xCB | 0xCD | 0xCF | 0xDA | 0xD9 => {
                return false;
            }
            _ => {}
        }
        let len = usize::from(bytes[i + 2]) << 8 | usize::from(bytes[i + 3]);
        if len < 2 {
            return false;
        }
        i += 2 + len;
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ImageError {
    #[error("the picture is empty")]
    Empty,
    #[error("the picture is {bytes} bytes; at most {limit} are put into every track")]
    TooLarge { bytes: usize, limit: usize },
    #[error("GIF pictures are not used; give a JPEG or PNG")]
    Gif,
    #[error("not a usable JPEG or PNG picture: {0}")]
    Unsupported(String),
}

/// Check a picture by its bytes (a server's `Content-Type` or a file's name proves nothing).
pub fn check_image(bytes: &[u8]) -> Result<ImageInfo, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::Empty);
    }
    if bytes.len() > MAX_EMBED_BYTES {
        return Err(ImageError::TooLarge {
            bytes: bytes.len(),
            limit: MAX_EMBED_BYTES,
        });
    }
    if bytes.starts_with(b"GIF") {
        return Err(ImageError::Gif);
    }
    let picture = Picture::new(PictureType::FrontCover, "", bytes)
        .map_err(|e| ImageError::Unsupported(e.to_string()))?;
    Ok(ImageInfo {
        media_type: picture.media_type,
        width: picture.width,
        height: picture.height,
        color_depth: picture.color_depth,
        bytes: bytes.len(),
        progressive: is_progressive_jpeg(bytes),
    })
}
