/// The largest response text the parser accepts.
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// What the parser takes from one `entry` element of a lookup response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// How many submitters confirmed this entry.
    pub confidence: u32,
    /// The CRC32 of the whole disc's audio, if the entry states one.
    pub crc32: Option<u32>,
    /// One CRC32 per audio track, in track order. A zero stands for "not known".
    pub track_crcs: Vec<u32>,
}

/// A parsed lookup response for a disc with `track_count` audio tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub track_count: usize,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResponseError {
    #[error("the text is not a CTDB answer (no <ctdb> element)")]
    NotCtdb,
    #[error("the answer ends before it is complete")]
    Truncated,
    #[error("the answer is {0} bytes, more than the {MAX_RESPONSE_BYTES} accepted")]
    TooLarge(usize),
    #[error("an entry has no {0} attribute")]
    MissingAttribute(&'static str),
    #[error("an entry has an unreadable value: {0}")]
    BadValue(String),
    #[error("an entry lists {got} track CRCs but the disc has {expected} audio tracks")]
    CrcCount { expected: usize, got: usize },
}

/// Index of the `>` that ends the tag whose attributes start at `from`, skipping quoted values.
pub(crate) fn tag_end(text: &str, from: usize) -> Result<usize, ResponseError> {
    let mut quote: Option<char> = None;
    for (i, c) in text[from..].char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Ok(from + i),
            None => {}
        }
    }
    Err(ResponseError::Truncated)
}

/// The `name="value"` pairs inside a tag (the part after the element name).
pub(crate) fn attributes(tag: &str) -> Result<Vec<(&str, &str)>, ResponseError> {
    let bad = |what: &str| ResponseError::BadValue(format!("malformed attribute near {what:?}"));
    let mut out = Vec::new();
    let mut rest = tag.trim().trim_end_matches('/').trim();
    while !rest.is_empty() {
        let eq = rest.find('=').ok_or_else(|| bad(rest))?;
        let name = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'');
        let quote = quote.ok_or_else(|| bad(name))?;
        let body = &after[1..];
        let close = body.find(quote).ok_or_else(|| bad(name))?;
        out.push((name, &body[..close]));
        rest = body[close + 1..].trim_start();
    }
    Ok(out)
}

fn hex32(text: &str, what: &str) -> Result<u32, ResponseError> {
    u32::from_str_radix(text, 16)
        .map_err(|_| ResponseError::BadValue(format!("{what} {text:?} is not a hexadecimal value")))
}

fn entry_from(tag: &str, track_count: usize) -> Result<Entry, ResponseError> {
    let attrs = attributes(tag)?;
    let find = |name: &str| attrs.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let confidence = find("confidence").ok_or(ResponseError::MissingAttribute("confidence"))?;
    let confidence = confidence.trim().parse::<u32>().map_err(|_| {
        ResponseError::BadValue(format!("confidence {confidence:?} is not a number"))
    })?;
    let crcs = find("trackcrcs").ok_or(ResponseError::MissingAttribute("trackcrcs"))?;
    let track_crcs = crcs
        .split_whitespace()
        .map(|t| hex32(t, "track CRC"))
        .collect::<Result<Vec<_>, _>>()?;
    if track_crcs.len() != track_count {
        return Err(ResponseError::CrcCount {
            expected: track_count,
            got: track_crcs.len(),
        });
    }
    let crc32 = find("crc32")
        .map(|v| hex32(v.trim(), "disc CRC"))
        .transpose()?;
    Ok(Entry {
        confidence,
        crc32,
        track_crcs,
    })
}

/// Start of the next `<name` element at or after `from`, where the name is followed by white
/// space, `/` or `>`.
pub(crate) fn next_element(text: &str, from: usize, name: &str) -> Option<usize> {
    let open = format!("<{name}");
    let mut at = from;
    while let Some(i) = text[at..].find(&open) {
        let start = at + i;
        match text[start + open.len()..].chars().next() {
            Some(c) if c.is_whitespace() || c == '/' || c == '>' => return Some(start),
            _ => at = start + open.len(),
        }
    }
    None
}

/// Parse a lookup response for a disc with `track_count` audio tracks.
///
/// The text must hold a complete `ctdb` element; an answer cut short is an error, not a shorter
/// answer. Only `confidence`, `crc32` and `trackcrcs` are read; other attributes are ignored.
pub fn parse_response(text: &str, track_count: usize) -> Result<Response, ResponseError> {
    if text.len() > MAX_RESPONSE_BYTES {
        return Err(ResponseError::TooLarge(text.len()));
    }
    let root = next_element(text, 0, "ctdb").ok_or(ResponseError::NotCtdb)?;
    let root_end = tag_end(text, root + "<ctdb".len())?;
    let mut entries = Vec::new();
    if !text[..root_end].ends_with('/') {
        let close = text.rfind("</ctdb>").ok_or(ResponseError::Truncated)?;
        if close < root_end {
            return Err(ResponseError::Truncated);
        }
        let body = &text[..close];
        let mut at = root_end;
        while let Some(start) = next_element(body, at, "entry") {
            let attrs_from = start + "<entry".len();
            let end = tag_end(body, attrs_from)?;
            entries.push(entry_from(&body[attrs_from..end], track_count)?);
            at = end + 1;
        }
    }
    Ok(Response {
        track_count,
        entries,
    })
}
