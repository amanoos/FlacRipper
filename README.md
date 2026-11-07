# FlacRipper

A secure CD-to-FLAC ripper for Windows, written in Rust. It reads audio CDs through the drive's own SCSI interface (Windows SPTI), reads every sector at least twice with the drive's cache flushed between the reads, encodes to FLAC, decodes the file back to prove it holds exactly what was read, and writes a log that says what was and was not checked. It is a personal, non-commercial project built for one reference drive.

Status: working end to end on the reference drive (HP HLDS DVDROM DUD1N, firmware MDM2, Windows 11). Every module has been reviewed against its spec, with the gaps each review accepted; what was and was not shown on real hardware is recorded per module in `docs/acceptance-*.md`.

## What it does

- **Reads securely.** Two flush-separated matching reads per sector, up to 8 reads for a questionable one; a sector that never agrees is reported, never papered over. Statuses are `secure`, `uncertain`, `incomplete`, and they are about the read, not about the audio.
- **Writes FLAC** with tags, an optional front cover, an optional CUE sheet and an ISRC/catalogue number when the disc carries them. Every file is decoded again and compared before it is kept.
- **Says only what it knows.** Every fact in a log carries its evidence state and its source. Nothing is called "verified" or "accurate" from encoding, repeat reads or a database alone. A match in the CUETools or AccurateRip database is shown as a database match at a named offset, nothing more.
- **Stays read-only toward the drive.** The transport has an opcode allowlist: no write, erase, format, eject or firmware command can even be built. It runs as a normal user (no administrator rights).
- **Keeps the network opt-in.** Nothing touches the network unless you ask, each request is announced first, and the only identification sent is the program's name and this project's web page (MusicBrainz and the Cover Art Archive need no account or key). A contact you enter yourself replaces that, and is never written to a log, a summary or an output folder.

## Two ways to use it

- `discovery`, the command-line tool: `probe`, `report`, `rip`, `auto` (one command for a whole disc), `cue`, `eta`, and checks for metadata, covers, sub-channel scans and database answers. Start with `discovery auto --drive G: --dry-run`, which reads only the table of contents and prints the plan.
- `flacripper`, a small desktop window (WebView2) that runs the same `auto` workflow, with live progress and a remaining-time estimate. Its page holds no ripping or status logic; everything it shows comes from the engine in fixed words.

## Build and test

Needs Rust (the stable toolchain pinned in `rust-toolchain.toml`) and, for the desktop window's page, Node.

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The desktop app:

```
npm --prefix frontend install
npm --prefix frontend run build
npm --prefix frontend test
cargo build --release -p desktop -p discovery-app
```

Tests that need a real drive and disc are `#[ignore]` and feature-gated; they never run in ordinary builds:

```
cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1
```

`scripts/package.ps1` builds a portable zip of both executables.

## Where things are

- `docs/Secure_CD_to_FLAC_Ripper_PRD.md`: the product requirements.
- `SPEC.md` and `SPEC-<module>.md`: the capability map and one spec per module.
- `tasks/todo.md`: the task list and the checkpoints, with what was accepted as not demonstrated.
- `docs/acceptance-<module>.md`: what was run, on what, and what was not shown.
- `docs/prd-17-decisions.md`: what the evidence says about the PRD's open drive questions (offset, cache, C2, Accurate Stream, and so on).
- `docs/rip-log-schema.md`, `docs/drive-capability-report-schema.md`, `docs/disc-summary-schema.md`, `docs/ipc-protocol.md`: the formats.
- `crates/`: one crate per module. `unsafe` appears only in `mmc-transport`.

## Limits worth knowing

- One reference drive. The validated read offset (+6) is recorded for that unit only, and it cannot be applied to a disc's last track because the drive cannot read into the lead-out.
- AccurateRip lookups are not built and will not be until AccurateRip's permission is in hand. CTDB and MusicBrainz are used on request, for personal use.
- Cache behaviour, C2 reliability and Accurate Stream are recorded as unknown, not as absent.

## License

MIT. See `LICENSE`.
