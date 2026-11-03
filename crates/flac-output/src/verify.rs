use std::io::Read;
use std::path::Path;

use claxon::FlacReader;
use flac_codec::byteorder::LittleEndian;
use flac_codec::decode::{FlacByteReader, Metadata};
use sha2::{Digest, Sha256};

use crate::{Decoded, FlacError, PcmDigest, DECODER, ENCODER};

/// Lowercase hexadecimal text for `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decode a FLAC file and return the length and SHA-256 of the 16-bit little-endian stereo PCM
/// it contains, and which library did the decoding.
///
/// The independent decoder (claxon) is used first. It does not implement the "unencoded binary"
/// residual coding, which is valid FLAC that the encoder emits for incompressible audio; only
/// then does the encoder's own library decode instead, and the result says so. Both check every
/// frame's CRC, so a damaged file is an error, not a mismatch.
pub fn decode_digest(flac: &Path) -> Result<Decoded, FlacError> {
    match claxon_digest(flac) {
        Ok(digest) => Ok(Decoded {
            digest,
            decoder: DECODER.to_string(),
        }),
        Err(claxon::Error::Unsupported(_)) => Ok(Decoded {
            digest: flac_codec_digest_guarded(flac)?,
            decoder: format!("{ENCODER} (the independent decoder does not support this stream)"),
        }),
        Err(e) => Err(FlacError::Decode(e.to_string())),
    }
}

fn claxon_digest(flac: &Path) -> Result<PcmDigest, claxon::Error> {
    let mut reader = FlacReader::open(flac)?;
    let info = reader.streaminfo();
    if info.channels != 2 || info.bits_per_sample != 16 || info.sample_rate != 44_100 {
        return Err(claxon::Error::FormatError(
            "not 2 channels, 16 bits, 44100 Hz",
        ));
    }
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut pcm = Vec::new();
    let mut frames = reader.blocks();
    let mut buffer = Vec::new();
    while let Some(block) = frames.read_next_or_eof(buffer)? {
        pcm.clear();
        for (left, right) in block.channel(0).iter().zip(block.channel(1)) {
            pcm.extend_from_slice(&(*left as i16).to_le_bytes());
            pcm.extend_from_slice(&(*right as i16).to_le_bytes());
        }
        hasher.update(&pcm);
        bytes += pcm.len() as u64;
        buffer = block.into_buffer();
    }
    Ok(PcmDigest {
        bytes,
        sha256: hex(&hasher.finalize()),
    })
}

/// The fallback decoder panics (integer overflow in a debug build) on some damaged streams
/// instead of returning an error; a panic here must be a failed check, never a crash.
fn flac_codec_digest_guarded(flac: &Path) -> Result<PcmDigest, FlacError> {
    std::panic::catch_unwind(|| flac_codec_digest(flac)).unwrap_or_else(|_| {
        Err(FlacError::Decode(
            "the decoder gave up on a damaged stream".into(),
        ))
    })
}

fn flac_codec_digest(flac: &Path) -> Result<PcmDigest, FlacError> {
    let decode = |e: &dyn std::fmt::Display| FlacError::Decode(e.to_string());
    let mut reader = FlacByteReader::open(flac, LittleEndian).map_err(|e| decode(&e))?;
    if reader.channel_count() != 2
        || reader.bits_per_sample() != 16
        || reader.sample_rate() != 44_100
    {
        return Err(FlacError::Decode(
            "not 2 channels, 16 bits, 44100 Hz".into(),
        ));
    }
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut chunk).map_err(|e| decode(&e))?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
        bytes += n as u64;
    }
    Ok(PcmDigest {
        bytes,
        sha256: hex(&hasher.finalize()),
    })
}
