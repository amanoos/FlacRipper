# Spec: Secure CD-to-FLAC Ripper — Capability Map & Shared Conventions

Source: `docs/Secure_CD_to_FLAC_Ripper_PRD.md` (v0.1). This file is the index. Each module has its own `SPEC-<module-id>.md`.
Status: **Draft — awaiting human approval of the five Deliverable A module specs.**

## Objective
Build a Windows audiophile CD-to-FLAC ripper in Rust. Work is staged: **Deliverable A** (Optical Drive Capability Discovery Utility) is built and run on the reference HP HLDS DVDROM DUD1N *before* Deliverable B (the full ripper) is specified in detail. Guiding principle (PRD App. B): safe defaults, visible uncertainty, never claim more certainty than the evidence supports.

Every capability result carries an **evidence state**: `Confirmed` (demonstrated by a test) · `Advertised` (drive reports it) · `Database` (third-party reference) · `Disproven` · `Unknown` / `NotTested`. These are never interchangeable.

## Approved Capability Map

| Module id | Responsibility | Depends on | Spec |
|---|---|---|---|
| `mmc-transport` | SPTI wrapper, read-only command allowlist, timeouts, cancellation, sense data | — | `SPEC-mmc-transport.md` |
| `drive-discovery` | Enumerate drives, INQUIRY vs Windows driver info, GET CONFIGURATION, TOC, CD-Text | mmc-transport | `SPEC-drive-discovery.md` |
| `cd-extraction` | Raw CDDA reads → PCM, boundaries, offset convention, checksums | mmc-transport | `SPEC-cd-extraction.md` |
| `drive-characterization` | Offset lookup, cache / C2 / Accurate Stream tests, repeat-read compare, versioned JSON + human report | drive-discovery, cd-extraction | `SPEC-drive-characterization.md` |
| `discovery-app` | Standalone **CLI** utility (`probe`, `read-test`, `report`) | drive-characterization | `SPEC-discovery-app.md` |
| `flac-encoding` | PCM→FLAC, tags, integrity check, atomic writes | — | *deferred* |
| `secure-rip` | Cache-aware overlapped reads, retries, status classification | cd-extraction, drive-characterization | *deferred* |
| `metadata` | MusicBrainz, Cover Art Archive, CD-Text fallback | — | *deferred* |
| `verification` | AccurateRip, later CTDB, result states | cd-extraction | *deferred* |
| `app-core` | Job orchestration, SQLite profiles/history, logs, CUE | engine modules | *deferred* |
| `desktop-ui` | WebUI Desktop / WebView2 host + TypeScript frontend | app-core | *deferred* |
| `audio-dsp` | Gain, equaliser filters, peak, dither; pure computation (added 2026-12-27) | — | `SPEC-enhanced-flac.md` |
| `enhance` | Processed copy of a ripped disc: sound profiles, export, record (added 2026-12-27) | audio-dsp, flac-encoding | `SPEC-enhanced-flac.md` |

**Build order:** `mmc-transport` → (`drive-discovery` ∥ `cd-extraction`) → `drive-characterization` → `discovery-app` → **GATE: review real DUD1N report (PRD §17)** → `flac-encoding`, `metadata`, `verification` → `secure-rip` → `app-core` → `desktop-ui`.

Deferred modules are specced only after the gate; FLAC encoder choice (libFLAC FFI vs alternatives) is decided then.

## Tech Stack (Deliverable A)
Stable Rust, Windows 10/11 x64 only. Crates (versions pinned at Milestone 0, verified current at that time): `windows` (Win32 FFI, SPTI/SetupAPI), `serde` + `serde_json`, `thiserror`, `tracing` + `tracing-subscriber`, `clap` (CLI), `crc32fast` / `sha2` (checksums). No async runtime in A — device I/O is blocking with timeouts, run on worker threads, cancelled via an atomic flag. Tokio arrives with `app-core`.

## Commands
```
Build:        cargo build --workspace
Test (CI):    cargo test --workspace
Lint:         cargo clippy --workspace --all-targets -- -D warnings
Format:       cargo fmt --all -- --check
Hardware:     cargo test --workspace --features hardware -- --ignored --test-threads=1
Run utility:  cargo run -p discovery-app -- probe
              cargo run -p discovery-app -- read-test --drive E: --track 1 --repeat 3
              cargo run -p discovery-app -- report --drive E: --out reports/
```
Hardware tests require a drive and disc, are `#[ignore]` + feature-gated, and never run in ordinary CI.

## Project Structure
```
Cargo.toml                workspace
crates/
  mmc-transport/          SPTI, CDB builders, sense decoding, allowlist
  drive-discovery/        enumeration, INQUIRY, driver info, features, TOC, CD-Text
  cd-extraction/          CDDA reads, PCM, offset convention, checksums
  drive-characterization/ offset lookup, cache/C2/AS tests, report model + writers
  discovery-app/          CLI binary
  (later: flac-encoding, secure-rip, metadata, verification, app-core)
tests/fixtures/           captured byte fixtures (INQUIRY, TOC, sense, sectors)
docs/                     PRD, drive-capability-report-schema.md, offset-convention.md
reports/                  generated reports (git-ignored)
```

## Code Style
Idiomatic Rust, `rustfmt` defaults, no `unsafe` outside `mmc-transport` (and each `unsafe` block carries a `// SAFETY:` comment). Errors are typed and carry context; evidence states are explicit enums, never `bool`.

```rust
/// Result of a capability probe. Never collapse Unknown into false.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence { Confirmed, Advertised, Database, Disproven, Unknown, NotTested }

pub fn parse_inquiry(data: &[u8]) -> Result<Inquiry, ParseError> {
    if data.len() < 36 {
        return Err(ParseError::Truncated { need: 36, got: data.len() });
    }
    Ok(Inquiry {
        vendor: ascii_trim(&data[8..16]),
        product: ascii_trim(&data[16..32]),
        revision: ascii_trim(&data[32..36]),
    })
}
```
Conventions: `snake_case` fns, `PascalCase` types, units in names (`offset_samples`, `lba`, `timeout_ms`); parsers are pure functions over `&[u8]` so they test from fixtures.

## Testing Strategy
- **Unit (CI):** every CDB builder and parser (INQUIRY, GET CONFIGURATION, READ TOC/PMA/ATIP/CD-Text, sense data), offset math, sector assembly, checksum, JSON schema round-trip — against byte fixtures in `tests/fixtures/`.
- **Fake transport (CI):** `mmc-transport` exposes a `Transport` trait; higher crates are tested with a scripted fake (incl. injected errors, timeouts, inconsistent repeat reads, cached-read behavior).
- **Hardware (manual, gated):** per-module integration tests on the DUD1N with a known-good clean CD; results recorded in the report, not asserted as universal truths.
- **Coverage:** ≥80% line coverage on parsing/logic crates; `unsafe` paths covered by hardware tests plus fake-transport contract tests.
- Bug fixes start with a failing test.

## Boundaries
- **Always:** keep the tool read-only (allowlist); bounded timeouts + cancellation on every device command; record sense data on failures; label every claim with an evidence state and its source; run fmt/clippy/tests before commit; commit the spec.
- **Ask first:** adding a dependency; changing the report JSON schema (versioned); adding any SCSI opcode to the allowlist; anything requiring administrator privileges; network access (lookups are optional and off by default; the owner approved on 2026-11-07 that the window sends its one MusicBrainz disc lookup by itself when a disc is loaded, while the cover lookup stays confirmed per request); eject/load-tray commands (the owner approved the window's Eject button on 2026-11-07: it opens the tray through Windows' own call, not through the allowlist; closing the tray is not done).
- **Never:** issue write, format, firmware, or erase commands; mark an offset/C2/cache/Accurate Stream result as validated from a database or advertisement alone; treat `10.0.26100.9711` as firmware without INQUIRY evidence; apply DSP to PCM; commit secrets or personal disc data without review; claim "verified" from successful encoding.

## Success Criteria (Deliverable A — PRD §9, restated testably)
1. `probe` detects the HP HLDS DVDROM DUD1N.
2. Report shows SCSI INQUIRY revision and Windows driver version as separate fields.
3. TOC of a standard audio CD displayed and written to the report.
4. At least one audio track extracted to raw PCM with CRC/SHA-256.
5. Repeat reads compared; mismatches reported by LBA.
6. Read errors reported with SCSI sense key/ASC/ASCQ.
7. Offset shown as candidate with source + confidence, `validated_for_physical_drive: false` unless measured.
8. C2, caching, Accurate Stream each reported Confirmed / Disproven / Unknown with evidence.
9. Valid JSON (matches versioned schema) + human-readable Markdown report exported.
10. Fails safely: no drive, no disc, unreadable disc, unsupported command, user cancel → clear message, nonzero exit code, partial report preserved.

## Decisions (from review)
1. **Privileges:** run as a normal user by default. Milestone 0 verifies read-only SPTI works without admin; if it doesn't, document it and ask before requiring elevation.
2. **Offset lookup:** bundled, dated, versioned snapshot of AccurateRip drive offsets (works offline; report records snapshot date), plus optional online refresh via `--online-lookups`. Snapshot data is `Database` evidence, never validated.
3. **Report location:** default `reports/` next to the exe (overridable with `--out`).
4. **Driver version:** Windows 11 reports `10.0.26100.9711` as the driver version. This confirms the PRD's value is the Windows driver, not firmware. The drive's firmware revision still comes only from SCSI INQUIRY. Read via `DEVPKEY_Device_DriverVersion` (confirm at M0).
5. **Test media:** only a clean CD is available. Scratched-disc recovery tests and second-drive comparison are "pending media".

## Open Questions
- Where does the snapshot come from and how is it refreshed/licensed? AccurateRip's page has no documented API; confirm terms and format at M0 before bundling.
- Items 1 and 3 were answered "yes" to a choice question; I've read them as above. Correct me if not.
