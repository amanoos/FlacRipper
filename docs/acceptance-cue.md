# cue-sheet acceptance

Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user, release build. Spec: `SPEC-cue-sheet.md`; reference: `docs/cue-sheet.md`. Nothing here uses the network.

## What was run on the DUD1N (2026-11-04)

The second test disc (3 audio tracks, track 1 starting at sector 33, no CD-Text, no data track) with synthetic test metadata (`reports/cue-a/album.json`: "Test Artist", "Test Disc Two", 2024-11-04, track 2 titled `Two: Café ♥` with the artist "Guest Artist").

`discovery rip --drive G: --all --flac --metadata reports/cue-a/album.json --cue --out reports/cue-a` (no offset: the last track cannot be ripped with a positive offset on this drive):

| Result | Value |
|---|---|
| Track 1 | `secure`, 119 740 sectors, FLAC decode-back passed |
| Track 2 | `secure`, 51 332 sectors, FLAC decode-back passed |
| Track 3 | `secure`, 46 235 sectors, FLAC decode-back passed |
| Sheet | `Test Artist/2024 - Test Disc Two/Test Disc Two.cue`, beside the three FLAC files |
| Terminal | `CUE sheet: ... (3 audio tracks; no INDEX 00, ISRC or CATALOG).` |

The sheet, checked with a separate script (not the tool's reader): no byte-order mark; every line ends in CRLF; three `FILE` lines, each naming a file that exists in the same folder (`01 - Track One.flac`, `02 - Two_ Café ♥.flac`, `03 - Track Three.flac`); `TRACK 01..03 AUDIO` each with `INDEX 01 00:00:00`; titles and performers as in the metadata (track 2: `TITLE "Two: Café ♥"`, `PERFORMER "Guest Artist"`; the file name has the colon replaced); `REM DISCID 280B5103` (the disc's CDDB ID, which `accuraterip-ids` printed as `...-280b5103`); `REM GENRE "Test"`, `REM DATE 2024-11-04`; `REM Hidden audio before track 1, 33 sectors (00:00:33), was not ripped.` for the 33 sectors before track 1; no `INDEX 00`, `ISRC` or `CATALOG` line.

The logs: tracks 1 and 2 are schema 1.5 without a `cue` block; track 3's is schema 1.6 with `cue.file` = `Test Artist/2024 - Test Disc Two/Test Disc Two.cue`, `cue.sha256` = `7960c85cee2bf89441639b6fe727a6cebf9f7621f22c9ccb0440279fdc6e575f` (equal to the SHA-256 of the file on disk), `cue.tracks` = 3 and `index_00`, `isrc`, `catalog` all false.

## `discovery cue` on the drive (2026-11-05)

Run on a scratch copy of the files from the rip above (`reports/cue-b`, sheet removed), with the same disc in the drive: `discovery cue --drive G: --metadata reports/cue-b/album.json --out reports/cue-b`. Exit 0, "Wrote ... (3 audio tracks; no INDEX 00, ISRC or CATALOG)." The new sheet's SHA-256 is `7960c85c...e575f`, byte-identical to the sheet `rip --all --cue` wrote. Run again with the sheet in place: refused, "already exists; use --overwrite" (exit 2). With track 3's FLAC file removed: refused, "these FLAC files are not in ...; a sheet for files that are not there would mislead" (exit 2). The release binary used predates the E6 estimator change, which does not touch this path.

## Spec criteria (SPEC-cue-sheet.md)

| # | Criterion | Result |
|---|---|---|
| 1 | The sheet for a real rip lists every audio track with the right file, title, performer and `INDEX 01 00:00:00`, and an independent parser reads it back | Pass for the content and the files (checked by a separate script above). The reader in `crates/cue` is the project's own code; the spec's idea of an independent parser is met only by that script and by the reader's tests on EAC and CUETools sample sheets, not by a third-party program |
| 2 | Text escaped as specified; data tracks and hidden start in comments; no INDEX 00, ISRC or CATALOG | Pass (hidden start shown on the real disc; the data-track comment is unit-tested only, this disc has no data track) |
| 3 | A partial run, a missing file or an existing sheet never gives a misleading or overwritten sheet | Pass (fake-disc tests: cancelled run, existing sheet before any read, `cue` command naming missing files) |
| 4 | The `cue` block validates; the validator rejects inconsistent claims | Pass |
| 5 | Without `--cue` nothing changes | Pass |
| 6 | Lint, format, workspace tests; a hardware run writes and re-reads a sheet | Pass (820 tests) |

## Not demonstrated, and known gaps
**Closed 2026-11-05 at the owner's request. Accepted as not demonstrated: pre-emphasis and data tracks on a real disc, multi-disc albums on hardware, `--cue` with `--cd-text`, the full hardware suite re-run, and CUETools (failed with a decoder error on this machine, cause unconfirmed). foobar2000 read the sheet correctly (owner screenshot); `discovery cue` was run on the drive.**

- **Third-party programs (2026-11-05, reported by the owner, not observed by me):** foobar2000 loaded `Test Disc Two.cue` and listed the 3 FLAC files. A screenshot from the owner then showed: album "Test Artist - Test Disc Two"; track 1 "Track One" 26:37, track 2 "Two: Café ♥ // Guest Artist" 11:24, track 3 "Track Three" 10:16. The lengths match the sector counts (119 740, 51 332, 46 235 sectors at 75 per second, rounded), and the non-ASCII title and per-track artist read correctly. foobar2000 labels the disc "CD1"; the sheet has no disc number, and where that label comes from was not checked. CUETools read the sheet as far as the first file and then failed with "Exception: Unsupported audio type" on `01 - Track One.flac`; the FLAC headers are ordinary (16-bit, 44.1 kHz, stereo, STREAMINFO, tags, padding), so this is taken to be the CUETools install having no FLAC decoder, but that was not confirmed with another FLAC file.
- **Pre-emphasis** (`FLAGS PRE`) and **data tracks** on a real disc: unit tests only.
- **Multi-disc albums** (`Disc N` folder) on hardware.
- **`--cue` with `--cd-text`** on a disc that carries CD-Text.
- The ignored hardware test suite was not re-run.
- By design: no `INDEX 00`, `ISRC`, `CATALOG`. Exact pre-gaps, ISRCs and the catalogue number need the sub-channel, which this tool does not read (a separate spec if wanted).
