use std::path::Path;

use rusty_flac::Decoder;
use sha2::{Digest, Sha256};

use crate::{Decoded, FlacError, PcmDigest, DECODER};

/// Lowercase hexadecimal text for `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decode a FLAC file with the independent decoder (a different implementation from the encoder)
/// and return the length and SHA-256 of the 16-bit little-endian stereo PCM it contains.
///
/// The decoder checks every frame's header and data CRC, so a damaged file is an error here, not
/// a mismatch. A decoder panic on a damaged stream is also reported as a failed check.
pub fn decode_digest(flac: &Path) -> Result<Decoded, FlacError> {
    let data = read(flac)?;
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    decode_chunks(&data, |chunk| {
        hasher.update(chunk);
        bytes += chunk.len() as u64;
    })?;
    Ok(Decoded {
        digest: PcmDigest {
            bytes,
            sha256: hex(&hasher.finalize()),
        },
        decoder: DECODER.to_string(),
    })
}

/// Decode a FLAC file into the 16-bit little-endian stereo PCM it contains, held in memory.
///
/// Same checks as [`decode_digest`]. For comparing a finished file with an outside value, such as
/// an AccurateRip checksum from another ripper's log; one CD track is about 50 MB.
pub fn decode_pcm(flac: &Path) -> Result<Vec<u8>, FlacError> {
    let data = read(flac)?;
    let mut pcm = Vec::new();
    decode_chunks(&data, |chunk| pcm.extend_from_slice(chunk))?;
    Ok(pcm)
}

pub(crate) fn read(flac: &Path) -> Result<Vec<u8>, FlacError> {
    std::fs::read(flac).map_err(|e| FlacError::io(format!("cannot read {}", flac.display()), e))
}

/// Run the decoder over `data`, handing each decoded frame's PCM bytes to `sink`. A decoder
/// panic on a damaged stream becomes an error.
fn decode_chunks(data: &[u8], mut sink: impl FnMut(&[u8])) -> Result<(), FlacError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| chunks_of(data, &mut sink)))
        .unwrap_or_else(|_| {
            Err(FlacError::Decode(
                "the decoder gave up on a damaged stream".into(),
            ))
        })
}

fn chunks_of(data: &[u8], sink: &mut impl FnMut(&[u8])) -> Result<(), FlacError> {
    let decode = |e: rusty_flac::DecodeError| FlacError::Decode(e.to_string());
    let mut decoder = Decoder::new(data).map_err(decode)?;
    let info = decoder.streaminfo();
    if info.channels != 2 || info.bits_per_sample != 16 || info.sample_rate != 44_100 {
        return Err(FlacError::Decode(format!(
            "expected 2 channels, 16 bits, 44100 Hz; the file has {} channels, {} bits, {} Hz",
            info.channels, info.bits_per_sample, info.sample_rate
        )));
    }
    let mut samples: Vec<i16> = Vec::new();
    let mut pcm: Vec<u8> = Vec::new();
    loop {
        samples.clear();
        if decoder
            .next_frame_interleaved::<i16>(&mut samples)
            .map_err(decode)?
            .is_none()
        {
            return Ok(());
        }
        pcm.clear();
        for sample in &samples {
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        sink(&pcm);
    }
}
