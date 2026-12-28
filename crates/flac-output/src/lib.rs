//! Turn a securely read track (raw CD audio PCM) into a FLAC file and prove, with a second
//! FLAC implementation, that the file decodes back to exactly the PCM that was read.
//!
//! The check proves only that the FLAC equals the PCM. It says nothing about whether the PCM
//! matches the pressed disc; that needs an independent database and is not done here.
//! No `unsafe`, no network.

mod encode;
mod error;
mod read;
mod tags;
mod verify;
mod write;

pub use encode::{encode_and_verify, encode_and_verify_with, EncodeOptions};
pub use error::FlacError;
pub use flac_codec::metadata::{Picture, PictureType};
pub use read::{read_info, read_samples, FlacInfo};
pub use tags::{rip_tags, standard_tags};
pub use verify::{decode_digest, decode_pcm};
pub use write::{BitDepth, FlacWriter, WriteOptions, Written};

/// The library that writes the FLAC file. Must match `Cargo.lock` (a test checks this).
pub const ENCODER: &str = "flac-codec 1.3.3";
/// The independent library that decodes the file again; it shares no code with the encoder.
/// Must match `Cargo.lock`.
pub const DECODER: &str = "rusty_flac 0.2.2";

/// Length and SHA-256 of a run of PCM bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmDigest {
    pub bytes: u64,
    /// Lowercase hexadecimal.
    pub sha256: String,
}

/// The audio found by decoding a finished FLAC file, and which library decoded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub digest: PcmDigest,
    pub decoder: String,
}

/// What an encode-and-verify run did. Only returned when the decoded audio equals the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlacReport {
    pub flac_bytes: u64,
    pub level: u8,
    /// The PCM that was read and encoded.
    pub source: PcmDigest,
    /// The PCM obtained by decoding the finished file.
    pub decoded: PcmDigest,
    pub encoder: String,
    pub decoder: String,
}
