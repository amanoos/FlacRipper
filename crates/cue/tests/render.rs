//! Rendering a CUE sheet: the exact text, the rules, and what must never appear in it.

use cue::{msf, render, Sheet, SheetTrack};

fn track(number: u8, file: &str, title: &str, performer: &str, pre: bool) -> SheetTrack {
    SheetTrack {
        number,
        file: file.to_string(),
        title: title.to_string(),
        performer: performer.to_string(),
        pre_emphasis: pre,
        isrc: None,
        pregap_offset: None,
    }
}

fn full() -> Sheet {
    Sheet {
        title: "His Definitive Greatest Hits".into(),
        performer: "B. B. King".into(),
        genre: Some("Blues".into()),
        date: Some("1999-05-04".into()),
        disc: Some((1, 2)),
        disc_id: Some("4f0ded07".into()),
        tool: "discovery 0.1.0".into(),
        hidden_start_sectors: 33,
        data_tracks: vec![3],
        tracks: vec![
            track(
                1,
                "01 - The Thrill Is Gone.flac",
                "The Thrill Is Gone",
                "B. B. King",
                false,
            ),
            track(
                2,
                "02 - Paying The Cost To Be The Boss.flac",
                "Paying The Cost To Be The Boss",
                "B. B. King & Friends",
                true,
            ),
        ],
        catalog: None,
        subchannel: false,
        eac_index00: false,
    }
}

fn crlf(text: &str) -> String {
    text.replace('\n', "\r\n")
}

const EXPECTED_FULL: &str = r#"REM GENRE "Blues"
REM DATE 1999-05-04
REM DISCID 4F0DED07
REM DISCNUMBER 1
REM TOTALDISCS 2
REM COMMENT "discovery 0.1.0"
REM No INDEX 00, ISRC or CATALOG lines: this tool does not read the sub-channel.
REM Hidden audio before track 1, 33 sectors (00:00:33), was not ripped.
REM Data track(s) not ripped: 3.
PERFORMER "B. B. King"
TITLE "His Definitive Greatest Hits"
FILE "01 - The Thrill Is Gone.flac" WAVE
  TRACK 01 AUDIO
    TITLE "The Thrill Is Gone"
    PERFORMER "B. B. King"
    INDEX 01 00:00:00
FILE "02 - Paying The Cost To Be The Boss.flac" WAVE
  TRACK 02 AUDIO
    TITLE "Paying The Cost To Be The Boss"
    PERFORMER "B. B. King & Friends"
    FLAGS PRE
    INDEX 01 00:00:00
"#;

#[test]
fn a_full_sheet_is_exactly_this_text() {
    assert_eq!(render(&full()), crlf(EXPECTED_FULL));
}

#[test]
fn a_minimal_sheet_has_only_what_it_knows() {
    let sheet = Sheet {
        genre: None,
        date: None,
        disc: None,
        disc_id: None,
        hidden_start_sectors: 0,
        data_tracks: vec![],
        tracks: vec![track(1, "01 - A.flac", "A", "B. B. King", false)],
        ..full()
    };
    let text = render(&sheet);
    for absent in [
        "GENRE",
        "DATE",
        "DISCID",
        "DISCNUMBER",
        "TOTALDISCS",
        "Hidden audio",
        "Data track",
        "FLAGS",
    ] {
        assert!(!text.contains(absent), "{absent}: {text}");
    }
    assert!(
        text.contains("REM COMMENT \"discovery 0.1.0\"\r\n"),
        "{text}"
    );
    assert!(text.contains("No INDEX 00, ISRC or CATALOG"), "{text}");
}

#[test]
fn lines_end_in_crlf_and_there_is_no_byte_order_mark() {
    let text = render(&full());
    assert!(!text.starts_with('\u{feff}'));
    assert!(text.ends_with("\r\n"));
    assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
}

#[test]
fn a_double_quote_becomes_a_single_quote_and_a_line_break_cannot_split_a_line() {
    let mut sheet = full();
    sheet.title = "The \"Best\" of".into();
    sheet.tracks[0].title = "Say \"Hi\"\nand more".into();
    sheet.tracks[0].performer = "A\r\nB".into();
    let text = render(&sheet);
    assert!(text.contains("TITLE \"The 'Best' of\"\r\n"), "{text}");
    assert!(text.contains("TITLE \"Say 'Hi' and more\"\r\n"), "{text}");
    assert!(text.contains("PERFORMER \"A B\"\r\n"), "{text}");
    // Every quoted value is still one properly closed pair on its line.
    for line in text.split("\r\n") {
        assert_eq!(line.matches('"').count() % 2, 0, "{line}");
    }
}

#[test]
fn unicode_is_kept() {
    let mut sheet = full();
    sheet.tracks[1].title = "Two Caf\u{e9} \u{2665} \u{65e5}\u{672c}".into();
    assert!(render(&sheet).contains("TITLE \"Two Caf\u{e9} \u{2665} \u{65e5}\u{672c}\""));
}

#[test]
fn every_track_has_one_file_and_one_index_01_at_zero_and_nothing_the_tool_does_not_know() {
    let text = render(&full());
    let files = text
        .lines()
        .filter(|l| l.trim_start().starts_with("FILE \""))
        .count();
    assert_eq!(files, 2);
    assert_eq!(text.matches("INDEX 01 00:00:00").count(), 2);
    for line in text.lines() {
        let word = line.split_whitespace().next().unwrap_or("");
        assert!(
            !matches!(word, "ISRC" | "CATALOG" | "PREGAP" | "POSTGAP")
                && !line.trim_start().starts_with("INDEX 00"),
            "{line}"
        );
    }
}

#[test]
fn the_sheet_never_claims_verification_or_accuracy() {
    let lower = render(&full()).to_lowercase();
    assert!(!lower.contains("verified"));
    assert!(!lower.contains("accurate"));
}

#[test]
fn times_are_minutes_seconds_and_frames_at_75_to_the_second() {
    for (sectors, text) in [
        (0, "00:00:00"),
        (1, "00:00:01"),
        (74, "00:00:74"),
        (75, "00:01:00"),
        (4499, "00:59:74"),
        (4500, "01:00:00"),
        (24515, "05:26:65"),
        (314_920, "69:58:70"),
    ] {
        assert_eq!(msf(sectors), text, "{sectors}");
    }
}
