//! Sheets with what the sub-channel gave: `INDEX 00` in the layout EAC writes for one file per
//! track (the pre-gap is the end of the previous track's file), `ISRC` and `CATALOG`.

use cue::{parse, render, Sheet, SheetTrack};

fn track(number: u8, name: &str) -> SheetTrack {
    SheetTrack {
        number,
        file: format!("{number:02} - {name}.flac"),
        title: name.to_string(),
        performer: "Band".to_string(),
        pre_emphasis: false,
        isrc: None,
        pregap_offset: None,
    }
}

fn sheet(tracks: Vec<SheetTrack>) -> Sheet {
    Sheet {
        title: "Album".into(),
        performer: "Band".into(),
        genre: None,
        date: None,
        disc: None,
        disc_id: None,
        tool: "discovery 0.1.0".into(),
        hidden_start_sectors: 0,
        data_tracks: vec![],
        tracks,
        catalog: None,
        subchannel: false,
        eac_index00: false,
    }
}

const NOTE: &str = "REM INDEX 00, ISRC and CATALOG lines are what the disc advertises in its Q sub-channel, CRC-checked and not compared with any database.";
const DEFAULT_NOTE: &str = "REM ISRC, CATALOG and PREGAP lines are what the disc advertises in its Q sub-channel, CRC-checked and not compared with any database.";

#[test]
fn by_default_every_file_comes_before_its_track_and_no_index_00_is_written() {
    // foobar2000 rejects an INDEX 00 that is in another file than the track's INDEX 01 ("invalid
    // index list"), so the pre-gap is kept as a comment line and the sheet stays compliant.
    let mut two = track(2, "Two");
    two.pregap_offset = Some(24_000); // 05:20:00 into the first file
    let mut three = track(3, "Three");
    three.isrc = Some("USRC17607839".into());
    let mut s = sheet(vec![track(1, "One"), two, three]);
    s.catalog = Some("0028941381828".into());
    s.subchannel = true;
    let expected = [
        "REM COMMENT \"discovery 0.1.0\"",
        DEFAULT_NOTE,
        "CATALOG 0028941381828",
        "PERFORMER \"Band\"",
        "TITLE \"Album\"",
        "FILE \"01 - One.flac\" WAVE",
        "  TRACK 01 AUDIO",
        "    TITLE \"One\"",
        "    PERFORMER \"Band\"",
        "    INDEX 01 00:00:00",
        "FILE \"02 - Two.flac\" WAVE",
        "  TRACK 02 AUDIO",
        "    TITLE \"Two\"",
        "    PERFORMER \"Band\"",
        "    REM PREGAP 05:20:00 into the previous file (INDEX 00 is not written: foobar2000 rejects it)",
        "    INDEX 01 00:00:00",
        "FILE \"03 - Three.flac\" WAVE",
        "  TRACK 03 AUDIO",
        "    TITLE \"Three\"",
        "    PERFORMER \"Band\"",
        "    ISRC USRC17607839",
        "    INDEX 01 00:00:00",
        "",
    ]
    .join("\r\n");
    assert_eq!(render(&s), expected);
    for line in render(&s).lines() {
        assert!(!line.trim_start().starts_with("INDEX 00"), "{line}");
    }
}

#[test]
fn the_default_sheet_reads_back_with_the_pre_gap_in_no_index() {
    let mut two = track(2, "Two");
    two.pregap_offset = Some(24_000);
    let mut s = sheet(vec![track(1, "One"), two, track(3, "Three")]);
    s.subchannel = true;
    let p = parse(&render(&s)).unwrap();
    assert_eq!(p.tracks.len(), 3);
    assert_eq!(p.tracks[1].indexes, [(1, 0)]);
    assert_eq!(p.tracks[1].file, "02 - Two.flac");
}

#[test]
fn the_eac_layout_puts_the_pre_gap_at_the_end_of_the_previous_file_only_when_asked_for() {
    let mut two = track(2, "Two");
    two.pregap_offset = Some(24_000); // 05:20:00 into the first file
    let mut three = track(3, "Three");
    three.isrc = Some("USRC17607839".into());
    let mut s = sheet(vec![track(1, "One"), two, three]);
    s.catalog = Some("0028941381828".into());
    s.subchannel = true;
    s.eac_index00 = true;
    let expected = [
        "REM COMMENT \"discovery 0.1.0\"",
        NOTE,
        "CATALOG 0028941381828",
        "PERFORMER \"Band\"",
        "TITLE \"Album\"",
        "FILE \"01 - One.flac\" WAVE",
        "  TRACK 01 AUDIO",
        "    TITLE \"One\"",
        "    PERFORMER \"Band\"",
        "    INDEX 01 00:00:00",
        "  TRACK 02 AUDIO",
        "    TITLE \"Two\"",
        "    PERFORMER \"Band\"",
        "    INDEX 00 05:20:00",
        "FILE \"02 - Two.flac\" WAVE",
        "    INDEX 01 00:00:00",
        "FILE \"03 - Three.flac\" WAVE",
        "  TRACK 03 AUDIO",
        "    TITLE \"Three\"",
        "    PERFORMER \"Band\"",
        "    ISRC USRC17607839",
        "    INDEX 01 00:00:00",
        "",
    ]
    .join("\r\n");
    assert_eq!(render(&s), expected);
}

#[test]
fn the_eac_sheet_reads_back_with_each_index_in_its_own_file() {
    let mut two = track(2, "Two");
    two.pregap_offset = Some(24_000);
    let mut s = sheet(vec![track(1, "One"), two, track(3, "Three")]);
    s.subchannel = true;
    s.eac_index00 = true;
    let p = parse(&render(&s)).unwrap();
    assert_eq!(p.tracks.len(), 3);
    let t2 = &p.tracks[1];
    // INDEX 01 is where the track is: in its own file, at its start.
    assert_eq!(t2.file, "02 - Two.flac");
    assert_eq!(t2.indexes, [(0, 24_000), (1, 0)]);
    assert_eq!(
        t2.index_files,
        ["01 - One.flac".to_string(), "02 - Two.flac".to_string()]
    );
    assert_eq!(p.tracks[0].indexes, [(1, 0)]);
    assert_eq!(p.tracks[2].file, "03 - Three.flac");
}

#[test]
fn isrc_and_catalog_read_back() {
    let mut one = track(1, "One");
    one.isrc = Some("GBAYE0601498".into());
    let mut s = sheet(vec![one, track(2, "Two")]);
    s.catalog = Some("5901234123457".into());
    s.subchannel = true;
    let p = parse(&render(&s)).unwrap();
    assert_eq!(p.catalog.as_deref(), Some("5901234123457"));
    assert_eq!(p.tracks[0].isrc.as_deref(), Some("GBAYE0601498"));
    assert_eq!(p.tracks[1].isrc, None);
}

#[test]
fn the_catalog_line_comes_before_the_performer_as_eac_writes_it() {
    let mut s = sheet(vec![track(1, "One")]);
    s.catalog = Some("5901234123457".into());
    s.subchannel = true;
    let text = render(&s);
    let catalog = text.find("CATALOG").unwrap();
    let performer = text.find("PERFORMER \"Band\"").unwrap();
    assert!(catalog < performer, "{text}");
}

#[test]
fn a_pre_gap_given_for_track_one_is_not_written() {
    // File 1 starts at track 1's INDEX 01, so its own pre-gap is not in any file.
    let mut one = track(1, "One");
    one.pregap_offset = Some(33);
    let mut s = sheet(vec![one]);
    s.subchannel = true;
    for eac in [false, true] {
        s.eac_index00 = eac;
        let text = render(&s);
        assert!(text.lines().all(|l| {
            let l = l.trim_start();
            !l.starts_with("INDEX 00") && !l.starts_with("REM PREGAP")
        }));
    }
}

#[test]
fn without_sub_channel_data_the_sheet_says_it_has_none_and_has_no_such_lines() {
    let s = sheet(vec![track(1, "One"), track(2, "Two")]);
    let text = render(&s);
    assert!(
        text.contains("No INDEX 00, ISRC or CATALOG lines"),
        "{text}"
    );
    for line in text.lines() {
        let word = line.split_whitespace().next().unwrap_or("");
        assert!(!matches!(word, "ISRC" | "CATALOG"), "{line}");
        assert!(!line.trim_start().starts_with("INDEX 00"), "{line}");
    }
}

#[test]
fn a_real_eac_sheet_in_this_layout_is_read() {
    // Shape taken from a sheet EAC wrote for a disc with real pre-gaps (names changed).
    let eac = "REM GENRE Blues\r\nREM DISCID 4F0DED07\r\nREM COMMENT \"ExactAudioCopy v1.0b3\"\r\n\
PERFORMER \"Artist\"\r\nTITLE \"Album\"\r\n\
FILE \"01 One.wav\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"One\"\r\n    PERFORMER \"Artist\"\r\n    INDEX 01 00:00:00\r\n\
  TRACK 02 AUDIO\r\n    TITLE \"Two\"\r\n    PERFORMER \"Artist\"\r\n    INDEX 00 05:25:05\r\n\
FILE \"02 Two.wav\" WAVE\r\n    INDEX 01 00:00:00\r\n\
  TRACK 03 AUDIO\r\n    TITLE \"Three\"\r\n    PERFORMER \"Artist\"\r\n    INDEX 00 02:32:25\r\n\
FILE \"03 Three.wav\" WAVE\r\n    INDEX 01 00:00:00\r\n";
    let p = parse(eac).unwrap();
    assert_eq!(p.tracks.len(), 3);
    assert_eq!(p.tracks[1].indexes, [(0, (5 * 60 + 25) * 75 + 5), (1, 0)]);
    assert_eq!(p.tracks[1].file, "02 Two.wav");
    assert_eq!(p.tracks[2].indexes[0], (0, (2 * 60 + 32) * 75 + 25));
    assert_eq!(p.tracks[2].file, "03 Three.wav");
}
