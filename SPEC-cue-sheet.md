# Spec: `cue-sheet` (Deliverable B, sixth module)

**Depends on:** metadata (album, names), drive-discovery (TOC), secure-rip (rip log), accuraterip (CDDB disc ID) · **PRD:** RIP-045 (Should: "optionally generate a CUE sheet preserving disc track layout"); the PRD's defaults table says "generate by default or offer a simple preference" and its suggested folder shows `Album.cue` beside the tracks · **Status:** built and closed 2026-11-05 (gaps accepted, see `docs/acceptance-cue.md`)

## Objective
Write a CUE sheet that describes the disc's track layout for the FLAC files this tool made, so players and tools such as CUETools can treat the files as the disc: the album and track titles and artists, the track order, the files, and the flags the disc carries (pre-emphasis). It states only what the tool knows. It is not a quality statement: nothing in it says the rip is verified or accurate.

Success looks like: `discovery rip --drive G: --all --flac --metadata album.json --cue` writes `<out>/<Artist>/<Year> - <Album>/<Album>.cue` next to the FLAC files, and the sheet lists every audio track with its file, title, performer and `INDEX 01 00:00:00`; an independent parser reads it back to the same tracks and files.

## What the tool knows, and what it does not (this shapes the sheet)
- **Known:** the table of contents (every track's start sector, audio or data, the lead-out), the track flags in it (pre-emphasis, copy permitted, four-channel), the CD-Text if the disc has any, the album and track metadata (from the metadata module), the file names, and the disc's CDDB ID (the accuraterip crate computes it).
- **Not known, so never invented:** the **index 00 positions** inside the disc (the pre-gaps between tracks). The table of contents holds only index 01 starts; finding index 00 needs the sub-channel Q data, which this tool does not read. The **ISRC** of each track and the disc's **catalogue number (MCN)** also come from the sub-channel and are not read. A sheet from this tool therefore has **no `INDEX 00`, no `ISRC` and no `CATALOG`** line, and says so in a comment instead of guessing.
- **How the tool rips:** each audio track is read from its own table-of-contents start to the next track's start, so a pre-gap's audio is at the end of the previous track ("gaps appended to previous track", as EAC's default). With one file per track the sheet is exact for that layout: every track is a file that starts at `INDEX 01 00:00:00`.
- **Hidden audio before track 1:** if track 1 starts after sector 0 (the DUD1N test disc 2 starts at sector 33), the audio before it is not ripped. The sheet records that in a comment; it does not claim to preserve it.
- **Format facts used:** a sheet is plain text; `FILE "name" WAVE` is what players expect even for FLAC files; times are `MM:SS:FF` with 75 frames to the second; there is no standard way to escape a double quote inside a quoted string.

## Assumptions
1. The sheet is for the per-track files the tool writes (the album layout or `--layout flat`). A one-file disc image is not made, so no image sheet is written.
2. The sheet is written at the end of a successful `rip --all`, when every audio track has a FLAC file, and only then; a partial rip does not get one (a sheet for a disc with files missing would mislead).
3. Players read UTF-8 text without a byte-order mark. Windows line ends (CRLF).

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Run:    discovery rip --drive G: --all --flac --metadata album.json --cue      # writes the sheet after the last track
        discovery cue --drive G: --metadata album.json --out DIR [--layout flat]   # writes the sheet for files already ripped; reads the TOC only
```
`--cue` needs `--flac` and either `--metadata` or `--cd-text` (a sheet without titles is not useful), and is refused with a message otherwise. Without `--cue` nothing changes. The `cue` command checks that the files the sheet names exist in `DIR` and refuses to write a sheet for files that are not there.

## Behavior
1. **Header.** `REM GENRE`, `REM DATE`, `REM DISCNUMBER` and `REM TOTALDISCS` when the metadata has them; `REM DISCID` (the CDDB ID in eight hex digits); `REM COMMENT "discovery 0.1.0"`; then a comment block that says: no INDEX 00, ISRC or CATALOG (not read), and the hidden audio before track 1 when there is any. `PERFORMER` and `TITLE` of the album.
2. **Tracks.** For each audio track in order: `FILE "<name>" WAVE`, `TRACK NN AUDIO`, `TITLE`, `PERFORMER`, `FLAGS PRE` when the table of contents says pre-emphasis, `INDEX 01 00:00:00`. The file name is the name of the FLAC file relative to the sheet.
3. **Data tracks** are not listed (they are not ripped); a comment names them, so the sheet does not pretend the disc has none.
4. **Text.** Titles and artists as typed, except that a double quote becomes a single quote (the format has no escape), and control characters cannot occur (the metadata is checked). The tags keep the original.
5. **Where.** Beside the FLAC files: in the album folder with the album layout (`<Album>.cue`, the name made Windows-safe like the folders, and cut if the full path would pass 240 characters), in `<out>` with `--layout flat` (`disc.cue`). An existing sheet is not replaced without `--overwrite`, and that is checked before any sector is read.
6. **Rip log.** An optional `cue` block (schema 1.6): the sheet's path relative to `--out`, its SHA-256, the number of tracks, and the statement that it holds no INDEX 00, ISRC or CATALOG. The sheet is written once per run, so only the last track's log of a `rip --all` run carries the block (Open Question 4).
7. **Never** in the sheet or the log: the words verified or accurate, a database result, an offset claim.

## Project Structure
```
crates/cue/                          new library crate (no unsafe, no network): the sheet model, MSF times, text rules, rendering, and a small reader used by the tests
crates/cue/src/{lib,model,render,parse}.rs
crates/cue/tests/                    golden sheets, escaping, MSF, round trip through the reader
crates/discovery-app/src/{cue_cmd,rip_cmd,main}.rs
crates/secure-rip/src/{log,validate,markdown}.rs     optional cue block (schema 1.6)
docs/cue-sheet.md, docs/rip-log-schema.md, docs/acceptance-cue.md
```

## Code Style
Same as the other crates: small pure functions, typed errors, no `unsafe`.

```rust
pub struct Sheet { /* album fields, tracks: Vec<SheetTrack { number, file, title, performer, pre_emphasis }> */ }
pub fn render(sheet: &Sheet) -> String;                 // UTF-8, CRLF
pub fn parse(text: &str) -> Result<ParsedSheet, ParseError>;   // reads what render writes (and ordinary sheets)
pub fn msf(sectors: u32) -> String;                     // 75 frames to the second
```

## Testing Strategy
- **Render:** a golden sheet for an album with a data track, pre-emphasis, a hidden start, a quote in a title, Unicode; exactly one `FILE` and `INDEX 01 00:00:00` per track; CRLF; no BOM; no `INDEX 00`, `ISRC` or `CATALOG`.
- **MSF:** 0, 74, 75, 4499, 4500 sectors and a long disc.
- **Round trip:** `parse(render(sheet))` gives the same tracks, files, titles and flags; the reader also reads sheets in the common shapes other rippers write (an independent hand-written sample from EAC and CUETools).
- **Rip:** a fake-disc `rip --all --metadata --cue` writes the sheet in the album folder after the last track and the sheet names files that exist; a partial or cancelled run writes none; an existing sheet stops the run before any read; `--cue` without metadata or without `--flac` is refused.
- **Log:** the validator accepts the block and rejects one that disagrees with its schema version or claims INDEX 00, ISRC or CATALOG.
- **Hardware:** a real `rip --all` of the three-track test disc with the sheet, then the independent reader reads it back and every named file exists.

## Boundaries
- **Always:** list only what the tool knows; say what it leaves out; name files relative to the sheet; check the target before any read.
- **Ask first:** reading sub-channel data for index 00, ISRC or MCN (a new SCSI command, a new capability and a separate spec); writing a disc image; new dependencies (none needed here); changing the log schema after approval.
- **Never:** invent an INDEX 00, an ISRC or a catalogue number; put a quality claim or a database result in the sheet; write a sheet over an existing file without `--overwrite`.

## Success Criteria
1. The sheet for a real rip lists every audio track with the right file, title, performer and `INDEX 01 00:00:00`, and an independent parser reads it back to the same tracks.
2. Text is escaped as specified; data tracks and hidden start are stated in comments; no INDEX 00, ISRC or CATALOG appears.
3. A partial run, a missing file or an existing sheet never produces a misleading or overwritten sheet.
4. The `cue` block validates and the validator rejects inconsistent claims.
5. Without `--cue` nothing changes.
6. Lint, format and workspace tests pass; a hardware run writes and re-reads a sheet.

## Open Questions (need you)
1. **Scope:** per-track files only, with `INDEX 01 00:00:00` in each and no index 00 (recommended, because the tool cannot know index 00 without reading the sub-channel). The alternative is a separate spec first for reading sub-channel data (index 00, ISRC, MCN), which adds a new SCSI command.
2. **Default:** `--cue` is opt-in (recommended), since the PRD allows "by default or a simple preference". Or on by default whenever `--flac` and metadata are given?
3. **Encoding:** UTF-8 without a byte-order mark, CRLF (recommended). Some older players want a BOM or ANSI; tell me if you use one.
4. **Log:** an optional `cue` block (schema 1.6) in the last track's log of the run (recommended; one sheet per run). Or write a separate small `rip.json` for the album?
5. **The `cue` command** for files that were already ripped: include it (recommended) or only `rip --all --cue`?
6. **Quotes:** a double quote in a title becomes a single quote in the sheet only (the tags keep it). OK?

## Decisions and changes after approval (2026-11-04)
- **Approved as drafted** (user: "Approve as drafted"): all six questions as recommended: per-track files only with `INDEX 01 00:00:00` and no index 00, ISRC or catalogue number; `--cue` opt-in; UTF-8 without a byte-order mark and CRLF; an optional `cue` block (schema 1.6) in the last track's log of the run; the `cue` command for files already ripped; a double quote in a title becomes a single quote in the sheet only.
- **Built (2026-11-04), as specified, with these details:** `crates/cue` (no dependency beyond `thiserror`): sheet model, `msf`, `render` (UTF-8, CRLF, no byte-order mark, a double quote becomes a single quote, line breaks cannot split a line) and `parse`, a reader used to prove the output (it also reads sheets in the shapes EAC and CUETools write, with `INDEX 00`, `ISRC` and `CATALOG`, which the renderer never writes); `discovery rip --all --cue` and `discovery cue`; rip log schema 1.6 `cue` block (`index_00`, `isrc` and `catalog` are always false and the validator rejects anything else). Details the spec left open: `REM DISCNUMBER` and `REM TOTALDISCS` only for an album of more than one disc; a sheet in a `Disc N` folder for a multi-disc album; the sheet is read back by the reader before it is written; the last track's log files are written again once the sheet exists; `--cue` without `--all` is a parser error (`requires`), and with a single track in the library it is a usage error; a track whose FLAC check did not pass, or a cancelled run, gets no sheet and the terminal says why.
- **Tasks:** U1 `cue` crate (model, MSF, render, reader); U2 rip log schema 1.6 `cue` block; U3 `rip --all --cue` and the `cue` command; U4 hardware run, docs, acceptance.
