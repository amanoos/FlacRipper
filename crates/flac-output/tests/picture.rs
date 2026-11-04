//! A cover picture stored in the FLAC file as a PICTURE block, and read back.

use std::fs;

use claxon::FlacReader;
use flac_codec::metadata::{blocks_of, Picture, PictureType};
use flac_output::{encode_and_verify, EncodeOptions, FlacError};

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

fn scratch(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("flac-output-picture-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("in.pcm"), vec![7u8; 2352 * 3]).unwrap();
    dir
}

fn pictures(path: &std::path::Path) -> Vec<Picture> {
    blocks_of::<_, Picture>(path)
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[test]
fn the_picture_is_stored_as_the_front_cover_and_reads_back_byte_for_byte() {
    let dir = scratch("stored");
    let image = png(500, 480);
    let opts = EncodeOptions {
        tags: vec![("TITLE".to_string(), "Kept".to_string())],
        picture: Some(image.clone()),
        ..EncodeOptions::default()
    };
    let report = encode_and_verify(&dir.join("in.pcm"), &dir.join("o.flac"), &opts).unwrap();
    assert_eq!(
        report.source, report.decoded,
        "the audio check is unchanged"
    );
    let found = pictures(&dir.join("o.flac"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].picture_type, PictureType::FrontCover);
    assert_eq!(found[0].media_type, "image/png");
    assert_eq!((found[0].width, found[0].height), (500, 480));
    assert_eq!(found[0].data, image);
    // The other tags are still there and the file still decodes.
    let reader = FlacReader::open(dir.join("o.flac")).unwrap();
    assert!(reader
        .tags()
        .any(|(k, v)| k.eq_ignore_ascii_case("TITLE") && v == "Kept"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn without_a_picture_no_picture_block_is_written() {
    let dir = scratch("none");
    encode_and_verify(
        &dir.join("in.pcm"),
        &dir.join("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    assert!(pictures(&dir.join("o.flac")).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bytes_that_are_not_a_picture_stop_the_encode_before_any_file_is_made() {
    let dir = scratch("bad");
    let opts = EncodeOptions {
        picture: Some(b"this is not an image".to_vec()),
        ..EncodeOptions::default()
    };
    let err = encode_and_verify(&dir.join("in.pcm"), &dir.join("o.flac"), &opts).unwrap_err();
    assert!(matches!(err, FlacError::Picture(_)), "{err}");
    assert!(!dir.join("o.flac").exists());
    let _ = fs::remove_dir_all(&dir);
}
