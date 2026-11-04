//! Q sub-channel frames from raw P-W data.
//!
//! A raw sector carries 96 sub-channel bytes; bit 7 of each is the P channel, bit 6 the Q
//! channel, and so on down to W. The 96 Q bits, most significant first, are 12 bytes: the control
//! nibble and ADR, nine data bytes and a CRC-16 (polynomial 0x1021, start 0, stored inverted)
//! over the first ten.

use thiserror::Error;

/// Bytes of raw P-W sub-channel data per sector.
pub const RAW_PW_BYTES: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum QError {
    #[error("a raw sub-channel block is 96 bytes, not {0}")]
    Length(usize),
    #[error("the Q channel's CRC does not match")]
    Crc,
    #[error("the Q frame has ADR {0}, which this tool does not read")]
    UnknownAdr(u8),
    #[error("a Q field is not valid BCD")]
    Bcd,
    #[error("the ISRC holds a character that is not a letter or digit")]
    IsrcCharacter,
}

/// Which track a position frame names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QTrack {
    LeadIn,
    Track(u8),
    LeadOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QData {
    /// ADR 1: where the pickup is. In a pre-gap the track is the upcoming one and the index 0.
    Position {
        track: QTrack,
        index: u8,
        /// Time within the track (or counting down to it in a pre-gap), in frames of 1/75 s.
        relative_frames: u32,
        /// Absolute time on the disc in frames; the first sector of the programme area is 150.
        absolute_frames: u32,
    },
    /// ADR 2: the media catalogue number, 13 digits.
    Mcn(String),
    /// ADR 3: the ISRC of the track being read, 12 characters.
    Isrc(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QFrame {
    /// The control nibble (pre-emphasis, copy permitted, data track, four channels).
    pub control: u8,
    pub data: QData,
}

/// The LBA of an absolute time in frames (the time of LBA 0 is 150 frames).
pub fn abs_lba(absolute_frames: u32) -> i64 {
    i64::from(absolute_frames) - 150
}

fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    !crc
}

fn q_bytes(raw: &[u8]) -> [u8; 12] {
    let mut q = [0u8; 12];
    for (i, byte) in raw.iter().enumerate() {
        let bit = (byte >> 6) & 1;
        q[i / 8] |= bit << (7 - (i % 8));
    }
    q
}

fn bcd(byte: u8) -> Result<u8, QError> {
    let (hi, lo) = (byte >> 4, byte & 0x0F);
    if hi > 9 || lo > 9 {
        return Err(QError::Bcd);
    }
    Ok(hi * 10 + lo)
}

fn frames(minute: u8, second: u8, frame: u8) -> Result<u32, QError> {
    Ok((u32::from(bcd(minute)?) * 60 + u32::from(bcd(second)?)) * 75 + u32::from(bcd(frame)?))
}

fn nibble(body: &[u8; 9], i: usize) -> Result<u8, QError> {
    let byte = body[i / 2];
    let n = if i.is_multiple_of(2) {
        byte >> 4
    } else {
        byte & 0x0F
    };
    if n > 9 {
        return Err(QError::Bcd);
    }
    Ok(n)
}

/// The six-bit ISRC character code: 0-9 are the digits and 17-42 the letters A-Z.
fn isrc_char(code: u8) -> Result<char, QError> {
    match code {
        0..=9 => Ok(char::from(b'0' + code)),
        17..=42 => Ok(char::from(b'A' + (code - 17))),
        _ => Err(QError::IsrcCharacter),
    }
}

/// Decode the Q channel of one raw sector's 96 sub-channel bytes. A frame whose CRC does not
/// match is an error, never a guess.
pub fn decode_q(raw_pw: &[u8]) -> Result<QFrame, QError> {
    if raw_pw.len() != RAW_PW_BYTES {
        return Err(QError::Length(raw_pw.len()));
    }
    let q = q_bytes(raw_pw);
    let stored = u16::from_be_bytes([q[10], q[11]]);
    if crc16(&q[..10]) != stored {
        return Err(QError::Crc);
    }
    let control = q[0] >> 4;
    let adr = q[0] & 0x0F;
    let mut body = [0u8; 9];
    body.copy_from_slice(&q[1..10]);
    let data = match adr {
        1 => {
            let track = match body[0] {
                0x00 => QTrack::LeadIn,
                0xAA => QTrack::LeadOut,
                other => QTrack::Track(bcd(other)?),
            };
            QData::Position {
                track,
                index: bcd(body[1])?,
                relative_frames: frames(body[2], body[3], body[4])?,
                absolute_frames: frames(body[6], body[7], body[8])?,
            }
        }
        2 => {
            let mut digits = String::with_capacity(13);
            for i in 0..13 {
                digits.push(char::from(b'0' + nibble(&body, i)?));
            }
            QData::Mcn(digits)
        }
        3 => {
            let mut bits: u64 = 0;
            for byte in &body[..8] {
                bits = (bits << 8) | u64::from(*byte);
            }
            let mut text = String::with_capacity(12);
            for i in 0..5 {
                let code = ((bits >> (58 - 6 * i)) & 0x3F) as u8;
                text.push(isrc_char(code)?);
            }
            // Two zero bits, then seven decimal digits of four bits each.
            for i in 0..7 {
                let digit = ((bits >> (28 - 4 * i)) & 0x0F) as u8;
                if digit > 9 {
                    return Err(QError::Bcd);
                }
                text.push(char::from(b'0' + digit));
            }
            QData::Isrc(text)
        }
        other => return Err(QError::UnknownAdr(other)),
    };
    Ok(QFrame { control, data })
}

/// `CCOOOYYNNNNN`: two upper-case letters (country), three upper-case letters or digits
/// (owner), two digits (year), five digits (designation).
pub fn is_valid_isrc(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 12
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..5]
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && b[5..].iter().all(u8::is_ascii_digit)
}

/// Thirteen digits with a correct EAN-13 check digit. All zeros means the disc carries none.
pub fn is_valid_mcn(text: &str) -> bool {
    let d: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if text.len() != 13 || d.len() != 13 || d.iter().all(|x| *x == 0) {
        return false;
    }
    let sum: u32 = d[..12]
        .iter()
        .enumerate()
        .map(|(i, x)| if i % 2 == 0 { *x } else { x * 3 })
        .sum();
    (10 - sum % 10) % 10 == d[12]
}
