//! A damaged FLAC file must never be reported as matching the audio it came from.

use std::fs;
use std::path::PathBuf;

use flac_output::{decode_digest, encode_and_verify, EncodeOptions};

fn make_flac(name: &str) -> (PathBuf, String, Vec<u8>) {
    let dir =
        std::env::temp_dir().join(format!("flac-output-damage-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut pcm = Vec::new();
    for i in 0..(588 * 12) {
        let t = i as f64 / 44100.0;
        let l = ((t * 523.0 * std::f64::consts::TAU).sin() * 15000.0) as i16;
        let r = ((t * 392.0 * std::f64::consts::TAU).sin() * 9000.0) as i16;
        pcm.extend_from_slice(&l.to_le_bytes());
        pcm.extend_from_slice(&r.to_le_bytes());
    }
    fs::write(dir.join("in.pcm"), &pcm).unwrap();
    let report = encode_and_verify(
        &dir.join("in.pcm"),
        &dir.join("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    (
        dir.join("o.flac"),
        report.source.sha256,
        fs::read(dir.join("o.flac")).unwrap(),
    )
}

/// Where the audio frames begin: the byte after the last metadata block.
fn audio_start(flac: &[u8]) -> usize {
    let mut pos = 4; // "fLaC"
    loop {
        let header = flac[pos];
        let len = usize::from(flac[pos + 1]) << 16
            | usize::from(flac[pos + 2]) << 8
            | usize::from(flac[pos + 3]);
        pos += 4 + len;
        if header & 0x80 != 0 {
            return pos;
        }
    }
}

/// True when decoding the damaged bytes fails or gives different audio.
fn is_caught(damaged: &[u8], path: &PathBuf, original_sha: &str) -> bool {
    fs::write(path, damaged).unwrap();
    match decode_digest(path) {
        Err(_) => true,
        Ok(decoded) => decoded.digest.sha256 != original_sha,
    }
}

#[test]
fn a_flipped_byte_anywhere_in_the_audio_is_caught() {
    let (path, sha, original) = make_flac("flip");
    let start = audio_start(&original);
    let step = ((original.len() - start) / 40).max(1);
    for offset in (start..original.len()).step_by(step) {
        let mut damaged = original.clone();
        damaged[offset] ^= 0x10;
        assert!(
            is_caught(&damaged, &path, &sha),
            "a flipped byte at {offset} of {} went unnoticed",
            original.len()
        );
    }
}

#[test]
fn a_truncated_file_is_caught() {
    let (path, sha, original) = make_flac("truncate");
    for keep in [original.len() - 1, original.len() - 100, original.len() / 2] {
        assert!(
            is_caught(&original[..keep], &path, &sha),
            "a file cut to {keep} bytes went unnoticed"
        );
    }
}

#[test]
fn a_file_that_is_not_flac_is_rejected() {
    let (path, _, _) = make_flac("garbage");
    fs::write(&path, b"this is not a flac file at all").unwrap();
    assert!(decode_digest(&path).is_err());
}
