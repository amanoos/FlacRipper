#![allow(dead_code)]

/// Build a READ TOC format-5 (CD-Text) response from `(pack type, language block, strings)`.
/// Strings are NUL-terminated and packed 12 bytes per 18-byte pack; each pack header carries
/// the index of the string that occupies the pack's first byte.
pub fn cd_text_response(groups: &[(u8, u8, &[&str])]) -> Vec<u8> {
    let mut packs: Vec<[u8; 18]> = Vec::new();
    let mut seq = 0u8;
    for &(pack_type, block, strings) in groups {
        let mut bytes = Vec::new();
        let mut string_at = Vec::new();
        for (i, s) in strings.iter().enumerate() {
            for b in s.bytes() {
                bytes.push(b);
                string_at.push(i as u8);
            }
            bytes.push(0);
            string_at.push(i as u8);
        }
        for (n, chunk) in bytes.chunks(12).enumerate() {
            let mut pack = [0u8; 18];
            pack[0] = pack_type;
            pack[1] = string_at[n * 12];
            pack[2] = seq;
            pack[3] = block << 4;
            pack[4..4 + chunk.len()].copy_from_slice(chunk);
            seq = seq.wrapping_add(1);
            packs.push(pack);
        }
    }
    let total = 4 + 18 * packs.len();
    let mut out = vec![0u8; 4];
    out[..2].copy_from_slice(&((total - 2) as u16).to_be_bytes());
    for p in packs {
        out.extend_from_slice(&p);
    }
    out
}

/// A formatted-TOC response for `tracks` (control nibble, start LBA) plus a lead-out.
pub fn toc_response(tracks: &[(u8, u32)], leadout: u32) -> Vec<u8> {
    let count = tracks.len();
    let mut out = vec![0u8; 4];
    out[..2].copy_from_slice(&((2 + 8 * (count + 1)) as u16).to_be_bytes());
    out[2] = 1;
    out[3] = count as u8;
    for (i, &(control, lba)) in tracks.iter().enumerate() {
        out.extend_from_slice(&[0, 0x10 | control, (i + 1) as u8, 0]);
        out.extend_from_slice(&lba.to_be_bytes());
    }
    out.extend_from_slice(&[0, 0x10, 0xAA, 0]);
    out.extend_from_slice(&leadout.to_be_bytes());
    out
}
