//! Reading a finished FLAC file: its format, comments and pictures, and its samples block by
//! block. Any sample format is reported as it is; the caller decides what it accepts.

use std::fs::File;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use flac_codec::metadata::{blocks_of, Picture, VorbisComment};
use rusty_flac::Decoder;

use crate::verify::read;
use crate::FlacError;

/// What a FLAC file says about itself, without its audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlacInfo {
    pub sample_rate: u32,
    pub channels: u32,
    pub bits_per_sample: u32,
    /// Samples per channel; `None` when the file does not say.
    pub frames: Option<u64>,
    /// Every comment as stored, `FIELD=value`, in file order, repeated and unknown ones included.
    pub comments: Vec<String>,
    /// Every picture, in file order.
    pub pictures: Vec<Picture>,
}

/// The format, comments and pictures of a FLAC file.
pub fn read_info(flac: &Path) -> Result<FlacInfo, FlacError> {
    // A file that cannot be opened is an I/O error here, not a damaged FLAC file.
    File::open(flac).map_err(|e| FlacError::io(format!("cannot read {}", flac.display()), e))?;
    let decode =
        |e: flac_codec::Error| FlacError::Decode(format!("cannot read {}: {e}", flac.display()));
    let info = flac_codec::metadata::info(flac).map_err(decode)?;
    let comments = blocks_of::<_, VorbisComment>(flac)
        .collect::<Result<Vec<_>, _>>()
        .map_err(decode)?
        .into_iter()
        .flat_map(|block| block.fields)
        .collect();
    let pictures = blocks_of::<_, Picture>(flac)
        .collect::<Result<Vec<_>, _>>()
        .map_err(decode)?;
    Ok(FlacInfo {
        sample_rate: info.sample_rate,
        channels: u32::from(info.channels.get()),
        bits_per_sample: info.bits_per_sample.into(),
        frames: info.total_samples.map(|n| n.get()),
        comments,
        pictures,
    })
}

/// Decode a FLAC file with the independent decoder, handing `sink` one block of interleaved
/// samples at a time at the file's own depth. Returns the samples per channel.
///
/// The compressed file is held in memory, the decoded audio is not. Every frame's CRCs are
/// checked, and so is the length the file states, because a file cut between two frames has
/// nothing else wrong with it. An error from `sink` ends the decoding and is returned as it is.
pub fn read_samples<E: From<FlacError>>(
    flac: &Path,
    mut sink: impl FnMut(&[i32]) -> Result<(), E>,
) -> Result<u64, E> {
    let data = read(flac)?;
    let mut decoder = guarded(|| Decoder::new(&data))?;
    let stated = decoder.streaminfo().total_samples;
    let mut block: Vec<i32> = Vec::new();
    let mut frames = 0u64;
    loop {
        block.clear();
        match guarded(|| decoder.next_frame_interleaved::<i32>(&mut block))? {
            Some(n) => frames += n as u64,
            None => break,
        }
        sink(&block)?;
    }
    if stated != 0 && stated != frames {
        return Err(FlacError::Decode(format!(
            "the file says it holds {stated} samples per channel but has {frames}"
        ))
        .into());
    }
    Ok(frames)
}

/// Run one decoder call; a panic on a damaged stream becomes an error.
fn guarded<T>(call: impl FnOnce() -> Result<T, rusty_flac::DecodeError>) -> Result<T, FlacError> {
    catch_unwind(AssertUnwindSafe(call))
        .unwrap_or(Err(rusty_flac::DecodeError::Inconsistent(
            "the decoder gave up on a damaged stream",
        )))
        .map_err(|e| FlacError::Decode(e.to_string()))
}
