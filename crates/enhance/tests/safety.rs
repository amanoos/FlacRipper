//! What is refused, and what is left behind when an export does not finish: nothing, with the
//! originals and any earlier export as they were.

mod common;

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::process::Command;

use common::*;
use enhance::{export, EnhanceError, Hooks, Stage, MANIFEST_FILE};
use flac_output::{BitDepth, FlacError};

const B: BitDepth = BitDepth::Sixteen;

/// The export is refused with these words and changes nothing anywhere in the scratch folder.
fn refused(s: &Scratch, r: &enhance::ExportRequest, words: &str) {
    let before = snapshot(&s.0);
    match run(r) {
        Err(EnhanceError::Refused(why)) => assert!(why.contains(words), "{why}"),
        other => panic!("expected a refusal with {words:?}, got {other:?}"),
    }
    assert_eq!(snapshot(&s.0), before, "{words}: nothing may be written");
}

#[test]
fn unusable_source_folders_are_refused() {
    let s = Scratch::new("source");
    let r = request(&s.album(), &s.dest(), B);
    refused(&s, &r, "cannot open");
    fs::create_dir_all(s.album()).unwrap();
    refused(&s, &r, "no FLAC files");

    let bad = s.album().join("x.flac");
    let one = |bits, comments: &[&str], words: &str| {
        write_flac(&bad, bits, &noise(50, 1), comments);
        refused(&s, &r, words);
        fs::remove_file(&bad).unwrap();
    };
    one(BitDepth::TwentyFour, &["TRACKNUMBER=1"], "24 bits");
    one(B, &["TITLE=x"], "TRACKNUMBER");
    one(B, &["TRACKNUMBER=one"], "TRACKNUMBER");
    one(
        B,
        &["TRACKNUMBER=1", "dsp_processed=1"],
        "already an export",
    );
    fs::write(&bad, b"not flac").unwrap();
    refused(&s, &r, "x.flac cannot be read");
    fs::remove_file(&bad).unwrap();

    write_track(&s.album(), 1, &noise(50, 1));
    write_flac(&bad, B, &noise(50, 1), &["TRACKNUMBER=01"]);
    refused(&s, &r, "both track 1");
}

#[test]
fn an_export_is_not_exported_again() {
    let s = Scratch::new("again");
    make_album(&s.album());
    run(&request(&s.album(), &s.dest(), B)).unwrap();
    let r = request(&s.dest(), &s.0.join("Second"), B);
    refused(&s, &r, "already an export");
}

fn junction(link: &Path, target: &Path) {
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[test]
fn a_destination_that_touches_the_source_is_refused_however_it_is_written() {
    let s = Scratch::new("overlap");
    make_album(&s.album());
    let upper = s.album().to_string_lossy().to_uppercase();
    junction(&s.0.join("link"), &s.album());
    junction(&s.0.join("up"), &s.0.join("Rips"));
    for dest in [
        s.album(),
        s.album().join("sub").join("deeper"),
        s.0.join("Rips"),
        upper.into(),
        s.0.join("link"),
        s.0.join("link").join("new"),
        s.0.join("up").join("Artist"),
    ] {
        let mut r = request(&s.album(), &dest, B);
        r.overwrite = true;
        refused(&s, &r, "overlaps");
    }
    let dotted = s.0.join("Out").join("..").join("Rips");
    refused(&s, &request(&s.album(), &dotted, B), "`..`");
    // The links must go before their targets do.
    fs::remove_dir(s.0.join("link")).unwrap();
    fs::remove_dir(s.0.join("up")).unwrap();
}

#[test]
fn a_path_that_would_be_too_long_is_refused() {
    let s = Scratch::new("long");
    make_album(&s.album());
    let dest = s.0.join("d".repeat(120)).join("e".repeat(100));
    refused(&s, &request(&s.album(), &dest, B), "too long");
}

#[test]
fn an_earlier_export_is_replaced_only_when_asked_and_only_if_it_is_one() {
    let s = Scratch::new("replace");
    make_album(&s.album());
    let mut r = request(&s.album(), &s.dest(), B);
    let first = run(&r).unwrap();
    refused(&s, &r, "already exists");

    r.overwrite = true;
    r.bits = BitDepth::TwentyFour;
    let second = run(&r).unwrap();
    assert_ne!(first.manifest.render_id, second.manifest.render_id);
    assert_eq!(second.note, None);
    let left: Vec<_> = fs::read_dir(s.dest().parent().unwrap()).unwrap().collect();
    assert_eq!(left.len(), 1, "nothing is left beside it");

    fs::write(s.dest().join("my notes.txt"), b"mine").unwrap();
    refused(&s, &r, "my notes.txt");
    fs::remove_file(s.dest().join("my notes.txt")).unwrap();
    fs::remove_file(s.dest().join(MANIFEST_FILE)).unwrap();
    refused(&s, &r, "was not made by this export");
}

#[test]
fn an_earlier_export_with_a_file_in_use_stays_whole() {
    let s = Scratch::new("inuse");
    make_album(&s.album());
    let mut r = request(&s.album(), &s.dest(), B);
    run(&r).unwrap();
    let before = snapshot(&s.0);
    r.overwrite = true;
    let playing = fs::File::open(s.dest().join("01 - Title.flac")).unwrap();
    let err = run(&r).unwrap_err();
    assert!(err.to_string().contains("open in another program"), "{err}");
    drop(playing);
    assert_eq!(snapshot(&s.0), before);
}

#[test]
fn a_partial_folder_is_cleared_only_if_it_is_a_crashed_exports() {
    let s = Scratch::new("leftover");
    make_album(&s.album());
    let mut partial = s.dest().into_os_string();
    partial.push(".partial");
    let partial = std::path::PathBuf::from(partial);
    fs::create_dir_all(&partial).unwrap();
    fs::write(partial.join("something.txt"), b"mine").unwrap();
    let r = request(&s.album(), &s.dest(), B);
    refused(&s, &r, "in the way");

    fs::write(partial.join("export-in-progress.txt"), b"").unwrap();
    run(&r).unwrap();
    assert!(!partial.exists());
}

#[test]
fn a_second_export_to_the_same_place_is_refused_while_one_runs() {
    let s = Scratch::new("twice");
    make_album(&s.album());
    let r = request(&s.album(), &s.dest(), B);
    let tried = Cell::new(false);
    export(
        &r,
        &Hooks {
            progress: &|_| {
                if !tried.replace(true) {
                    let e = run(&r).unwrap_err();
                    assert!(e.to_string().contains("another export"), "{e}");
                }
            },
            stop: &|| false,
        },
    )
    .unwrap();
    assert!(tried.get());
}

/// Cancelling at every single point where the export asks.
#[test]
fn cancelling_at_any_point_leaves_nothing_behind() {
    let s = Scratch::new("cancel");
    make_album(&s.album());
    let before = snapshot(&s.0);
    let r = request(&s.album(), &s.dest(), B);
    let mut at = 0;
    loop {
        let asked = Cell::new(0);
        let end = export(
            &r,
            &Hooks {
                progress: &|_| {},
                stop: &|| {
                    asked.set(asked.get() + 1);
                    asked.get() > at
                },
            },
        );
        match end {
            Err(EnhanceError::Cancelled) => assert_eq!(snapshot(&s.0), before, "point {at}"),
            Ok(_) => break,
            Err(e) => panic!("{e}"),
        }
        at += 1;
    }
    assert!(at > 15, "only {at} points");
}

/// Run an export during which `harm` is done once, at the first report of `stage`.
fn harmed(s: &Scratch, stage: Stage, harm: &dyn Fn()) -> EnhanceError {
    let done = Cell::new(false);
    export(
        &request(&s.album(), &s.dest(), B),
        &Hooks {
            progress: &|p| {
                if p.stage == stage && !done.replace(true) {
                    harm();
                }
            },
            stop: &|| false,
        },
    )
    .unwrap_err()
}

#[test]
fn a_failure_in_any_stage_leaves_no_folder() {
    let s = Scratch::new("fail");
    let last = s.album().join("03 - Title.flac");

    // A damaged source, found while measuring.
    make_album(&s.album());
    let mut data = fs::read(&last).unwrap();
    let at = data.len() - 500;
    data[at] ^= 0x20;
    fs::write(&last, &data).unwrap();
    let err = run(&request(&s.album(), &s.dest(), B)).unwrap_err();
    assert!(
        matches!(&err, EnhanceError::Track { file, source: FlacError::Decode(_), .. } if file == "03 - Title.flac"),
        "{err}"
    );
    assert!(!s.0.join("Out").exists());

    // A source that changes between the passes: other audio, then only another tag.
    for retagged in [false, true] {
        fs::remove_dir_all(s.album()).unwrap();
        make_album(&s.album());
        let same = noise(9_003, 10);
        let other = noise(9_003, 99);
        let err = harmed(&s, Stage::Writing, &|| {
            fs::remove_file(&last).unwrap();
            let audio = if retagged { &same } else { &other };
            write_flac(&last, B, audio, &["TRACKNUMBER=3", "TITLE=new"]);
        });
        assert!(
            matches!(&err, EnhanceError::SourceChanged(f) if f == "03 - Title.flac"),
            "{err}"
        );
        assert!(!s.0.join("Out").exists());
    }

    // A cover that vanishes before it is copied.
    let err = harmed(&s, Stage::Writing, &|| {
        fs::remove_file(s.album().join("cover-abc.jpg")).unwrap()
    });
    assert!(err.to_string().contains("cover-abc.jpg"), "{err}");
    assert!(!s.0.join("Out").exists());

    // The folder's name is taken by someone else at the last moment.
    let err = harmed(&s, Stage::Writing, &|| {
        fs::create_dir_all(s.dest()).unwrap();
        fs::write(s.dest().join("mine.txt"), b"mine").unwrap();
    });
    assert!(err.to_string().contains("not made by this export"), "{err}");
    assert_eq!(fs::read(s.dest().join("mine.txt")).unwrap(), b"mine");
    assert_eq!(fs::read_dir(s.0.join("Out")).unwrap().count(), 1);
}

#[test]
fn a_panic_leaves_no_folder_either() {
    let s = Scratch::new("panic");
    make_album(&s.album());
    let before = snapshot(&s.0);
    let r = request(&s.album(), &s.dest(), B);
    let end = std::panic::catch_unwind(|| {
        export(
            &r,
            &Hooks {
                progress: &|p| assert!(p.stage != Stage::Writing, "on purpose"),
                stop: &|| false,
            },
        )
        .map(|_| ())
    });
    assert!(end.is_err());
    assert_eq!(snapshot(&s.0), before);
}

#[test]
fn overwriting_never_replaces_the_export_of_another_disc() {
    let s = Scratch::new("otherdisc");
    let (a, b) = (s.0.join("Rips/A/Disc 1"), s.0.join("Rips/B/Disc 1"));
    write_track(&a, 1, &noise(5_000, 1));
    write_track(&b, 1, &noise(6_000, 2));
    let out = s.0.join("Other");
    let to = |album: &Path| {
        let mut r = request(album, &enhance::destination(&out, album, "reference"), B);
        r.overwrite = true;
        r
    };
    assert_eq!(
        to(&a).destination,
        to(&b).destination,
        "the case this is about"
    );
    run(&to(&a)).unwrap();
    let before = snapshot(&out);
    let err = run(&to(&b)).unwrap_err().to_string();
    assert!(err.contains("another disc"), "{err}");
    assert_eq!(snapshot(&out), before);

    // The same disc may, also after a new rip that got one more track.
    write_track(&a, 2, &noise(5_500, 3));
    assert_eq!(run(&to(&a)).unwrap().manifest.tracks.len(), 2);
}

#[test]
fn an_export_that_appears_meanwhile_is_not_replaced_unasked() {
    let s = Scratch::new("meanwhile");
    make_album(&s.album());
    let ready = s.0.join("Ready");
    run(&request(&s.album(), &ready, B)).unwrap();
    let before = snapshot(&ready);
    let err = harmed(&s, Stage::Writing, &|| {
        fs::create_dir_all(s.dest().parent().unwrap()).unwrap();
        fs::rename(&ready, s.dest()).unwrap();
    });
    assert!(err.to_string().contains("was made meanwhile"), "{err}");
    let names = |m: std::collections::BTreeMap<std::path::PathBuf, String>| {
        m.into_values().collect::<Vec<_>>()
    };
    assert_eq!(names(snapshot(&s.dest())), names(before));
}
