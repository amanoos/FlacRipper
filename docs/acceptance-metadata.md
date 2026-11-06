# metadata-core acceptance

Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user, release build. Spec: `SPEC-metadata.md`. Nothing here uses the network.

## What was run on the DUD1N (2026-11-04)

The second test disc (3 audio tracks) was in the drive. It has no CD-Text.

| Command | Result |
|---|---|
| `discovery metadata-template --drive G: --cd-text --out reports/meta-a/album.json` | Wrote a template for 3 audio tracks and said: the disc has no CD-Text, or it could not be read (the drive reported no CD-Text on this disc). |
| (the template filled in with synthetic test metadata: "Test Artist", "Test Disc Two", date 2024-11-04, genre "Test", track 2 titled `Two: Café ♥` with the artist "Guest Artist") | |
| `discovery metadata-check --metadata reports/meta-a/album.json --tracks 3 --out reports/meta-a` | Showed all three paths and tag lists; track 2's file name was `02 - Two_ Café ♥.flac` while its tag stayed `TITLE=Two: Café ♥`. |
| `discovery rip --drive G: --track 2 --offset 6 --flac --metadata reports/meta-a/album.json --ctdb-response reports/disc2-a/ctdb-response.xml --out reports/meta-a` | Status `secure`, exit 0, 51 333 sectors. FLAC written to `Test Artist/2024 - Test Disc Two/02 - Two_ Café ♥.flac`, decoded back identical to the PCM. PCM SHA-256 `41a9b845...` (the same as every earlier +6 rip of this track). Log schema 1.5 with the `metadata` block (`file`, `user_supplied`, `album` layout, the file's SHA-256), `flac.file` = `Test Artist/2024 - Test Disc Two/02 - Two_ Café ♥.flac`, CTDB `matched` (confidence 766), offset +6 validated. |

The Vorbis comments of that file, read back with a separate hand-written FLAC metadata parser: `TITLE=Two: Café ♥`, `ARTIST=Guest Artist`, `ALBUM=Test Disc Two`, `ALBUMARTIST=Test Artist`, `TRACKNUMBER=2`, `TRACKTOTAL=3`, `DISCNUMBER=1`, `DISCTOTAL=1`, `DATE=2024-11-04`, `GENRE=Test`, `ENCODER=discovery 0.1.0` and `COMMENT=Secure read, rip status secure; CTDB matched (confidence 766); sample offset 6 applied by user request; validated for this drive by a recorded measurement (docs/offset-validation.md)`. The comment states the real database state; before this module it would have said "no database check made".

## Spec criteria (SPEC-metadata.md)

| # | Criterion | Result |
|---|---|---|
| 1 | A valid file gives the right Vorbis comments and Windows-safe paths; an invalid one is refused with the reason before any sector is read | Pass (unit tests on the file, names and tags; fake-disc tests that no sector is read after a bad file, a missing track, an existing target or a path that is too long; the real rip above) |
| 2 | CD-Text gives the same model; a disc without it is refused with a pointer to the template | Pass on the mapping and on the refusal (unit tests; the real disc has no CD-Text and `rip --cd-text` stops with the pointer); **not tested with a disc that has CD-Text** |
| 3 | The FLAC `COMMENT` always matches the rip log's database state | Pass (`RipLog::database_summary`, tests for none, AccurateRip, CTDB and both; the real FLAC above) |
| 4 | The `metadata` block validates; the validator rejects inconsistent claims | Pass |
| 5 | Without `--metadata` or `--cd-text` the output is what it is today except for the corrected `COMMENT` | Pass (the existing flat-name tests are unchanged; only the comment text differs) |
| 6 | Lint, format and workspace tests; a hardware run tags and names a real track | Pass |

## Not demonstrated, and known gaps
- **CD-Text on a disc that carries it.** Only the mapping and the error paths are tested; the DUD1N's disc here has none.
- **`rip --all` with metadata on hardware.** Covered by a fake-disc test (all targets checked before the first read, every track tagged), not run on the drive.
- **Multi-disc albums on hardware** (the `Disc N` folder is unit-tested only).
- **Very long paths on a real file system**; the 240-character limit is checked as text.
- **The `.partial` file after a failed FLAC check** now sits in the album folder, not in the output folder.
- The ignored hardware test suite was not re-run.
- Not in this module (see `SPEC-metadata.md`): MusicBrainz lookup, artwork, CUE sheet.

## Closing the open items (2026-11-05)
| Item | Result |
|---|---|
| `rip --all --flac --metadata` on the drive (Beethoven/Mutter, 3 tracks, DUD1N) | Pass: exit 0, tracks 1-3 `secure`, FLAC decode-back passed for all. Files named `<artist>/1985 - Violin Concerto/NN - <title>.flac` with `:` shown as `_` |
| Tags checked with a separate Python parser (not the tool's reader) | Pass: every file has TITLE, ARTIST, ALBUM, ALBUMARTIST, TRACKNUMBER/TRACKTOTAL 3, DISCNUMBER/DISCTOTAL 1, DATE and the three MusicBrainz IDs, with the right per-track recording ID; the COMMENT says no database was consulted and no offset was applied |
| Audio in the FLAC files | Pass: the MD5 in each file's STREAMINFO equals the MD5 of the PCM file read from the disc, for all four files |
| `Disc N` folder through a real rip | Pass for the layout and tags: track 3 with an album file edited to "disc 2 of 2" went to `.../1985 - Violin Concerto/Disc 2/03 - ....flac` with DISCNUMBER 2, DISCTOTAL 2. **This is the same physical disc with the file's disc number changed, not a real multi-disc album** |
| 240-character limit on a real file system | Pass: `crates/app-core/tests/long_path.rs`: folders, encode, check and rename at exactly 240 characters (the `.partial` sibling is 8 longer); 241 refused before anything is created |
| `.partial` after a failed FLAC check | Already covered, no new test: `<name>.flac.partial` stays beside the target, the final file is never created, and the rip log records the check as failed (flac-output `roundtrip.rs`; `rip_cmd` tests) |
| Ignored hardware suite re-run (`--features hardware -- --ignored`) | 14 of 15 pass. **`the_overlap_test_completes_and_reports_every_comparison` fails**: it hard-codes the old reference disc's size (267,415 sectors) and reads past the end of the 217,340-sector Beethoven disc (ILLEGAL REQUEST, ASC/ASCQ 21/00). A test written for another disc, not a module #9 fault. **Fixed afterwards**: the hardware tests now read the lead-out from the disc's TOC instead of a typed-in size; re-run on the Beethoven disc, all 3 drive-characterization hardware tests pass (27 overlap comparisons at 3 positions, 0 disagreed) |

**Closed 2026-11-05 at the owner's request; these gaps are accepted (no such disc, no second CD drive or PC to try others).** Still not demonstrated: CD-Text on a disc that carries it (the discs here have none); a real multi-disc album.
