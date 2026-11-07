//! The cover-art decisions: the lookup URL, which redirects may be followed, which images are
//! accepted. Images are tiny hand-built headers; nothing here touches the network.

use cover_art::{
    check_image, check_redirect, front_url, ImageError, RedirectError, Size, UrlError,
    MAX_EMBED_BYTES,
};

const RELEASE: &str = "ad96923b-54ba-353a-9c22-7703743dbfaf";

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&[8, 2, 0, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 0]); // CRC, not checked by the reader
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(b"IEND");
    b.extend_from_slice(&[0, 0, 0, 0]);
    b
}

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 8];
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&width.to_be_bytes());
    b.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    b.extend_from_slice(&[0xFF, 0xD9]);
    b
}

/// The same picture header, but coded as a progressive JPEG (start-of-frame type 2).
fn progressive_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut b = jpeg(width, height);
    b[3] = 0xC2;
    b
}

#[test]
fn a_baseline_jpeg_and_a_png_are_not_progressive_and_a_progressive_jpeg_is() {
    assert!(!check_image(&jpeg(500, 480)).unwrap().progressive);
    assert!(!check_image(&png(500, 500)).unwrap().progressive);
    assert!(
        check_image(&progressive_jpeg(500, 480))
            .unwrap()
            .progressive
    );
}

#[test]
fn a_comment_or_app_segment_before_the_frame_does_not_hide_the_frame_type() {
    // SOI, an APP0 segment of 4 bytes, then the progressive frame header.
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
    b.extend_from_slice(&progressive_jpeg(300, 300)[2..]);
    assert!(check_image(&b).unwrap().progressive);
    let mut c = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46];
    c.extend_from_slice(&jpeg(300, 300)[2..]);
    assert!(!check_image(&c).unwrap().progressive);
}

#[test]
fn the_progressive_note_names_the_risk_without_calling_the_picture_bad() {
    let note = cover_art::PROGRESSIVE_JPEG_NOTE;
    assert!(note.contains("progressive"));
    assert!(note.contains("baseline"));
    assert!(!note.to_lowercase().contains("corrupt"));
}

#[test]
fn the_front_url_names_the_release_and_the_size() {
    let base = format!("https://coverartarchive.org/release/{RELEASE}/front");
    assert_eq!(front_url(RELEASE, Size::Original).unwrap(), base);
    assert_eq!(
        front_url(RELEASE, Size::P250).unwrap(),
        format!("{base}-250")
    );
    assert_eq!(
        front_url(RELEASE, Size::P500).unwrap(),
        format!("{base}-500")
    );
    assert_eq!(
        front_url(RELEASE, Size::P1200).unwrap(),
        format!("{base}-1200")
    );
}

#[test]
fn a_release_id_that_is_not_a_uuid_is_refused() {
    for bad in [
        "",
        "not-a-uuid",
        "ad96923b-54ba-353a-9c22",
        "../etc/passwd",
        "ad96923b-54ba-353a-9c22-7703743dbfa?",
    ] {
        assert_eq!(front_url(bad, Size::P500), Err(UrlError::NotAUuid), "{bad}");
    }
}

#[test]
fn sizes_parse_from_the_command_line_words() {
    assert_eq!(Size::parse("250"), Some(Size::P250));
    assert_eq!(Size::parse("500"), Some(Size::P500));
    assert_eq!(Size::parse("1200"), Some(Size::P1200));
    assert_eq!(Size::parse("original"), Some(Size::Original));
    assert_eq!(Size::parse("big"), None);
}

#[test]
fn the_redirects_the_archive_really_uses_are_followed() {
    for ok in [
        "https://s3.us.archive.org/download/mbid-x/mbid-x-1.jpg",
        "https://ia800000.us.archive.org/1/items/mbid-x/mbid-x-1_thumb500.jpg",
        "https://archive.org/download/mbid-x/mbid-x-1.jpg",
        "https://coverartarchive.org/release/x/front-500",
        "HTTPS://Archive.Org/download/x",
    ] {
        assert!(check_redirect(ok, 1).is_ok(), "{ok}");
    }
}

#[test]
fn every_other_destination_is_refused() {
    for bad in [
        "http://archive.org/download/x",
        "https://example.com/x.jpg",
        "https://archive.org.evil.example/x",
        "https://evilarchive.org/x",
        "https://notarchive.org/x",
        "https://archive.org@evil.example/x",
        "https://user:pw@archive.org/x",
        "https://archive.org:8443/x",
        "//archive.org/x",
        "/download/x",
        "download/x",
        "ftp://archive.org/x",
        "https://archive.org./x",
        "https://archive.org/x y",
        "https://archive.org/x\r\nSet-Cookie: a=b",
        "https://127.0.0.1/x",
        "",
    ] {
        assert!(
            matches!(check_redirect(bad, 1), Err(RedirectError::Refused(_))),
            "{bad:?}"
        );
    }
}

#[test]
fn at_most_three_hops_are_followed() {
    let ok = "https://archive.org/download/x";
    assert!(check_redirect(ok, 3).is_ok());
    assert_eq!(check_redirect(ok, 4), Err(RedirectError::TooMany));
}

#[test]
fn a_jpeg_and_a_png_are_read_for_their_type_and_size() {
    let info = check_image(&jpeg(500, 480)).unwrap();
    assert_eq!(info.media_type, "image/jpeg");
    assert_eq!((info.width, info.height), (500, 480));
    assert_eq!(info.bytes, jpeg(500, 480).len());
    let info = check_image(&png(1200, 1200)).unwrap();
    assert_eq!(info.media_type, "image/png");
    assert_eq!((info.width, info.height), (1200, 1200));
}

#[test]
fn anything_else_is_not_a_cover() {
    assert_eq!(check_image(b""), Err(ImageError::Empty));
    assert!(matches!(
        check_image(b"just some text"),
        Err(ImageError::Unsupported(_))
    ));
    assert!(matches!(
        check_image(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;"),
        Err(ImageError::Gif)
    ));
    assert!(check_image(&jpeg(10, 10)[..5]).is_err());
    let mut truncated = png(10, 10);
    truncated.truncate(12);
    assert!(check_image(&truncated).is_err());
}

#[test]
fn a_picture_too_big_to_put_in_every_track_is_refused() {
    let mut big = jpeg(10, 10);
    big.resize(MAX_EMBED_BYTES + 1, 0);
    assert_eq!(
        check_image(&big),
        Err(ImageError::TooLarge {
            bytes: MAX_EMBED_BYTES + 1,
            limit: MAX_EMBED_BYTES
        })
    );
    let mut fits = jpeg(10, 10);
    fits.resize(MAX_EMBED_BYTES, 0);
    assert!(check_image(&fits).is_ok());
}
