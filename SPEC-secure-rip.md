# Spec: `secure-rip` (Deliverable B, first module)

**Depends on:** mmc-transport, drive-discovery, cd-extraction · **Used by:** later modules (flac-output, verification, metadata) · **PRD:** RIP-020, 021, 022, 023, 024, 025, 026, 027, 028, 029, 030; Milestones 2 and 4

## Objective
Read a whole audio track from a CD as raw PCM with *secure-read* checks: every sector is read more than once, with the drive's audio cache defeated, the reads are compared, and any sector the reads do not agree on is retried and then reported. The output is the PCM, a machine-readable rip log, and an honest per-track status. No FLAC, no metadata, no network, no AccurateRip (those are later modules).

Success looks like: ripping the clean 7-track disc on the DUD1N gives byte-identical PCM on repeated runs, a log that says exactly how every sector was verified, and, when a read is made to misbehave in a fake-transport test, the log says so instead of claiming success.

Scope decided with the user: option A only (secure-read engine). FLAC encoding (library chosen later), AccurateRip and CTDB lookups, MusicBrainz and the UI are out of scope here. The user approved adding an HTTP dependency (T13, online offset refresh) as a separate task; it is not part of this module.

## Assumptions
1. Windows 11, normal user, SPTI read-only (as in Deliverable A); CLI only (`discovery rip`, new subcommand), no new dependencies.
2. Offset: the DUD1N's +6 comes from a database and is *not validated for this unit* (validation needs an AccurateRip-matched disc: "pending media"). So the default is to apply **no** offset and record that the output is in the drive's native alignment. A user may pass `--offset N` explicitly; the log records it as `user-supplied, unvalidated`. Applying an offset never zero-fills; unreachable samples are reported (existing `plan_read` behaviour).
3. The cache test (Deliverable A) was inconclusive (`unknown`), so the engine must assume the drive *may* cache audio and always defeat the cache between verification reads (see Behavior).
4. C2 pointers are advertised but their reliability is unknown, so C2 is **not used** to accept or reject a sector. It may be requested and logged as extra information only if the user passes `--log-c2`; it never changes the status. (RIP-025.)
5. One unexplained re-read mismatch occurred early on (about 1 in 140 short-read trials); it did not reproduce in 100 further cache trials or in 16 full-track passes (about 440 000 sectors, all identical). The engine must therefore treat any single disagreement as real and recoverable by re-reading, which is what it is built for.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
HW:     cargo test --workspace --features hardware --no-fail-fast -- --ignored --test-threads=1
Run:    discovery rip --drive G: (--track 2 | --all) --out rips [--offset N] [--max-reads N] [--media "text"] [--overwrite]
```

## Behavior
**Secure read of a sector range** (a track, or any LBA range):
1. Read the range in chunks (default 26 sectors; configurable).
2. Pass 1 stores a 16-byte digest per sector and the PCM. Pass 2 re-reads the same chunk after a **cache flush**: a read of a region at least 2 500 sectors away (more than the drive's likely buffer), then a seek back. Digests are compared per sector.
3. Sectors whose digests match are `verified` (read count recorded). Sectors that differ, or whose read failed, go to retry.
4. **Retry policy** (configurable, simple default): for each questionable sector, re-read it (each attempt preceded by a cache flush) up to `max-attempts` (default 8). Accept a value only when it was read at least twice **and** strictly more often than any other value. If no value qualifies by the limit, the sector is `inconsistent` (reads disagree) or `unreadable` (all attempts failed). The *most frequent* value is kept in the PCM for `inconsistent` sectors and the log says so; `unreadable` sectors are written as silence **and listed as unreadable**, never as verified.
5. Cancellation (Ctrl-C) stops after the current command; the PCM and log written so far are kept and marked partial (exit 130).
6. Reads are READ CD, CD-DA, user data only, no DSP (RIP-029). Pre-emphasis flags from the TOC are logged, never applied (RIP-030).

**Track boundaries and disc edges (RIP-028):** a track's range comes from the TOC (start LBA to next track start, or lead-out for the last). The drive cannot read before LBA 0 or past the lead-out (DUD1N finding), so with a positive offset the last samples are `unavailable`, recorded in the log, not invented.

**Status classification per track** (never "verified"/"accurate"; that needs an independent database, a later module):
- `secure`: every sector verified by at least two flush-separated matching reads and no retries needed.
- `secure_after_retries`: every sector verified, but some needed retries.
- `uncertain`: one or more sectors `inconsistent` (listed by LBA).
- `incomplete`: one or more sectors `unreadable` (listed), or the run was cancelled.
- The log states what "secure" means (two matching flush-separated reads, no C2, no database) so it cannot be over-read.

**Rip log** (JSON, versioned, validator + Markdown like the capability report): tool/build info, drive, media label, TOC, offset applied (value, source, `validated: false`), chunk/attempt settings, per-track status, PCM CRC32 and SHA-256 (scope stated), counts (sectors, verified, retried, inconsistent, unreadable), a list of every non-clean LBA with the digests seen and the attempts, command failures with sense, run status. Every fact carries an evidence state and source as elsewhere.

**Output safety:** never overwrite an existing rip (`--overwrite` required); write to a `.partial` name and rename when complete; the PCM file is exactly `sectors * 2352` bytes.

## Project Structure
```
crates/secure-rip/                     new library crate (no unsafe): plan, verify, retry, classify
crates/secure-rip/src/{lib,flush,compare,retry,classify,log}.rs
crates/secure-rip/tests/               fake-transport scenarios + golden log
crates/discovery-app/src/rip_cmd.rs    `rip` subcommand
docs/rip-log-schema.md                 log schema (version 1.0)
```

## Code Style
Same as the existing crates: small pure functions with fake-transport tests, typed errors (`thiserror`), `Evidenced<T>` for facts, no `unsafe` outside `mmc-transport`, generic over `Transport`.

```rust
pub fn secure_read<T: Transport + ?Sized>(
    transport: &T, cancel: &CancelToken, range: LbaRange, policy: &RetryPolicy,
    progress: &mut dyn FnMut(Progress),
) -> SecureReadResult  // pcm + per-sector outcomes; never panics, never zero-fills as "verified"
```

## Testing Strategy
- Unit: digest comparison, majority rule (ties, 2-vs-1, all-different), cache-flush region choice (including near the disc end), status classification table, offset interaction with `plan_read`.
- Fake-transport scenarios: clean range; one sector differs once and recovers; a sector that never agrees (`uncertain`); a sector that always errors (`incomplete`, silence not claimed verified); cancel mid-range keeps partial PCM; a "caching" fake that returns stale data unless flushed, proving the flush is what makes the second read independent.
- Golden file for the Markdown log; JSON validator tests like the capability report.
- Hardware (gated): rip tracks 2 and 4 of the clean disc twice; PCM identical (SHA-256) between runs and equal to the read-test hashes; status `secure`.
- Pending media: scratched disc behaviour and a second drive. Error paths are covered by the fake transport.

## Boundaries
- Always: re-read after a cache flush; log every non-clean sector by LBA; say what "secure" means; keep partial output on cancel or failure.
- Ask first: adding dependencies; changing the log schema after approval; using C2 as an input to decisions; applying a database offset by default; changing default retry limits; adding SCSI opcodes.
- Never: label anything "verified" or "accurate" from a database or from repeat reads alone; zero-fill or interpolate without listing it as unreadable; apply DSP or de-emphasis; require admin; use the network in this module.

## Success Criteria
1. `discovery rip` writes a track's PCM and a valid JSON + Markdown rip log; repeat runs on the clean disc give identical SHA-256.
2. Every sector in the log has a stated outcome; counts add up to the track length.
3. All fake-transport scenarios above pass, including the stale-cache fake (without the flush that test must fail, to prove it is meaningful).
4. A track with a never-agreeing or unreadable sector is `uncertain` / `incomplete`, never `secure`, and lists the LBAs.
5. Cancel gives exit 130 with partial PCM and a log marked partial.
6. Offset default is none; any applied offset is recorded as unvalidated unless a measurement says otherwise.
7. Lint, format, workspace tests and hardware suite pass; no new dependencies.

## Open Questions (need the user)
1. **Retry defaults:** 2 flush-separated matching reads to accept, up to 8 attempts per questionable sector, chunk of 26 sectors. Acceptable, or a stricter default (for example 3 matching reads)?
2. **Whole disc:** one track per command in this first version, or also `--all` into a folder?
3. **Offset default:** apply no offset (my recommendation, because it is unvalidated) or apply the database +6 and log it as unvalidated?
4. **Inconsistent sectors:** keep the most frequent value in the PCM (my recommendation, flagged in the log) or write silence as for unreadable ones?

## Decisions and changes after approval
- **`--all` (2026-11-03, user):** the first version ripped one track per command; the user then asked for `--all`. `rip --all` probes the disc once, skips data tracks (named in the summary), and before reading anything checks that the disc has audio, that no track's output exists (without `--overwrite`) and that any `--offset` is reachable for every track. It then rips the audio tracks in order, each with its own PCM and log. A track that is `uncertain` or `incomplete` does not stop the others; a cancel (130) or a failure to write output (3) does, and the tracks not started are listed. The exit code is the worst of: 130, 3, 1, else 0. There is no combined disc log yet.
- **Unconfirmed outcome:** a sector read once successfully and failing on every other read is `unconfirmed`, not `inconsistent` or `verified`. It makes the track `incomplete`.
- **Read range in the log:** the log records the raw sectors read (`settings.read_first_lba`, `read_sectors`), which is one sector longer than the track when an offset is applied.
