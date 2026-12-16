use drive_discovery::Toc;
use sha1::{Digest, Sha1};

/// The server's lookup endpoint (the `cdtoc` crate documents this shape).
const LOOKUP: &str = "https://db.cue.tools/lookup2.php?version=3&ctdb=1";

/// Length of the buffer that is hashed: 100 entries of 8 hex digits.
const BUFFER_LEN: usize = 800;

/// Why a TOC cannot be turned into a CTDB ID or lookup URL.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("the disc has no tracks")]
    NoTracks,
    #[error("{0} tracks is more than the 99 a CD can hold")]
    TooManyTracks(usize),
    #[error("the track start addresses are not in ascending order")]
    NotAscending,
    #[error("the lead-out does not come after the last track")]
    LeadoutTooEarly,
    #[error("the drive did not report a lead-out, so the disc ID cannot be computed")]
    NoLeadout,
    #[error("the table of contents is incomplete")]
    IncompleteToc,
    #[error(
        "track {0} is a data track; the CTDB ID of a disc with data tracks has not been \
         confirmed, so only audio-only discs are supported"
    )]
    DataTrack(u8),
    #[error("the first track is number {0}, not 1")]
    FirstTrackNotOne(u8),
}

fn check(starts_lba: &[u32], leadout_lba: u32) -> Result<(), IdError> {
    if starts_lba.is_empty() {
        return Err(IdError::NoTracks);
    }
    if starts_lba.len() > 99 {
        return Err(IdError::TooManyTracks(starts_lba.len()));
    }
    if starts_lba.windows(2).any(|w| w[0] >= w[1]) {
        return Err(IdError::NotAscending);
    }
    if leadout_lba <= *starts_lba.last().expect("not empty") {
        return Err(IdError::LeadoutTooEarly);
    }
    Ok(())
}

/// Standard base64 of `bytes` with CTDB's three substitutions: `+` becomes `.`, `/` becomes `_`
/// and the padding `=` becomes `-`.
fn base64_ctdb(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('-');
            }
        }
    }
    out
}

/// The CTDB ID of an audio-only disc: the start LBA of every track (track 1 first) and the
/// lead-out LBA.
///
/// The hashed text is the upper-case 8-digit hexadecimal address of every track after the first
/// and then of the lead-out, each counted from the start of track 1, padded with `0` to 800
/// characters. This layout was confirmed against the ID in a real EAC log (see the tests).
pub fn ctdb_id_from_starts(starts_lba: &[u32], leadout_lba: u32) -> Result<String, IdError> {
    check(starts_lba, leadout_lba)?;
    let first = starts_lba[0];
    let mut text = String::with_capacity(BUFFER_LEN);
    for &address in starts_lba[1..].iter().chain([&leadout_lba]) {
        text.push_str(&format!("{:08X}", address - first));
    }
    while text.len() < BUFFER_LEN {
        text.push('0');
    }
    Ok(base64_ctdb(&Sha1::digest(text.as_bytes())))
}

/// The `toc=` value: every track start and the lead-out, for an audio-only disc.
fn toc_parameter(starts_lba: &[u32], leadout_lba: u32) -> Result<String, IdError> {
    check(starts_lba, leadout_lba)?;
    Ok(starts_lba
        .iter()
        .chain([&leadout_lba])
        .map(|a| a.to_string())
        .collect::<Vec<_>>()
        .join(":"))
}

/// The URL that asks for the names of an audio-only disc (no rip results). The answer
/// is XML: the server refuses `type=json` ("Invalid type", 2026-12-16).
pub fn metadata_url_from_starts(starts_lba: &[u32], leadout_lba: u32) -> Result<String, IdError> {
    let toc = toc_parameter(starts_lba, leadout_lba)?;
    Ok(format!(
        "https://db.cue.tools/lookup2.php?version=3&ctdb=0&fuzzy=0&metadata=default&toc={toc}"
    ))
}

/// The lookup URL for an audio-only disc. `fuzzy` also returns near-matching TOCs.
pub fn lookup_url_from_starts(
    starts_lba: &[u32],
    leadout_lba: u32,
    fuzzy: bool,
) -> Result<String, IdError> {
    let toc = toc_parameter(starts_lba, leadout_lba)?;
    Ok(format!(
        "{LOOKUP}&fuzzy={}&metadata=none&toc={toc}",
        u8::from(fuzzy)
    ))
}

/// Start LBAs and lead-out of an audio-only TOC.
fn audio_layout(toc: &Toc) -> Result<(Vec<u32>, u32), IdError> {
    if !toc.complete {
        return Err(IdError::IncompleteToc);
    }
    if let Some(first) = toc.tracks.first() {
        if first.number != 1 {
            return Err(IdError::FirstTrackNotOne(first.number));
        }
    }
    let leadout = toc.leadout_lba.ok_or(IdError::NoLeadout)?;
    if let Some(data) = toc.tracks.iter().find(|t| !t.is_audio) {
        return Err(IdError::DataTrack(data.number));
    }
    Ok((toc.tracks.iter().map(|t| t.lba_start).collect(), leadout))
}

/// The CTDB ID from a table of contents.
pub fn ctdb_id(toc: &Toc) -> Result<String, IdError> {
    let (starts, leadout) = audio_layout(toc)?;
    ctdb_id_from_starts(&starts, leadout)
}

/// The names URL from a table of contents.
pub fn metadata_url(toc: &Toc) -> Result<String, IdError> {
    let (starts, leadout) = audio_layout(toc)?;
    metadata_url_from_starts(&starts, leadout)
}

/// The lookup URL from a table of contents.
pub fn lookup_url(toc: &Toc, fuzzy: bool) -> Result<String, IdError> {
    let (starts, leadout) = audio_layout(toc)?;
    lookup_url_from_starts(&starts, leadout, fuzzy)
}
