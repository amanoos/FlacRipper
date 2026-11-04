/// One track as a sheet describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTrack {
    pub number: u8,
    /// `AUDIO`, `MODE1/2352` and so on.
    pub kind: String,
    /// The file the track is in: the file of its `INDEX 01` (before that is read, the last
    /// `FILE` before the `TRACK` line).
    pub file: String,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub isrc: Option<String>,
    pub flags: Vec<String>,
    /// `(index number, position in sectors from the start of the file that index is in)`.
    pub indexes: Vec<(u8, u32)>,
    /// The file each entry of `indexes` is in. With one file per track and a pre-gap, `INDEX 00`
    /// is in the previous track's file and `INDEX 01` in the track's own.
    pub index_files: Vec<String>,
}

/// What a sheet says, as far as this tool needs to read it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedSheet {
    pub title: Option<String>,
    pub performer: Option<String>,
    pub catalog: Option<String>,
    /// `REM` lines as (first word, rest of the line with one pair of quotes removed).
    pub rems: Vec<(String, String)>,
    pub tracks: Vec<ParsedTrack>,
}

impl ParsedSheet {
    /// The value of the first `REM <key>` line, ignoring case.
    pub fn rem(&self, key: &str) -> Option<&str> {
        self.rems
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

fn err(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        message: message.into(),
    }
}

/// The words of `rest`, a quoted word keeping its spaces.
fn words(rest: &str, line: usize) -> Result<Vec<String>, ParseError> {
    let mut out = Vec::new();
    let mut chars = rest.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut word = String::new();
            loop {
                match chars.next() {
                    Some('"') => break,
                    Some(ch) => word.push(ch),
                    None => return Err(err(line, "unterminated quote")),
                }
            }
            out.push(word);
        } else {
            let mut word = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                word.push(ch);
                chars.next();
            }
            out.push(word);
        }
    }
    Ok(out)
}

/// A value that is either quoted (text after the closing quote is ignored) or the whole rest.
fn value(rest: &str, line: usize) -> Result<String, ParseError> {
    let rest = rest.trim();
    match rest.strip_prefix('"') {
        Some(inner) => inner
            .find('"')
            .map(|end| inner[..end].to_string())
            .ok_or_else(|| err(line, "unterminated quote")),
        None => Ok(rest.to_string()),
    }
}

/// `MM:SS:FF` as sectors.
fn time(text: &str, line: usize) -> Result<u32, ParseError> {
    let bad = || {
        err(
            line,
            format!("time {text:?} is not MM:SS:FF with frames below 75"),
        )
    };
    let parts: Vec<&str> = text.split(':').collect();
    let [m, s, f] = parts.as_slice() else {
        return Err(bad());
    };
    let number = |p: &str| p.parse::<u32>().map_err(|_| bad());
    let (m, s, f) = (number(m)?, number(s)?, number(f)?);
    if s >= 60 || f >= 75 {
        return Err(bad());
    }
    Ok((m * 60 + s) * 75 + f)
}

/// Read a CUE sheet (UTF-8, with or without a byte-order mark, CRLF or LF). Unknown commands are
/// ignored; a sheet with no track is an error.
pub fn parse(text: &str) -> Result<ParsedSheet, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut sheet = ParsedSheet::default();
    let mut file: Option<String> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (command, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((c, r)) => (c, r.trim_start()),
            None => (trimmed, ""),
        };
        match command.to_ascii_uppercase().as_str() {
            "REM" => {
                let (key, remainder) = match rest.split_once(char::is_whitespace) {
                    Some((k, r)) => (k, r.trim()),
                    None => (rest, ""),
                };
                let unquoted = remainder
                    .strip_prefix('"')
                    .and_then(|r| r.strip_suffix('"'))
                    .unwrap_or(remainder);
                sheet.rems.push((key.to_string(), unquoted.to_string()));
            }
            "CATALOG" => sheet.catalog = Some(value(rest, line)?),
            "PERFORMER" | "TITLE" => {
                let v = value(rest, line)?;
                let is_title = command.eq_ignore_ascii_case("TITLE");
                match sheet.tracks.last_mut() {
                    Some(t) if is_title => t.title = Some(v),
                    Some(t) => t.performer = Some(v),
                    None if is_title => sheet.title = Some(v),
                    None => sheet.performer = Some(v),
                }
            }
            "FILE" => {
                let w = words(rest, line)?;
                file = Some(
                    w.first()
                        .cloned()
                        .ok_or_else(|| err(line, "FILE needs a name"))?,
                );
            }
            "TRACK" => {
                let current = file
                    .clone()
                    .ok_or_else(|| err(line, "TRACK before any FILE"))?;
                let w = words(rest, line)?;
                let [number, kind, ..] = w.as_slice() else {
                    return Err(err(line, "TRACK needs a number and a kind"));
                };
                let number = number
                    .parse::<u8>()
                    .ok()
                    .filter(|n| (1..=99).contains(n))
                    .ok_or_else(|| err(line, format!("track number {number:?} is not 1 to 99")))?;
                sheet.tracks.push(ParsedTrack {
                    number,
                    kind: kind.clone(),
                    file: current,
                    title: None,
                    performer: None,
                    isrc: None,
                    flags: Vec::new(),
                    indexes: Vec::new(),
                    index_files: Vec::new(),
                });
            }
            "INDEX" => {
                let w = words(rest, line)?;
                let track = sheet
                    .tracks
                    .last_mut()
                    .ok_or_else(|| err(line, "INDEX before any TRACK"))?;
                let [number, at, ..] = w.as_slice() else {
                    return Err(err(line, "INDEX needs a number and a time"));
                };
                let number = number
                    .parse::<u8>()
                    .map_err(|_| err(line, format!("index number {number:?} is not a number")))?;
                let position = time(at, line)?;
                if number == 1 {
                    if let Some(current) = &file {
                        track.file = current.clone();
                    }
                }
                track.indexes.push((number, position));
                track.index_files.push(file.clone().unwrap_or_default());
            }
            "FLAGS" => {
                let w = words(rest, line)?;
                sheet
                    .tracks
                    .last_mut()
                    .ok_or_else(|| err(line, "FLAGS before any TRACK"))?
                    .flags = w;
            }
            "ISRC" => {
                let v = value(rest, line)?;
                sheet
                    .tracks
                    .last_mut()
                    .ok_or_else(|| err(line, "ISRC before any TRACK"))?
                    .isrc = Some(v);
            }
            _ => {}
        }
    }
    if sheet.tracks.is_empty() {
        return Err(err(0, "the sheet has no tracks"));
    }
    Ok(sheet)
}
