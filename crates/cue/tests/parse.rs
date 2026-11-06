//! The reader: what the renderer writes, the shapes other rippers write, and bad sheets.

use cue::{parse, render, Sheet, SheetTrack};

fn sheet() -> Sheet {
    let track = |n: u8, file: &str, title: &str, performer: &str, pre: bool| SheetTrack {
        number: n,
        file: file.to_string(),
        title: title.to_string(),
        performer: performer.to_string(),
        pre_emphasis: pre,
        isrc: None,
        pregap_offset: None,
    };
    Sheet {
        title: "Album".into(),
        performer: "Band".into(),
        genre: Some("Blues".into()),
        date: Some("1999".into()),
        disc: Some((2, 3)),
        disc_id: Some("0007c15b".into()),
        tool: "discovery 0.1.0".into(),
        hidden_start_sectors: 0,
        data_tracks: vec![],
        tracks: vec![
            track(1, "01 - One.flac", "One", "Band", false),
            track(2, "02 - Two \u{2665}.flac", "Two", "Guest", true),
            track(3, "03 - Three.flac", "Three", "Band", false),
        ],
        catalog: None,
        subchannel: false,
        eac_index00: false,
    }
}

#[test]
fn what_the_renderer_writes_is_read_back_to_the_same_tracks() {
    let parsed = parse(&render(&sheet())).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("Album"));
    assert_eq!(parsed.performer.as_deref(), Some("Band"));
    assert_eq!(parsed.rem("GENRE"), Some("Blues"));
    assert_eq!(parsed.rem("DATE"), Some("1999"));
    assert_eq!(parsed.rem("DISCID"), Some("0007C15B"));
    assert_eq!(parsed.rem("DISCNUMBER"), Some("2"));
    assert_eq!(parsed.rem("TOTALDISCS"), Some("3"));
    assert_eq!(parsed.rem("COMMENT"), Some("discovery 0.1.0"));
    assert_eq!(parsed.tracks.len(), 3);
    let t2 = &parsed.tracks[1];
    assert_eq!(t2.number, 2);
    assert_eq!(t2.kind, "AUDIO");
    assert_eq!(t2.file, "02 - Two \u{2665}.flac");
    assert_eq!(t2.title.as_deref(), Some("Two"));
    assert_eq!(t2.performer.as_deref(), Some("Guest"));
    assert_eq!(t2.flags, ["PRE"]);
    assert_eq!(t2.indexes, [(1, 0)]);
    assert!(parsed.tracks[0].flags.is_empty());
    assert!(parsed.catalog.is_none());
    assert!(parsed.tracks.iter().all(|t| t.isrc.is_none()));
}

#[test]
fn a_sheet_in_the_shape_exact_audio_copy_writes_is_read() {
    let eac = "REM GENRE Blues\r\nREM DATE 1999\r\nREM DISCID 4F0DED07\r\nREM COMMENT \"ExactAudioCopy v1.0b3\"\r\n\
CATALOG 0602498638429\r\nPERFORMER \"B. B. King\"\r\nTITLE \"His Definitive Greatest Hits\"\r\n\
FILE \"01 The Thrill Is Gone.wav\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"The Thrill Is Gone\"\r\n    PERFORMER \"B. B. King\"\r\n    ISRC USAB19900001\r\n    INDEX 01 00:00:00\r\n\
FILE \"02 Paying.wav\" WAVE\r\n  TRACK 02 AUDIO\r\n    TITLE \"Paying\"\r\n    PERFORMER \"B. B. King\"\r\n    FLAGS DCP PRE\r\n    INDEX 00 00:00:00\r\n    INDEX 01 00:01:50\r\n";
    let p = parse(eac).unwrap();
    assert_eq!(p.catalog.as_deref(), Some("0602498638429"));
    assert_eq!(p.rem("GENRE"), Some("Blues"));
    assert_eq!(p.rem("COMMENT"), Some("ExactAudioCopy v1.0b3"));
    assert_eq!(p.tracks[0].isrc.as_deref(), Some("USAB19900001"));
    assert_eq!(p.tracks[1].flags, ["DCP", "PRE"]);
    // 00:01:50 is one second and fifty frames.
    assert_eq!(p.tracks[1].indexes, [(0, 0), (1, 75 + 50)]);
}

#[test]
fn a_one_file_image_sheet_gives_every_track_the_same_file_and_its_start() {
    let image = "FILE \"disc.flac\" WAVE\n\
  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n\
  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 00 05:24:15\n    INDEX 01 05:26:65\n";
    let p = parse(image).unwrap();
    assert_eq!(p.tracks.len(), 2);
    assert!(p.tracks.iter().all(|t| t.file == "disc.flac"));
    // 05:26:65 is the start of the second track of a real 16-track disc: sector 24515.
    assert_eq!(
        p.tracks[1].indexes,
        [(0, 5 * 60 * 75 + 24 * 75 + 15), (1, 24515)]
    );
}

#[test]
fn a_leading_byte_order_mark_and_plain_line_ends_are_accepted() {
    let text = "\u{feff}FILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n";
    assert_eq!(parse(text).unwrap().tracks.len(), 1);
}

#[test]
fn unquoted_values_and_unknown_commands_are_tolerated() {
    let text = "TITLE Plain Title\nSONGWRITER \"X\"\nFILE a.flac WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n";
    let p = parse(text).unwrap();
    assert_eq!(p.title.as_deref(), Some("Plain Title"));
    assert_eq!(p.tracks[0].file, "a.flac");
}

#[test]
fn bad_sheets_are_refused_with_the_line() {
    for (text, line, what) in [
        ("TITLE \"open\nFILE \"a\" WAVE\n", 1, "quote"),
        ("TRACK 01 AUDIO\n", 1, "FILE"),
        ("FILE \"a.flac\" WAVE\n  TRACK 00 AUDIO\n", 2, "track"),
        ("FILE \"a.flac\" WAVE\n  TRACK 100 AUDIO\n", 2, "track"),
        (
            "FILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:75:00\n",
            3,
            "time",
        ),
        (
            "FILE \"a.flac\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 xx\n",
            3,
            "time",
        ),
        ("FILE \"a.flac\" WAVE\n  INDEX 01 00:00:00\n", 2, "TRACK"),
    ] {
        let e = parse(text).unwrap_err();
        assert_eq!(e.line, line, "{text:?}: {e}");
        assert!(e.to_string().contains(what), "{text:?}: {e}");
    }
    assert!(parse("").unwrap_err().to_string().contains("no tracks"));
    assert!(parse("REM only a comment\n")
        .unwrap_err()
        .to_string()
        .contains("no tracks"));
}
