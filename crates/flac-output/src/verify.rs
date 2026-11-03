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
    let data = std::fs::read(flac)
        .map_err(|e| FlacError::io(format!("cannot read {}", flac.display()), e))?;
    let digest = std::panic::catch_unwind(|| digest_of(&data)).unwrap_or_else(|_| {
        Err(FlacError::Decode(
            "the decoder gave up on a damaged stream".into(),
        ))
    })?;
    Ok(Decoded {
        digest,
        decoder: DECODER.to_string(),
    })
}

fn digest_of(data: &[u8]) -> Result<PcmDigest, FlacError> {
    let decode = |e: rusty_flac::DecodeError| FlacError::Decode(e.to_string());
    let mut decoder = Decoder::new(data).map_err(decode)?;
    let info = decoder.streaminfo();
    if info.channels != 2 || info.bits_per_sample != 16 || info.sample_rate != 44_100 {
        return Err(FlacError::Decode(format!(
            "expected 2 channels, 16 bits, 44100 Hz; the file has {} channels, {} bits, {} Hz",
            info.channels, info.bits_per_sample, info.sample_rate
        )));
    }
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut samples: Vec<i16> = Vec::new();
    let mut pcm: Vec<u8> = Vec::new();
    loop {
        samples.clear();
        if decoder
            .next_frame_interleaved::<i16>(&mut samples)
            .map_err(decode)?
            .is_none()
        {
            break;
        }
        pcm.clear();
        for sample in &samples {
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        hasher.update(&pcm);
        bytes += pcm.len() as u64;
    }
    Ok(PcmDigest {
        bytes,
        sha256: hex(&hasher.finalize()),
    })
}
