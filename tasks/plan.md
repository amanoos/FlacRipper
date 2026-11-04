# Implementation Plan: Optical Drive Capability Discovery Utility (Deliverable A)

Spec: `SPEC.md` + `SPEC-mmc-transport.md`, `SPEC-drive-discovery.md`, `SPEC-cd-extraction.md`, `SPEC-drive-characterization.md`, `SPEC-discovery-app.md` (approved).
Task list: `tasks/todo.md` (acceptance criteria, verification, files per task).
Scope: Milestones 0–1 only. Deferred modules (flac-encoding, secure-rip, metadata, verification, app-core, desktop-ui) are planned after the DUD1N report review gate.

## Overview
Build a read-only Rust CLI that identifies the HP HLDS DVDROM DUD1N, queries what it advertises, reads audio sectors, tests behavior (repeat reads, caching, offset), and writes an evidence-labeled JSON + Markdown report. Work is sliced vertically: from Task 4 onward, every task adds a user-visible `discovery` CLI capability end to end (crate logic + CLI output + fixture tests + hardware check) rather than building crate layers in isolation.

## Dependency graph
```
T1 workspace
 └─ T2 transport core (trait, CDB builders, sense, allowlist, FakeTransport)
     └─ T3 SPTI backend + INQUIRY on real drive   ◄── Milestone 0 exit gate
         ├─ T4 enumerate + identity + driver info  → `probe`
         │    ├─ T5 features + media state
         │    └─ T6 TOC + CD-Text
         └─ T7 offset convention + sector math (pure; can run parallel to T4–T6)
              └─ T8 read track → PCM + checksums  (needs T6 for TOC)
                   └─ T9 read errors, cancel, partial results
T10 report model/JSON/MD  (needs T4, T6)
 ├─ T11 repeat-read compare  (needs T9, T10)
 ├─ T12 offset finding: bundled snapshot  (needs T4, T10)
 │    └─ T13 optional online refresh
 ├─ T14 cache test   (needs T11)
 ├─ T15 C2 + Accurate Stream  (needs T5, T11)
 └─ T16 boundary / pregap / HTOA / lead-out probes (needs T8, T9, T10)
T17 fail-safe paths + exit codes  (needs T9, T10)
T18 full DUD1N run, schema doc, criteria sign-off  (needs all)
```
Parallelizable after T3: T7 alongside T4–T6. T12's source/terms research can start any time.

## Architecture decisions
- `Transport` trait + scripted `FakeTransport` shipped from T2 so every later task is testable without hardware; hardware tests are `#[ignore]` + `hardware` feature.
- `unsafe` confined to `mmc-transport`; typed CDB builders only; runtime opcode allowlist (read-only).
- Blocking I/O with timeouts and an atomic `CancelToken`; no async runtime in A.
- `Evidence` enum and `Evidenced<T>{value, evidence, source}` live in `drive-discovery::evidence` from T4 and are re-exported to later crates, avoiding a later move.
- Report schema versioned (`schema_version: "1.0"`), documented in `docs/drive-capability-report-schema.md`.
- Offset sign convention documented once (`docs/offset-convention.md`), translated in a single function.

## Phases
- **Phase 0 – Foundation / M0:** T1–T3. Gate: INQUIRY on DUD1N without admin (or documented).
- **Phase 1 – Discovery:** T4–T6. `probe` shows identity, driver, features, TOC.
- **Phase 2 – Extraction:** T7–T9. `read-test` yields PCM + checksums, robust to errors.
- **Phase 3 – Characterization & report:** T10–T16.
- **Phase 4 – Hardening & sign-off:** T17–T18. Gate: review real report (SPEC §17 decisions).

## Risks and mitigations
| Risk | Impact | Mitigation |
|---|---|---|
| SPTI needs admin on this Windows build | High | T3 tests this first; document and ask before requiring elevation |
| Drive rejects READ CD variants / C2 flags via SPTI | High | T8/T15 record failures as evidence; fall back to alternative read command, never fake success |
| Cache test inconclusive | Med | Report `Unknown` with raw timings; never infer "no cache" from absence |
| Offset snapshot source/licensing unclear | Med | T12 starts with source/terms check; fall back to manual entry + user-supplied file if unusable |
| Only one clean disc | Med | Scratched-disc tests deferred as "pending media"; error paths covered via FakeTransport |
| `windows` crate API churn / SetupAPI complexity for driver version | Low | Isolate in `drive-discovery::windows_info`; fixture-test property parsing |
| Hardware tests untestable in CI | Med | Parsing + fake-transport coverage ≥80%; manual hardware checklist in T18 |

## Findings from hardware
- Overlap test on the DUD1N: 18 and 27 comparisons (overlapping reads, different command boundaries, reads after a seek, at three positions) all agreed. The one earlier re-read mismatch is still unexplained.
- The DUD1N rejects READ CD before LBA 0 (pregap) and at the lead-out start with ILLEGAL REQUEST 21/00 (address out of range). It cannot overread into the lead-out, so with a positive read offset (the database says +6) the last frames of the last track are unreachable on this drive. Relevant to PRD section 17 item 7 and to the secure-rip design.
- Intermittent re-read mismatch: once in roughly 140 cache-test trials on the DUD1N (clean disc), a re-read of the same 52 sectors returned different audio. It was not reproduced in 80 further comparisons. Possible causes include the drive losing sample alignment after a seek (the kind of fault an Accurate Stream drive should not show) or another process touching the drive. The cache test now records the first differing LBA. T16 (boundary and overlap) should look at alignment across command boundaries; this needs attention before the drive is trusted for secure ripping.
- C2: the DUD1N advertises C2 pointers (CD Read feature and mode page 0x2A agree) and a READ CD requesting them returned 24 sectors at 2646 bytes with 0 error bits on the clean disc. That shows C2 data can be requested, not that it is reliable; reliability needs a disc with known read errors.
- The first version of the cache test reported "cache detected, 5 of 5" on the DUD1N. That was a false positive: it compared a re-read against a read that included a full-stroke seek, and the re-reads still took 110-230 ms (disc speed, not buffer speed). T14 changed the method (flush region beside the target, speed-up must be at least 4x and 20 ms). Corrected result: immediate re-read about 110 ms vs about 140 ms after a flush, i.e. no speed-up observed; evidence stays Unknown.
- READ TOC format 5 (CD-Text) takes about 6.4 s on the DUD1N even on a disc without CD-Text; every other command takes milliseconds. `read-test` therefore uses a TOC-only probe (T9). Report the timing in T10.
- Intermittent CD-Text failure: in one of three full report runs READ TOC format 5 failed after about 8 s with an I/O device error (0x8007045D); the other two returned in about 6.4 s. The report recorded the failure and exited 1.
- Re-read mismatch investigation (2026-11-03): 16 full-track passes (tracks 2 and 4, 8 passes each, about 440 000 sectors compared) and 100 more cache-test trials (5 runs of 20) were all identical. The earlier mismatch (about 1 in 140 short-read trials) did not reproduce, so it is neither explained nor ruled out; 100 trials at that rate would only expect about 0.7 events. Deliverable B treats any disagreement as real (see SPEC-secure-rip.md).
- Real Ctrl-C verified end to end (exit code 130, process ends 0.14 s later, partial file checksummed).

## Open questions
- AccurateRip drive-offset list: the page states no licence or terms (its footer is a copyright notice, "All Rights Reserved") and offers no download/API. T12 ships only the reference drive's single entry and supports a user-supplied list (`--offsets-file`). Decision needed from the owner before T13 (online refresh, which also adds an HTTP client dependency) and before bundling the full list.
- Drive serial number (feature 0x0108) arrives inside GET CONFIGURATION raw bytes on the DUD1N. Decided in T10: reports always redact it (zeroed in the feature data and raw bytes, listed under `redactions`), with no option to include it. Do not commit raw dumps made outside the report writer.
- Offset snapshot source and licensing (T12 resolves; may need your decision).
- Whether the DUD1N exposes enough via SPTI to run the cache test meaningfully (T14 resolves empirically).
- T13 (HTTP client dependency): approved by the user 2026-11-03; done as fetch-on-demand, see `docs/offset-convention.md`.

## Review gates
Checkpoints after T3, T6, T9, T16, T18 (see `tasks/todo.md`); human review at each before continuing.

## Deliverable B
- Scope (user, 2026-11-03): secure-read engine only, spec in `SPEC-secure-rip.md` (awaiting approval and four open questions). HTTP dependency approved for T13 (online offset refresh), still to be scheduled. Offset validation stays "pending media". FLAC library decided when the encoding module comes up.
- secure-rip built and signed off 2026-11-03 (R1-R5, `docs/acceptance-secure-rip.md`): tracks 2 and 4 ripped twice on the DUD1N, status secure, SHA-256 identical across runs and equal to the read-test hashes. Real Ctrl-C for `rip` not re-run on hardware. Pending media: scratched disc, second drive, offset validation.
- T13 done 2026-11-03: `report --online-lookups`; first real fetch parsed 4 692 drives, 7 purged, 9 with conflicting rows; DUD1N still +6 (6 submissions, 100%). The real page leaves some rows unclosed, which the synthetic test fixture now reproduces.
- flac-output specced and approved 2026-11-03 (`SPEC-flac-output.md`): flac-codec encodes, rusty_flac decodes back as an independent check (claxon could not read the encoder's output; replaced 2026-11-03); tasks F1-F5 in `tasks/todo.md`. Encoding runs after each track's secure read completes; the decode-back check proves only that the FLAC equals the PCM read, never that the disc matches a pressing.
- ctdb specced and approved 2026-11-03 (`SPEC-ctdb.md`, all five open questions as recommended: `sha1` crate added, hand-written CRC32/base64/XML scan, `fuzzy=0`, schema 1.3 optional `ctdb` block, response saved as `<name>.ctdb.xml`). CTDB TOC ID layout confirmed by experiment against the TOC ID in the B. B. King EAC log (track 2..n starts then lead-out, relative to track 1, 8-digit upper-case hex, zero-padded to 800 characters, SHA-1, base64 with `+`→`.`, `/`→`_`, `=`→`-`). Tasks C1-C5 offline, C6 live lookup (announced to the owner before the first request).
