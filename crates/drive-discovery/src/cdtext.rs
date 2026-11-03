//! READ TOC format 5 (CD-Text): album and track titles and performers carried on the disc.
//! Only the first language block and single-byte (ISO 8859-1) text are supported.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::inquiry::{serialize_hex, ParseError};

const HEADER_LEN: usize = 4;
const PACK_LEN: usize = 18;
const PACK_TEXT: std::ops::Range<usize> = 4..16;
const PACK_TITLE: u8 = 0x80;
const PACK_PERFORMER: u8 = 0x81;
const DOUBLE_BYTE_FLAG: u8 = 0x80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CdTextTrack {
    pub number: u8,
    pub title: Option<String>,
    pub performer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CdText {
    pub album_title: Option<String>,
    pub album_artist: Option<String>,
    pub tracks: Vec<CdTextTrack>,
    #[serde(serialize_with = "serialize_hex")]
    pub raw: Vec<u8>,
}

impl CdText {
    pub fn is_empty(&self) -> bool {
        self.album_title.is_none() && self.album_artist.is_none() && self.tracks.is_empty()
    }
}

pub fn parse_cd_text(data: &[u8]) -> Result<CdText, ParseError> {
    if data.len() < HEADER_LEN {
        return Err(ParseError::Truncated {
            need: HEADER_LEN,
            got: data.len(),
        });
    }
    let declared_total = usize::from(u16::from_be_bytes([data[0], data[1]])) + 2;
    let end = declared_total.clamp(HEADER_LEN, data.len());
    let body = &data[HEADER_LEN..end];
    if !body.len().is_multiple_of(PACK_LEN) {
        return Err(ParseError::Truncated {
            need: HEADER_LEN + body.len().div_ceil(PACK_LEN) * PACK_LEN,
            got: end,
        });
    }

    let mut titles = Strings::default();
    let mut performers = Strings::default();
    let (packs, _) = body.as_chunks::<PACK_LEN>();
    for pack in packs {
        if pack[3] & DOUBLE_BYTE_FLAG != 0 {
            return Err(ParseError::Unexpected(
                "double-byte CD-Text is not supported".into(),
            ));
        }
        if (pack[3] >> 4) & 0x07 != 0 {
            continue; // not the first language block
        }
        match pack[0] {
            PACK_TITLE => titles.feed(pack),
            PACK_PERFORMER => performers.feed(pack),
            _ => {}
        }
    }
    let titles = titles.finish();
    let performers = performers.finish();

    let last = titles
        .keys()
        .chain(performers.keys())
        .copied()
        .max()
        .unwrap_or(0);
    let tracks = (1..=last)
        .map(|number| CdTextTrack {
            number,
            title: titles.get(&number).cloned(),
            performer: performers.get(&number).cloned(),
        })
        .collect();

    Ok(CdText {
        album_title: titles.get(&0).cloned(),
        album_artist: performers.get(&0).cloned(),
        tracks,
        raw: data.to_vec(),
    })
}

/// Accumulates one pack type's NUL-terminated strings, numbered from the first pack's track.
#[derive(Default)]
struct Strings {
    next_track: Option<u8>,
    current: String,
    done: Vec<(u8, String)>,
}

impl Strings {
    fn feed(&mut self, pack: &[u8]) {
        let track = self.next_track.get_or_insert(pack[1]);
        let mut track_now = *track;
        for &b in &pack[PACK_TEXT] {
            if b == 0 {
                let s = std::mem::take(&mut self.current);
                self.done.push((track_now, s));
                track_now = track_now.wrapping_add(1);
            } else {
                self.current.push(char::from(b)); // ISO 8859-1
            }
        }
        self.next_track = Some(track_now);
    }

    fn finish(mut self) -> BTreeMap<u8, String> {
        if !self.current.is_empty() {
            if let Some(track) = self.next_track {
                self.done.push((track, std::mem::take(&mut self.current)));
            }
        }
        let mut out = BTreeMap::new();
        let mut previous = String::new();
        for (track, s) in self.done {
            let value = if s == "\t" { previous.clone() } else { s };
            previous = value.clone();
            if !value.is_empty() {
                out.insert(track, value);
            }
        }
        out
    }
}
