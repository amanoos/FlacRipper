//! Overlap and boundary test: do reads that cover the same sectors agree sample for sample?
//!
//! Three kinds of comparison, repeated at several positions on the disc:
//! - `overlap`: two reads offset by half a window; the sectors they share must match.
//! - `chunk_boundaries`: the same range read as 26-sector commands and as 13-sector commands,
//!   so the command boundaries fall in different places.
//! - `after_seek`: the same window read before and after a seek elsewhere on the disc.
//!
//! One disagreement disproves a claim that the stream is sample-exact. Any number of agreements
//! cannot prove it, so the verdict on Accurate Stream is made from this result elsewhere.

use cd_extraction::{read_range, ReadOptions, BYTES_PER_FRAME, BYTES_PER_SECTOR};
use drive_discovery::{Evidence, Evidenced};
use mmc_transport::{CancelToken, Transport};
use serde::Serialize;

const WINDOW: u32 = 26;
const OVERLAP_OFFSET: u32 = 13;
const CHUNKED_SECTORS: u32 = 52;
const SMALL_CHUNK: u32 = 13;
const SEEK_DISTANCE: u32 = 20_000;
const MIN_SEEK_DISTANCE: u32 = 10_000;
const MIN_DISC_SECTORS: u32 = 15_000;
const MAX_SHIFT_FRAMES: i32 = 16;
/// Frames ignored at the end when looking for a shift, where a shifted read has no data.
const SHIFT_GUARD_FRAMES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlapPosition {
    pub lba: u32,
    /// Where to seek to between the two reads of the `after_seek` comparison.
    pub seek_lba: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlapPlan {
    pub positions: Vec<OverlapPosition>,
    pub repeats: u32,
}

/// Three positions spread over the disc, each with a seek target well away from it.
pub fn choose_overlap_positions(
    leadout_lba: u32,
    first_audio_lba: u32,
) -> Result<Vec<OverlapPosition>, String> {
    if leadout_lba < MIN_DISC_SECTORS {
        return Err(format!(
            "the disc is too short for the overlap test (lead-out at LBA {leadout_lba}, \
             at least {MIN_DISC_SECTORS} needed)"
        ));
    }
    [first_audio_lba + 200, leadout_lba / 2, leadout_lba - 5_000]
        .into_iter()
        .map(|lba| {
            let seek_lba = if lba + SEEK_DISTANCE + WINDOW <= leadout_lba {
                lba + SEEK_DISTANCE
            } else if lba >= SEEK_DISTANCE {
                lba - SEEK_DISTANCE
            } else {
                return Err(format!("the disc is too short to seek away from LBA {lba}"));
            };
            debug_assert!(seek_lba.abs_diff(lba) >= MIN_SEEK_DISTANCE);
            Ok(OverlapPosition { lba, seek_lba })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlapComparison {
    /// `overlap`, `chunk_boundaries` or `after_seek`.
    pub kind: String,
    pub position_lba: u32,
    pub first_lba: u32,
    pub sectors: u32,
    pub matched: bool,
    pub first_mismatch_lba: Option<u32>,
    /// If the second read is the first one shifted by this many frames (stereo samples), the
    /// shift; positive means the second read is the first one's audio arriving late.
    pub shift_frames: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlapTestResult {
    pub comparisons: Vec<OverlapComparison>,
    pub compared: u32,
    pub mismatched: u32,
    pub repeats: u32,
    pub media_label: Option<String>,
    pub notes: Vec<String>,
}

/// The shift `k` (in frames, `-16..=16`, `k != 0`) for which `b[j] == a[j + k]`, if any.
fn estimate_shift(a: &[u8], b: &[u8]) -> Option<i32> {
    let guard = SHIFT_GUARD_FRAMES * BYTES_PER_FRAME;
    (1..=MAX_SHIFT_FRAMES).find_map(|magnitude| {
        [magnitude, -magnitude].into_iter().find(|&k| {
            let bytes = k.unsigned_abs() as usize * BYTES_PER_FRAME;
            let n = a.len().min(b.len()).saturating_sub(bytes + guard);
            if n == 0 {
                return false;
            }
            if k > 0 {
                a[bytes..bytes + n] == b[..n]
            } else {
                a[..n] == b[bytes..bytes + n]
            }
        })
    })
}

fn compare(
    kind: &str,
    position_lba: u32,
    first_lba: u32,
    sectors: u32,
    a: &[u8],
    b: &[u8],
) -> OverlapComparison {
    let matched = a == b;
    let first_mismatch_lba = (!matched).then(|| {
        let byte = a
            .iter()
            .zip(b)
            .position(|(x, y)| x != y)
            .unwrap_or_else(|| a.len().min(b.len()));
        first_lba + (byte / BYTES_PER_SECTOR) as u32
    });
    OverlapComparison {
        kind: kind.to_string(),
        position_lba,
        first_lba,
        sectors,
        matched,
        first_mismatch_lba,
        shift_frames: if matched { None } else { estimate_shift(a, b) },
    }
}

fn read<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    opts: &ReadOptions,
    lba: u32,
    sectors: u32,
    chunk: u32,
) -> Result<Vec<u8>, String> {
    let mut audio = Vec::with_capacity(sectors as usize * BYTES_PER_SECTOR);
    let options = ReadOptions {
        chunk_sectors: chunk,
        ..*opts
    };
    read_range(
        transport,
        cancel,
        lba,
        sectors,
        &options,
        &mut |c| {
            audio.extend_from_slice(c);
            Ok(())
        },
        &mut |_, _| {},
    )
    .map_err(|f| f.error.to_string())?;
    Ok(audio)
}

fn unknown(reason: impl Into<String>) -> Evidenced<Option<OverlapTestResult>> {
    Evidenced::new(None, Evidence::Unknown, reason)
}

/// Run the overlap test. A read failure at any point makes the whole result `Unknown`.
pub fn run_overlap_test<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    plan: &OverlapPlan,
    opts: &ReadOptions,
    media_label: Option<&str>,
    progress: &mut dyn FnMut(u32, u32),
) -> Evidenced<Option<OverlapTestResult>> {
    if plan.positions.is_empty() {
        return unknown("the overlap test has no positions to read");
    }
    if plan.repeats == 0 {
        return unknown("the overlap test needs at least one repeat");
    }

    let total = plan.positions.len() as u32 * plan.repeats * 3;
    let mut comparisons = Vec::new();
    let mut done = 0;

    for repeat in 1..=plan.repeats {
        for pos in &plan.positions {
            let p = pos.lba;
            let fail = |kind: &str, e: String| {
                unknown(format!(
                    "the overlap test could not be completed: {kind} comparison at LBA {p} \
                     (repeat {repeat}) failed: {e}"
                ))
            };

            // 1. Two reads offset by half a window share their middle sectors.
            let (a, b) = match (
                read(transport, cancel, opts, p, WINDOW, WINDOW),
                read(transport, cancel, opts, p + OVERLAP_OFFSET, WINDOW, WINDOW),
            ) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => return fail("overlap", e),
            };
            let shared = OVERLAP_OFFSET as usize * BYTES_PER_SECTOR;
            comparisons.push(compare(
                "overlap",
                p,
                p + OVERLAP_OFFSET,
                WINDOW - OVERLAP_OFFSET,
                &a[shared..],
                &b[..a.len() - shared],
            ));
            done += 1;
            progress(done, total);

            // 2. The same range split into commands at different places.
            let (a, b) = match (
                read(transport, cancel, opts, p, CHUNKED_SECTORS, WINDOW),
                read(transport, cancel, opts, p, CHUNKED_SECTORS, SMALL_CHUNK),
            ) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => return fail("chunk_boundaries", e),
            };
            comparisons.push(compare("chunk_boundaries", p, p, CHUNKED_SECTORS, &a, &b));
            done += 1;
            progress(done, total);

            // 3. The same window before and after a seek away.
            let before = match read(transport, cancel, opts, p, WINDOW, WINDOW) {
                Ok(a) => a,
                Err(e) => return fail("after_seek", e),
            };
            if let Err(e) = read(transport, cancel, opts, pos.seek_lba, WINDOW, WINDOW) {
                return fail("after_seek", e);
            }
            let after = match read(transport, cancel, opts, p, WINDOW, WINDOW) {
                Ok(b) => b,
                Err(e) => return fail("after_seek", e),
            };
            comparisons.push(compare("after_seek", p, p, WINDOW, &before, &after));
            done += 1;
            progress(done, total);
        }
    }

    let mismatched = comparisons.iter().filter(|c| !c.matched).count() as u32;
    let mut notes = Vec::new();
    for c in comparisons.iter().filter(|c| !c.matched) {
        match c.shift_frames {
            Some(k) => notes.push(format!(
                "{} comparison at LBA {}: the second read's audio was shifted by {k} frame(s) \
                 relative to the first, so the stream was not sample-exact across these reads",
                c.kind, c.position_lba
            )),
            None => notes.push(format!(
                "{} comparison at LBA {}: the audio differed, first at LBA {}",
                c.kind,
                c.position_lba,
                c.first_mismatch_lba.unwrap_or(c.first_lba)
            )),
        }
    }
    notes.push(
        "Agreement at the tested positions does not prove the stream is accurate everywhere; \
         one disagreement does show it is not."
            .to_string(),
    );

    let compared = comparisons.len() as u32;
    let result = OverlapTestResult {
        comparisons,
        compared,
        mismatched,
        repeats: plan.repeats,
        media_label: media_label.map(str::to_string),
        notes,
    };
    Evidenced::new(
        Some(result),
        Evidence::Confirmed,
        format!(
            "{compared} comparisons at {} positions: {mismatched} disagreed",
            plan.positions.len()
        ),
    )
}
