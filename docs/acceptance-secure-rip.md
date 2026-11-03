# secure-rip acceptance (R5)

Reference drive: HP HLDS DVDROM DUD1N (firmware per the log), normal (non-elevated) user, the same clean 7-track audio CD as Deliverable A. Release build, commit 57c01b9.

Commands (run twice, into two directories):

```
discovery rip --drive G: --track 2 --out reports/rips-a --media "Clean audio CD, 7 tracks (user-supplied)"
discovery rip --drive G: --track 4 --out reports/rips-a --media "Clean audio CD, 7 tracks (user-supplied)"
(same again with --out reports/rips-b)
```

Sample log: [`samples/dud1n-rip-track02.rip.md`](samples/dud1n-rip-track02.rip.md) and [`.json`](samples/dud1n-rip-track02.rip.json) (schema 1.0, validated by `crates/secure-rip/tests/samples.rs`).

## Results

| Run | Track | Status | Sectors | Exit | SHA-256 of the PCM |
|---|---|---|---|---|---|
| a | 2 | secure | 21 932 verified by the first two reads, 0 retries | 0 | `87cc8844...67a3` |
| b | 2 | secure | same | 0 | `87cc8844...67a3` |
| a | 4 | secure | 29 202 verified by the first two reads, 0 retries | 0 | `93f5e3b1...e784` |
| b | 4 | secure | same | 0 | `93f5e3b1...e784` |

The hashes are identical between the two rips and equal to the eight-pass `read-test` hashes recorded on 2026-11-03 for the same tracks (same bytes, no offset).

## The seven criteria in SPEC-secure-rip.md

| # | Criterion | Result | Evidence |
|---|---|---|---|
| 1 | `discovery rip` writes the PCM and a valid JSON + Markdown log; repeat runs give identical SHA-256 | Pass | Table above; sample log validates |
| 2 | Every sector has a stated outcome; counts add up to the track length | Pass | Validator rule 5 and 7; counts 21 932 / 21 932 and 29 202 / 29 202 |
| 3 | Fake-transport scenarios pass, including the stale-cache fake | Pass | `crates/secure-rip/tests/engine.rs` (15 tests). Mutation check: with the flush disabled, `a_cached_glitch_is_only_caught_because_the_cache_is_flushed` fails |
| 4 | A never-agreeing or unreadable sector gives `uncertain` / `incomplete`, never `secure`, and lists the LBAs | Pass | `engine.rs` and `rip_cmd` tests; validator rejects a `secure` status over problem counts |
| 5 | Cancel gives exit 130 with partial PCM and a log marked partial | Pass with a caveat | Fake-transport test `cancelling_leaves_a_partial_file_and_a_log_that_says_so`. A real Ctrl-C was verified earlier for `read-test` (same handler) but **not re-run for `rip` on hardware** |
| 6 | Default offset none; any applied offset recorded as unvalidated | Pass | `rip_cmd` offset tests; validator rejects `validated_for_physical_drive: true`; offsets that reach outside the disc are refused, not zero-filled |
| 7 | Lint, format, workspace tests and hardware suite pass; no new dependencies | Pass for lint, format, tests | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo test --workspace`. No new external crates (only `serde`, `serde_json`, `sha2` which were already in the workspace). The ignored hardware suite (`--features hardware -- --ignored --test-threads=1`) passed with 0 failures after R4, and the four rips above are the hardware evidence for this module |

## `rip --all` on the DUD1N (2026-11-03)

`discovery rip --drive G: --all --out reports/rips-all --media "Clean audio CD, 7 tracks (user-supplied)"`, release build, exit code 0.

| Track | Sectors | Status |
|---|---|---|
| 1 | 43 435 | secure |
| 2 | 21 932 | secure |
| 3 | 56 033 | secure |
| 4 | 29 202 | secure |
| 5 | 28 455 | secure |
| 6 | 24 805 | secure |
| 7 | 63 553 | secure |

The sectors add up to 267 415, the lead-out LBA, so every sector of the disc was ripped. Tracks 2 and 4 have the same SHA-256 as in the single-track rips above (`87cc8844...`, `93f5e3b1...`). No sector needed a retry. Each track has its own `.pcm`, `.rip.json` and `.rip.md`. The disc has no data track, so skipping data tracks and the cancel path of `--all` are covered by the fake-transport tests only.

## Not demonstrated

- Behaviour on a scratched disc or a second drive: **pending media.** Retry, inconsistent and unreadable paths are covered only by the fake transport.
- The cache flush is a read of 2 500 sectors. Whether that evicts the DUD1N's cache is not measured (the Deliverable A cache test was inconclusive); the engine assumes it may cache and flushes regardless.
- Offset: the database value +6 for this model is not applied and not validated. A rip with `--offset` is refused for the last track (it would need frames past the lead-out).
- Performance: a failed 26-sector read re-reads each of its sectors one at a time with a flush before each. That is fine for a few bad chunks and slow for a badly scratched disc.
- No database check (AccurateRip, CTDB) is part of this module, so no rip is called verified or accurate.
- The earlier unexplained re-read mismatch did not occur in these four rips (about 102 000 sectors read twice each, no retry).

## Personal-data review of the sample

Same as `acceptance-deliverable-a.md`: Windows version, driver version, the free-text media label, and the drive information in the log. No user name, file path or email address appears.
