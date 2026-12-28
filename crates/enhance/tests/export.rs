//! Exporting a disc without changing its audio: samples, tags, files and the record.

mod common;

use std::cell::RefCell;
use std::fs;

use common::*;
use enhance::{destination, export, Hooks, Stage, MANIFEST_FILE};
use flac_output::{read_info, BitDepth};
use serde_json::Value;

#[test]
fn a_reference_export_holds_the_same_samples_at_16_bits_and_shifted_at_24() {
    let s = Scratch::new("samples");
    make_album(&s.album());
    let before = snapshot(&s.album());
    for (bits, factor) in [(BitDepth::Sixteen, 1), (BitDepth::TwentyFour, 256)] {
        let dest = s.0.join(format!("Out{}", bits.bits()));
        let done = run(&request(&s.album(), &dest, bits)).unwrap();
        assert_eq!(done.folder, dest);
        assert_eq!(done.manifest.tracks.len(), 3);
        for track in &done.manifest.tracks {
            let source = samples_of(&s.album().join(&track.file));
            let out = samples_of(&dest.join(&track.file));
            assert!(out == source.iter().map(|v| v * factor).collect::<Vec<_>>());
            assert_eq!(track.frames, out.len() as u64 / 2);
            if bits == BitDepth::Sixteen {
                assert_eq!(track.source_pcm_sha256, track.output_pcm_sha256);
            }
        }
    }
    assert_eq!(snapshot(&s.album()), before, "the originals are untouched");
}

#[test]
fn tags_are_kept_except_those_that_no_longer_hold() {
    let s = Scratch::new("tags");
    make_album(&s.album());
    let done = run(&request(&s.album(), &s.dest(), BitDepth::TwentyFour)).unwrap();
    let file = &done.manifest.tracks[1].file;
    let info = read_info(&s.dest().join(file)).unwrap();
    assert_eq!(info.pictures, [picture()]);
    assert_eq!(info.bits_per_sample, 24);

    let c = &info.comments;
    assert_eq!(
        c[..5],
        [
            "ALBUM=Album",
            "TRACKNUMBER=2",
            "ARTIST=One",
            "ARTIST=Two",
            "MY_FIELD=kept"
        ]
    );
    let all = |field: &str| -> Vec<&str> {
        c.iter()
            .filter_map(|c| c.split_once('='))
            .filter(|(f, _)| f.eq_ignore_ascii_case(field))
            .map(|(_, v)| v)
            .collect()
    };
    assert_eq!(all("ENCODER"), ["test 1.0"]);
    assert!(all("REPLAYGAIN_TRACK_GAIN").is_empty());
    assert_eq!(all("COMMENT").len(), 1);
    assert!(all("COMMENT")[0].contains("not the original rip"));
    assert!(!all("COMMENT")[0].contains("ecure read"));
    assert_eq!(
        all("DSP_SOURCE_COMMENT"),
        ["Secure read, rip status secure"]
    );
    assert_eq!(all("DSP_PROCESSED"), ["0"]);
    assert_eq!(all("DSP_PROFILE"), ["Reference"]);
    assert_eq!(all("DSP_PROFILE_ID"), ["reference"]);
    assert_eq!(all("DSP_ENGINE_VERSION"), [enhance::ENGINE_VERSION]);
    assert_eq!(all("DSP_CONFIG_HASH"), [done.manifest.config_hash.as_str()]);
    assert_eq!(all("DSP_SOURCE_FORMAT"), ["16-bit 44100 Hz stereo"]);
    assert_eq!(all("DSP_OUTPUT_FORMAT"), ["24-bit 44100 Hz stereo"]);
    assert_eq!(all("DSP_EXPORT_DATE"), [done.manifest.export_date.as_str()]);
    assert_eq!(all("DSP_RENDER_ID"), [done.manifest.render_id.as_str()]);
    let source = sha(&fs::read(s.album().join(file)).unwrap());
    assert_eq!(all("DSP_SOURCE_SHA256"), [source.as_str()]);
    let text = c.join("\n").to_lowercase();
    assert!(!text.contains("verified") && !text.contains("accurate"));
}

#[test]
fn the_folder_holds_the_tracks_the_cover_the_sheet_and_the_record_only() {
    let s = Scratch::new("files");
    make_album(&s.album());
    let done = run(&request(&s.album(), &s.dest(), BitDepth::TwentyFour)).unwrap();
    let mut names: Vec<String> = fs::read_dir(s.dest())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "01 - Title.flac",
            "02 - Title.flac",
            "03 - Title.flac",
            "Album.cue",
            "cover-abc.jpg",
            MANIFEST_FILE
        ]
    );
    assert_eq!(fs::read(s.dest().join("cover-abc.jpg")).unwrap(), b"cover");
    assert_eq!(fs::read(s.dest().join("Album.cue")).unwrap(), b"sheet");

    let text = fs::read_to_string(s.dest().join(MANIFEST_FILE)).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["profile"]["id"], "reference");
    assert_eq!(json["processed"], false);
    assert_eq!(json["output_bits"], 24);
    assert_eq!(json["headroom_gain_db"], 0.0);
    assert_eq!(json["tracks"][2]["number"], 3);
    assert_eq!(
        json["tracks"][0]["source_sha256"].as_str().unwrap().len(),
        64
    );
    assert!(!text.contains(":\\\\"), "no full path: {text}");
    assert!(!text.contains("1999 - Album"), "no folder name: {text}");
    assert_eq!(done.manifest.missing_tracks, [0u32; 0]);
}

#[test]
fn progress_covers_both_passes_and_ends_at_the_total() {
    let s = Scratch::new("progress");
    make_album(&s.album());
    let seen = RefCell::new(Vec::new());
    export(
        &request(&s.album(), &s.dest(), BitDepth::Sixteen),
        &Hooks {
            progress: &|p| seen.borrow_mut().push(p),
            stop: &|| false,
        },
    )
    .unwrap();
    let seen = seen.into_inner();
    assert!(seen.windows(2).all(|w| w[0].done < w[1].done));
    let last = seen.last().unwrap();
    assert_eq!((last.done, last.track_done), (last.total, last.track_total));
    let tracks: Vec<_> = seen
        .iter()
        .filter(|p| p.track_done == p.track_total)
        .map(|p| (p.stage, p.track))
        .collect();
    use Stage::*;
    assert_eq!(
        tracks,
        [
            (Measuring, 1),
            (Measuring, 2),
            (Measuring, 3),
            (Writing, 1),
            (Writing, 2),
            (Writing, 3)
        ]
    );
}

#[test]
fn tracks_go_in_number_order_whatever_their_names() {
    let s = Scratch::new("order");
    fs::create_dir_all(s.album()).unwrap();
    for (file, number) in [("a.flac", "10/12"), ("b.flac", "9"), ("c.FLAC", "08")] {
        write_flac(
            &s.album().join(file),
            BitDepth::Sixteen,
            &noise(100, 3),
            &[&format!("tracknumber={number}")],
        );
    }
    let done = run(&request(&s.album(), &s.dest(), BitDepth::Sixteen)).unwrap();
    let order: Vec<_> = done
        .manifest
        .tracks
        .iter()
        .map(|t| (t.number, t.file.as_str()))
        .collect();
    assert_eq!(order, [(8, "c.FLAC"), (9, "b.flac"), (10, "a.flac")]);
}

#[test]
fn a_gap_in_the_track_numbers_is_exported_and_reported() {
    let s = Scratch::new("gap");
    for n in [1, 2, 5] {
        write_track(&s.album(), n, &noise(500, n));
    }
    let done = run(&request(&s.album(), &s.dest(), BitDepth::Sixteen)).unwrap();
    assert_eq!(done.manifest.missing_tracks, [3, 4]);
    assert_eq!(done.manifest.tracks.len(), 3);
}

#[test]
fn the_destination_mirrors_the_album_path_under_enhanced() {
    let s = Scratch::new("where");
    make_album(&s.album());
    let rips = s.0.join("Rips");
    assert_eq!(
        destination(&rips, &s.album(), "warm"),
        rips.join("Enhanced")
            .join("Artist")
            .join("1999 - Album [warm]")
    );
    let elsewhere = s.0.join("Other");
    assert_eq!(
        destination(&elsewhere, &s.album(), "warm"),
        elsewhere.join("Enhanced").join("1999 - Album [warm]")
    );
}
