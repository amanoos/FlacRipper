use crate::model::Sheet;

/// `MM:SS:FF` for a number of sectors: 75 frames to the second, 60 seconds to the minute.
pub fn msf(sectors: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        sectors / 4500,
        sectors / 75 % 60,
        sectors % 75
    )
}

/// Text for inside a quoted value: the format has no escape for a double quote, so it becomes a
/// single quote, and a run of line breaks or other control characters becomes one space so a
/// value can never split its line.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after_control = false;
    for c in text.chars() {
        if c.is_control() {
            if !after_control {
                out.push(' ');
            }
            after_control = true;
        } else {
            out.push(if c == '"' { '\'' } else { c });
            after_control = false;
        }
    }
    out
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", clean(text))
}

/// The sheet as UTF-8 text with Windows line ends and no byte-order mark.
pub fn render(sheet: &Sheet) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(genre) = &sheet.genre {
        lines.push(format!("REM GENRE {}", quoted(genre)));
    }
    if let Some(date) = &sheet.date {
        lines.push(format!("REM DATE {}", clean(date)));
    }
    if let Some(id) = &sheet.disc_id {
        lines.push(format!("REM DISCID {}", clean(id).to_uppercase()));
    }
    if let Some((disc, total)) = sheet.disc {
        lines.push(format!("REM DISCNUMBER {disc}"));
        lines.push(format!("REM TOTALDISCS {total}"));
    }
    lines.push(format!("REM COMMENT {}", quoted(&sheet.tool)));
    if sheet.subchannel && sheet.eac_index00 {
        lines.push(
            "REM INDEX 00, ISRC and CATALOG lines are what the disc advertises in its Q sub-channel, CRC-checked and not compared with any database."
                .to_string(),
        );
    } else if sheet.subchannel {
        lines.push(
            "REM ISRC, CATALOG and PREGAP lines are what the disc advertises in its Q sub-channel, CRC-checked and not compared with any database."
                .to_string(),
        );
    } else {
        lines.push(
            "REM No INDEX 00, ISRC or CATALOG lines: this tool does not read the sub-channel."
                .to_string(),
        );
    }
    if sheet.hidden_start_sectors > 0 {
        lines.push(format!(
            "REM Hidden audio before track 1, {} sectors ({}), was not ripped.",
            sheet.hidden_start_sectors,
            msf(sheet.hidden_start_sectors)
        ));
    }
    if !sheet.data_tracks.is_empty() {
        let numbers: Vec<String> = sheet.data_tracks.iter().map(u8::to_string).collect();
        lines.push(format!(
            "REM Data track(s) not ripped: {}.",
            numbers.join(", ")
        ));
    }
    if let Some(catalog) = &sheet.catalog {
        lines.push(format!("CATALOG {}", clean(catalog)));
    }
    lines.push(format!("PERFORMER {}", quoted(&sheet.performer)));
    lines.push(format!("TITLE {}", quoted(&sheet.title)));
    for (i, track) in sheet.tracks.iter().enumerate() {
        // A pre-gap is the end of the previous track's file. foobar2000 rejects an INDEX 00 in
        // another file than the track's INDEX 01, so by default the file comes first and the
        // pre-gap is a comment. With `eac_index00` the sheet has the layout EAC writes: the track
        // and its INDEX 00 first, then the track's own file with INDEX 01.
        let gap = if i > 0 { track.pregap_offset } else { None };
        let eac_gap = if sheet.eac_index00 { gap } else { None };
        if eac_gap.is_none() {
            lines.push(format!("FILE {} WAVE", quoted(&track.file)));
        }
        lines.push(format!("  TRACK {:02} AUDIO", track.number));
        lines.push(format!("    TITLE {}", quoted(&track.title)));
        lines.push(format!("    PERFORMER {}", quoted(&track.performer)));
        if track.pre_emphasis {
            lines.push("    FLAGS PRE".to_string());
        }
        if let Some(isrc) = &track.isrc {
            lines.push(format!("    ISRC {}", clean(isrc)));
        }
        if let Some(offset) = eac_gap {
            lines.push(format!("    INDEX 00 {}", msf(offset)));
            lines.push(format!("FILE {} WAVE", quoted(&track.file)));
        } else if let Some(offset) = gap {
            lines.push(format!(
                "    REM PREGAP {} into the previous file (INDEX 00 is not written: foobar2000 rejects it)",
                msf(offset)
            ));
        }
        lines.push("    INDEX 01 00:00:00".to_string());
    }
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    text
}
