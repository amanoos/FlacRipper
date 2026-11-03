//! Turns the published drive-offset page into an offset list.
//!
//! The page is one table with the columns "CD Drive", "Correction Offset", "Submitted By" and
//! "Percentage Agree". A drive whose offset reads `[Purged]` was found not to have a constant
//! offset. The parser is strict about the header (a changed layout is an error, not a guess) and
//! about the size of the result (a truncated page is an error).

use std::collections::BTreeMap;

use drive_characterization::{OffsetEntry, OffsetSnapshot};

use crate::fetch::SOURCE_URL;

/// Fewer rows than this on the real page means it was cut short or its layout changed. The page
/// held about 4 900 rows when this was written.
pub const MIN_REAL_ROWS: usize = 1000;

const HEADER: [&str; 4] = [
    "cd drive",
    "correction offset",
    "submitted by",
    "percentage agree",
];

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|&e| e <= 8) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "nbsp" => Some(' '),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The visible text of an HTML fragment: tags removed, entities decoded.
fn cell_text(fragment: &str) -> String {
    let mut text = String::with_capacity(fragment.len());
    let mut in_tag = false;
    for c in fragment.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    normalize(&decode_entities(&text))
}

/// The cells of every table row, in page order.
fn rows(html: &str) -> Vec<Vec<String>> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = lower[at..].find("<tr") {
        let row_start = at + start;
        // A row ends at its closing tag or where the next row starts: the real page leaves some
        // rows unclosed.
        let after_open = row_start + 3;
        let next_close = lower[after_open..].find("</tr>").map(|e| after_open + e);
        let next_open = lower[after_open..].find("<tr").map(|e| after_open + e);
        let row_end = [next_close, next_open]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(html.len());
        let (row, row_lower) = (&html[row_start..row_end], &lower[row_start..row_end]);
        let mut cells = Vec::new();
        let mut cell_at = 0;
        while let Some(cs) = row_lower[cell_at..].find("<td") {
            let open = cell_at + cs;
            let Some(body_start) = row_lower[open..].find('>').map(|g| open + g + 1) else {
                break;
            };
            let body_end = row_lower[body_start..]
                .find("</td>")
                .map_or(row.len(), |e| body_start + e);
            cells.push(cell_text(&row[body_start..body_end]));
            cell_at = body_end;
        }
        out.push(cells);
        at = row_end.max(after_open);
    }
    out
}

struct Row {
    drive: String,
    offset: Option<i32>, // None = purged
    submissions: u32,
    agreement: u8,
}

fn parse_row(cells: &[String]) -> Option<Row> {
    let drive = cells[0].clone();
    if cells[1].eq_ignore_ascii_case("[purged]") {
        return Some(Row {
            drive,
            offset: None,
            submissions: 0,
            agreement: 0,
        });
    }
    let offset = cells[1].trim_start_matches('+').parse::<i32>().ok()?;
    let submissions = cells[2].parse::<u32>().ok()?;
    let agreement = cells[3].strip_suffix('%')?.trim().parse::<u8>().ok()?;
    (agreement <= 100).then_some(Row {
        drive,
        offset: Some(offset),
        submissions,
        agreement,
    })
}

/// Parse the page into an offset list dated `snapshot_date`.
///
/// Rows whose drive name has no "vendor - product" form or whose numbers do not parse are left
/// out (they could not match a real drive). A drive listed several times with the same offset is
/// merged (submissions added, the lowest agreement kept); one listed with different offsets is
/// recorded as ambiguous and gets no offset. `min_rows` is the least number of rows the page must
/// hold for the parse to count as complete.
pub fn parse_offsets_page(
    html: &str,
    snapshot_date: &str,
    min_rows: usize,
) -> Result<OffsetSnapshot, String> {
    let all = rows(html);
    let header_at = all
        .iter()
        .position(|cells| {
            cells.len() == 4
                && cells
                    .iter()
                    .zip(HEADER)
                    .all(|(cell, want)| cell.eq_ignore_ascii_case(want))
        })
        .ok_or("the offset page layout has changed: the table header was not found")?;

    let mut groups: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    let mut data_rows = 0;
    for cells in &all[header_at + 1..] {
        if cells.len() != 4 {
            continue;
        }
        data_rows += 1;
        let Some(row) = parse_row(cells) else {
            continue;
        };
        if !row.drive.contains(" - ") {
            continue;
        }
        groups
            .entry(row.drive.to_lowercase())
            .or_default()
            .push(row);
    }
    if data_rows < min_rows {
        return Err(format!(
            "the offset page held only {data_rows} rows (expected at least {min_rows}); it may be \
             incomplete or its layout may have changed"
        ));
    }

    let (mut entries, mut purged, mut ambiguous) = (Vec::new(), Vec::new(), Vec::new());
    for rows in groups.into_values() {
        let drive = rows[0].drive.clone();
        let offsets: Vec<Option<i32>> = rows.iter().map(|r| r.offset).collect();
        if offsets.iter().all(Option::is_none) {
            purged.push(drive);
        } else if offsets.iter().any(Option::is_none) || offsets.windows(2).any(|w| w[0] != w[1]) {
            ambiguous.push(drive);
        } else {
            entries.push(OffsetEntry {
                drive,
                correction_samples: offsets[0].expect("checked above"),
                submissions: rows.iter().map(|r| r.submissions).sum(),
                agreement_percent: rows.iter().map(|r| r.agreement).min().unwrap_or(0),
            });
        }
    }

    let snapshot = OffsetSnapshot {
        format: 1,
        source: format!("AccurateRip drive offsets list ({SOURCE_URL}), fetched online"),
        snapshot_date: snapshot_date.to_string(),
        entries,
        purged,
        ambiguous,
    };
    // The same checks a saved or user-supplied list goes through.
    let json = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    OffsetSnapshot::from_json(&json)
}
