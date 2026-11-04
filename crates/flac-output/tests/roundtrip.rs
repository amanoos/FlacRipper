//! Encode a PCM file, decode it back with the independent decoder, and compare.

use std::fs;
use std::path::{Path, PathBuf};

use flac_output::{
    encode_and_verify, encode_and_verify_with, Decoded, EncodeOptions, FlacError, PcmDigest,
};
use sha2::{Digest, Sha256};

/// A scratch directory that is removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("flac-output-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Stereo 16-bit little-endian PCM from `(left, right)` frames.
fn pcm_from(frames: impl Iterator<Item = (i16, i16)>) -> Vec<u8> {
    let mut out = Vec::new();
    for (l, r) in frames {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

fn sine(frames: usize) -> Vec<u8> {
    pcm_from((0..frames).map(|i| {
        let t = i as f64 / 44100.0;
        let l = (t * 440.0 * std::f64::consts::TAU).sin() * 20000.0;
        let r = (t * 660.0 * std::f64::consts::TAU).sin() * 12000.0;
        (l as i16, r as i16)
    }))
}

fn square(frames: usize) -> Vec<u8> {
    pcm_from((0..frames).map(|i| {
        if (i / 50) % 2 == 0 {
            (i16::MAX, i16::MIN)
        } else {
            (i16::MIN, i16::MAX)
        }
    }))
}

fn noise(frames: usize) -> Vec<u8> {
    let mut x: u32 = 0x1234_5678;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as i16
    };
    pcm_from((0..frames).map(|_| (next(), next())))
}

fn decoded_as(bytes: u64, sha256: String) -> Decoded {
    Decoded {
        digest: PcmDigest { bytes, sha256 },
        decoder: "stand-in".into(),
    }
}

fn round_trip(name: &str, data: &[u8]) {
    let dir = Scratch::new(name);
    let pcm = dir.path("in.pcm");
    let flac = dir.path("out.flac");
    fs::write(&pcm, data).unwrap();

    let report = encode_and_verify(&pcm, &flac, &EncodeOptions::default()).expect(name);

    assert_eq!(report.source.bytes, data.len() as u64, "{name}");
    assert_eq!(report.source.sha256, sha(data), "{name}");
    assert_eq!(report.decoded, report.source, "{name}");
    assert!(flac.exists(), "{name}: final file missing");
    assert!(
        !dir.path("out.flac.partial").exists(),
        "{name}: partial left behind"
    );
    assert_eq!(report.flac_bytes, fs::metadata(&flac).unwrap().len());
    // The finished file decodes to the same bytes when decoded again on its own.
    let again = flac_output::decode_digest(&flac).unwrap();
    assert_eq!(again.digest.sha256, sha(data), "{name}");
}

#[test]
fn silence_of_one_sector_round_trips() {
    round_trip("silence", &[0u8; 2352]);
}

#[test]
fn a_sine_wave_round_trips() {
    round_trip("sine", &sine(588 * 10));
}

#[test]
fn a_full_scale_square_wave_round_trips() {
    round_trip("square", &square(588 * 4));
}

#[test]
fn noise_round_trips() {
    round_trip("noise", &noise(588 * 7));
}

#[test]
fn a_single_stereo_sample_round_trips() {
    round_trip("one-sample", &[1, 0, 255, 255]);
}

#[test]
fn lengths_around_the_block_size_round_trip() {
    for frames in [4095, 4096, 4097, 8193] {
        round_trip(&format!("len-{frames}"), &noise(frames));
    }
}

#[test]
fn every_level_round_trips() {
    for level in 0..=8u8 {
        let dir = Scratch::new(&format!("level-{level}"));
        let data = sine(588 * 6);
        fs::write(dir.path("in.pcm"), &data).unwrap();
        let opts = EncodeOptions {
            level,
            ..EncodeOptions::default()
        };
        let report = encode_and_verify(&dir.path("in.pcm"), &dir.path("o.flac"), &opts).unwrap();
        assert_eq!(report.level, level);
        assert_eq!(report.decoded.sha256, sha(&data));
    }
}

#[test]
fn a_level_above_eight_is_refused() {
    let dir = Scratch::new("bad-level");
    fs::write(dir.path("in.pcm"), [0u8; 2352]).unwrap();
    let opts = EncodeOptions {
        level: 9,
        ..EncodeOptions::default()
    };
    let err = encode_and_verify(&dir.path("in.pcm"), &dir.path("o.flac"), &opts).unwrap_err();
    assert!(matches!(err, FlacError::BadLevel(9)), "{err}");
}

fn assert_refused(name: &str, data: Option<&[u8]>, check: impl Fn(&FlacError) -> bool) {
    let dir = Scratch::new(name);
    let pcm = dir.path("in.pcm");
    if let Some(d) = data {
        fs::write(&pcm, d).unwrap();
    }
    let err = encode_and_verify(&pcm, &dir.path("o.flac"), &EncodeOptions::default()).unwrap_err();
    assert!(check(&err), "{name}: unexpected error {err}");
    assert!(!dir.path("o.flac").exists(), "{name}: final file exists");
}

#[test]
fn a_length_that_is_not_whole_stereo_samples_is_refused() {
    assert_refused("odd", Some(&[0u8; 2350]), |e| {
        matches!(e, FlacError::Input(_))
    });
}

#[test]
fn an_empty_file_is_refused() {
    assert_refused("empty", Some(&[]), |e| matches!(e, FlacError::Input(_)));
}

#[test]
fn a_missing_input_is_refused() {
    assert_refused("missing", None, |e| matches!(e, FlacError::Io { .. }));
}

#[test]
fn an_existing_output_is_not_replaced_without_overwrite() {
    let dir = Scratch::new("exists");
    fs::write(dir.path("in.pcm"), [0u8; 2352]).unwrap();
    fs::write(dir.path("o.flac"), b"keep me").unwrap();
    let err = encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, FlacError::AlreadyExists(_)), "{err}");
    assert_eq!(fs::read(dir.path("o.flac")).unwrap(), b"keep me");

    let opts = EncodeOptions {
        overwrite: true,
        ..EncodeOptions::default()
    };
    encode_and_verify(&dir.path("in.pcm"), &dir.path("o.flac"), &opts).unwrap();
    assert_ne!(fs::read(dir.path("o.flac")).unwrap(), b"keep me");
}

#[test]
fn a_decoder_that_returns_different_audio_fails_the_check() {
    let dir = Scratch::new("mutation");
    let data = sine(588 * 3);
    fs::write(dir.path("in.pcm"), &data).unwrap();
    let altered = |_: &Path| -> Result<Decoded, FlacError> {
        let mut changed = data.clone();
        changed[100] ^= 1;
        Ok(decoded_as(changed.len() as u64, sha(&changed)))
    };
    let err = encode_and_verify_with(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
        &altered,
    )
    .unwrap_err();
    assert!(matches!(err, FlacError::Mismatch { .. }), "{err}");
    assert!(
        !dir.path("o.flac").exists(),
        "a failed check left a final file"
    );
    assert!(
        dir.path("o.flac.partial").exists(),
        "the partial file must stay for inspection"
    );
}

#[test]
fn a_decoder_that_returns_a_different_length_fails_the_check() {
    let dir = Scratch::new("mutation-len");
    let data = sine(588 * 3);
    fs::write(dir.path("in.pcm"), &data).unwrap();
    let short = |_: &Path| -> Result<Decoded, FlacError> {
        Ok(decoded_as(data.len() as u64 - 4, sha(&data)))
    };
    let err = encode_and_verify_with(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
        &short,
    )
    .unwrap_err();
    assert!(matches!(err, FlacError::Mismatch { .. }), "{err}");
}

#[test]
fn the_reported_library_versions_match_the_lockfile() {
    let lock = include_str!("../../../Cargo.lock").replace("\r\n", "\n");
    for (name, label) in [
        ("flac-codec", flac_output::ENCODER),
        ("rusty_flac", flac_output::DECODER),
    ] {
        let version = label.strip_prefix(&format!("{name} ")).expect(label);
        let wanted = format!("name = \"{name}\"\nversion = \"{version}\"");
        assert!(
            lock.contains(&wanted),
            "{label} is not what Cargo.lock pins"
        );
    }
}

#[test]
fn incompressible_audio_is_checked_by_the_independent_decoder_too() {
    // Full-scale square waves make flac-codec store residuals "unencoded", which claxon cannot
    // read; the independent decoder must handle them.
    let dir = Scratch::new("unencoded");
    let data = square(588 * 4);
    fs::write(dir.path("in.pcm"), &data).unwrap();
    let report = encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    assert_eq!(report.decoded.sha256, sha(&data));
    assert_eq!(report.decoder, flac_output::DECODER);
}

#[test]
fn a_track_that_starts_in_silence_is_checked_by_the_independent_decoder() {
    // Real tracks begin with digital silence; this is what made claxon give up on real discs.
    let dir = Scratch::new("silent-start");
    let mut data = vec![0u8; 588 * 4 * 6];
    data.extend(sine(588 * 8));
    fs::write(dir.path("in.pcm"), &data).unwrap();
    let report = encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    assert_eq!(report.decoded.sha256, sha(&data));
    assert_eq!(report.decoder, flac_output::DECODER);
}

#[test]
fn ordinary_audio_is_checked_by_the_independent_decoder() {
    let dir = Scratch::new("independent");
    fs::write(dir.path("in.pcm"), sine(588 * 3)).unwrap();
    let report = encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    assert_eq!(report.decoder, flac_output::DECODER);
}

#[test]
fn decode_pcm_returns_exactly_the_audio_that_was_encoded() {
    let dir = Scratch::new("decode-pcm");
    let data = noise(588 * 5 + 17);
    fs::write(dir.path("in.pcm"), &data).unwrap();
    encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &EncodeOptions::default(),
    )
    .unwrap();
    let pcm = flac_output::decode_pcm(&dir.path("o.flac")).unwrap();
    assert_eq!(pcm, data);
}

#[test]
fn decode_pcm_refuses_a_file_that_is_not_flac() {
    let dir = Scratch::new("decode-pcm-bad");
    fs::write(dir.path("x.flac"), b"not a flac file at all").unwrap();
    assert!(flac_output::decode_pcm(&dir.path("x.flac")).is_err());
    assert!(flac_output::decode_pcm(&dir.path("missing.flac")).is_err());
}
