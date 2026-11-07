# Acceptance: `workflow` (`discovery auto`)

Spec: `SPEC-workflow.md`. Status of the spec's success criteria. "Tests" means the fake-port tests in `crates/workflow/tests/` and `crates/discovery-app/src/auto_cmd.rs`; nothing in this table has been run on a full disc yet unless it says so.

| # | Criterion | Result |
|---|---|---|
| 1 | `--dry-run` shows the plan and reads only the table of contents | Pass: test (one TOC read, no request, scan or rip) and a hardware dry run on the 16-track disc in the DUD1N (plan printed, no request sent) |
| 2 | Without `--online` no network function is reachable | Pass by test: an offline run with a metadata file makes zero MusicBrainz and cover requests; the runner never runs a network step without `online` |
| 3 | A run produces the same folder as the separate commands, byte for byte except timestamps | **Pass for the audio and the sheet, with explained differences elsewhere** (hardware, 2026-11-04, Beethoven/Mutter disc, `--online --pick 3`): all three PCM files have the same SHA-256 as the earlier separate-command rip (`reports/sub-b`), the CUE sheet is byte-identical, the cover is the same file. The FLAC files differ in bytes only because that earlier rip used FLAC level 5 and `auto` uses 8; the rip logs differ only in time, tool commit, FLAC size and level, and the file names of the metadata, cover and scan |
| 4 | Several candidates without `--pick` stop with exit code 2 and write nothing | Pass by test, with one difference from the wording: the raw MusicBrainz answer **is** kept, so `--pick` can be given without a second request. The album file, rip output and summary are not written |
| 5 | Re-running on a finished folder changes nothing | Pass by test for the pieces (saved answer, album file, cover and scan reused; existing rip output is a choice for the owner and nothing is replaced). Not demonstrated on a real finished folder |
| 6 | The disc state follows the rules for every combination | Pass: 10 table tests in `crates/workflow/tests/state.rs` |
| 7 | The summary validates and holds no contact string | Pass by test: summary and every file in `--out` checked for the contact text; validator rejects unknown fields, a forged state and contact-like hosts |
| 8 | Lint, format, whole workspace tests; hardware run recorded | Lint, format and tests pass. Hardware run recorded below |

## Hardware run (2026-11-04)
- First attempt: MusicBrainz answered HTTP 503 (busy). `auto` stopped at that step, nothing else ran, nothing was written. The same approved lookup was retried once; it and the cover lookup succeeded (one request each).
- Second attempt: the rip refused the validated +6 offset on the last track (`6 frame(s) lie after the readable area`), the documented limit. The owner chose native alignment as the default; `auto` now applies an offset only with `--offset`.
- Third run (saved album, cover and scan reused, no request): all three tracks `secure`, FLAC checks passed, exit code 0, CUE sheet with `INDEX 00` and `CATALOG` from the scan (at that time; since commit f3e3fce the default sheet has `REM PREGAP` comments instead of `INDEX 00`, because foobar2000 rejects a cross-file `INDEX 00`; the byte-for-byte comparison in criterion 3 was not re-run after that change), disc state "Securely extracted, not database verified", `offset_validated` false. The contact text appears in no file the run wrote.
- The summary's `requests` list is empty for that run, because it records only the requests of the run that wrote it; the two live requests were made by the earlier attempt.

## Differences from the spec as approved
- Offline database checks are the existing `--accuraterip-entry` and `--ctdb-response` options passed through to `rip`; `auto` does not look for a saved answer in the folder by itself.
- The sub-channel scan runs before `rip` makes its up-front output checks, so existing rip output is found after the scan, not before it.
- The disc state's top value is named `matches_database_entry` and is worded "Securely extracted; every track matches a database entry" (Open Question 1, as proposed).

## Not demonstrated, and known gaps
**Closed 2026-11-05 at the owner's request. Re-running on a finished folder was shown on the drive (16 files unchanged by hash). Accepted as not demonstrated: a single uninterrupted `auto --online` run from an empty folder (needs live requests), a rip with `--offset 6` through `auto`, `rip_summary` against a real rip log in a test, a second drive, a scratched disc, a multi-disc album.**

- A single uninterrupted `auto --online` run from an empty folder (the lookups and the rip happened over three runs because of the 503 and the offset refusal).
- A rip with `--offset 6` through `auto` (only possible on a disc where the last track can be covered, if any).
- `rip_summary` (the conversion of a real rip outcome into the summary) is exercised by the hardware run, not by a test with a real rip log; the hardware run's summary agrees with the three rip logs.
- A second drive, a scratched disc, multi-disc.

## Re-running on a finished folder, on the drive (2026-11-05)
- **A folder finished by an older version** (`reports/auto-b`, 2026-11-04, files named `album.json`, `cover.jpg`, `subchannel-scan.json`): `discovery auto --drive G: --out reports/auto-b` offline, no `--overwrite`. The rip step stopped with exit code 2 ("Nothing was ripped"), and all 19 existing files kept their SHA-256. One file was added, `subchannel-scan-5c109116ee66.json`: since then the names carry a per-disc tag, so the current code did not see the old scan and scanned again. Reading the Q sub-channel is read-only on the drive. This is what happens to a folder from an older version; it is not the criterion's case.
- **A folder finished by the current version** (`reports/auto-c`): a full offline run from an empty folder, `auto --drive G: --metadata reports/mb-a/album.json --out reports/auto-c`, no request sent (cover and lookup skipped as designed), about 18 minutes: all three tracks `secure`, FLAC decode-back passed, exit 0, disc state "Securely extracted, not database verified", 16 files. The same command run again: the scan was reused ("already exists, is valid for this disc and is used as it is"), the rip step stopped on the existing sheet with exit code 2, and **all 16 files kept their SHA-256, none added or removed**. Criterion 5 is now shown on a real finished folder.
- **Comparison with the separate-command rip** (`reports/sub-b`): the three PCM files have the same SHA-256, and the new sheet is byte-identical to the one regenerated there from the same scan and the same album file (the sheet that foobar2000 loaded without error). This is the audio and sheet half of criterion 3 re-checked after the layout change; the FLAC files and logs were not compared again.
- Not done here: a single uninterrupted `auto --online` run from an empty folder (it needs live requests, which need the owner's approval each time).


## Disc folders (2026-11-06, owner request)
Request: a new CD gets a folder named from its album, a multi-disc album gets a `Disc N` sub-folder, all made before the FLAC files and the other artifacts are written. Decisions (owner): keep `Artist\Year - Album` (what named rips already produced for the FLAC files), and `Unknown Album - <disc id>` when no name is known.
- Before: only the FLAC files and the CUE sheet were in the album folder; the rip logs, PCM, summary, scan and cover went into the output root, so a second CD was stopped by the first's `track01.rip.json` and unnamed rips were flat in the root.
- Now (`discovery auto`, so also the window): `names::disc_dir` decides the folder; `RipArgs.disc_dir` sends the PCM, logs and saved answers there; the cover, scan and summary steps use it. Only `album-<tag>.json` and `musicbrainz-<id>.json` stay in the output root (the folder cannot be known before they exist). `--cd-text` (names read during the rip) and a bare `rip` keep the old placement. No log or summary schema change (the logs' file names are still relative to the output folder).
- Tests: `crates/metadata/tests/names.rs`, `crates/app-core/src/names.rs` (named, multi-disc, unnamed, explicit metadata path, unreadable file), `rip_cmd.rs` (artifacts in the disc folder and not the root; two discs do not collide), `auto_cmd.rs` (named, multi-disc, unnamed, the dry-run plan, the summary in the disc folder). 1146 workspace tests pass.
- On the DUD1N: dry run prints `Unknown Album - 5c109116ee66` for the unnamed disc; a 45-second offline rip using a saved MusicBrainz answer whose first candidate is "CD 10 of 10" wrote the scan and the in-progress PCM into `Herbert von Karajan\2007 - Master Recordings\Disc 10\`, with only the names file in the output root. The rip was stopped by the time limit, not run to the end.
- Not demonstrated: a full rip into the new layout through the window; a real two-disc album; folders created from names with unusual characters on the real drive (covered by unit tests); existing output folders from earlier builds are not moved (a re-rip of the same disc makes a new folder).
