# Spec: subchannel (module `subchannel`, draft for approval)

Depends on: `mmc-transport`, `drive-discovery`, `cue-sheet`, `secure-rip` (log), `flac-output` (tags). It is the follow-up the cue-sheet spec promised ("exact pre-gaps, ISRCs and the catalogue number need the sub-channel").

## Objective
Read what the disc itself says in its Q sub-channel, and use it for the three things the CUE sheet could not state:

1. the **pre-gap** of each track (where `INDEX 00` is),
2. each track's **ISRC**,
3. the disc's **catalogue number (MCN/UPC)**.

Success looks like:
```
discovery subchannel --drive G: --out scan.json          # reads the disc, prints a table, saves the scan
discovery rip --drive G: --all --flac --metadata album.json --cue --subchannel scan.json
```
The sheet then has `INDEX 00` lines, `ISRC` lines and a `CATALOG` line where the disc has them; the FLAC files carry an `ISRC` tag; the log records where each value came from. Without `--subchannel` nothing changes.

**Every value is what the disc advertises**, read with a checked CRC, and never "verified": it has not been compared with any database, and a disc may carry no ISRC, no MCN, or wrong ones. The audio read is unchanged (files still run from each track's INDEX 01 to the next track's INDEX 01, pre-gap audio at the end of the previous file).

## What is known (documentation and the owner's own files; nothing probed yet)
- READ CD (`0xBE`, already allowed) can return the sub-channel with each sector: selection `001b` raw P-W (96 bytes), `010b` formatted Q (16 bytes). The drive needs to support it; the DUD1N has **not been tested**. The raw form lets the tool check the Q CRC itself; the formatted form trusts the drive.
- Q frames: ADR 1 = position (track, index, relative and absolute time), ADR 2 = MCN, ADR 3 = ISRC. ADR 2 and 3 frames appear in about every hundredth frame, so about 100 consecutive sectors in a track show its ISRC, and any 100 sectors show the MCN if there is one. Q is protected by a CRC-16.
- In a pre-gap the Q frames say the **upcoming** track with index 0; so "first sector of track n+1 with index 0" is where `INDEX 00` is, and the track number in Q changes once, which allows a **binary search** between track n's INDEX 01 and track n+1's INDEX 01 (a handful of reads per track).
- READ SUB-CHANNEL (`0x42`, formats 2 and 3) would give MCN and ISRC directly but is **not in the opcode allowlist**; this spec does not need it.
- How EAC writes a sheet for one file per track (the owner's `BB King - His Definitive Greatest Hits CD01.cue`): the pre-gap of track 2 is `TRACK 02` then `INDEX 00 05:25:05` placed under track 1's `FILE`, followed by `FILE "02 ....wav"` and `INDEX 01 00:00:00`. This disc therefore has real pre-gaps, and EAC's positions are an independent set of values to compare ours with.

## Assumptions (correct me now)
1. The drive can return raw sub-channel data with READ CD; if the DUD1N cannot, the first deliverable reports that plainly and nothing else is built on it.
2. Only audio tracks; a disc with a data track is handled for its audio tracks only and says so.
3. A disc with no ISRC or no MCN is normal; the tool says "none found", never invents a value.
4. Reading is read-only, non-elevated, one pass per disc; a scratched disc may give gaps, which are reported as such.

## Commands
```
Build:  cargo build --workspace
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check

Probe:  discovery subchannel-probe --drive G:      # can this drive return raw/formatted Q? shows a few decoded frames; writes nothing
Scan:   discovery subchannel --drive G: [--out scan.json] [--overwrite]
Use:    discovery rip ... --subchannel scan.json   (with --cue and/or --flac)
        discovery cue ... --subchannel scan.json
Check:  discovery subchannel-check --scan scan.json   # re-validates a saved scan, offline
```

## Behavior
1. **Probe first.** `subchannel-probe` reads a few sectors in the first audio track with each sub-channel selection, decodes Q, checks the CRC and reports which selections the drive supports. Its result is recorded as a characterization fact with evidence state and source, like the other drive capabilities.
2. **Scan.** For each audio track the tool (a) finds the pre-gap start by binary search on the Q track number between that track's INDEX 01 and the previous one's, confirming with the neighbouring sectors, (b) reads about 100 consecutive sectors in the track's middle for ADR 3, and (c) reads 100 sectors for ADR 2 once per disc (more if none shows up, up to a fixed limit). Only frames whose Q CRC is good count. The limits are fixed and stated; nothing loops forever.
3. **Checks.** Q's absolute time must agree with the LBA read (within the drive's reporting); an ISRC must have the form `CCOOOYYNNNNN` (two letters, three letters or digits, two digits, five digits) and appear identically in at least 2 frames; an MCN must be 13 digits with a correct EAN-13 check digit and appear identically in at least 2 frames; all-zero MCN means "none". Anything that fails is reported as unreliable, not used.
4. **The scan file** (`scan.json`, its own schema with a version): the disc's TOC identity, per track `pregap_start_lba` (or `none`), `isrc` (or `none`), the disc `mcn`, and for each value the evidence state, the number of agreeing frames, how it was read (raw or formatted) and the drive. Written once; never over an existing file without `--overwrite`.
5. **CUE sheet.** With a scan: `INDEX 00 mm:ss:ff` for each track that has a pre-gap, placed as the EAC form above (under the previous track's `FILE`, with times relative to that file), `ISRC` per track, `CATALOG` for the disc, and the sheet's "no INDEX 00..." comment is replaced by a note of where the values came from. The sheet reader is extended to read this layout and is checked on the owner's real EAC sheets (read-only, in the tool's tests only as small synthetic extracts, not whole files).
6. **FLAC tags.** `ISRC=<value>` when the scan has one for the track (see open question 4 for the catalogue number). The `COMMENT` tag is unchanged.
7. **Rip log.** Schema 1.8 adds a `subchannel` block (scan file, its SHA-256, this track's `pregap_start_lba` and `isrc`, the disc `mcn`, evidence "advertised by the disc, CRC-checked, not compared with any database"); the validator rejects inconsistent claims and the `cue` block's `index_00`, `isrc` and `catalog` flags may be true only when a `subchannel` block backs them.
8. **Nothing else.** No ripping of the pre-gap or hidden-track-one audio, no sub-channel R-W (CD-TEXT/graphics), no C2, no write commands.

## Project structure
```
crates/mmc-transport/        Cdb::read_cd_sub (same opcode READ CD, sub-channel selection) + tests
crates/subchannel/           src/{lib,q,scan,file}.rs   Q decode and CRC, ISRC/MCN checks, the pre-gap search, scan file (all against a fake drive)
crates/cue/                  INDEX 00 under the previous FILE, ISRC, CATALOG (render and parse)
crates/flac-output/          ISRC tag helper
crates/secure-rip/           log schema 1.8 `subchannel` block + validator
crates/discovery-app/        src/{subchannel_cmd,cue_cmd,rip_cmd,main}.rs
docs/subchannel.md   docs/acceptance-subchannel.md
```

## Code style
Pure decoding on byte slices, tests first, `thiserror` errors, no `unsafe` outside `mmc-transport`.
```rust
pub fn decode_q(raw_pw: &[u8; 96]) -> Result<QFrame, QError>;      // CRC checked
pub fn is_valid_isrc(text: &str) -> bool;
pub fn is_valid_mcn(text: &str) -> bool;                            // 13 digits, EAN-13 check digit
pub fn find_pregap(read_q: &mut dyn FnMut(u32) -> Option<QFrame>, prev_start: u32, start: u32, track: u8) -> PregapResult;
```

## Testing strategy
- Q decoding with hand-built frames (good CRC, bad CRC, each ADR), the P-W de-interleave, ISRC 6-bit unpacking and MCN BCD, including the published examples and corrupted ones.
- The pre-gap search against a fake disc model (monotone track number, no pre-gap, pre-gap of 1 and of 150+ sectors, a frame that fails CRC in the middle of the search, a drive that returns nothing); the number of reads is bounded.
- ISRC/MCN gathering against a fake disc where ADR 2 and 3 frames are every ~100th sector, with bad frames and conflicting values.
- The CUE writer and reader with the EAC layout, round-tripped, and `INDEX 00` placement checked against numbers computed by hand; the validator and markdown for log 1.8.
- The command level with the fake transport: probe on a drive that cannot do it, scan, refusal to overwrite.
- **Hardware, read-only:** `subchannel-probe` and a scan on the DUD1N for the discs that are available; for the BB King disc (if it is available), compare our pre-gaps with the `INDEX 00` values in the owner's EAC sheet. Results go in `docs/acceptance-subchannel.md`, including every disagreement.

## Boundaries
- **Always:** Q CRC checked; limits fixed; evidence state and source on every value; "none found" instead of a guess; the owner's go-ahead is not needed for reads (they are local), but new capabilities are recorded as characterization facts.
- **Ask first:** the log schema change (below), a new SCSI opcode (not planned), a new dependency (none planned), requiring administrator rights.
- **Never:** call a value verified or correct because the disc says it; write to the disc or drive; change how the audio is read; use the network.

## Success criteria
1. The probe states plainly what the DUD1N supports, with evidence.
2. Decoding rejects every frame with a bad CRC and accepts the good ones; ISRC and MCN checks reject malformed values.
3. The scan finds pre-gaps within bounded reads, and ISRC/MCN only when at least two good frames agree.
4. The CUE sheet carries `INDEX 00`, `ISRC` and `CATALOG` from a scan, in the layout EAC writes, and the project's reader and the owner's real sheets' layout agree.
5. The FLAC files carry the `ISRC` tag; the audio and every other tag are unchanged.
6. The rip log (1.8) says where the values came from and the validator rejects inconsistent claims; without `--subchannel` nothing changes.
7. On the DUD1N, the scan of at least one disc is recorded, with any comparison against EAC's sheet reported as it came out.
8. Lint, format, workspace tests pass.

## Open questions (my recommendation first)
1. **Raw or formatted:** use raw P-W (96 bytes, so this tool checks the CRC) and fall back to formatted Q only if the drive cannot return raw (recommended), or formatted only?
2. **Opcode:** READ CD only, no READ SUB-CHANNEL (`0x42`) (recommended; no new opcode)?
3. **Log schema 1.8** with a `subchannel` block as described (recommended), or no log change?
4. **Catalogue number in tags:** only in the CUE `CATALOG` line and the log (recommended: a wrong or recycled MCN is common, and a tag is easy to trust too much); or also a `BARCODE` tag?
5. **Pre-gap audio:** keep the current layout (files from INDEX 01, pre-gap at the end of the previous file) and only describe `INDEX 00` (recommended), or also offer a mode that ranges differently later (separate spec)?
6. **Hidden audio before track 1:** record its length only (recommended; today the sheet already says "was not ripped"), or add reading it later in a separate spec?
7. **Scan as a separate file** (`scan.json`, reusable for `cue` and `rip`, and checkable offline; recommended), or have `rip` scan on its own each time?
8. **If the DUD1N cannot return sub-channel data:** stop there and report (recommended), or look at reading it a different way?

## Tasks (proposed, ordered)
- S1 `Cdb::read_cd_sub` and the Q decoder: frames, CRC, ISRC, MCN (M)
- S2 `subchannel-probe` and the characterization fact; **hardware probe on the DUD1N, which decides whether S3-S8 proceed** (M)
- S3 pre-gap search and ISRC/MCN gathering against a fake disc (M)
- S4 scan file, `subchannel` and `subchannel-check` commands (M)
- S5 CUE: `INDEX 00` (EAC layout), `ISRC`, `CATALOG` in render and parse (M)
- S6 FLAC `ISRC` tag and `--subchannel` for `rip` and `cue` (M)
- S7 log schema 1.8 block and validator (S)
- S8 docs, hardware scan and the comparison with EAC's sheet, acceptance sheet (M)

## Decisions and changes after approval (2026-11-04)
- **Approved as drafted** (user: "Approved"): all eight recommendations stand (raw P-W with formatted Q only as a fallback; READ CD only, no `0x42`; log schema 1.8 `subchannel` block; catalogue number only in the CUE `CATALOG` line and the log; layout of the files unchanged, `INDEX 00` only described; hidden audio before track 1 recorded by length only; a separate `scan.json`; stop and report if the DUD1N cannot return sub-channel data).
- S2's hardware probe decides whether S3-S8 proceed.
- **Built (2026-11-04), as specified, with these details:** `crates/subchannel` (Q decoder with CRC check, ISRC/MCN form checks, `DriveQ`, `probe`, `scan_disc`, the scan file and its validator), `Cdb::read_cd_sub` (same READ CD opcode, no new opcode), `discovery subchannel-probe`, `subchannel`, `subchannel-check`, `--subchannel` for `rip` and `cue`, CUE `INDEX 00` in the EAC layout, `ISRC` and `CATALOG`, FLAC `ISRC` tag, rip log schema 1.8 `subchannel` block. Details the spec left open: an ISRC read on more than one track is marked unreliable for all of them (the first real disc carried one ISRC for the whole disc); the scan windows are 250 sectors; the formatted-Q fallback was not built because the DUD1N returns the raw sub-channel; `rip --subchannel` needs `--flac`; the probe's result is printed, not written into the drive characterization report (that would need a report schema change, asked first). Tasks were done in the order S1-S5, S7, S6 so that no commit could write a log that the validator rejects. See `docs/subchannel.md` and `docs/acceptance-subchannel.md`.
