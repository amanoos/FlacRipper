//! READ TOC (formatted TOC) parsing: the disc's track layout as the drive reports it.

use serde::Serialize;

use crate::inquiry::{serialize_hex, ParseError};

const HEADER_LEN: usize = 4;
const DESCRIPTOR_LEN: usize = 8;
const LEADOUT_TRACK: u8 = 0xAA;
const SECTORS_PER_SECOND: u32 = 75;
/// MSF addresses count from 2 seconds before LBA 0.
const MSF_OFFSET_SECTORS: u32 = 150;
/// On a disc with a second session (an enhanced CD: audio first, a data track after), the audio
/// ends this many sectors before the data track starts: the first session's lead-out (6750), the
/// second session's lead-in (4500) and its pre-gap (150). The drive cannot read them; a READ CD
/// there is answered ILLEGAL REQUEST. MusicBrainz and AccurateRip treat the disc the same way.
pub const SESSION_GAP_SECTORS: u32 = 11_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TocTrack {
    pub number: u8,
    pub adr: u8,
    pub control: u8,
    pub lba_start: u32,
    /// The sectors up to the next track or the lead-out, or, for an audio track followed by a
    /// data track, up to where the audio ends ([`SESSION_GAP_SECTORS`] before the data track).
    /// `None` when the next track or the lead-out is not known.
    pub length_sectors: Option<u32>,
    pub is_audio: bool,
    pub pre_emphasis: bool,
    pub copy_permitted: bool,
    pub four_channel: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Toc {
    pub first_track: u8,
    pub last_track: u8,
    pub tracks: Vec<TocTrack>,
    pub leadout_lba: Option<u32>,
    /// False if the drive reported more entries than were returned.
    pub complete: bool,
    #[serde(serialize_with = "serialize_hex")]
    pub raw: Vec<u8>,
}

impl Toc {
    pub fn is_mixed_mode(&self) -> bool {
        self.tracks.iter().any(|t| t.is_audio) && self.tracks.iter().any(|t| !t.is_audio)
    }

    pub fn audio_tracks(&self) -> impl Iterator<Item = &TocTrack> {
        self.tracks.iter().filter(|t| t.is_audio)
    }
}

pub fn parse_toc(data: &[u8]) -> Result<Toc, ParseError> {
    if data.len() < HEADER_LEN {
        return Err(ParseError::Truncated {
            need: HEADER_LEN,
            got: data.len(),
        });
    }
    let declared_total = usize::from(u16::from_be_bytes([data[0], data[1]])) + 2;
    let end = declared_total.clamp(HEADER_LEN, data.len());

    let mut entries: Vec<(u8, u8, u32)> = Vec::new();
    let mut pos = HEADER_LEN;
    while pos < end {
        if pos + DESCRIPTOR_LEN > end {
            return Err(ParseError::Truncated {
                need: pos + DESCRIPTOR_LEN,
                got: end,
            });
        }
        let lba = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]);
        entries.push((data[pos + 2], data[pos + 1], lba));
        pos += DESCRIPTOR_LEN;
    }
    if entries.is_empty() {
        return Err(ParseError::Unexpected(
            "TOC lists neither tracks nor a lead-out".into(),
        ));
    }

    let leadout_lba = entries.iter().find(|e| e.0 == LEADOUT_TRACK).map(|e| e.2);
    let listed: Vec<&(u8, u8, u32)> = entries.iter().filter(|e| (1..=99).contains(&e.0)).collect();
    let tracks = listed
        .iter()
        .enumerate()
        .map(|(i, &&(number, adr_control, lba_start))| {
            let next = listed.get(i + 1).map(|e| e.2).or(leadout_lba);
            let control = adr_control & 0x0F;
            let is_audio = control & 0x04 == 0;
            let before_data = listed.get(i + 1).is_some_and(|e| e.1 & 0x04 != 0);
            let length_sectors =
                next.and_then(|n| n.checked_sub(lba_start)).map(|plain| {
                    match plain.checked_sub(SESSION_GAP_SECTORS) {
                        Some(audio) if is_audio && before_data && audio > 0 => audio,
                        _ => plain,
                    }
                });
            TocTrack {
                number,
                adr: adr_control >> 4,
                control,
                lba_start,
                length_sectors,
                is_audio,
                pre_emphasis: is_audio && control & 0x01 != 0,
                copy_permitted: control & 0x02 != 0,
                four_channel: is_audio && control & 0x08 != 0,
            }
        })
        .collect();

    Ok(Toc {
        first_track: data[2],
        last_track: data[3],
        tracks,
        leadout_lba,
        complete: declared_total <= data.len(),
        raw: data.to_vec(),
    })
}

/// Minutes, seconds, frames as shown on a disc (offset by the 2-second lead-in).
pub fn lba_to_msf(lba: u32) -> (u32, u32, u32) {
    let total = lba + MSF_OFFSET_SECTORS;
    (
        total / (SECTORS_PER_SECOND * 60),
        total / SECTORS_PER_SECOND % 60,
        total % SECTORS_PER_SECOND,
    )
}

/// `MM:SS.FF` for a length in sectors.
pub fn format_length(sectors: u32) -> String {
    let seconds = sectors / SECTORS_PER_SECOND;
    format!(
        "{:02}:{:02}.{:02}",
        seconds / 60,
        seconds % 60,
        sectors % SECTORS_PER_SECOND
    )
}
