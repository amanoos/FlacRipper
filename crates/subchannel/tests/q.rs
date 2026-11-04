//! Decoding the Q sub-channel from raw P-W data.
//!
//! The frames are built here by a separate, bitwise encoder, so the decoder is checked against a
//! second implementation of the layout. What the drive really returns is checked on hardware.

use subchannel::{
    abs_lba, decode_q, is_valid_isrc, is_valid_mcn, QData, QError, QTrack, RAW_PW_BYTES,
};

/// CRC-16 of the first 10 Q bytes: polynomial 0x1021, start 0, stored inverted.
fn crc(bytes: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in bytes {
        for bit in (0..8).rev() {
            let top = (c >> 15) & 1;
            let input = u16::from((b >> bit) & 1);
            c <<= 1;
            if top ^ input == 1 {
                c ^= 0x1021;
            }
        }
    }
    !c
}

fn q_bytes(control: u8, adr: u8, body: [u8; 9]) -> [u8; 12] {
    let mut q = [0u8; 12];
    q[0] = (control << 4) | adr;
    q[1..10].copy_from_slice(&body);
    let c = crc(&q[..10]);
    q[10] = (c >> 8) as u8;
    q[11] = c as u8;
    q
}

/// Spread the 96 Q bits over bit 6 of 96 bytes; the other channels carry noise.
fn to_raw(q: [u8; 12]) -> [u8; 96] {
    let mut raw = [0u8; 96];
    for (i, byte) in raw.iter_mut().enumerate() {
        let bit = (q[i / 8] >> (7 - (i % 8))) & 1;
        let noise = if i.is_multiple_of(2) { 0x80 } else { 0x00 } | 0x2B; // P and R-W bits
        *byte = noise | (bit << 6);
    }
    raw
}

fn bcd(n: u8) -> u8 {
    ((n / 10) << 4) | (n % 10)
}

fn position(control: u8, track: u8, index: u8, rel: (u8, u8, u8), abs: (u8, u8, u8)) -> [u8; 96] {
    to_raw(q_bytes(
        control,
        1,
        [
            bcd(track),
            bcd(index),
            bcd(rel.0),
            bcd(rel.1),
            bcd(rel.2),
            0,
            bcd(abs.0),
            bcd(abs.1),
            bcd(abs.2),
        ],
    ))
}

#[test]
fn a_position_frame_gives_track_index_and_times() {
    let raw = position(0, 2, 1, (1, 2, 3), (5, 6, 7));
    let frame = decode_q(&raw).unwrap();
    assert_eq!(frame.control, 0);
    match frame.data {
        QData::Position {
            track,
            index,
            relative_frames,
            absolute_frames,
        } => {
            assert_eq!(track, QTrack::Track(2));
            assert_eq!(index, 1);
            assert_eq!(relative_frames, (60 + 2) * 75 + 3);
            assert_eq!(absolute_frames, (5 * 60 + 6) * 75 + 7);
            assert_eq!(abs_lba(absolute_frames), (5 * 60 + 6) * 75 + 7 - 150);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_pre_gap_frame_has_index_zero_for_the_upcoming_track() {
    let raw = position(0, 3, 0, (0, 1, 70), (9, 9, 9));
    let frame = decode_q(&raw).unwrap();
    assert!(matches!(
        frame.data,
        QData::Position {
            track: QTrack::Track(3),
            index: 0,
            ..
        }
    ));
}

#[test]
fn lead_in_and_lead_out_are_named() {
    let lead_out = to_raw(q_bytes(0, 1, [0xAA, 0x01, 0, 0, 0, 0, 0x60, 0, 0]));
    assert!(matches!(
        decode_q(&lead_out).unwrap().data,
        QData::Position {
            track: QTrack::LeadOut,
            ..
        }
    ));
    let lead_in = to_raw(q_bytes(0, 1, [0x00, 0x01, 0, 0, 0, 0, 0, 0, 0]));
    assert!(matches!(
        decode_q(&lead_in).unwrap().data,
        QData::Position {
            track: QTrack::LeadIn,
            ..
        }
    ));
}

#[test]
fn the_control_nibble_is_kept() {
    let raw = position(0b0001, 1, 1, (0, 0, 0), (0, 2, 0));
    assert_eq!(decode_q(&raw).unwrap().control, 0b0001);
}

fn mcn_body(digits: &str) -> [u8; 9] {
    let d: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    assert_eq!(d.len(), 13);
    let mut body = [0u8; 9];
    for (i, digit) in d.iter().enumerate() {
        let byte = i / 2;
        body[byte] |= if i.is_multiple_of(2) {
            digit << 4
        } else {
            *digit
        };
    }
    body
}

#[test]
fn an_mcn_frame_gives_thirteen_digits() {
    let raw = to_raw(q_bytes(0, 2, mcn_body("4006381333931")));
    assert_eq!(
        decode_q(&raw).unwrap().data,
        QData::Mcn("4006381333931".to_string())
    );
}

fn six_bit(c: char) -> u8 {
    match c {
        '0'..='9' => c as u8 - b'0',
        'A'..='Z' => 17 + (c as u8 - b'A'),
        _ => panic!("{c}"),
    }
}

fn isrc_body(isrc: &str) -> [u8; 9] {
    let chars: Vec<char> = isrc.chars().collect();
    assert_eq!(chars.len(), 12);
    let mut bits: u128 = 0;
    let mut count = 0;
    for c in &chars[..5] {
        bits = (bits << 6) | u128::from(six_bit(*c));
        count += 6;
    }
    bits <<= 2; // two zero bits
    count += 2;
    for c in &chars[5..] {
        bits = (bits << 4) | u128::from(*c as u8 - b'0');
        count += 4;
    }
    bits <<= 4; // the last nibble of byte 8 is zero
    count += 4;
    assert_eq!(count, 64);
    let mut body = [0u8; 9];
    for (i, b) in body.iter_mut().take(8).enumerate() {
        *b = (bits >> (56 - 8 * i)) as u8;
    }
    body
}

#[test]
fn an_isrc_frame_gives_twelve_characters() {
    let raw = to_raw(q_bytes(0, 3, isrc_body("USRC17607839")));
    assert_eq!(
        decode_q(&raw).unwrap().data,
        QData::Isrc("USRC17607839".to_string())
    );
    let raw = to_raw(q_bytes(0, 3, isrc_body("GBAYE0601498")));
    assert_eq!(
        decode_q(&raw).unwrap().data,
        QData::Isrc("GBAYE0601498".to_string())
    );
}

#[test]
fn a_single_flipped_bit_anywhere_in_q_fails_the_crc() {
    let good = position(0, 2, 1, (1, 2, 3), (5, 6, 7));
    assert!(decode_q(&good).is_ok());
    for i in 0..96 {
        let mut bad = good;
        bad[i] ^= 0x40;
        assert_eq!(decode_q(&bad), Err(QError::Crc), "bit {i}");
    }
}

#[test]
fn noise_in_the_other_channels_changes_nothing() {
    let mut raw = position(0, 2, 1, (1, 2, 3), (5, 6, 7));
    let clean = decode_q(&raw).unwrap();
    for b in &mut raw {
        *b ^= 0xBF; // every bit except Q
    }
    assert_eq!(decode_q(&raw).unwrap(), clean);
}

#[test]
fn the_wrong_length_is_refused() {
    assert_eq!(decode_q(&[0u8; 95]), Err(QError::Length(95)));
    assert_eq!(decode_q(&[0u8; 97]), Err(QError::Length(97)));
    assert_eq!(RAW_PW_BYTES, 96);
}

#[test]
fn unknown_adr_and_bad_bcd_are_refused_even_with_a_good_crc() {
    let raw = to_raw(q_bytes(0, 5, [0; 9]));
    assert_eq!(decode_q(&raw), Err(QError::UnknownAdr(5)));
    let raw = to_raw(q_bytes(0, 1, [0x1A, 0x01, 0, 0, 0, 0, 0, 0, 0]));
    assert_eq!(decode_q(&raw), Err(QError::Bcd));
    let mut mcn = mcn_body("4006381333931");
    mcn[0] = 0xFA; // a non-decimal nibble
    assert_eq!(decode_q(&to_raw(q_bytes(0, 2, mcn))), Err(QError::Bcd));
}

#[test]
fn isrc_and_mcn_values_are_checked_for_form() {
    for ok in ["USRC17607839", "GBAYE0601498", "FR9W11234567"] {
        assert!(is_valid_isrc(ok), "{ok}");
    }
    for bad in [
        "",
        "usrc17607839",
        "US-RC-17-607839",
        "USRC1760783",
        "USRC176078390",
        "1SRC17607839",
        "USRC1760783A",
        "????????????",
    ] {
        assert!(!is_valid_isrc(bad), "{bad}");
    }
    assert!(is_valid_mcn("4006381333931"));
    assert!(is_valid_mcn("5901234123457"));
    for bad in [
        "4006381333932",
        "400638133393",
        "40063813339311",
        "40063813339A1",
        "0000000000000",
        "",
    ] {
        assert!(!is_valid_mcn(bad), "{bad}");
    }
}
