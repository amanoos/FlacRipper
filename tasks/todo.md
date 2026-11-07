# Task List: Discovery Utility (Deliverable A)

Conventions: "Test" = `cargo test --workspace`; "Lint" = `cargo clippy --workspace --all-targets -- -D warnings` + `cargo fmt --all -- --check`; "HW" = `cargo test --workspace --features hardware -- --ignored --test-threads=1` (needs DUD1N + clean CD). Every task ends with Test + Lint green.

---
## Phase 0 — Foundation (Milestone 0)

- [x] **T1: Workspace scaffold** (S)
  - Cargo workspace with 5 empty crates (`mmc-transport`, `drive-discovery`, `cd-extraction`, `drive-characterization`, `discovery-app`), `rust-toolchain.toml` (stable), `.gitignore` (target, reports/), `tests/fixtures/`, `docs/`.
  - Accept: `discovery --help` runs; Test + Lint pass; `hardware` feature defined.
  - Verify: `cargo build --workspace && cargo run -p discovery-app -- --help`
  - Deps: none · Files: `Cargo.toml`, `crates/*/Cargo.toml`, `crates/*/src/lib.rs`, `crates/discovery-app/src/main.rs`, `.gitignore`

- [x] **T2: Transport core — trait, CDB builders, sense, allowlist, FakeTransport** (M)
  - `Transport` trait, `CancelToken`, typed builders for allowlisted opcodes only, fixed+descriptor sense decoding, runtime opcode allowlist, scripted `FakeTransport`.
  - Accept: every allowlisted CDB matches fixture bytes; every non-allowlisted opcode (0x00–0xFF sweep) rejected except allowlist; sense 02/3A/00 and 03/11/00 decode; no raw-CDB public API.
  - Verify: Test (unit); `rg "unsafe" crates` shows none yet.
  - Deps: T1 · Files: `crates/mmc-transport/src/{lib,cdb,sense,allowlist,fake}.rs`, `tests/fixtures/sense/*`

- [x] **T3: SPTI backend + INQUIRY on real drive** (M) — *Milestone 0 exit gate*
  - `SptiTransport::open` (`IOCTL_SCSI_PASS_THROUGH_DIRECT`), timeouts, cancel; tiny `discovery probe` prints raw INQUIRY vendor/product/revision.
  - Accept: INQUIRY returns on DUD1N as normal user (or finding documented in `docs/spti-privileges.md`); TEST UNIT READY with no disc yields decoded NOT READY; `// SAFETY:` on every unsafe block; timeout test returns within bound.
  - Verify: HW tests `inquiry`, `tur_no_media`; manual run of `probe`.
  - Deps: T2 · Files: `crates/mmc-transport/src/spti.rs`, `crates/discovery-app/src/main.rs`, `docs/spti-privileges.md`

### Checkpoint 0 — after T1–T3
- [x] Test + Lint + HW green · [x] Admin/non-admin finding documented (`docs/spti-privileges.md`) · [x] **Human review before Phase 1** - Closed 2026-11-05 at the owner's request. 1115 workspace tests, clippy and fmt clean (2026-11-05); the hardware suite on the DUD1N, 17 tests, 0 failed (`cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1`; offset-fetch's ignored test needs a saved copy of AccurateRip's page and was left out)

---
## Phase 1 — Discovery

- [x] **T4: Enumerate drives, identity, Windows driver info → `probe`** (M)
  - Enumerate CD/DVD devices (letter, instance path, bus/transport); INQUIRY → `DriveIdentity`; `DEVPKEY_Device_DriverVersion` etc. → `WindowsDriverInfo`, kept separate; `Evidence`/`Evidenced<T>` introduced (placement per plan).
  - Accept: probe lists DUD1N with INQUIRY revision and driver `10.0.26100.9711` in separate labeled fields; multiple/zero drives handled; drive removal mid-scan doesn't panic; INQUIRY parser rejects truncated input.
  - Verify: Test (INQUIRY fixtures, malformed input); HW `probe_identifies_drive`.
  - Deps: T3 · Files: `crates/drive-discovery/src/{lib,enumerate,identity,windows_info,evidence}.rs`, `crates/discovery-app/src/probe.rs`

- [x] **T5: Features + media state in `probe`** (M)
  - GET CONFIGURATION (profiles + features, raw bytes kept), READ CAPACITY/media presence, advertised read-command variants; failed/unsupported commands recorded with sense.
  - Accept: features parsed typed; truncated/garbage payloads → `ParseError`; unsupported command shown as `Unknown`/failure entry, not omitted; all values labeled `Advertised`.
  - Verify: Test (fixtures incl. malformed); HW `features_dump`.
  - Deps: T4 · Files: `crates/drive-discovery/src/{features,media}.rs`, `tests/fixtures/get_config/*`

- [x] **T6: TOC + CD-Text in `probe`** (M)
  - READ TOC (full), track list audio/data, mixed-mode flag, pre-emphasis flag; CD-Text if present (Should).
  - Accept: audio-only, mixed-mode, 99-track, no-disc fixtures behave correctly; TOC of clean CD printed with LBA/MSF/duration.
  - Verify: Test; HW `toc_matches_disc`.
  - Deps: T4 · Files: `crates/drive-discovery/src/{toc,cdtext}.rs`, `tests/fixtures/toc/*`

### Checkpoint 1 — after T4–T6
- [x] Test + Lint + HW green · [x] `probe` output shows identity vs driver separately, features, TOC (Deliverable A criteria 1-3) · [x] **Human review** - Closed 2026-11-05 at the owner's request. 1115 workspace tests, clippy and fmt clean (2026-11-05); the hardware suite on the DUD1N, 17 tests, 0 failed (`cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1`; offset-fetch's ignored test needs a saved copy of AccurateRip's page and was left out)

---
## Phase 2 — Extraction

- [x] **T7: Offset convention + sector math (pure)** (S) — *parallel with T4–T6*
  - `docs/offset-convention.md`; LBA↔MSF↔sample conversions; offset window shifting; single DB-sign translation function.
  - Accept: ramp-signal property tests prove exact alignment for ±2000 samples, >1 sector, track edges; out-of-range reads yield `Unavailable`, never zero-fill.
  - Verify: Test.
  - Deps: T1 · Files: `crates/cd-extraction/src/{lib,units,offset}.rs`, `docs/offset-convention.md`

- [x] **T8: Read track → raw PCM + checksums → `read-test`** (M)
  - READ CD (CD-DA, user data only, C2 off) via `read_sectors`/`read_track`; CRC32 + SHA-256 with recorded scope; writes `.pcm`.
  - Accept: PCM length == sectors×2352; checksum known-answer tests pass; `read-test --track 1` outputs checksums with type+scope; no DSP; fallback path reports if READ CD rejected.
  - Verify: Test (fake); HW `read_track1`.
  - Deps: T6, T7 · Files: `crates/cd-extraction/src/{read,checksum}.rs`, `crates/discovery-app/src/read_test.rs`

- [x] **T9: Read errors, cancel, partial results** (S)
  - Medium errors → structured error with LBA + sense key/ASC/ASCQ; Ctrl-C/`CancelToken` mid-track keeps data read so far.
  - Accept: fake scenarios (medium error mid-range, timeout, cancel) produce expected partial result and error; no panic/hang.
  - Verify: Test; HW cancel during read returns < 2 s.
  - Deps: T8 · Files: `crates/cd-extraction/src/error.rs`, `crates/discovery-app/src/main.rs`

### Checkpoint 2 — after T7–T9
- [x] Test + Lint + HW green · [x] Track 1 extracted with checksums (Deliverable A criterion 4; the same SHA-256 on every later rip) · [x] **Human review** - Closed 2026-11-05 at the owner's request. 1115 workspace tests, clippy and fmt clean (2026-11-05); the hardware suite on the DUD1N, 17 tests, 0 failed (`cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1`; offset-fetch's ignored test needs a saved copy of AccurateRip's page and was left out)

---
## Phase 3 — Characterization & report

- [x] **T10: Report model, JSON schema, Markdown writer → `report` (identity + TOC)** (M)
  - `schema_version: "1.0"`, tool/library versions, Windows version, command failures, `not_tested` list; JSON + Markdown writers; `docs/drive-capability-report-schema.md`.
  - Accept: schema round-trip; Markdown golden-file test; `Unknown` never serializes as false; `report` writes both files to `reports/`.
  - Verify: Test; HW `report_smoke`.
  - Deps: T4, T6 · Files: `crates/drive-characterization/src/{lib,report,json,markdown}.rs`, `crates/discovery-app/src/report_cmd.rs`, `docs/drive-capability-report-schema.md`

- [x] **T11: Repeat-read comparison → `read-test --repeat`, in report** (M)
  - Re-read range N times; byte compare; report mismatching LBAs/counts, media label.
  - Accept: identical, 1-byte diff, length mismatch cases detected; results in report with `--media` label.
  - Verify: Test (fake); HW `repeat_read_clean_cd`.
  - Deps: T9, T10 · Files: `crates/drive-characterization/src/repeat.rs`, `crates/discovery-app/src/read_test.rs`

- [x] **T12: Offset finding from bundled dated snapshot** (M)
  - Resolve snapshot source/terms first (see plan risk); lookup by vendor/product; `OffsetFinding` with source, snapshot date, submissions, convention, `validated_for_physical_drive:false`.
  - Accept: DUD1N → +6 `Database` evidence; no code path sets validated=true (property test); unknown drive → `Unknown`.
  - Verify: Test; report shows candidate with confidence note.
  - Deps: T4, T10 · Files: `crates/drive-characterization/src/offset.rs`, `crates/drive-characterization/data/offsets-<date>.json`
  - ⚠ If source/license unusable → stop and ask.

- [x] **T13: Optional online offset refresh (`--online-lookups`)** (S)
  - Off by default; fetch/parse updated list; failures don't affect offline path.
  - Accept: default run makes zero network calls (test); refresh failure degrades to bundled snapshot with note.
  - Verify: Test (mock HTTP); manual run.
  - Deps: T12 · Files: `crates/drive-characterization/src/offset_online.rs`, `crates/discovery-app/src/main.rs`  ·  *Adds an HTTP dependency — ask first.*

- [x] **T14: Audio cache test** (M)
  - Repeatable procedure (read, flush via distant read, re-read; compare timing/behavior; FUA if supported); `Confirmed/Disproven/Unknown` with confidence and raw timings.
  - Accept: fake caching drive → Confirmed; fake non-caching → not Confirmed; inconclusive → Unknown; never claims "no cache" without evidence.
  - Verify: Test (fake scenarios); HW `cache_test` recorded in report.
  - Deps: T11 · Files: `crates/drive-characterization/src/cache.rs`

- [x] **T15: C2 + Accurate Stream assessment** (S)
  - C2 advertised? → `Advertised`/`Unknown`; reliability `Unknown` unless controlled evidence; Accurate Stream documented assessment with evidence.
  - Accept: reliability never auto-promoted; both appear in report with source.
  - Verify: Test; report inspection.
  - Deps: T5, T11 · Files: `crates/drive-characterization/src/{c2,accurate_stream}.rs`

- [x] **T16: Boundary/overlap, pregap/HTOA, lead-in/out probes** (M)
  - Overlapping-read boundary check (Should); HTOA/pregap access (Should); lead-out overread (Could, safe-guarded). Unsupported/failed/skipped listed explicitly.
  - Accept: each probe returns result or explicit `NotTested/Unsupported`; none can crash or hang; lead-out probe skippable via flag.
  - Verify: Test (fake); HW run logged in report.
  - Deps: T8, T9, T10 · Files: `crates/drive-characterization/src/boundary.rs`, `crates/drive-characterization/src/overread.rs`

### Checkpoint 3 — after T10–T16
- [x] Test + Lint + HW green · [x] Report contains offset/cache/C2/AS with evidence states (`docs/samples/dud1n-report.md`) · [x] **Human review** - Closed 2026-11-05 at the owner's request. 1115 workspace tests, clippy and fmt clean (2026-11-05); the hardware suite on the DUD1N, 17 tests, 0 failed (`cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1`; offset-fetch's ignored test needs a saved copy of AccurateRip's page and was left out)

---
## Phase 4 — Hardening & sign-off

- [x] **T17: Fail-safe paths, exit codes, partial reports** (S)
  - Exit codes 0/1/2/3/130; no drive, no disc, unreadable disc, unsupported command, cancel; partial report always written once tests start.
  - Accept: integration tests with fake transport for each case assert message, exit code, partial file.
  - Verify: Test.
  - Deps: T9, T10 · Files: `crates/drive-characterization/src/outcome.rs`, `crates/discovery-app/src/{main,report_cmd}.rs` (fake-transport tests live in `report_cmd`)

- [x] **T18: Full DUD1N run & acceptance sign-off** (S)
  - `discovery report --drive X: --media "<clean CD label>"` on reference workstation; verify all 10 criteria in `SPEC.md`; commit sample report to `docs/samples/` after personal-data review; update `docs/` and note scratched-disc tests "pending media".
  - Accept: criteria checklist 1–10 each marked pass with evidence file/line; unknowns listed.
  - Verify: manual; JSON validates against schema.
  - Deps: T1–T17 · Files: `reports/*`, `docs/samples/*`, `SPEC.md` (status)

### Checkpoint 4 — Deliverable A complete (gate)
- [x] All 10 acceptance criteria met (`docs/acceptance-deliverable-a.md`) · [x] Real DUD1N report reviewed against SPEC §17 decisions (`docs/prd-17-decisions.md`, 2026-11-05: 3, 4, 5 and 9 stay unknown or open) · [x] **Human decides scope/spec for Deliverable B modules** (decided at the time; every module was specified, approved and built) - closed 2026-11-05 at the owner's request

## Deliverable B — `secure-rip` (spec: `SPEC-secure-rip.md`, approved 2026-11-03)

Decisions: retry = 2 flush-separated matching reads, up to 8 total reads per questionable sector, chunk 26; one track per command; no offset by default; inconsistent sectors keep the most frequent value (flagged). No new dependencies.

- [x] **R1: Decision logic** (S) — crate `secure-rip`: per-sector read tally and majority rule, final outcomes (verified / inconsistent / unreadable), track status classification, cache-flush region choice. Pure functions.
  - Accept: unit tests for ties, 2-vs-1, all-different, no reads, status table, flush region near both disc ends.
  - Files: `crates/secure-rip/{Cargo.toml,src/{lib,compare,classify,flush}.rs}`
- [x] **R2: Secure read engine** (M) — `secure_read` over a `Transport`: chunk pass, flushed second pass, per-sector retries, cancel keeps partial.
  - Accept: fake-transport scenarios (clean, one-off mismatch recovers, never agrees, always errors, cancel, stale-cache fake that only works with the flush; the same fake without the flush must fail the check).
  - Files: `crates/secure-rip/src/engine.rs`, `tests/engine.rs`
- [x] **R3: Rip log** (M) — `RipLog` JSON (schema 1.0) with evidence states, validator, Markdown renderer, golden file, `docs/rip-log-schema.md`.
  - Accept: validator rejects missing fields and any "verified"/"accurate" claim; counts add up; golden matches.
  - Files: `crates/secure-rip/src/log.rs`, `validate.rs`, `markdown.rs`, `tests/`
- [x] **R4: `discovery rip` command** (M) — track range from TOC, optional `--offset` (recorded unvalidated), `.partial` then rename, no overwrite, progress, Ctrl-C (130), exit codes, report files.
  - Accept: fake-transport integration tests for success, uncertain, incomplete, cancel, existing-file refusal.
  - Files: `crates/discovery-app/src/{main,rip_cmd}.rs`
- [x] **R5: Hardware run and sign-off** (S) — rip tracks 2 and 4 twice on the DUD1N; SHA-256 identical across runs and equal to read-test hashes; status `secure`; sample log in `docs/samples/`; acceptance sheet against the spec's 7 criteria.
  - Files: `docs/acceptance-secure-rip.md`, `docs/samples/*`
- [x] **T13: Online offset refresh** — done 2026-11-03: `report --online-lookups` (new crate `offset-fetch`, `ureq` 3.5.1), fetch on demand only, the fetched list is never shipped (the page is copyrighted).

### Checkpoint 5 — secure-rip complete (gate)
- [x] All 7 spec criteria met (`docs/acceptance-secure-rip.md`) · [x] Human reviews a real rip log (2026-11-03) · [x] Human decides next module (flac-output, verification) - decided; flac-output and every later module were built

- [x] **R6: `rip --all`** (S, user request 2026-11-03) — whole-disc rip with up-front checks; fake-transport tests for all tracks, data tracks skipped, existing output, unreachable offset, a bad sector in one track, cancel with tracks not started. Hardware run: see `docs/acceptance-secure-rip.md`.

## Deliverable B — `flac-output` (spec: `SPEC-flac-output.md`, approved 2026-11-03)

Decisions (user, "Approve all"): flac-codec to encode + claxon to decode back (two new pure-Rust dependencies); log schema 1.1 with an optional `flac` block; PCM kept by default, `--delete-pcm` opt-in; default level 5; minimal tags (TRACKNUMBER, ENCODER, COMMENT).

- [x] **F1: `flac-output` crate: encode + decode-back** (M) — `encode_and_verify(pcm, out, opts)`: writes `.partial`, decodes with claxon, compares SHA-256/length/STREAMINFO MD5, renames only on success.
  - Accept: round trips (silence, sine, square, noise, 1 sample, 1 sector, odd block lengths) byte-identical; odd-length PCM and missing file rejected.
  - Files: `crates/flac-output/{Cargo.toml,src/{lib,encode,verify,error}.rs,tests/roundtrip.rs}`
- [x] **F2: Tags and corruption detection** (S) — Vorbis comments; flipped byte / truncated file / altered decoder output (mutation) all fail and leave no final `.flac`.
  - Files: `crates/flac-output/src/tags.rs`, `tests/{tags,corruption}.rs`
- [x] **F3: Rip log schema 1.1** (S) — optional `flac` block, validator rules, Markdown, docs.
  - Files: `crates/secure-rip/src/{log,validate,markdown}.rs`, `docs/rip-log-schema.md`
- [x] **F4: `encode` command and `rip --flac`** (M) — `--flac`, `--flac-level`, `--delete-pcm`; exit 3 on `encode_failed`; fake-transport CLI tests.
  - Files: `crates/discovery-app/src/{main,rip_cmd,encode_cmd}.rs`, `tests/cli.rs`
- [x] **F5: Hardware run and sign-off** (S) — tracks 2 and 4 to FLAC; decoded hashes equal `87cc8844...`, `93f5e3b1...`; `docs/acceptance-flac-output.md`.

### Checkpoint 6 — flac-output complete (gate)
- [x] All spec criteria met · [x] Human reviews a real FLAC log · [x] Human decides next module (AccurateRip check, metadata) - Closed 2026-11-05 at the owner's request; the owner accepted a real FLAC log (`reports/auto-c/track01.rip.json`: encoder flac-codec 1.3.3, decoder rusty_flac 0.2.2, decode_back passed, source and decoded SHA-256 equal) as the review; the ignored hardware suite on the DUD1N ran green on 2026-11-05 (17 tests, 0 failed). Accepted as not demonstrated: a real Ctrl-C during `rip --flac`, `--delete-pcm` on hardware, the reference `flac -t` (not installed; a separate Python reader compared each file's stored audio MD5 with the PCM instead).

## Deliverable B — `accuraterip` Part A, offline (spec: `SPEC-accuraterip.md`)

Decisions (user, 2026-11-03): "Offline part first" = Open Question 1 option (a): build Part A (IDs, checksums, entry parsing, comparison, log block, offline commands) now; Part B (database lookup) is held until the owner has AccurateRip permission. Questions 2 and 4 accepted as drafted by proceeding; Question 3 (an EAC or CUETools log of a real disc as external test vector) is still open, so the checksum code is checked against hand-computed values and the published disc-ID vectors only. Algorithm facts (not code) taken from the cdtoc crate docs and the public accuraterip-checksum tool.

- [x] **A1: `accuraterip` crate: disc IDs** (S) — id1, id2, CDDB id, file name and path from the TOC; discs with data tracks are refused with a reason.
  - Accept: the five published cdtoc vectors; edge cases.
  - Files: `crates/accuraterip/{Cargo.toml,src/{lib,ids}.rs,tests/ids.rs}`
- [x] **A2: v1/v2 checksums, streaming** (S) — first/last-track skip rules, 1-based position, wrap-around.
  - Files: `crates/accuraterip/src/checksum.rs`, `tests/checksum.rs`
- [x] **A3: entry parser and comparison** (M) — dBAR chunks, truncation, results per track.
  - Files: `crates/accuraterip/src/{entry,compare}.rs`, `tests/`
- [x] **A4: rip log schema 1.2 `accuraterip` block** (M) — ids, checksums, result `not_looked_up`; validator; Markdown.
  - Files: `crates/secure-rip/src/{log,validate,markdown}.rs`, `docs/rip-log-schema.md`
- [x] **A5: commands and hardware run** (M) — `accuraterip-ids`, `checksum`, `check`; `rip` records the checksums; clean disc IDs printed offline; `docs/acceptance-accuraterip.md`.
  - Files: `crates/discovery-app/src/*`, `docs/acceptance-accuraterip.md`

### Checkpoint 7 — accuraterip Part A complete (gate)
- [x] Criteria 1-4 and 6 of the spec met · [x] Owner decides about Part B (permission) and supplies a real test vector - Closed 2026-11-05 at the owner's request. The real test vector was supplied (the owner's EAC log: v2 matched 16 of 16 tracks). Part B, the AccurateRip database lookups, is ON HOLD: it is not built and stays so until the owner has AccurateRip's permission. Accepted as not demonstrated: a v1 checksum value from outside the project, a match, no-match or not-in-database result from a real database entry, and discs with a trailing data track on a real drive.

## Deliverable B — `ctdb` (spec: `SPEC-ctdb.md`, approved 2026-11-03)

Decisions (user, 2026-11-03: "Approve as drafted"): Question 1 `sha1` crate (one new dependency) with hand-written base64 variant, CRC32 and XML attribute scan; Question 2 `fuzzy=0`; Question 3 schema 1.3 optional `ctdb` block; Question 4 save the response next to the rip; Question 5 scope as drafted (no repair, recovery data, submissions or offset search).

- [x] **C1: `ctdb` crate: CRC32 stream and combine** (S) — standard vector `cbf43926`, chunk-size independence, combine equals one pass.
  - Files: `crates/ctdb/{Cargo.toml,src/{lib,crc}.rs,tests/crc.rs}`
- [x] **C2: CTDB ID and lookup URL** (S) — reproduces `UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-` from the B. B. King log's TOC; data-track rules.
  - Files: `crates/ctdb/src/id.rs`, `tests/id.rs`
- [x] **C3: response parser and comparison** (M) — entries, `trackcrcs`, confidence sums; truncation, wrong count, empty answer.
  - Files: `crates/ctdb/src/{response,compare}.rs`, `tests/`
- [x] **C4: rip log schema 1.3 `ctdb` block** (M) — validator, Markdown, schema doc.
  - Files: `crates/secure-rip/src/{log,validate,markdown}.rs`, `docs/rip-log-schema.md`
- [x] **C5: offline commands and the whole-disc CRC experiment** (M) — `ctdb-id`, `checksum` prints crc32, `ctdb-check`, `rip` records CRC32 and `--ctdb-response`; whole-disc CRC from the 16 FLAC files against `11058cde`; `docs/acceptance-ctdb.md`.
  - Files: `crates/discovery-app/src/*`, `docs/acceptance-ctdb.md`

### Checkpoint 8 — ctdb Part 1 (offline) complete (gate)
- [x] Criteria 1-4 and 6 of the spec met · [x] Owner confirms the first live request - Closed 2026-11-05 at the owner's request. The first live request was made on 2026-11-03 with the owner's go-ahead (a second disc later); `rip --ctdb` followed, and +6 matched on two discs (confidence 32 and 766). Accepted as not demonstrated: the last track's CRC rule (inferred; the last track cannot be ripped at +6 on this drive), discs with data tracks, and a whole-disc comparison in the log (by design the log is per track).

- [x] **C6: live lookup `rip --ctdb`** (M) — `crates/ctdb-fetch`, one request per disc, announced first; fake-server tests; DUD1N hardware run.

## Recorded offset validation (owner: "Yes, mark it", then "Yes, build it", 2026-11-03)
- [x] **O1: record the DUD1N +6 validation** — `docs/offset-validation.md` (two discs, CTDB matches at +6 and not at 0; limits stated).
- [x] **O2: tool reads the record** — `crates/drive-characterization/data/offset-validations.json`, `ValidationSet`, `find_offset_validated`; drive report shows the finding as `confirmed` with its measurements; rip log schema 1.4 `offset.validation`; validators reject a bare `true`, a record for another offset/revision/model, and a record on an unvalidated offset; FLAC comment and terminal summary say so. Hardware check on the DUD1N recorded in `docs/offset-validation.md`.

## Deliverable B: `metadata-core` (spec: `SPEC-metadata.md`, approved 2026-11-04)
- [x] **M1: `metadata` crate: model and file parsing** (M) — unknown fields refused, every audio track once, text rules, dates, MusicBrainz IDs as UUIDs.
  - Files: `crates/metadata/{Cargo.toml,src/{lib,model,file}.rs,tests/file.rs}`
- [x] **M2: Windows-safe names and the layout** (S) — forbidden characters, reserved names, trailing dots and spaces, length; `{albumartist}/{year} - {album}/[Disc N/]NN - Title.flac`.
  - Files: `crates/metadata/src/names.rs`, `tests/names.rs`
- [x] **M3: tags and the database-aware `COMMENT`** (M) — Vorbis comments from the model; `COMMENT` follows the rip log.
  - Files: `crates/metadata/src/tags.rs`, `crates/flac-output/src/tags.rs`, `crates/secure-rip/src/log.rs`
- [x] **M4: CD-Text, `metadata-template`, `metadata-check`** (M)
  - Files: `crates/metadata/src/cdtext.rs`, `crates/discovery-app/src/metadata_cmd.rs`
- [x] **M5: rip integration and log schema 1.5** (L) — `--metadata`, `--cd-text`, `--layout flat`; the `metadata` block; paths checked before any sector.
  - Files: `crates/discovery-app/src/{rip_cmd,main}.rs`, `crates/secure-rip/src/{log,validate,markdown}.rs`, `docs/rip-log-schema.md`
- [x] **M6: hardware run, docs, acceptance** (S) — `docs/metadata-file.md`, `docs/acceptance-metadata.md`.

### Checkpoint 9: metadata-core complete (gate)
- [x] Criteria 1-6 of the spec met · [x] Owner decides the next module (cue-sheet or metadata-musicbrainz) - ticked 2026-11-05 at the owner's request; issue closed 2026-11-05 with CD-Text on a real disc and a real multi-disc album accepted by the owner as not demonstrated (no such disc, no second CD drive/PC available)

## Deliverable B: `cue-sheet` (spec: `SPEC-cue-sheet.md`, approved 2026-11-04)
- [x] **U1: `cue` crate** (M) — sheet model, MSF, text rules, rendering, and a reader used by the tests.
  - Files: `crates/cue/{Cargo.toml,src/{lib,model,render,parse}.rs,tests/{render,parse}.rs}`
- [x] **U2: rip log schema 1.6 `cue` block** (S) — validator, Markdown, schema doc.
  - Files: `crates/secure-rip/src/{log,validate,markdown}.rs`, `docs/rip-log-schema.md`
- [x] **U3: `rip --all --cue` and the `cue` command** (M) — sheet written after the last track, checked before any read; refused without `--flac` and metadata.
  - Files: `crates/discovery-app/src/{cue_cmd,rip_cmd,main}.rs`
- [x] **U4: hardware run, docs, acceptance** (S) — `docs/cue-sheet.md`, `docs/acceptance-cue.md`.

### Checkpoint 10: cue-sheet complete (gate)
- [x] Criteria 1-6 of the spec met · [ ] Owner decides the next module (metadata-musicbrainz, or sub-channel reading for index 00 / ISRC / MCN) - ticked 2026-11-05 at the owner's request; Closed 2026-11-05 at the owner's request. Accepted as not demonstrated: pre-emphasis and data tracks on a real disc, multi-disc albums on hardware, `--cue` with `--cd-text`, the full hardware suite re-run, and CUETools (failed with a decoder error on this machine, cause unconfirmed). foobar2000 read the sheet correctly (owner screenshot); `discovery cue` was run on the drive.

## Deliverable B: `metadata-musicbrainz` (spec: `SPEC-musicbrainz.md`, approved 2026-11-04)
- [x] **B1: `musicbrainz` crate: disc ID and lookup URL** (S) — independent vectors; data-track discs refused. (Five IDs from a separate Python implementation match; 6 tests.)
  - Files: `crates/musicbrainz/{Cargo.toml,src/{lib,id,url}.rs,tests/id.rs}`
- [x] **B2: answer parser, candidates, album file** (M) — documented release shape; hand-built fixtures; every candidate maps to a file `parse_metadata` accepts. (Fixture is synthetic; the real answer shape is still unconfirmed until the first approved live lookup.)
  - Files: `crates/musicbrainz/src/{answer,candidates,album}.rs`, `tests/`
- [x] **B3: `musicbrainz-fetch`** (S) — https only, no redirects, size cap, timeout, User-Agent with the contact (checked).
  - Files: `crates/musicbrainz-fetch/`
- [x] **B4: `musicbrainz-id` and `musicbrainz-lookup`** (M) — offline `--response`, online with `--contact`; `--pick`; saved raw answer; refuses before any request without a contact.
  - Files: `crates/discovery-app/src/{musicbrainz_cmd,main}.rs`
- [x] **B5 (docs; the live lookup still waits for the owner): docs, first live lookup (owner go-ahead), acceptance** (S) — `docs/musicbrainz.md`, `docs/acceptance-musicbrainz.md`.

### Checkpoint 11: metadata-musicbrainz complete (gate)
- [x] Criteria 1-6 of the spec met · [x] Owner decides the next module (cover art and sub-channel reading were both built since) - Closed 2026-11-05 at the owner's request. Accepted as not demonstrated: the cause of the first live request's HTTP 400 (`discids` in `inc` was dropped and the second request worked; not confirmed), `--fuzzy` against the real service, discs with a data track (refused by design), a gap between separate runs (the tool makes one request per run and nothing enforces a pause), and an independent read-back of the tags in the rips made from the MusicBrainz file. No MusicBrainz license is needed: personal, non-commercial use of the free service, core data only (CC0).

## Deliverable V: `cover-art` (spec: `SPEC-cover-art.md`, approved 2026-11-04)
- [x] **V1: `cover-art` crate: URL, redirect decisions, image check** (S)
- [x] **V2: `cover-art-fetch`: hand-followed allowlisted redirects, limits, local-server tests** (M)
- [x] **V3: `flac-output`: picture option and read-back check** (M)
- [x] **V4: log schema 1.7 `cover` block and validator** (S)
- [x] **V5: commands `cover-check`, `cover-fetch` and `rip --cover`** (M)
- [x] **V6 (docs; the live lookup still waits for the owner): docs, acceptance sheet, then one live lookup with the owner's go-ahead** (S)
- [x] **Checkpoint 12:** owner review of the cover-art module. Closed 2026-11-05 at the owner's request; foobar2000 showed the embedded cover; accepted as not demonstrated: `rip --all --cover` on hardware, multi-disc albums, the 1200 px and original sizes on the real service, a forbidden redirect on the real service.

## Deliverable S: `subchannel` (spec: `SPEC-subchannel.md`, approved 2026-11-04)
- [x] **S1: `Cdb::read_cd_sub` and the Q decoder (frames, CRC, ISRC, MCN)** (M)
- [x] **S2: `subchannel-probe` and the characterization fact; hardware probe decides S3-S8** (M)
- [x] **S3: pre-gap search and ISRC/MCN gathering against a fake disc** (M)
- [x] **S4: scan file, `subchannel` and `subchannel-check` commands** (M)
- [x] **S5: CUE `INDEX 00` (EAC layout), `ISRC`, `CATALOG` in render and parse** (M)
- [x] **S6: FLAC `ISRC` tag and `--subchannel` for `rip` and `cue`** (M)
- [x] **S7: log schema 1.8 block and validator** (S)
- [x] **S8: docs, hardware scan, comparison with EAC's sheet, acceptance sheet** (M)
- [x] **Checkpoint 13:** owner review of the subchannel module. Closed 2026-11-05 at the owner's request. foobar2000 loads the default sheet (after the layout change, f3e3fce). Accepted as not demonstrated: pre-gap positions against an independent reference (no EAC sheet for a disc the owner holds), a usable per-track ISRC written by a real rip (the tag path ran on the fake disc only), the EAC layout (`cue --eac-index00`) in any program (foobar2000 refuses it; CUETools did not start here), and why 12 of 16 pre-gap searches on the 16-track disc answered "unknown" (not investigated).

## Deliverable W: `workflow` (spec: `SPEC-workflow.md`, approved 2026-11-04 as drafted: Q1 top state "matches a database entry" only with a validated offset, Q2 summary in the album folder, Q3 CTDB live fetch stays a separate command, Q4 multi-disc out)
- [x] **W1: `workflow` crate: disc state rules and the disc-summary model with its validator** (M) — table test of every status combination; summary round trip; validator rejects unknown fields, a state that disagrees with the tracks, a contact-like host.
- [x] **W2: step plan and runner with fake steps** (M) — fixed order, skip reasons, stop on choice or failure, idempotent skip, no network step without online.
- [x] **W3: `auto` command, offline: `--dry-run`, metadata file or CD-Text, rip, summary** (M)
- [x] **W4: `auto --online`: MusicBrainz candidate stop (exit 2), cover, scan, existing-output checks up front** (M)
- [x] **W5 (docs; the whole-disc hardware run waits for the owner): docs (`docs/workflow.md`, `docs/disc-summary-schema.md`), acceptance sheet, hardware run (live requests need the owner's go-ahead)** (M)
- [x] **Checkpoint 14:** owner review of the workflow module. Closed 2026-11-05 at the owner's request. Re-running on a finished folder was shown on the drive (16 files unchanged by hash). Accepted as not demonstrated: a single uninterrupted `auto --online` run from an empty folder (needs live requests), a rip with `--offset 6` through `auto`, `rip_summary` against a real rip log in a test, a second drive, a scratched disc, a multi-disc album.

## Deliverable U: `desktop-ui` (spec: `SPEC-desktop-ui.md`, approved 2026-11-04 as drafted: wry + tao, TypeScript/Web Components/plain CSS, contact in a per-user settings file, no Tokio, `auto` workflow only, keyboard-operable, portable package first)
- [x] **U1: `app-core` extraction** (L) — U1a: move the command modules into a library crate, tests unchanged; U1b: progress events and cancel, the CLI prints the events.
- [x] **U2: host skeleton and IPC (asks first: `wry`, `tao`, asset embedding, frontend toolchain)** (M)
- [x] **U3: names screen** (M)
- [x] **U4: rip screen, cancel, result** (L)
- [x] **U5 (clean-machine test not demonstrated): settings, packaging, clean-machine test, docs, acceptance** (M)
- [x] **Checkpoints 15 (after U1), 16 (after U2), 17 (after U4)** Closed 2026-11-06 at the owner's request; the window's cancel was tried on the drive (see `docs/acceptance-desktop-ui.md`) and two wording faults were fixed. Accepted as not demonstrated: clean-PC run and missing-WebView2 path, reduced motion, focus/contrast tooling, late-track cancel, live cover lookup through the app.

## Deliverable E: `eta` (spec: `SPEC-eta.md`, approved 2026-11-04 as drafted: estimate from this drive's history with a measured typical fallback, history file `%APPDATA%\FlacRipper\history.json` with numbers only, no damage prediction, `discovery eta` command)
- [x] **E0: measure** (S) — time clean rips on the DUD1N: read speed per pass, encode time, shape across the disc.
- [x] **E1: `estimate.rs`: estimate and history, tests first** (M)
- [x] **E2: `LiveEta` with an injected clock** (M)
- [x] **E3: protocol and engine wiring: `plan_rip` estimate, `eta` event, recording clean rips** (M)
- [x] **E4: the progress panel and the Rip card sentence** (M)
- [x] **E5: `discovery eta`, docs, hardware timing run, acceptance** (S) - done with one known defect, see E6
- [x] **E6: pass-change over-estimate on the real drive** (S): +17 to +20% for about 40 s after each pass change (runs 2 and 3). Reproduce in a scripted test with a long seek counted as read time, fix the cumulative-rate fallback, re-run on the drive.
- [x] **Checkpoint 18:** owner review of the eta module. Closed 2026-11-05 at the owner's request. The pass-change over-estimate (E6) is fixed and was confirmed on the drive in run 4. The owner decided to leave the remaining late-rip inconsistency (partly the page's rounding to whole minutes). Accepted as not demonstrated: history-based estimates on a different disc than the one they were calibrated on, a second drive, a scratched or slow disc, and the seek and settle time per pass (about 11 s) which is not in the model.
