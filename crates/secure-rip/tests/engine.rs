//! Scenarios for the secure-read engine against a simulated drive.

use std::collections::VecDeque;
use std::sync::Mutex;

use cd_extraction::{read_range, ReadOptions};
use mmc_transport::{CancelToken, Command, Response, Sense, Transport, TransportError};
use secure_rip::{
    digest, secure_read, LbaRange, Progress, RetryPolicy, RunControl, SectorOutcome,
    SecureReadError, Stop, TrackStatus, SECTOR_BYTES,
};

const LEADOUT: u32 = 60_000;

/// Every range under test ends below this LBA.
const FAR_LBA: u32 = 1100;

/// The true audio of a sector: a pattern that differs for every LBA.
fn truth(lba: u32) -> Vec<u8> {
    (0..SECTOR_BYTES)
        .map(|i| (lba as usize * 31 + i * 7) as u8)
        .collect()
}

fn lba_and_count(cmd: &Command) -> (u32, u32) {
    let b = cmd.cdb.as_bytes();
    (
        u32::from_be_bytes([b[2], b[3], b[4], b[5]]),
        u32::from_be_bytes([0, b[6], b[7], b[8]]),
    )
}

fn medium_error() -> Sense {
    Sense::parse(include_bytes!(
        "../../../tests/fixtures/sense/fixed_medium_error_unrecovered_read.bin"
    ))
    .unwrap()
}

/// What a read of one sector returns on its n-th read (counting from 0).
type Behaviour = Box<dyn Fn(u32, usize) -> Result<Vec<u8>, ()> + Send>;

/// A drive with a cache: a read command identical to one still in the cache returns the cached
/// bytes, as a drive that serves repeats from its buffer would. The cache holds the most recent
/// `cache_sectors` sectors and is emptied by reading more than that.
struct SimDrive {
    behaviour: Behaviour,
    cache_sectors: u32,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    reads_of: std::collections::HashMap<u32, usize>,
    cache: VecDeque<(u32, u32, Vec<u8>)>,
    commands: Vec<(u32, u32)>,
    cancel_after: Option<(usize, CancelToken)>,
}

impl SimDrive {
    fn new(behaviour: Behaviour, cache_sectors: u32) -> Self {
        Self {
            behaviour,
            cache_sectors,
            state: Mutex::default(),
        }
    }

    fn healthy() -> Self {
        Self::new(Box::new(|lba, _| Ok(truth(lba))), 0)
    }

    /// Reads of `lba` glitch on their first attempt only.
    fn glitching_once(lba_glitch: u32, cache_sectors: u32) -> Self {
        Self::new(
            Box::new(move |lba, attempt| {
                if lba == lba_glitch && attempt == 0 {
                    Ok(vec![0xEE; SECTOR_BYTES])
                } else {
                    Ok(truth(lba))
                }
            }),
            cache_sectors,
        )
    }

    fn cancel_after_commands(&self, n: usize, token: CancelToken) {
        self.state.lock().unwrap().cancel_after = Some((n, token));
    }

    fn commands(&self) -> Vec<(u32, u32)> {
        self.state.lock().unwrap().commands.clone()
    }
}

impl Transport for SimDrive {
    fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError> {
        if cancel.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        let (lba, count) = lba_and_count(cmd);
        let mut st = self.state.lock().unwrap();
        st.commands.push((lba, count));
        if let Some((n, token)) = &st.cancel_after {
            if st.commands.len() >= *n {
                token.cancel();
            }
        }

        if let Some((_, _, data)) = st.cache.iter().find(|(l, c, _)| *l == lba && *c == count) {
            return Ok(Response {
                data: data.clone(),
                scsi_status: 0,
                sense: None,
            });
        }

        // Sectors beyond the ranges under test are only ever read as cache flushes. Their content
        // does not matter, so skip building the test pattern for them (slow in a debug build).
        if lba >= FAR_LBA {
            let data = vec![0xAB; count as usize * SECTOR_BYTES];
            if self.cache_sectors > 0 {
                st.cache.push_back((lba, count, data.clone()));
                while st.cache.iter().map(|(_, c, _)| *c).sum::<u32>() > self.cache_sectors {
                    st.cache.pop_front();
                }
            }
            return Ok(Response {
                data,
                scsi_status: 0,
                sense: None,
            });
        }

        let mut data = Vec::new();
        for i in 0..count {
            let n = st.reads_of.entry(lba + i).or_insert(0);
            let attempt = *n;
            *n += 1;
            match (self.behaviour)(lba + i, attempt) {
                Ok(bytes) => data.extend_from_slice(&bytes),
                Err(()) => {
                    return Ok(Response {
                        data: vec![],
                        scsi_status: 0x02,
                        sense: Some(medium_error()),
                    })
                }
            }
        }
        if self.cache_sectors > 0 {
            st.cache.push_back((lba, count, data.clone()));
            while st.cache.iter().map(|(_, c, _)| *c).sum::<u32>() > self.cache_sectors {
                st.cache.pop_front();
            }
        }
        Ok(Response {
            data,
            scsi_status: 0,
            sense: None,
        })
    }
}

struct Run {
    result: secure_rip::SecureReadResult,
    pcm: Vec<u8>,
}

fn rip(drive: &SimDrive, range: LbaRange, cancel: &CancelToken, policy: &RetryPolicy) -> Run {
    let mut pcm = Vec::new();
    let result = secure_read(
        drive,
        RunControl::untimed(cancel),
        range,
        LEADOUT,
        policy,
        &mut |b| {
            pcm.extend_from_slice(b);
            Ok(())
        },
        &mut |_| {},
    )
    .unwrap();
    Run { result, pcm }
}

/// Like [`rip`], with the time allowed decided by `expired` (asked between reads).
fn rip_until(drive: &SimDrive, r: LbaRange, expired: &dyn Fn() -> bool) -> (Run, CancelToken) {
    let cancel = CancelToken::new();
    let mut pcm = Vec::new();
    let result = secure_read(
        drive,
        RunControl {
            cancel: &cancel,
            expired,
        },
        r,
        LEADOUT,
        &RetryPolicy::default(),
        &mut |b| {
            pcm.extend_from_slice(b);
            Ok(())
        },
        &mut |_| {},
    )
    .unwrap();
    (Run { result, pcm }, cancel)
}

fn range(first: u32, sectors: u32) -> LbaRange {
    LbaRange { first, sectors }
}

fn expected_pcm(r: LbaRange) -> Vec<u8> {
    (r.first..r.first + r.sectors).flat_map(truth).collect()
}

fn issue_at(run: &Run, lba: u32) -> &secure_rip::SectorIssue {
    run.result
        .issues
        .iter()
        .find(|i| i.lba == lba)
        .unwrap_or_else(|| panic!("no issue for LBA {lba}"))
}

fn silence() -> Vec<u8> {
    vec![0u8; SECTOR_BYTES]
}

#[test]
fn a_clean_range_is_written_exactly_and_is_secure() {
    let drive = SimDrive::healthy();
    let r = range(1000, 100);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.pcm, expected_pcm(r));
    assert_eq!(run.result.counts.verified_clean, 100);
    assert!(run.result.issues.is_empty());
    assert_eq!(run.result.status(), TrackStatus::Secure);
    assert_eq!(run.result.bytes_written, 100 * SECTOR_BYTES as u64);
    assert_eq!(run.result.stopped, None);
}

#[test]
fn the_checksums_cover_exactly_the_written_bytes() {
    let drive = SimDrive::healthy();
    let r = range(0, 60);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    let mut h = cd_extraction::PcmHasher::new();
    h.update(&expected_pcm(r));
    assert_eq!(run.result.checksums.sha256_hex(), h.finish().sha256_hex());
}

#[test]
fn a_sector_that_glitches_once_is_recovered_and_listed() {
    let drive = SimDrive::glitching_once(1010, 0);
    let r = range(1000, 100);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(
        run.pcm,
        expected_pcm(r),
        "the glitch must not reach the output"
    );
    assert_eq!(run.result.status(), TrackStatus::SecureAfterRetries);
    assert_eq!(run.result.counts.verified_after_retries, 1);
    assert_eq!(run.result.issues.len(), 1);
    let issue = &run.result.issues[0];
    assert_eq!((issue.lba, issue.outcome), (1010, SectorOutcome::Verified));
    assert_eq!(issue.values.len(), 2, "both values seen are recorded");
}

#[test]
fn a_sector_whose_reads_never_agree_is_uncertain_and_keeps_the_first_seen_value() {
    // Every read of LBA 1020 returns something different.
    let drive = SimDrive::new(
        Box::new(|lba, attempt| {
            if lba == 1020 {
                Ok(vec![attempt as u8; SECTOR_BYTES])
            } else {
                Ok(truth(lba))
            }
        }),
        0,
    );
    let r = range(1000, 50);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.result.status(), TrackStatus::Uncertain);
    assert_eq!(run.result.counts.inconsistent, 1);
    let issue = &run.result.issues[0];
    assert_eq!(
        (issue.lba, issue.outcome),
        (1020, SectorOutcome::Inconsistent)
    );
    assert_eq!(issue.reads, 8, "stops at the read limit");
    assert!(!issue.written_as_silence);
    // All values are tied at one read, so the first one read from the disc is written. Pass 1
    // is digest-only, so the first value that has bytes is the second read (all 0x01).
    let at = 20 * SECTOR_BYTES;
    assert_eq!(
        &run.pcm[at..at + SECTOR_BYTES],
        &vec![1u8; SECTOR_BYTES][..]
    );
    // Everything else is right.
    assert_eq!(&run.pcm[..at], &expected_pcm(r)[..at]);
}

#[test]
fn an_unreadable_sector_is_silence_and_makes_the_track_incomplete() {
    let drive = SimDrive::new(
        Box::new(|lba, _| if lba == 1005 { Err(()) } else { Ok(truth(lba)) }),
        0,
    );
    let r = range(1000, 30);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.result.status(), TrackStatus::Incomplete);
    assert_eq!(run.result.counts.unreadable, 1);
    // The drive fails the whole 26-sector chunk, so its neighbours are re-read one by one and
    // recover; only the bad sector stays unreadable.
    assert_eq!(run.result.counts.verified_after_retries, 25);
    let issue = issue_at(&run, 1005);
    assert_eq!(
        (issue.lba, issue.outcome),
        (1005, SectorOutcome::Unreadable)
    );
    assert!(issue.written_as_silence);
    let at = 5 * SECTOR_BYTES;
    assert_eq!(&run.pcm[at..at + SECTOR_BYTES], &silence()[..]);
    assert_eq!(
        run.pcm.len(),
        30 * SECTOR_BYTES,
        "the length is still exact"
    );
    assert!(run.result.read_problem_total > 0);
    assert!(run.result.read_problems[0].message.contains("MEDIUM ERROR"));
}

#[test]
fn a_sector_that_fails_only_at_first_is_recovered() {
    let drive = SimDrive::new(
        Box::new(|lba, attempt| {
            if lba == 1002 && attempt == 0 {
                Err(())
            } else {
                Ok(truth(lba))
            }
        }),
        0,
    );
    let r = range(1000, 30);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.pcm, expected_pcm(r));
    assert_eq!(run.result.status(), TrackStatus::SecureAfterRetries);
}

#[test]
fn a_sector_read_once_and_failing_afterwards_is_unconfirmed_not_verified() {
    let drive = SimDrive::new(
        Box::new(|lba, attempt| {
            if lba == 1002 && attempt >= 1 {
                Err(())
            } else {
                Ok(truth(lba))
            }
        }),
        0,
    );
    let r = range(1000, 30);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.result.status(), TrackStatus::Incomplete);
    assert_eq!(run.result.counts.unconfirmed, 1);
    let issue = issue_at(&run, 1002);
    assert_eq!(issue.outcome, SectorOutcome::Unconfirmed);
    // Only a digest of this value was ever kept, so there is nothing to write but silence.
    assert!(issue.written_as_silence);
}

#[test]
fn cancelling_keeps_what_was_written_and_marks_the_track_incomplete() {
    let drive = SimDrive::healthy();
    let cancel = CancelToken::new();
    // 100 sectors = 4 chunks per pass; cancel during pass 2.
    drive.cancel_after_commands(4 + 1 + 2, cancel.clone());
    let r = range(1000, 100);
    let run = rip(&drive, r, &cancel, &RetryPolicy::default());
    assert_eq!(run.result.stopped, Some(Stop::Cancelled));
    assert_eq!(run.result.status(), TrackStatus::Incomplete);
    assert!(run.pcm.len() < 100 * SECTOR_BYTES);
    assert_eq!(
        run.pcm,
        expected_pcm(range(1000, (run.pcm.len() / SECTOR_BYTES) as u32))
    );
    assert_eq!(run.result.bytes_written, run.pcm.len() as u64);
}

#[test]
fn time_that_has_run_out_before_the_first_read_reads_nothing() {
    let drive = SimDrive::healthy();
    let (run, _) = rip_until(&drive, range(1000, 100), &|| true);
    assert_eq!(run.result.stopped, Some(Stop::TimedOut));
    assert_eq!(run.result.status(), TrackStatus::Incomplete);
    assert!(drive.commands().is_empty());
    assert!(run.pcm.is_empty());
}

#[test]
fn running_out_of_time_in_the_second_pass_keeps_what_was_written_and_is_not_a_cancel() {
    let drive = SimDrive::healthy();
    // 100 sectors = 4 chunks per pass; the flush between them is 2500 sectors = 97 commands.
    // Time runs out two reads into pass 2.
    let (run, cancel) = rip_until(&drive, range(1000, 100), &|| {
        drive.commands().len() >= 4 + 97 + 2
    });
    assert_eq!(run.result.stopped, Some(Stop::TimedOut));
    assert!(
        !cancel.is_cancelled(),
        "a time-out ends this read only; it must never cancel the whole run"
    );
    assert_eq!(run.result.status(), TrackStatus::Incomplete);
    assert!(!run.pcm.is_empty() && run.pcm.len() < 100 * SECTOR_BYTES);
    assert_eq!(
        run.pcm,
        expected_pcm(range(1000, (run.pcm.len() / SECTOR_BYTES) as u32))
    );
    assert_eq!(run.result.bytes_written, run.pcm.len() as u64);
}

#[test]
fn a_sector_that_will_not_read_cannot_keep_the_run_past_its_time() {
    // Sector 1010 never reads: eight reads, each after a flush, if nothing stops it.
    let bad = || {
        SimDrive::new(
            Box::new(|lba, _| if lba == 1010 { Err(()) } else { Ok(truth(lba)) }),
            0,
        )
    };
    let full = bad();
    let (whole, _) = rip_until(&full, range(1000, 52), &|| false);
    assert_eq!(whole.result.stopped, None);
    assert_eq!(whole.result.counts.unreadable, 1);
    let all_commands = full.commands().len();

    // Time runs out once the retrying has started: far fewer reads than the full ladder.
    let limited = bad();
    let (run, _) = rip_until(&limited, range(1000, 52), &|| limited.commands().len() >= 8);
    assert_eq!(run.result.stopped, Some(Stop::TimedOut));
    assert!(
        limited.commands().len() < all_commands,
        "{} reads, the full ladder is {all_commands}",
        limited.commands().len()
    );
}

#[test]
fn a_cancel_before_the_first_read_reads_nothing() {
    let drive = SimDrive::healthy();
    let cancel = CancelToken::new();
    cancel.cancel();
    let run = rip(&drive, range(1000, 100), &cancel, &RetryPolicy::default());
    assert_eq!(run.result.stopped, Some(Stop::Cancelled));
    assert!(drive.commands().is_empty());
    assert!(run.pcm.is_empty());
}

#[test]
fn a_cached_glitch_is_only_caught_because_the_cache_is_flushed() {
    // The drive keeps the last 1500 sectors read and returns them for an identical command, so
    // a plain second read repeats the glitch.
    let r = range(1000, 100);

    // Without a flush, two reads agree on the wrong bytes: this is what a naive repeat-read
    // check would accept.
    let naive_drive = SimDrive::glitching_once(1010, 1500);
    let read_all = || {
        let mut out = Vec::new();
        read_range(
            &naive_drive,
            &CancelToken::new(),
            r.first,
            r.sectors,
            &ReadOptions::default(),
            &mut |b| {
                out.extend_from_slice(b);
                Ok(())
            },
            &mut |_, _| {},
        )
        .unwrap();
        out
    };
    let (a, b) = (read_all(), read_all());
    assert_eq!(a, b, "the cache makes the repeat agree");
    assert_ne!(a, expected_pcm(r), "and the agreed bytes are wrong");

    // The engine flushes between the passes, so the second read is independent and the glitch
    // is found and corrected.
    let drive = SimDrive::glitching_once(1010, 1500);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    assert_eq!(run.pcm, expected_pcm(r));
    assert_eq!(run.result.status(), TrackStatus::SecureAfterRetries);
    assert!(run.result.flush_reads >= 2);
}

#[test]
fn the_flush_region_is_read_between_the_passes_and_before_each_retry() {
    let drive = SimDrive::glitching_once(1010, 0);
    let r = range(1000, 52);
    let run = rip(&drive, r, &CancelToken::new(), &RetryPolicy::default());
    let flush = run.result.flush_region;
    assert!(flush.lba >= r.first + r.sectors || flush.lba + flush.sectors <= r.first);
    let cmds = drive.commands();
    let in_flush = |l: u32| l >= flush.lba && l < flush.lba + flush.sectors;
    let first_flush = cmds.iter().position(|(l, _)| in_flush(*l)).unwrap();
    // The two chunks of pass 1 come first, then the flush.
    assert_eq!(first_flush, 2);
    assert!(cmds[..first_flush].iter().all(|(l, _)| !in_flush(*l)));
    // One flush between the passes plus one before the single retry read.
    assert_eq!(run.result.flush_reads, 2);
}

#[test]
fn the_progress_callback_reports_both_passes_and_retries() {
    let drive = SimDrive::glitching_once(1010, 0);
    let mut seen = Vec::new();
    secure_read(
        &drive,
        RunControl::untimed(&CancelToken::new()),
        range(1000, 52),
        LEADOUT,
        &RetryPolicy::default(),
        &mut |_| Ok(()),
        &mut |p| seen.push(p),
    )
    .unwrap();
    assert!(seen.contains(&Progress::Pass {
        pass: 1,
        done: 52,
        total: 52
    }));
    assert!(seen.contains(&Progress::Pass {
        pass: 2,
        done: 52,
        total: 52
    }));
    assert!(seen.contains(&Progress::Retrying { lba: 1010 }));
}

#[test]
fn a_sink_that_fails_stops_the_run_and_says_why() {
    let drive = SimDrive::healthy();
    let result = secure_read(
        &drive,
        RunControl::untimed(&CancelToken::new()),
        range(1000, 100),
        LEADOUT,
        &RetryPolicy::default(),
        &mut |_| Err(std::io::Error::other("disk full")),
        &mut |_| {},
    )
    .unwrap();
    assert!(matches!(&result.stopped, Some(Stop::OutputFailed(m)) if m.contains("disk full")));
    assert_eq!(result.bytes_written, 0);
    assert_eq!(result.status(), TrackStatus::Incomplete);
}

#[test]
fn bad_arguments_are_rejected_before_any_read() {
    let drive = SimDrive::healthy();
    let go = |r: LbaRange, leadout: u32, p: &RetryPolicy| {
        secure_read(
            &drive,
            RunControl::untimed(&CancelToken::new()),
            r,
            leadout,
            p,
            &mut |_| Ok(()),
            &mut |_| {},
        )
        .err()
    };
    let ok = RetryPolicy::default();
    assert_eq!(
        go(range(0, 0), LEADOUT, &ok),
        Some(SecureReadError::EmptyRange)
    );
    assert_eq!(
        go(range(0, 10), 2000, &ok),
        Some(SecureReadError::NoFlushRegion)
    );
    let one_match = RetryPolicy {
        min_matches: 1,
        ..ok
    };
    assert!(matches!(
        go(range(0, 10), LEADOUT, &one_match),
        Some(SecureReadError::InvalidPolicy(_))
    ));
    let low_limit = RetryPolicy { max_reads: 1, ..ok };
    assert!(matches!(
        go(range(0, 10), LEADOUT, &low_limit),
        Some(SecureReadError::InvalidPolicy(_))
    ));
    assert!(drive.commands().is_empty());
}

#[test]
fn digests_in_issues_match_the_bytes_read() {
    let drive = SimDrive::glitching_once(1010, 0);
    let run = rip(
        &drive,
        range(1000, 52),
        &CancelToken::new(),
        &RetryPolicy::default(),
    );
    let issue = &run.result.issues[0];
    let glitch = issue.values.iter().find(|v| v.count == 1).unwrap();
    assert_eq!(glitch.digest, digest(&vec![0xEE; SECTOR_BYTES]));
    let good = issue.values.iter().find(|v| v.count >= 2).unwrap();
    assert_eq!(good.digest, digest(&truth(1010)));
}
