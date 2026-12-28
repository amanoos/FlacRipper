//! Writing stereo 44.1 kHz audio at 16 or 24 bits, block by block, with comments and pictures.
//! For files made from other files; the ripper's own path is `encode`.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use flac_codec::byteorder::LittleEndian;
use flac_codec::encode::FlacByteWriter;
use flac_codec::metadata::{Picture, VorbisComment};
use sha2::{Digest, Sha256};

use crate::encode::level_options;
use crate::read::{read_info, read_samples};
use crate::verify::hex;
use crate::{FlacError, PcmDigest};

const SAMPLE_RATE: u32 = 44_100;

/// The sample depths that can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitDepth {
    Sixteen,
    TwentyFour,
}

impl BitDepth {
    pub fn bits(self) -> u32 {
        match self {
            BitDepth::Sixteen => 16,
            BitDepth::TwentyFour => 24,
        }
    }

    /// The largest sample value.
    pub fn max(self) -> i32 {
        (1 << (self.bits() - 1)) - 1
    }

    /// The smallest sample value.
    pub fn min(self) -> i32 {
        -(1 << (self.bits() - 1))
    }
}

/// How to write a file and what to store beside the audio.
#[derive(Debug, Clone)]
pub struct WriteOptions {
    /// Compression effort, 0 (fastest) to 8 (smallest).
    pub level: u8,
    /// Comments as `FIELD=value`, stored in this order.
    pub comments: Vec<String>,
    pub pictures: Vec<Picture>,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            level: 5,
            comments: Vec::new(),
            pictures: Vec::new(),
        }
    }
}

/// A finished file whose decoded audio, comments and pictures equal what was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// Samples per channel.
    pub frames: u64,
    /// The little-endian PCM at the file's depth (3 bytes a sample for 24 bits).
    pub pcm: PcmDigest,
    pub flac_bytes: u64,
}

/// Writes one new FLAC file. Only [`FlacWriter::finish`] says the file is good; after an error,
/// or when the writer is dropped, whatever is on disk is for the caller to delete.
pub struct FlacWriter {
    path: PathBuf,
    bits: BitDepth,
    announced: u64,
    options: WriteOptions,
    encoder: FlacByteWriter<BufWriter<File>, LittleEndian>,
    hasher: Sha256,
    frames: u64,
    bytes: Vec<u8>,
}

impl FlacWriter {
    /// Start a file that will hold exactly `frames` samples per channel. An existing file is
    /// never replaced.
    pub fn create(
        path: &Path,
        bits: BitDepth,
        frames: u64,
        options: &WriteOptions,
    ) -> Result<Self, FlacError> {
        if options.level > 8 {
            return Err(FlacError::BadLevel(options.level));
        }
        if path.exists() {
            return Err(FlacError::AlreadyExists(path.to_path_buf()));
        }
        if frames == 0 {
            return Err(FlacError::Input("there is no audio to write".into()));
        }
        let mut flac_options = level_options(options.level)?.comment(VorbisComment {
            fields: options.comments.clone(),
            ..VorbisComment::default()
        });
        for picture in &options.pictures {
            flac_options = flac_options.picture(picture.clone());
        }
        let total = frames * 2 * u64::from(bits.bits() / 8);
        let encoder =
            FlacByteWriter::create(path, flac_options, SAMPLE_RATE, bits.bits(), 2, Some(total))
                .map_err(|e| FlacError::Encode(e.to_string()))?;
        Ok(FlacWriter {
            path: path.to_path_buf(),
            bits,
            announced: frames,
            options: options.clone(),
            encoder,
            hasher: Sha256::new(),
            frames: 0,
            bytes: Vec::new(),
        })
    }

    /// Add interleaved stereo samples. A value outside the depth is an error, never wrapped.
    pub fn write(&mut self, samples: &[i32]) -> Result<(), FlacError> {
        if !samples.len().is_multiple_of(2) {
            return Err(FlacError::Input(
                "the samples do not come in left and right pairs".into(),
            ));
        }
        self.frames += samples.len() as u64 / 2;
        if self.frames > self.announced {
            return Err(self.wrong_length());
        }
        self.bytes.clear();
        for &sample in samples {
            if sample < self.bits.min() || sample > self.bits.max() {
                return Err(FlacError::Input(format!(
                    "sample value {sample} does not fit in {} bits",
                    self.bits.bits()
                )));
            }
            push_sample(&mut self.bytes, sample, self.bits.bits());
        }
        self.hasher.update(&self.bytes);
        self.encoder
            .write_all(&self.bytes)
            .map_err(|e| FlacError::Encode(e.to_string()))
    }

    /// Complete the file, then read it back: the audio with the independent decoder, and the
    /// comments and pictures. All of it must equal what was given.
    pub fn finish(self) -> Result<Written, FlacError> {
        if self.frames != self.announced {
            return Err(self.wrong_length());
        }
        let bits = self.bits.bits();
        self.encoder
            .finalize()
            .map_err(|e| FlacError::Encode(e.to_string()))?;
        let given = PcmDigest {
            bytes: self.frames * 2 * u64::from(bits / 8),
            sha256: hex(&self.hasher.finalize()),
        };

        let info = read_info(&self.path)?;
        if (info.sample_rate, info.channels, info.bits_per_sample) != (SAMPLE_RATE, 2, bits) {
            return Err(FlacError::Decode(format!(
                "the file written says {} channels, {} bits, {} Hz",
                info.channels, info.bits_per_sample, info.sample_rate
            )));
        }
        if info.comments != self.options.comments {
            return Err(FlacError::Encode(
                "the comments in the file are not the ones given".into(),
            ));
        }
        if info.pictures != self.options.pictures {
            return Err(FlacError::Picture(
                "the pictures in the file are not the ones given".into(),
            ));
        }
        let decoded = digest_samples(&self.path, bits)?;
        if decoded != given {
            return Err(FlacError::Mismatch {
                source_pcm: given,
                decoded,
            });
        }
        let flac_bytes = std::fs::metadata(&self.path)
            .map_err(|e| FlacError::io(format!("cannot stat {}", self.path.display()), e))?
            .len();
        Ok(Written {
            frames: self.frames,
            pcm: given,
            flac_bytes,
        })
    }

    fn wrong_length(&self) -> FlacError {
        FlacError::Input(format!(
            "{} samples per channel were announced, {} were given",
            self.announced, self.frames
        ))
    }
}

/// The low `bits` of a sample, little-endian.
fn push_sample(out: &mut Vec<u8>, sample: i32, bits: u32) {
    out.extend_from_slice(&sample.to_le_bytes()[..bits as usize / 8]);
}

fn digest_samples(flac: &Path, bits: u32) -> Result<PcmDigest, FlacError> {
    let mut hasher = Sha256::new();
    let mut pcm = Vec::new();
    let mut bytes = 0u64;
    read_samples(flac, |block| {
        pcm.clear();
        for &sample in block {
            push_sample(&mut pcm, sample, bits);
        }
        hasher.update(&pcm);
        bytes += pcm.len() as u64;
        Ok::<(), FlacError>(())
    })?;
    Ok(PcmDigest {
        bytes,
        sha256: hex(&hasher.finalize()),
    })
}
