use std::io;
use std::path::PathBuf;

use crate::PcmDigest;

/// Why a PCM file could not be turned into a FLAC file that decodes back to the same audio.
#[derive(Debug, thiserror::Error)]
pub enum FlacError {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: io::Error,
    },
    #[error("unusable PCM input: {0}")]
    Input(String),
    #[error("compression level {0} is not between 0 and 8")]
    BadLevel(u8),
    #[error("{} already exists; pass --overwrite to replace it", .0.display())]
    AlreadyExists(PathBuf),
    #[error("the cover picture cannot be stored: {0}")]
    Picture(String),
    #[error("encoding failed: {0}")]
    Encode(String),
    #[error("decoding the FLAC file failed: {0}")]
    Decode(String),
    #[error(
        "the FLAC file does not decode to the PCM that was read: source {} bytes sha256 {}, \
         decoded {} bytes sha256 {}",
        .source_pcm.bytes, .source_pcm.sha256, .decoded.bytes, .decoded.sha256
    )]
    Mismatch {
        source_pcm: PcmDigest,
        decoded: PcmDigest,
    },
}

impl FlacError {
    pub(crate) fn io(context: impl Into<String>, source: io::Error) -> Self {
        FlacError::Io {
            context: context.into(),
            source,
        }
    }
}
