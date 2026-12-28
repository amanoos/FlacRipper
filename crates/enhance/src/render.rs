//! The export itself. Pass 1 reads the whole disc to check it and to learn what must be known
//! before the first file is written; pass 2 writes, and every file is decoded again and compared
//! before the folder gets its final name.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use audio_dsp::{db_to_gain, gain_to_db, peak, Chain, FilterKind, Quantizer};
use flac_output::{read_samples, BitDepth, FlacError, FlacWriter, WriteOptions};
use sha2::{Digest, Sha256};

use crate::album::{file_name, Album, Track};
use crate::commit::{check_destination, Staging};
use crate::error::EnhanceError;
use crate::manifest::{Dither, Manifest, ManifestTrack, MANIFEST_FILE};
use crate::profile::{config_hash, Filter, Profile, CEILING_DBFS};
use crate::tags::{exported_comments, Provenance};
use crate::time::format_utc;

const FLAC_LEVEL: u8 = 5;

/// What to export, and where to.
#[derive(Debug, Clone)]
pub struct ExportRequest {
    /// The disc's folder.
    pub album: PathBuf,
    /// The folder to make; see [`crate::destination`].
    pub destination: PathBuf,
    pub profile: Profile,
    pub bits: BitDepth,
    /// Replace an earlier export at the destination.
    pub overwrite: bool,
    /// Name and version of the program, for the tags.
    pub tool: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Pass 1: reading and measuring the disc.
    Measuring,
    /// Pass 2: writing the new files.
    Writing,
}

/// How far the export is, in samples per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    pub track: u32,
    pub track_done: u64,
    pub track_total: u64,
    /// Over both passes and all tracks.
    pub done: u64,
    pub total: u64,
}

/// How the export talks to whoever started it. `stop` is asked many times a second.
pub struct Hooks<'a> {
    pub progress: &'a dyn Fn(Progress),
    pub stop: &'a dyn Fn() -> bool,
}

/// A finished export.
#[derive(Debug, Clone)]
pub struct Export {
    pub folder: PathBuf,
    pub manifest: Manifest,
    /// Something that went less than perfectly without affecting the result.
    pub note: Option<String>,
}

/// What pass 1 learned about the disc.
struct Measured {
    source_sha256: Vec<String>,
    pcm_sha256: Vec<String>,
    /// All tracks as one stream.
    disc_sha256: String,
    /// Of the processed audio, 1.0 being full scale.
    peak: f64,
}

/// The processing of pass 2, which runs through the disc as one stream.
struct Processor {
    chain: Chain,
    headroom: f64,
    quantizer: Quantizer,
}

fn chain_of(profile: &Profile) -> Chain {
    let bands: Vec<audio_dsp::Band> = profile
        .eq
        .iter()
        .map(|b| audio_dsp::Band {
            kind: match b.filter {
                Filter::Peaking => FilterKind::Peaking,
                Filter::LowShelf => FilterKind::LowShelf,
                Filter::HighShelf => FilterKind::HighShelf,
                Filter::LowPass => FilterKind::LowPass,
                Filter::HighPass => FilterKind::HighPass,
                Filter::Notch => FilterKind::Notch,
                Filter::BandPass => FilterKind::BandPass,
            },
            frequency_hz: b.frequency_hz,
            gain_db: b.gain_db,
            q: b.q,
        })
        .collect();
    Chain::new(
        44_100.0,
        profile.input_gain_db,
        &bands,
        profile.output_gain_db,
    )
}

/// 16-bit samples as floating point, exactly; 1.0 is full scale.
fn to_float(block: &[i32], out: &mut Vec<f32>) {
    out.clear();
    out.extend(block.iter().map(|&s| s as f32 / 32_768.0));
}

/// The headroom gain in decibels: enough to bring the peak down to the ceiling, never upwards.
fn headroom_db(peak: f64) -> f64 {
    if peak > db_to_gain(CEILING_DBFS) {
        CEILING_DBFS - gain_to_db(peak)
    } else {
        0.0
    }
}

/// The same audio and settings give the same noise, whatever the tracks and tags.
fn dither_seed(disc_sha256: &str, config_hash: &str) -> u64 {
    let hash = Sha256::digest(format!("{disc_sha256} {config_hash}"));
    hash.iter()
        .take(8)
        .fold(0, |seed, &byte| (seed << 8) | u64::from(byte))
}

/// Everything that can be refused before the audio is read, without writing anything.
pub fn check(request: &ExportRequest) -> Result<Album, EnhanceError> {
    let album = Album::open(&request.album)?;
    check_destination(&album, &request.destination, request.overwrite)?;
    Ok(album)
}

/// Make the copy. On any error, cancelling included, no folder is left at the destination, an
/// earlier export there is still in place, and the source is untouched.
pub fn export(request: &ExportRequest, hooks: &Hooks) -> Result<Export, EnhanceError> {
    let profile = &request.profile;
    let processed = !profile.is_neutral();
    let album = check(request)?;

    let staging = Staging::create(&request.destination)?;
    let mut clock = Clock {
        hooks,
        done: 0,
        total: album.frames() * 2,
    };
    let mut chain = processed.then(|| chain_of(profile));
    let measured = measure(&album, chain.as_mut(), &mut clock)?;

    let config_hash = config_hash(profile, request.bits, CEILING_DBFS);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let date = format_utc(now.as_secs());
    let render_id = hex(&Sha256::digest(format!(
        "{} {} {config_hash} {}",
        now.as_nanos(),
        std::process::id(),
        request.destination.display()
    )))[..32]
        .to_string();

    let headroom_gain_db = if processed {
        headroom_db(measured.peak)
    } else {
        0.0
    };
    let seed = dither_seed(&measured.disc_sha256, &config_hash);
    let mut processor = processed.then(|| Processor {
        chain: chain_of(profile),
        headroom: db_to_gain(headroom_gain_db),
        quantizer: Quantizer::new(request.bits.bits(), seed),
    });

    let mut tracks = Vec::new();
    for (i, track) in album.tracks.iter().enumerate() {
        let comments = exported_comments(
            &track.info.comments,
            &Provenance {
                tool: &request.tool,
                processed,
                profile_name: &profile.name,
                profile_id: &profile.id,
                config_hash: &config_hash,
                source_sha256: &measured.source_sha256[i],
                output_bits: request.bits.bits(),
                date: &date,
                render_id: &render_id,
            },
        );
        let options = WriteOptions {
            level: FLAC_LEVEL,
            comments,
            pictures: track.info.pictures.clone(),
        };
        let out = staging.dir().join(&track.file);
        if let Some(p) = processor.as_mut().filter(|_| !album.follows_on(i)) {
            p.chain.reset();
        }
        let output_pcm_sha256 = write_track(
            track,
            &measured.pcm_sha256[i],
            &out,
            request.bits,
            &options,
            processor.as_mut(),
            &mut clock,
        )?;
        tracks.push(ManifestTrack {
            number: track.number,
            file: track.file.clone(),
            frames: track.frames,
            source_sha256: measured.source_sha256[i].clone(),
            source_pcm_sha256: measured.pcm_sha256[i].clone(),
            output_pcm_sha256,
        });
    }

    let mut copied = Vec::new();
    for extra in &album.extras {
        let name = file_name(extra);
        fs::copy(extra, staging.dir().join(&name))
            .map_err(|e| EnhanceError::io(format!("cannot copy {name}"), e))?;
        copied.push(name);
    }

    // The tags name the source files by hash, so they must still be those files.
    for (track, before) in album.tracks.iter().zip(&measured.source_sha256) {
        if file_sha256(&track.path, hooks)? != *before {
            return Err(EnhanceError::SourceChanged(track.file.clone()));
        }
    }

    let manifest = Manifest {
        kind: Manifest::kind(),
        schema_version: 1,
        render_id,
        export_date: date,
        tool: request.tool.clone(),
        engine_version: crate::ENGINE_VERSION.into(),
        encoder: flac_output::ENCODER.into(),
        decoder: flac_output::DECODER.into(),
        profile: profile.clone(),
        config_hash,
        processed,
        output_bits: request.bits.bits(),
        disc_pcm_sha256: measured.disc_sha256,
        dither: processor.is_some().then(|| Dither {
            kind: "tpdf".into(),
            seed: format!("{seed:016x}"),
        }),
        peak_dbfs: dbfs(measured.peak),
        headroom_gain_db,
        ceiling_dbfs: CEILING_DBFS,
        clipped_samples: processor.as_ref().map_or(0, |p| p.quantizer.clipped()),
        missing_tracks: album.missing(),
        tracks,
        copied,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| EnhanceError::io(format!("cannot write {MANIFEST_FILE}"), e.into()))?;
    fs::write(staging.dir().join(MANIFEST_FILE), json + "\n")
        .map_err(|e| EnhanceError::io(format!("cannot write {MANIFEST_FILE}"), e))?;

    if (hooks.stop)() {
        return Err(EnhanceError::Cancelled);
    }
    let note = staging.commit(request.overwrite)?;
    Ok(Export {
        folder: request.destination.clone(),
        manifest,
        note,
    })
}

/// Counts samples through both passes and asks whether to stop.
struct Clock<'a> {
    hooks: &'a Hooks<'a>,
    done: u64,
    total: u64,
}

impl Clock<'_> {
    fn tick(
        &mut self,
        stage: Stage,
        track: &Track,
        track_done: u64,
        frames: u64,
    ) -> Result<(), EnhanceError> {
        if (self.hooks.stop)() {
            return Err(EnhanceError::Cancelled);
        }
        self.done += frames;
        (self.hooks.progress)(Progress {
            stage,
            track: track.number,
            track_done,
            track_total: track.frames,
            done: self.done,
            total: self.total,
        });
        Ok(())
    }
}

/// An error from inside the decoding of a track: the decoder's, or one of ours passing through.
enum Halt {
    Flac(FlacError),
    Ours(EnhanceError),
}

impl From<FlacError> for Halt {
    fn from(e: FlacError) -> Self {
        Halt::Flac(e)
    }
}

/// Decode a source track, handing on each block as samples and as 16-bit PCM, and return the SHA-256 of its PCM.
fn read_track(
    track: &Track,
    mut sink: impl FnMut(&[i32], &[u8], u64) -> Result<(), EnhanceError>,
) -> Result<String, EnhanceError> {
    let mut hasher = Sha256::new();
    let mut bytes = Vec::new();
    let mut done = 0;
    let read = read_samples(&track.path, |block| {
        bytes.clear();
        for &sample in block {
            bytes.extend_from_slice(&(sample as i16).to_le_bytes());
        }
        hasher.update(&bytes);
        done += block.len() as u64 / 2;
        sink(block, &bytes, done).map_err(Halt::Ours)
    });
    match read {
        Ok(frames) if frames == track.frames => Ok(hex(&hasher.finalize())),
        Ok(_) => Err(EnhanceError::SourceChanged(track.file.clone())),
        Err(Halt::Ours(e)) => Err(e),
        Err(Halt::Flac(source)) => Err(EnhanceError::Track {
            file: track.file.clone(),
            stage: "reading the original",
            source,
        }),
    }
}

fn measure(
    album: &Album,
    mut chain: Option<&mut Chain>,
    clock: &mut Clock,
) -> Result<Measured, EnhanceError> {
    let mut disc = Sha256::new();
    let mut samples = Vec::new();
    let mut measured = Measured {
        source_sha256: Vec::new(),
        pcm_sha256: Vec::new(),
        disc_sha256: String::new(),
        peak: 0.0,
    };
    for (i, track) in album.tracks.iter().enumerate() {
        if let Some(chain) = chain.as_mut().filter(|_| !album.follows_on(i)) {
            chain.reset();
        }
        measured
            .source_sha256
            .push(file_sha256(&track.path, clock.hooks)?);
        let highest = &mut measured.peak;
        let pcm = read_track(track, |block, bytes, done| {
            disc.update(bytes);
            to_float(block, &mut samples);
            if let Some(chain) = chain.as_mut() {
                chain.process(&mut samples);
            }
            *highest = highest.max(f64::from(peak(&samples)));
            clock.tick(Stage::Measuring, track, done, block.len() as u64 / 2)
        })?;
        measured.pcm_sha256.push(pcm);
    }
    measured.disc_sha256 = hex(&disc.finalize());
    Ok(measured)
}

fn write_track(
    track: &Track,
    pcm_before: &str,
    out: &Path,
    bits: BitDepth,
    options: &WriteOptions,
    mut processor: Option<&mut Processor>,
    clock: &mut Clock,
) -> Result<String, EnhanceError> {
    let failed = |stage| {
        move |source| EnhanceError::Track {
            file: track.file.clone(),
            stage,
            source,
        }
    };
    let mut writer =
        FlacWriter::create(out, bits, track.frames, options).map_err(failed("writing"))?;
    // The same value at the new depth: 16-bit samples move up 8 bits to become 24-bit ones.
    let shift = bits.bits() - 16;
    let (mut floats, mut samples) = (Vec::new(), Vec::new());
    let pcm = read_track(track, |block, _, done| {
        samples.clear();
        match processor.as_mut() {
            None => samples.extend(block.iter().map(|s| s << shift)),
            Some(p) => {
                to_float(block, &mut floats);
                p.chain.process(&mut floats);
                p.quantizer.process(&floats, p.headroom, &mut samples);
            }
        }
        writer.write(&samples).map_err(failed("writing"))?;
        clock.tick(Stage::Writing, track, done, block.len() as u64 / 2)
    })?;
    if pcm != pcm_before {
        return Err(EnhanceError::SourceChanged(track.file.clone()));
    }
    let written = writer.finish().map_err(failed("checking the new file"))?;
    Ok(written.pcm.sha256)
}

fn file_sha256(path: &Path, hooks: &Hooks) -> Result<String, EnhanceError> {
    let io = |e| EnhanceError::io(format!("cannot read {}", file_name(path)), e);
    let mut file = File::open(path).map_err(io)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 1024 * 1024];
    loop {
        if (hooks.stop)() {
            return Err(EnhanceError::Cancelled);
        }
        let n = file.read(&mut chunk).map_err(io)?;
        if n == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&chunk[..n]);
    }
}

/// `None` for silence, which has no level in decibels.
fn dbfs(peak: f64) -> Option<f64> {
    (peak > 0.0).then(|| gain_to_db(peak))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
