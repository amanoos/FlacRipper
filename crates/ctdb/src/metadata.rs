//! The names in a lookup answer asked for with `metadata=`: one `metadata` element per release,
//! its values in attributes, with `track`, `label` and `release` children.

use crate::response::{attributes, next_element, tag_end, ResponseError, MAX_RESPONSE_BYTES};

/// A name with the value that goes with it: a track and its artist, a label and its catalogue
/// number. Either may be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub other: String,
}

/// One release as the answer lists it. Nothing is filled in that the answer does not say,
/// except disc 1 of 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    /// Where CTDB has it from, such as `musicbrainz`.
    pub source: String,
    /// The release's identifier at that source.
    pub id: String,
    pub album: String,
    pub artist: String,
    pub year: Option<String>,
    /// The date of the listed release.
    pub date: Option<String>,
    pub country: Option<String>,
    pub barcode: Option<String>,
    pub disc: u32,
    pub disc_total: u32,
    pub labels: Vec<Named>,
    /// In disc order.
    pub tracks: Vec<Named>,
}

/// The text of an attribute value, with XML's escapes resolved. An escape that is not one is
/// left as it is written.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                number => number
                    .strip_prefix("#x")
                    .map(|hex| u32::from_str_radix(hex, 16))
                    .or_else(|| number.strip_prefix('#').map(str::parse))
                    .and_then(Result::ok)
                    .and_then(char::from_u32),
            };
            c.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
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

/// The attributes of one tag, looked up by name. An absent attribute reads as empty.
struct Tag<'a>(Vec<(&'a str, &'a str)>);

impl Tag<'_> {
    fn text(&self, name: &str) -> String {
        self.0
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| unescape(v))
            .unwrap_or_default()
    }

    fn optional(&self, name: &str) -> Option<String> {
        Some(self.text(name)).filter(|t| !t.is_empty())
    }

    fn number(&self, name: &str) -> u32 {
        self.text(name).parse().ok().filter(|n| *n > 0).unwrap_or(1)
    }
}

/// Every `<name ...>` element in `body`, in order.
fn children<'a>(body: &'a str, name: &str) -> Result<Vec<Tag<'a>>, ResponseError> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = next_element(body, at, name) {
        let from = start + 1 + name.len();
        let end = tag_end(body, from)?;
        out.push(Tag(attributes(&body[from..end])?));
        at = end + 1;
    }
    Ok(out)
}

fn named(body: &str, element: &str, other: &str) -> Result<Vec<Named>, ResponseError> {
    Ok(children(body, element)?
        .iter()
        .map(|t| Named {
            name: t.text("name"),
            other: t.text(other),
        })
        .collect())
}

/// Every release named in a lookup answer. An answer cut short is an error.
pub fn parse_metadata_answer(text: &str) -> Result<Vec<Metadata>, ResponseError> {
    if text.len() > MAX_RESPONSE_BYTES {
        return Err(ResponseError::TooLarge(text.len()));
    }
    let root = next_element(text, 0, "ctdb").ok_or(ResponseError::NotCtdb)?;
    let root_end = tag_end(text, root + "<ctdb".len())?;
    if text[..root_end].ends_with('/') {
        return Ok(Vec::new());
    }
    let close = text.rfind("</ctdb>").ok_or(ResponseError::Truncated)?;
    let body = text.get(root_end..close).ok_or(ResponseError::Truncated)?;
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = next_element(body, at, "metadata") {
        let from = start + "<metadata".len();
        let end = tag_end(body, from)?;
        let head = Tag(attributes(&body[from..end])?);
        let inside = if body[..end].ends_with('/') {
            at = end + 1;
            ""
        } else {
            const CLOSE: &str = "</metadata>";
            let length = body[end + 1..]
                .find(CLOSE)
                .ok_or(ResponseError::Truncated)?;
            at = end + 1 + length + CLOSE.len();
            &body[end + 1..end + 1 + length]
        };
        let release = children(inside, "release")?;
        out.push(Metadata {
            source: head.text("source"),
            id: head.text("id"),
            album: head.text("album"),
            artist: head.text("artist"),
            year: head.optional("year"),
            date: release.first().and_then(|r| r.optional("date")),
            country: release.first().and_then(|r| r.optional("country")),
            barcode: head.optional("barcode"),
            disc: head.number("discnumber"),
            disc_total: head.number("disccount"),
            labels: named(inside, "label", "catno")?,
            tracks: named(inside, "track", "artist")?,
        });
    }
    Ok(out)
}
