//! Repeat-read consistency: read the same sectors several times and compare the passes.
//!
//! Memory stays small: each pass keeps a 16-byte digest per sector rather than the audio, so a
//! whole track can be compared. Matching passes are a measurement, not proof of correctness.

use std::io;

use cd_extraction::{read_range, ReadOptions, BYTES_PER_SECTOR};
use drive_discovery::{Evidence, Evidenced};
use mmc_transport::{CancelToken, Transport};
use serde::Serialize;
use sha2::{Digest, Sha256};

const MIN_PASSES: u32 = 2;
const MAX_LISTED_LBAS: usize = 200;
const MAX_LISTED_RANGES: usize = 50;
const DIGEST_LEN: usize = 16;

const CAVEAT: &str = "Matching passes do not prove the audio is correct: the drive may answer \
repeated reads from its own cache, and a consistent error is still an error. Cache behaviour has \
not been tested by this result.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepeatReadResult {
    pub first_lba: u32,
    pub sectors: u32,
    pub passes: u32,
    /// True only if every later pass matched the first, sector for sector.
    pub identical: bool,
    pub mismatched_sector_count: u32,
    /// Sectors that differ from the first pass, capped at 200 (the count above stays exact).
    pub mismatched_lbas: Vec<u32>,
    /// The same sectors grouped into inclusive `[first, last]` ranges, capped at 50.
    pub mismatch_ranges: Vec<[u32; 2]>,
    pub lists_truncated: bool,
    /// SHA-256 of the whole range for each pass, in order.
    pub pass_sha256: Vec<String>,
    /// The disc used, as described by the person running the test.
    pub media_label: Option<String>,
    pub caveat: String,
}

type Digests = Vec<[u8; DIGEST_LEN]>;

fn sector_digest(sector: &[u8]) -> [u8; DIGEST_LEN] {
    let full = Sha256::digest(sector);
    let mut out = [0u8; DIGEST_LEN];
    out.copy_from_slice(&full[..DIGEST_LEN]);
    out
}

/// Group sorted LBAs into inclusive ranges.
fn ranges_of(lbas: &[u32]) -> Vec<[u32; 2]> {
    let mut ranges: Vec<[u32; 2]> = Vec::new();
    for &lba in lbas {
        match ranges.last_mut() {
            Some(last) if last[1] + 1 == lba => last[1] = lba,
            _ => ranges.push([lba, lba]),
        }
    }
    ranges
}

fn unknown(reason: impl Into<String>) -> Evidenced<Option<RepeatReadResult>> {
    Evidenced::new(None, Evidence::Unknown, reason)
}

/// Read `sectors` sectors starting at `first_lba` `passes` times and compare every later pass
/// with the first. The first pass's audio is also passed to `tee`, so the caller can save it.
/// `progress` receives `(pass, sectors_done, sectors_total)`.
///
/// Any failed pass makes the whole result `Unknown` with the reason; a partial comparison is
/// never presented as a result.
#[allow(clippy::too_many_arguments)]
pub fn run_repeat_read<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    first_lba: u32,
    sectors: u32,
    passes: u32,
    opts: &ReadOptions,
    media_label: Option<&str>,
    tee: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    progress: &mut dyn FnMut(u32, u32, u32),
) -> Evidenced<Option<RepeatReadResult>> {
    if passes < MIN_PASSES {
        return unknown(format!(
            "repeat read needs at least {MIN_PASSES} passes to compare, got {passes}"
        ));
    }

    let mut digests: Vec<Digests> = Vec::new();
    let mut pass_sha256 = Vec::new();
    for pass in 1..=passes {
        let mut this_pass: Digests = Vec::with_capacity(sectors as usize);
        let result = read_range(
            transport,
            cancel,
            first_lba,
            sectors,
            opts,
            &mut |chunk| {
                if pass == 1 {
                    tee(chunk)?;
                }
                let (sectors_in_chunk, _) = chunk.as_chunks::<BYTES_PER_SECTOR>();
                this_pass.extend(sectors_in_chunk.iter().map(|s| sector_digest(s)));
                Ok(())
            },
            &mut |done, total| progress(pass, done, total),
        );
        match result {
            Ok(summary) => {
                pass_sha256.push(summary.checksums.sha256_hex());
                digests.push(this_pass);
            }
            Err(failure) => {
                return unknown(format!(
                    "repeat read could not be completed: pass {pass} of {passes} failed: {}",
                    failure.error
                ));
            }
        }
    }

    let mut mismatched = vec![false; sectors as usize];
    for later in &digests[1..] {
        for (i, digest) in later.iter().enumerate() {
            if *digest != digests[0][i] {
                mismatched[i] = true;
            }
        }
    }
    let lbas: Vec<u32> = mismatched
        .iter()
        .enumerate()
        .filter(|(_, bad)| **bad)
        .map(|(i, _)| first_lba + i as u32)
        .collect();
    let ranges = ranges_of(&lbas);

    let result = RepeatReadResult {
        first_lba,
        sectors,
        passes,
        identical: lbas.is_empty() && pass_sha256.iter().all(|h| h == &pass_sha256[0]),
        mismatched_sector_count: lbas.len() as u32,
        lists_truncated: lbas.len() > MAX_LISTED_LBAS || ranges.len() > MAX_LISTED_RANGES,
        mismatched_lbas: lbas.iter().copied().take(MAX_LISTED_LBAS).collect(),
        mismatch_ranges: ranges.into_iter().take(MAX_LISTED_RANGES).collect(),
        pass_sha256,
        media_label: media_label.map(str::to_string),
        caveat: CAVEAT.to_string(),
    };
    let last = first_lba + sectors.saturating_sub(1);
    Evidenced::new(
        Some(result),
        Evidence::Confirmed,
        format!("{passes} passes over LBA {first_lba}..{last}, compared sector by sector"),
    )
}
