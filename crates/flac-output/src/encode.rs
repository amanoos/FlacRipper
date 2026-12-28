use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use flac_codec::byteorder::LittleEndian;
use flac_codec::encode::{FlacByteWriter, Options};
use flac_codec::metadata::{blocks_of, Picture, PictureType};
use sha2::{Digest, Sha256};

use crate::verify::{decode_digest, hex};
use crate::{Decoded, FlacError, FlacReport, PcmDigest, ENCODER};

/// What to encode and how.
#[derive(Debug, Clone)]
pub struct EncodeOptions {
    /// Compression effort, 0 (fastest) to 8 (smallest).
    pub level: u8,
    /// Vorbis comments to store, as (field, value).
    pub tags: Vec<(String, String)>,
    /// Replace an existing output file.
    pub overwrite: bool,
    /// A JPEG or PNG to store as the front cover (a PICTURE block). It is read back and compared
    /// before the file is kept.
    pub picture: Option<Vec<u8>>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        EncodeOptions {
            level: 5,
            tags: Vec::new(),
            overwrite: false,
            picture: None,
        }
    }
}

/// Encode `pcm` (16-bit little-endian stereo, 44.1 kHz) to `out`, decode the result with the
/// independent decoder, and keep `out` only if the decoded audio is byte-identical to the input.
///
/// The file is written as `<out>.partial` and renamed when the comparison passes. After a failed
/// comparison the partial file stays for inspection and `out` is never created.
pub fn encode_and_verify(
    pcm: &Path,
    out: &Path,
    options: &EncodeOptions,
) -> Result<FlacReport, FlacError> {
    encode_and_verify_with(pcm, out, options, &decode_digest)
}

/// As [`encode_and_verify`], with the decoder supplied by the caller (tests use this to prove
/// the comparison fails when the decoded audio differs).
pub fn encode_and_verify_with(
    pcm: &Path,
    out: &Path,
    options: &EncodeOptions,
    decode: &dyn Fn(&Path) -> Result<Decoded, FlacError>,
) -> Result<FlacReport, FlacError> {
    if options.level > 8 {
        return Err(FlacError::BadLevel(options.level));
    }
    if out.exists() && !options.overwrite {
        return Err(FlacError::AlreadyExists(out.to_path_buf()));
    }
    let len = fs::metadata(pcm)
        .map_err(|e| FlacError::io(format!("cannot read {}", pcm.display()), e))?
        .len();
    if len == 0 {
        return Err(FlacError::Input("the PCM file is empty".into()));
    }
    if len % 4 != 0 {
        return Err(FlacError::Input(format!(
            "{len} bytes is not a whole number of 16-bit stereo samples (4 bytes each)"
        )));
    }

    let partial = partial_path(out);
    let source = write_flac(pcm, &partial, len, options)?;
    if let Some(image) = &options.picture {
        check_picture(&partial, image)?;
    }
    let Decoded {
        digest: decoded,
        decoder,
    } = decode(&partial)?;
    if decoded != source {
        return Err(FlacError::Mismatch {
            source_pcm: source,
            decoded,
        });
    }
    let flac_bytes = fs::metadata(&partial)
        .map_err(|e| FlacError::io(format!("cannot stat {}", partial.display()), e))?
        .len();
    fs::rename(&partial, out).map_err(|e| {
        FlacError::io(
            format!("cannot move {} to {}", partial.display(), out.display()),
            e,
        )
    })?;
    Ok(FlacReport {
        flac_bytes,
        level: options.level,
        source,
        decoded,
        encoder: ENCODER.to_string(),
        decoder,
    })
}

fn partial_path(out: &Path) -> PathBuf {
    let mut name: OsString = out.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}

/// Encoder settings for a level: 0 is the library's fastest, 8 its smallest, 5 its default.
pub(crate) fn level_options(level: u8) -> Result<Options, FlacError> {
    let bad = |e: flac_codec::encode::OptionsError| FlacError::Encode(e.to_string());
    Ok(match level {
        0 => Options::fast(),
        1 | 2 => Options::default().max_lpc_order(Some(4)).map_err(bad)?,
        3..=5 => Options::default(),
        6 | 7 => Options::default().max_lpc_order(Some(10)).map_err(bad)?,
        _ => Options::best(),
    })
}

/// The encoder settings, tags and front cover for a ripped track.
fn flac_options(
    level: u8,
    tags: &[(String, String)],
    picture: Option<&[u8]>,
) -> Result<Options, FlacError> {
    let mut options = level_options(level)?;
    for (field, value) in tags {
        options = options.tag(field, value);
    }
    if let Some(image) = picture {
        let picture = Picture::new(PictureType::FrontCover, "", image)
            .map_err(|e| FlacError::Picture(e.to_string()))?;
        options = options.picture(picture);
    }
    // The partial name is ours, so a leftover from an earlier failed run is replaced.
    Ok(options.overwrite())
}

/// The file must hold exactly one PICTURE block and its bytes must be the picture given.
fn check_picture(flac: &Path, image: &[u8]) -> Result<(), FlacError> {
    let found = blocks_of::<_, Picture>(flac)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| FlacError::Picture(format!("cannot read the picture back: {e}")))?;
    match found.as_slice() {
        [one] if one.data == image && one.picture_type == PictureType::FrontCover => Ok(()),
        [] => Err(FlacError::Picture("the file has no picture block".into())),
        _ => Err(FlacError::Picture(
            "the picture in the file is not the one given".into(),
        )),
    }
}

/// Write `pcm` to `partial` as FLAC and return the length and SHA-256 of what was read.
fn write_flac(
    pcm: &Path,
    partial: &Path,
    len: u64,
    options: &EncodeOptions,
) -> Result<PcmDigest, FlacError> {
    let flac_options = flac_options(options.level, &options.tags, options.picture.as_deref())?;
    let mut writer =
        FlacByteWriter::<_, LittleEndian>::create_cdda(partial, flac_options, Some(len))
            .map_err(|e| FlacError::Encode(e.to_string()))?;
    let file =
        File::open(pcm).map_err(|e| FlacError::io(format!("cannot open {}", pcm.display()), e))?;
    let mut input = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = input
            .read(&mut chunk)
            .map_err(|e| FlacError::io(format!("cannot read {}", pcm.display()), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
        total += n as u64;
        std::io::Write::write_all(&mut writer, &chunk[..n])
            .map_err(|e| FlacError::Encode(e.to_string()))?;
    }
    if total != len {
        return Err(FlacError::Input(format!(
            "the PCM file changed while it was being read ({len} bytes at the start, {total} read)"
        )));
    }
    writer
        .finalize()
        .map_err(|e| FlacError::Encode(e.to_string()))?;
    Ok(PcmDigest {
        bytes: total,
        sha256: hex(&hasher.finalize()),
    })
}
