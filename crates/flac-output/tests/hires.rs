//! Reading a FLAC file with its tags and pictures, and writing 16 and 24-bit files that the
//! independent decoder reads back to the same samples.

use std::fs;
use std::path::{Path, PathBuf};

use flac_output::{
    read_info, read_samples, BitDepth, FlacError, FlacWriter, Picture, PictureType, WriteOptions,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("flac-hires-{}-{name}", std::process::id()));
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

/// `frames` stereo frames, interleaved.
fn frames_of(frames: usize, f: impl Fn(usize) -> (i32, i32)) -> Vec<i32> {
    (0..frames)
        .flat_map(|i| {
            let (l, r) = f(i);
            [l, r]
        })
        .collect()
}

fn noise(samples: usize, bits: BitDepth) -> Vec<i32> {
    let mut x: u32 = 0x1234_5678;
    (0..samples)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as i32) >> (32 - bits.bits())
        })
        .collect()
}

fn collect(path: &Path) -> Result<Vec<i32>, FlacError> {
    let mut out = Vec::new();
    read_samples(path, |block| {
        out.extend_from_slice(block);
        Ok::<(), FlacError>(())
    })?;
    Ok(out)
}

fn write(path: &Path, bits: BitDepth, samples: &[i32], options: &WriteOptions) {
    let mut w = FlacWriter::create(path, bits, samples.len() as u64 / 2, options).unwrap();
    // Uneven pieces, so nothing depends on how the caller cuts the audio.
    for piece in samples.chunks(2 * 1777) {
        w.write(piece).unwrap();
    }
    let written = w.finish().unwrap();
    assert_eq!(written.frames, samples.len() as u64 / 2);
    assert_eq!(
        written.pcm.bytes,
        samples.len() as u64 * u64::from(bits.bits() / 8)
    );
}

#[test]
fn every_kind_of_audio_comes_back_sample_for_sample_at_both_depths() {
    let dir = Scratch::new("round");
    for bits in [BitDepth::Sixteen, BitDepth::TwentyFour] {
        let (max, min) = (bits.max(), bits.min());
        let sine = |i: usize| {
            let t = i as f64 / 44_100.0 * std::f64::consts::TAU;
            let a = f64::from(max) * 0.9;
            (
                ((t * 440.0).sin() * a) as i32,
                ((t * 660.0).sin() * a) as i32,
            )
        };
        let cases = [
            ("silence", vec![0; 20_000]),
            ("one-frame", vec![max, min]),
            ("sine", frames_of(30_001, sine)),
            (
                "square",
                frames_of(20_000, |i| {
                    if (i / 50) % 2 == 0 {
                        (max, min)
                    } else {
                        (min, max)
                    }
                }),
            ),
            (
                "alternating",
                frames_of(9_000, |i| if i % 2 == 0 { (max, min) } else { (min, max) }),
            ),
            ("noise", noise(2 * 25_003, bits)),
        ];
        for (name, samples) in cases {
            for level in [0, 5, 8] {
                let path = dir.path(&format!("{name}-{}-{level}.flac", bits.bits()));
                let options = WriteOptions {
                    level,
                    ..WriteOptions::default()
                };
                write(&path, bits, &samples, &options);
                let info = read_info(&path).unwrap();
                assert_eq!(
                    (info.bits_per_sample, info.sample_rate, info.channels),
                    (bits.bits(), 44_100, 2)
                );
                assert_eq!(info.frames, Some(samples.len() as u64 / 2));
                assert!(collect(&path).unwrap() == samples, "{name} level {level}");
            }
        }
    }
}

#[test]
fn a_file_the_ripper_wrote_is_read_with_the_samples_it_was_given() {
    let dir = Scratch::new("ripper");
    let samples = noise(2 * 5_000, BitDepth::Sixteen);
    let pcm: Vec<u8> = samples
        .iter()
        .flat_map(|s| (*s as i16).to_le_bytes())
        .collect();
    fs::write(dir.path("in.pcm"), pcm).unwrap();
    flac_output::encode_and_verify(
        &dir.path("in.pcm"),
        &dir.path("o.flac"),
        &flac_output::EncodeOptions::default(),
    )
    .unwrap();
    assert!(collect(&dir.path("o.flac")).unwrap() == samples);
}

#[test]
fn every_comment_and_picture_survives_a_copy() {
    let dir = Scratch::new("meta");
    let picture = |kind, description: &str, data: &[u8]| Picture {
        picture_type: kind,
        media_type: "image/jpeg".into(),
        description: description.into(),
        width: 10,
        height: 20,
        color_depth: 24,
        colors_used: None,
        data: data.to_vec(),
    };
    let options = WriteOptions {
        comments: vec![
            "ARTIST=One".into(),
            "ARTIST=Two".into(),
            "artist=lower case".into(),
            "MY_OWN_FIELD=a=b = c".into(),
            "TITLE=Größe 音楽".into(),
            "EMPTY=".into(),
        ],
        pictures: vec![
            picture(PictureType::FrontCover, "front", b"first picture"),
            picture(PictureType::BackCover, "Rückseite", b"second picture"),
        ],
        ..WriteOptions::default()
    };
    write(
        &dir.path("a.flac"),
        BitDepth::Sixteen,
        &[1, 2, 3, 4],
        &options,
    );
    let a = read_info(&dir.path("a.flac")).unwrap();
    assert_eq!(a.comments, options.comments);
    assert_eq!(a.pictures, options.pictures);

    let copy = WriteOptions {
        comments: a.comments.clone(),
        pictures: a.pictures.clone(),
        ..WriteOptions::default()
    };
    write(&dir.path("b.flac"), BitDepth::TwentyFour, &[5, 6], &copy);
    let b = read_info(&dir.path("b.flac")).unwrap();
    assert_eq!((b.comments, b.pictures), (a.comments, a.pictures));
}

#[test]
fn a_sample_that_does_not_fit_the_depth_is_an_error_not_a_wrap() {
    let dir = Scratch::new("range");
    for (bits, bad) in [
        (BitDepth::Sixteen, 32_768),
        (BitDepth::Sixteen, -32_769),
        (BitDepth::TwentyFour, 8_388_608),
        (BitDepth::TwentyFour, -8_388_609),
    ] {
        let path = dir.path(&format!("{bad}.flac"));
        let mut w = FlacWriter::create(&path, bits, 1, &WriteOptions::default()).unwrap();
        assert!(matches!(w.write(&[0, bad]), Err(FlacError::Input(_))));
    }
}

#[test]
fn the_audio_must_be_exactly_as_long_as_announced() {
    let dir = Scratch::new("length");
    for (name, samples) in [("short", vec![0; 6]), ("long", vec![0; 10])] {
        let path = dir.path(name);
        let mut w =
            FlacWriter::create(&path, BitDepth::TwentyFour, 4, &WriteOptions::default()).unwrap();
        let result = w.write(&samples).and_then(|()| w.finish().map(|_| ()));
        assert!(matches!(result, Err(FlacError::Input(_))), "{name}");
    }
    let mut w = FlacWriter::create(
        &dir.path("half"),
        BitDepth::Sixteen,
        1,
        &WriteOptions::default(),
    )
    .unwrap();
    assert!(matches!(w.write(&[0]), Err(FlacError::Input(_))));
}

#[test]
fn an_existing_file_is_never_replaced_and_a_bad_level_is_refused() {
    let dir = Scratch::new("exists");
    fs::write(dir.path("t.flac"), b"keep me").unwrap();
    let options = WriteOptions::default();
    assert!(matches!(
        FlacWriter::create(&dir.path("t.flac"), BitDepth::Sixteen, 1, &options),
        Err(FlacError::AlreadyExists(_))
    ));
    assert_eq!(fs::read(dir.path("t.flac")).unwrap(), b"keep me");
    let options = WriteOptions {
        level: 9,
        ..options
    };
    assert!(matches!(
        FlacWriter::create(&dir.path("u.flac"), BitDepth::Sixteen, 1, &options),
        Err(FlacError::BadLevel(9))
    ));
    assert!(!dir.path("u.flac").exists());
}

/// Where the first audio frame starts: after the marker and the metadata blocks.
fn audio_start(flac: &[u8]) -> usize {
    let mut at = 4;
    loop {
        let header = &flac[at..at + 4];
        at += 4 + u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;
        if header[0] & 0x80 != 0 {
            return at;
        }
    }
}

/// A cut between two frames leaves only whole, valid frames; the missing audio must still show.
#[test]
fn a_file_cut_short_anywhere_is_an_error() {
    let dir = Scratch::new("cut");
    let path = dir.path("t.flac");
    write(
        &path,
        BitDepth::Sixteen,
        &vec![0; 2 * 20_000],
        &WriteOptions::default(),
    );
    let whole = fs::read(&path).unwrap();
    let cut = dir.path("cut.flac");
    let audio = audio_start(&whole);
    assert!(audio < whole.len());
    // Every position in the audio; the metadata before it is only sampled, to stay quick.
    for len in (0..audio).step_by(97).chain(audio..whole.len()) {
        fs::write(&cut, &whole[..len]).unwrap();
        assert!(collect(&cut).is_err(), "cut to {len} of {}", whole.len());
    }
}

#[test]
fn a_damaged_file_is_an_error() {
    let dir = Scratch::new("damage");
    let path = dir.path("t.flac");
    let samples = noise(2 * 9_000, BitDepth::TwentyFour);
    write(
        &path,
        BitDepth::TwentyFour,
        &samples,
        &WriteOptions::default(),
    );
    let mut data = fs::read(&path).unwrap();
    let at = data.len() - 1_000;
    data[at] ^= 0x10;
    fs::write(&path, data).unwrap();
    assert!(matches!(collect(&path), Err(FlacError::Decode(_))));
    assert!(matches!(
        read_info(&dir.path("missing.flac")),
        Err(FlacError::Io { .. })
    ));
}

#[test]
fn audio_arrives_in_blocks_and_the_receiver_can_stop_it() {
    #[derive(Debug)]
    enum Stop {
        Asked,
        Flac,
    }
    impl From<FlacError> for Stop {
        fn from(_: FlacError) -> Self {
            Stop::Flac
        }
    }
    let dir = Scratch::new("stop");
    let path = dir.path("t.flac");
    write(
        &path,
        BitDepth::Sixteen,
        &vec![3; 2 * 100_000],
        &WriteOptions::default(),
    );
    let mut blocks = 0;
    let end = read_samples(&path, |block| {
        assert!(block.len() < 2 * 100_000, "not the whole track at once");
        blocks += 1;
        if blocks == 2 {
            Err(Stop::Asked)
        } else {
            Ok(())
        }
    });
    assert!(matches!(end, Err(Stop::Asked)), "{end:?}");
    assert_eq!(blocks, 2);
}
