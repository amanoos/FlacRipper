//! The 240-character path limit, against a real file system: a FLAC file whose path is exactly at
//! the limit (with its `.partial` sibling, 8 characters longer) is written, checked and moved into
//! place; one character more is refused before anything is written.

use std::fs;
use std::path::{Path, PathBuf};

use flac_output::{encode_and_verify, EncodeOptions};
use metadata::{check_path_length, MAX_PATH_CHARS};

fn pcm() -> Vec<u8> {
    let mut pcm = Vec::new();
    for i in 0..(588 * 4) {
        let l = ((i % 200) as i16 - 100) * 100;
        pcm.extend_from_slice(&l.to_le_bytes());
        pcm.extend_from_slice(&(-l).to_le_bytes());
    }
    pcm
}

/// An output path of exactly `total` characters: `base`, two 80-character folders, then a file
/// name that takes up the rest.
fn path_of(base: &Path, total: usize) -> PathBuf {
    let dir = base.join("a".repeat(80)).join("b".repeat(80));
    let used = dir.display().to_string().chars().count() + 1; // the separator
    let name_len = total - used;
    assert!(name_len > ".flac".len(), "base is too long for the test");
    dir.join(format!("{}.flac", "t".repeat(name_len - ".flac".len())))
}

#[test]
fn a_path_at_the_limit_is_written_on_the_real_file_system_and_one_more_is_refused() {
    let base = std::env::temp_dir().join(format!("long-path-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let at_limit = path_of(&base, MAX_PATH_CHARS);
    assert_eq!(
        at_limit.display().to_string().chars().count(),
        MAX_PATH_CHARS
    );
    check_path_length(Path::new(""), &at_limit).expect("a path at the limit is accepted");

    let over = path_of(&base, MAX_PATH_CHARS + 1);
    assert!(
        check_path_length(Path::new(""), &over).is_err(),
        "one character over the limit is refused"
    );
    assert!(
        !over.parent().unwrap().exists(),
        "nothing was created for it"
    );

    // The real thing: the folders, the PCM, the `.partial` file and the rename all work.
    fs::create_dir_all(at_limit.parent().unwrap()).unwrap();
    let pcm_path = base.join("in.pcm");
    fs::write(&pcm_path, pcm()).unwrap();
    encode_and_verify(&pcm_path, &at_limit, &EncodeOptions::default())
        .expect("the encode, check and rename work at the limit");
    assert!(at_limit.exists());
    let partial = PathBuf::from(format!("{}.partial", at_limit.display()));
    assert!(!partial.exists(), "no partial file left behind");
    let _ = fs::remove_dir_all(&base);
}
