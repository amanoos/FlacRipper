//! Exports that change the audio: the right processing, across track joins, without clipping and
//! the same every time.

mod common;

use std::fs;

use audio_dsp::{db_to_gain, Band, Chain, FilterKind};
use common::*;
use enhance::{Export, ExportRequest, Filter, Profile};
use flac_output::{read_info, BitDepth};

const BITS: [BitDepth; 2] = [BitDepth::Sixteen, BitDepth::TwentyFour];

fn with(profile: Profile, mut r: ExportRequest) -> ExportRequest {
    r.profile = profile;
    r
}

fn one_band(filter: Filter, frequency_hz: f64, gain_db: f64) -> Profile {
    let mut p = profile("detail");
    p.id = "mine".into();
    p.eq.truncate(1);
    p.eq[0].filter = filter;
    p.eq[0].frequency_hz = frequency_hz;
    p.eq[0].gain_db = gain_db;
    p
}

fn chain(p: &Profile) -> Chain {
    let bands: Vec<Band> =
        p.eq.iter()
            .map(|b| Band {
                kind: match b.filter {
                    Filter::Peaking => FilterKind::Peaking,
                    Filter::LowShelf => FilterKind::LowShelf,
                    Filter::HighShelf => FilterKind::HighShelf,
                    other => panic!("{other:?} is not used here"),
                },
                frequency_hz: b.frequency_hz,
                gain_db: b.gain_db,
                q: b.q,
            })
            .collect();
    Chain::new(44_100.0, p.input_gain_db, &bands, p.output_gain_db)
}

/// All tracks of an export, one after another.
fn joined(done: &Export) -> Vec<i32> {
    done.manifest
        .tracks
        .iter()
        .flat_map(|t| samples_of(&done.folder.join(&t.file)))
        .collect()
}

/// `out` is `input` through `chain` and the recorded headroom gain, give or take the dither.
fn assert_rendered(out: &[i32], input: &[i32], chain: &mut Chain, done: &Export) {
    let mut want: Vec<f32> = input.iter().map(|&s| s as f32 / 32_768.0).collect();
    chain.process(&mut want);
    let scale = 2f64.powi(done.manifest.output_bits as i32 - 1)
        * db_to_gain(done.manifest.headroom_gain_db);
    assert_eq!(out.len(), input.len());
    for (i, (&got, &want)) in out.iter().zip(&want).enumerate() {
        let error = f64::from(got) - f64::from(want) * scale;
        assert!(error.abs() < 1.6, "sample {i}: off by {error} steps");
    }
}

#[test]
fn a_disc_in_tracks_sounds_exactly_like_the_same_audio_in_one_piece() {
    let s = Scratch::new("joins");
    let audio = noise(30_000, 77);
    // Cut at places that fit no block size.
    write_track(&s.album(), 1, &audio[..2 * 10_001]);
    write_track(&s.album(), 2, &audio[2 * 10_001..2 * 17_350]);
    write_track(&s.album(), 3, &audio[2 * 17_350..]);
    let whole = s.0.join("Rips").join("Whole");
    write_track(&whole, 1, &audio);
    for bits in BITS {
        for id in ["warm", "detail"] {
            let name = format!("{id}{}", bits.bits());
            let r = |album, to: &str| {
                let dest = s.0.join(format!("{name}-{to}"));
                run(&with(profile(id), request(album, &dest, bits))).unwrap()
            };
            let (pieces, one) = (r(&s.album(), "a"), r(&whole, "b"));
            assert!(joined(&pieces) == joined(&one), "{name}");
            assert_rendered(&joined(&pieces), &audio, &mut chain(&profile(id)), &pieces);
        }
    }
}

#[test]
fn the_filters_start_afresh_after_a_gap() {
    let s = Scratch::new("gap");
    let (a, b) = (noise(5_000, 1), noise(5_000, 2));
    write_track(&s.album(), 1, &a);
    write_track(&s.album(), 3, &b);
    let p = one_band(Filter::LowShelf, 60.0, 12.0);
    let done = run(&with(p.clone(), request(&s.album(), &s.dest(), BITS[1]))).unwrap();
    let out = joined(&done);
    assert_rendered(&out[..a.len()], &a, &mut chain(&p), &done);
    assert_rendered(&out[a.len()..], &b, &mut chain(&p), &done);
}

#[test]
fn a_boost_on_loud_audio_is_lowered_by_one_gain_for_the_whole_disc() {
    let s = Scratch::new("loud");
    let square: Vec<i32> = (0..20_000)
        .flat_map(|i| {
            if (i / 200) % 2 == 0 {
                [32_767, -32_768]
            } else {
                [-32_768, 32_767]
            }
        })
        .collect();
    let quiet: Vec<i32> = noise(20_000, 3).iter().map(|v| v / 50).collect();
    write_track(&s.album(), 1, &quiet);
    write_track(&s.album(), 2, &square);
    let p = one_band(Filter::Peaking, 500.0, 12.0);
    for bits in BITS {
        let dest = s.0.join(format!("{}", bits.bits()));
        let done = run(&with(p.clone(), request(&s.album(), &dest, bits))).unwrap();
        let m = &done.manifest;
        let before = m.peak_dbfs.unwrap();
        assert!(before > 3.0, "the test must need headroom: {before}");
        assert!((m.headroom_gain_db + 1.0 + before).abs() < 1e-9);
        assert_eq!(m.clipped_samples, 0);
        let out = joined(&done);
        let top = db_to_gain(-1.0) * 2f64.powi(bits.bits() as i32 - 1);
        let loudest = f64::from(out.iter().map(|v| v.abs()).max().unwrap());
        assert!(
            loudest <= top + 2.0 && loudest > top - 3.0,
            "{loudest} {top}"
        );
        // The quiet track got the same gain, so the balance between the tracks is kept.
        let all: Vec<i32> = quiet.iter().chain(&square).copied().collect();
        assert_rendered(&out, &all, &mut chain(&p), &done);
    }
}

#[test]
fn quiet_audio_is_never_turned_up() {
    let s = Scratch::new("quiet");
    let quiet: Vec<i32> = noise(5_000, 3).iter().map(|v| v / 50).collect();
    write_track(&s.album(), 1, &quiet);
    let done = run(&with(
        profile("warm"),
        request(&s.album(), &s.dest(), BITS[1]),
    ))
    .unwrap();
    assert_eq!(done.manifest.headroom_gain_db, 0.0);
}

#[test]
fn the_same_disc_and_settings_always_give_the_same_audio() {
    let s = Scratch::new("same");
    make_album(&s.album());
    let mut count = 0;
    let mut hashes = |p: Profile, bits| {
        count += 1;
        let dest = s.0.join(format!("out{count}"));
        let done = run(&with(p, request(&s.album(), &dest, bits))).unwrap();
        let pcm: Vec<_> = done
            .manifest
            .tracks
            .iter()
            .map(|t| t.output_pcm_sha256.clone())
            .collect();
        (pcm, done.manifest.render_id)
    };
    let first = hashes(profile("warm"), BITS[0]);
    let second = hashes(profile("warm"), BITS[0]);
    assert_eq!(first.0, second.0);
    assert_ne!(first.1, second.1, "each export has its own id");

    // Other tags on a source, and another name for the profile: still the same audio.
    let file = s.album().join("02 - Title.flac");
    let audio = samples_of(&file);
    fs::remove_file(&file).unwrap();
    write_flac(&file, BITS[0], &audio, &["TRACKNUMBER=2", "TITLE=New"]);
    let mut renamed = profile("warm");
    renamed.id = "other".into();
    renamed.name = "Other".into();
    assert_eq!(hashes(renamed, BITS[0]).0, first.0);

    let mut louder = profile("warm");
    louder.output_gain_db = 0.1;
    assert_ne!(hashes(louder, BITS[0]).0, first.0);
}

#[test]
fn a_profile_of_ones_own_that_changes_nothing_copies_the_audio() {
    let s = Scratch::new("neutral");
    make_album(&s.album());
    let p = one_band(Filter::Peaking, 1000.0, 0.0);
    let done = run(&with(p, request(&s.album(), &s.dest(), BITS[0]))).unwrap();
    assert!(!done.manifest.processed && done.manifest.dither.is_none());
    for t in &done.manifest.tracks {
        assert_eq!(t.source_pcm_sha256, t.output_pcm_sha256);
    }
}

#[test]
fn the_files_and_the_record_say_what_was_done() {
    let s = Scratch::new("said");
    make_album(&s.album());
    let before = snapshot(&s.album());
    let done = run(&with(
        profile("warm"),
        request(&s.album(), &s.dest(), BITS[1]),
    ))
    .unwrap();
    assert_eq!(snapshot(&s.album()), before, "the originals are untouched");
    let info = read_info(&s.dest().join("01 - Title.flac")).unwrap();
    for wanted in ["DSP_PROCESSED=1", "DSP_PROFILE=Warm", "DSP_PROFILE_ID=warm"] {
        assert!(info.comments.iter().any(|c| c == wanted), "{wanted}");
    }
    assert!(info
        .comments
        .iter()
        .any(|c| c.starts_with("COMMENT=Processed copy")));
    assert_eq!(info.frames, Some(9_001));
    let dither = done.manifest.dither.unwrap();
    assert_eq!((dither.kind.as_str(), dither.seed.len()), ("tpdf", 16));
    assert_eq!(done.manifest.disc_pcm_sha256.len(), 64);
}
