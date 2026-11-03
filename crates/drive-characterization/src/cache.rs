//! Audio cache test.
//!
//! A drive that caches audio answers a repeated read of just-read sectors from its buffer in a
//! few milliseconds, far faster than it can read them from the disc. Each trial primes the target,
//! re-reads it at once (`warm`), reads a nearby region to flush the buffer, then re-reads the
//! target (`cold`). The flush region is adjacent to the target so both re-reads involve similar
//! head travel: comparing against a read that includes a long seek would mistake seek time for a
//! cache (an early version of this test did exactly that on the reference drive).
//!
//! Seek and rotation alone can make one read 2-3x faster than another, so a speed-up only counts
//! if it is at least 4x and 20 ms. The absence of a speed-up does not prove there is no cache, so
//! that outcome stays `Unknown`.

use std::time::Instant;

use cd_extraction::{read_range, ReadOptions};
use drive_discovery::{Evidence, Evidenced};
use mmc_transport::{CancelToken, Transport};
use serde::Serialize;

const MIN_TRIALS: u32 = 3;
/// The re-read must be at least this many times faster than the cold read...
const SPEEDUP_RATIO: f64 = 4.0;
/// ...and at least this many milliseconds faster, so timer noise on short reads cannot count.
const MIN_GAIN_MS: f64 = 20.0;
const TARGET_SECTORS: u32 = 52;
const FLUSH_SECTORS: u32 = 2_500;
const DEFAULT_TRIALS: u32 = 5;
/// Sectors between the target and the flush region.
const GAP_SECTORS: u32 = 200;

/// Which sectors to read, and how often.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePlan {
    pub target_lba: u32,
    pub target_sectors: u32,
    pub flush_lba: u32,
    pub flush_sectors: u32,
    pub trials: u32,
}

/// Pick a target near `preferred_target` and a flush region right next to it (after it if the
/// disc has room, otherwise before it), so head travel is similar for every re-read.
pub fn choose_cache_regions(leadout_lba: u32, preferred_target: u32) -> Result<CachePlan, String> {
    let target = preferred_target.min(leadout_lba.saturating_sub(TARGET_SECTORS));
    let flush = if target + TARGET_SECTORS + GAP_SECTORS + FLUSH_SECTORS <= leadout_lba {
        Some(target + TARGET_SECTORS + GAP_SECTORS)
    } else if target >= GAP_SECTORS + FLUSH_SECTORS {
        Some(target - GAP_SECTORS - FLUSH_SECTORS)
    } else {
        None
    };
    let flush_lba = flush.ok_or_else(|| {
        format!(
            "the disc is too short for the cache test: it needs {} sectors beside the target, \
             but the lead-out is at LBA {leadout_lba}",
            FLUSH_SECTORS + GAP_SECTORS
        )
    })?;
    Ok(CachePlan {
        target_lba: target,
        target_sectors: TARGET_SECTORS,
        flush_lba,
        flush_sectors: FLUSH_SECTORS,
        trials: DEFAULT_TRIALS,
    })
}

/// Timings of one trial.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CacheTrial {
    /// Time to re-read the target after a flush pushed it out of any buffer.
    pub cold_ms: f64,
    /// Time to re-read the target immediately after reading it.
    pub rewarm_ms: f64,
    /// Whether both reads returned identical audio.
    pub data_matched: bool,
}

impl CacheTrial {
    fn counts_as_cached(&self) -> bool {
        self.cold_ms - self.rewarm_ms >= MIN_GAIN_MS
            && self.rewarm_ms * SPEEDUP_RATIO <= self.cold_ms
    }

    fn speedup(&self) -> f64 {
        self.cold_ms / self.rewarm_ms.max(0.001)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheVerdict {
    /// Repeated reads were clearly served faster: a cache is demonstrated.
    CacheDetected,
    /// No speed-up was seen. This does not show that the drive has no cache.
    NoEffectObserved,
    Inconclusive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CacheAssessment {
    pub verdict: CacheVerdict,
    pub cached_trials: u32,
    pub trials: u32,
    pub confidence: &'static str,
    pub median_speedup: Option<f64>,
}

/// Decide from the timings alone.
pub fn assess_cache(trials: &[CacheTrial]) -> CacheAssessment {
    let n = trials.len() as u32;
    let cached = trials.iter().filter(|t| t.counts_as_cached()).count() as u32;
    let median_speedup = {
        let mut speedups: Vec<f64> = trials.iter().map(CacheTrial::speedup).collect();
        speedups.sort_by(|a, b| a.total_cmp(b));
        speedups.get(speedups.len() / 2).copied()
    };

    let (verdict, confidence) = if n < MIN_TRIALS {
        (CacheVerdict::Inconclusive, "low")
    } else if cached * 5 >= n * 3 {
        let confidence = if cached * 5 >= n * 4 {
            "high"
        } else {
            "medium"
        };
        (CacheVerdict::CacheDetected, confidence)
    } else if cached == 0 {
        // Absence of a speed-up cannot establish absence of a cache.
        (CacheVerdict::NoEffectObserved, "low")
    } else {
        (CacheVerdict::Inconclusive, "low")
    };
    CacheAssessment {
        verdict,
        cached_trials: cached,
        trials: n,
        confidence,
        median_speedup,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CacheTrialRecord {
    pub cold_ms: f64,
    pub rewarm_ms: f64,
    pub speedup: f64,
    pub counted_as_cached: bool,
    pub data_matched: bool,
    /// First sector where a re-read differed from the first read, if any did.
    pub first_mismatch_lba: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CacheTestResult {
    pub target_lba: u32,
    pub target_sectors: u32,
    pub flush_lba: u32,
    pub flush_sectors: u32,
    pub trials: Vec<CacheTrialRecord>,
    pub verdict: CacheVerdict,
    pub cached_trials: u32,
    pub confidence: String,
    pub median_speedup: Option<f64>,
    pub media_label: Option<String>,
    pub notes: Vec<String>,
}

fn unknown(reason: impl Into<String>) -> Evidenced<Option<CacheTestResult>> {
    Evidenced::new(None, Evidence::Unknown, reason)
}

/// Read a region, returning how long it took and the audio.
fn timed_read<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    lba: u32,
    sectors: u32,
    opts: &ReadOptions,
    keep_audio: bool,
) -> Result<(f64, Vec<u8>), String> {
    let mut audio = Vec::new();
    let started = Instant::now();
    read_range(
        transport,
        cancel,
        lba,
        sectors,
        opts,
        &mut |chunk| {
            if keep_audio {
                audio.extend_from_slice(chunk);
            }
            Ok(())
        },
        &mut |_, _| {},
    )
    .map_err(|failure| failure.error.to_string())?;
    Ok((started.elapsed().as_secs_f64() * 1000.0, audio))
}

/// Run the cache test. A read failure at any point makes the whole result `Unknown`.
pub fn run_cache_test<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    plan: &CachePlan,
    opts: &ReadOptions,
    media_label: Option<&str>,
    progress: &mut dyn FnMut(u32, u32),
) -> Evidenced<Option<CacheTestResult>> {
    if plan.trials < MIN_TRIALS {
        return unknown(format!(
            "the cache test needs at least {MIN_TRIALS} trials, got {}",
            plan.trials
        ));
    }

    let mut trials = Vec::new();
    let mut first_mismatches: Vec<Option<u32>> = Vec::new();
    for trial in 1..=plan.trials {
        progress(trial, plan.trials);
        let fail = |step: &str, e: String| {
            unknown(format!(
                "the cache test could not be completed: trial {trial} failed {step}: {e}"
            ))
        };
        // 1. Prime: read the target so a cache, if there is one, now holds it (untimed).
        let (_, primed) = match timed_read(
            transport,
            cancel,
            plan.target_lba,
            plan.target_sectors,
            opts,
            true,
        ) {
            Ok(r) => r,
            Err(e) => return fail("while priming the target", e),
        };
        // 2. Warm: re-read it at once. A cache would answer in milliseconds.
        let (rewarm_ms, warm) = match timed_read(
            transport,
            cancel,
            plan.target_lba,
            plan.target_sectors,
            opts,
            true,
        ) {
            Ok(r) => r,
            Err(e) => return fail("while re-reading the target", e),
        };
        // 3. Flush: read a region next to the target, enough to push it out of any buffer.
        if let Err(e) = timed_read(
            transport,
            cancel,
            plan.flush_lba,
            plan.flush_sectors,
            opts,
            false,
        ) {
            return fail("while flushing", e);
        }
        // 4. Cold: read the target again. It must now come from the disc.
        let (cold_ms, cold) = match timed_read(
            transport,
            cancel,
            plan.target_lba,
            plan.target_sectors,
            opts,
            true,
        ) {
            Ok(r) => r,
            Err(e) => return fail("while re-reading the target after the flush", e),
        };
        first_mismatches.push(first_mismatch_lba(
            plan.target_lba,
            &primed,
            &[&warm, &cold],
        ));
        trials.push(CacheTrial {
            cold_ms,
            rewarm_ms,
            data_matched: primed == warm && primed == cold,
        });
    }

    let assessment = assess_cache(&trials);
    let mut notes = vec![
        "READ CD has no forced-unit-access bit, so bypassing the cache could not be tested."
            .to_string(),
        "Reads are timed from the host and include seek and rotation time, so a speed-up must be \
         at least 4x and 20 ms to count."
            .to_string(),
    ];
    let mismatched = trials.iter().filter(|t| !t.data_matched).count();
    if mismatched > 0 {
        notes.push(format!(
            "the re-read returned audio that differs from the first read in {mismatched} of {} \
             trial(s)",
            trials.len()
        ));
    }

    for (i, lba) in first_mismatches.iter().enumerate() {
        if let Some(lba) = lba {
            notes.push(format!(
                "trial {}: the re-read audio first differed from the first read at LBA {lba}",
                i + 1
            ));
        }
    }

    let (evidence, source) = match assessment.verdict {
        CacheVerdict::CacheDetected => (
            Evidence::Confirmed,
            format!(
                "repeated reads were served faster in {} of {} trials (median speed-up {:.1}x): \
                 the drive caches audio",
                assessment.cached_trials,
                assessment.trials,
                assessment.median_speedup.unwrap_or(0.0)
            ),
        ),
        CacheVerdict::NoEffectObserved => (
            Evidence::Unknown,
            format!(
                "no speed-up was observed in {} trials; this does not prove the drive has no \
                 audio cache",
                assessment.trials
            ),
        ),
        CacheVerdict::Inconclusive => (
            Evidence::Unknown,
            format!(
                "the trials were inconclusive: {} of {} showed a speed-up; this does not prove \
                 the drive has no audio cache",
                assessment.cached_trials, assessment.trials
            ),
        ),
    };

    let result = CacheTestResult {
        target_lba: plan.target_lba,
        target_sectors: plan.target_sectors,
        flush_lba: plan.flush_lba,
        flush_sectors: plan.flush_sectors,
        trials: trials
            .iter()
            .zip(&first_mismatches)
            .map(|(t, first_mismatch_lba)| CacheTrialRecord {
                cold_ms: t.cold_ms,
                rewarm_ms: t.rewarm_ms,
                speedup: t.speedup(),
                counted_as_cached: t.counts_as_cached(),
                data_matched: t.data_matched,
                first_mismatch_lba: *first_mismatch_lba,
            })
            .collect(),
        verdict: assessment.verdict,
        cached_trials: assessment.cached_trials,
        confidence: assessment.confidence.to_string(),
        median_speedup: assessment.median_speedup,
        media_label: media_label.map(str::to_string),
        notes,
    };
    Evidenced::new(Some(result), evidence, source)
}

/// The first sector (as an LBA) at which any of `others` differs from `first`.
fn first_mismatch_lba(target_lba: u32, first: &[u8], others: &[&Vec<u8>]) -> Option<u32> {
    others
        .iter()
        .filter_map(|other| {
            first
                .iter()
                .zip(other.iter())
                .position(|(a, b)| a != b)
                .or_else(|| (first.len() != other.len()).then(|| first.len().min(other.len())))
        })
        .min()
        .map(|byte| target_lba + (byte / cd_extraction::BYTES_PER_SECTOR) as u32)
}
