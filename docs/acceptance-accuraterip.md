# accuraterip Part A acceptance (offline)

Reference drive: HP HLDS DVDROM DUD1N, normal (non-elevated) user, the same clean 7-track audio CD. Release build, commit 8ae0cc2. Nothing in Part A uses the network. Part B (the database lookup) is not built: AccurateRip requires prior agreement for third-party access (see `SPEC-accuraterip.md`) and the owner chose "offline part first".

## What was run on the DUD1N

| Command | Result |
|---|---|
| `discovery accuraterip-ids --drive G:` | `007-000fbbe2-005e0766-4f0ded07`; database file `dBAR-007-000fbbe2-005e0766-4f0ded07.bin`, server path `2/e/b/...`. Reads the TOC only. |
| `discovery checksum --track 2 --of 7 --pcm reports/flac-a/track02.pcm` | v1 `5ef7657b`, v2 `5b57a523` |
| `discovery checksum --track 4 --of 7 --pcm reports/flac-a/track04.pcm` | v1 `bebe7f73`, v2 `cd929512` |
| `discovery rip --drive G: --track 2 --out reports/ar-a` | status `secure`, exit 0, log schema 1.2, `accuraterip.result` = `not_looked_up`, checksums v1 `5ef7657b` / v2 `5b57a523`: equal to the values computed from the finished file, so the streaming computation during the rip agrees with the whole-file one. `external_verification` stays `not_tested`. |

## What the checksums have and have not been checked against

- **Disc IDs:** reproduce four published vectors from the `cdtoc` crate's documentation exactly (a 13-track enhanced CD, and 4, 16 and 21-track discs), including the file name and path rule. The first vector showed that a trailing data track is left out of `id1`, `id2` and the track count but is part of the CDDB ID; the code follows that.
- **Checksums:** verified against hand-computed values for the rules (1-based position, first track skips frames before 2940, last track ignores the last 2940, v2 folds the 64-bit product), and streaming equals one pass for any chunk size. The rules come from the public `accuraterip-checksum` tool's description; the code was written from the rules.
- **External vector (added 2026-11-03):** the owner supplied an EAC log (V1.0 beta 3, secure mode, read offset correction +667, CUETools DB plugin 2.1.3) and the 16 FLAC files of B. B. King, *His Definitive Greatest Hits* CD01 (a different disc from the DUD1N one). Each FLAC was decoded with rusty_flac and checksummed with `accuraterip::checksum` (`TrackPosition::of(track, 16)`). **All 16 AccurateRip v2 checksums equal the values EAC printed in its log**, for example track 1 `199CACC8` and track 16 `A62551D9`; the decoded frame counts equal the FLAC headers and the TOC (track 1: 24515 sectors). Track 1 and track 16 exercise the first-track and last-track skip rules. EAC reported each track as accurately ripped with confidence 7 (track 16: 6), so the values are also the ones other rippers produced. This was done with a throwaway program outside the repository, not a repository test (the audio is not ours to commit). The same check is now a command, `discovery checksum --flac FILE --track N --of M`, which gives for the B. B. King files track 1 `v1 b9de1ae8, v2 199cacc8` and track 16 `v1 2c69911c, v2 a62551d9` (v1 shown for reference; the log has no v1 to compare with).
  - **What this proves:** the v2 formula, the first/last track skip rules, and the frame and position conventions are right for a 16-track disc on real audio.
  - **What it does not prove:** v1 (the log prints only the v2 value, so v1 is still checked only by hand-computed vectors); the disc-ID functions on this disc (the log has no AccurateRip disc ID, only a CTDB TOC ID); a database lookup; anything about the DUD1N drive, its offset, or the entry parser on a real `dBAR` file.
- **Still not checked against any external value for the DUD1N disc.** No EAC/CUETools log or database file for that disc was available, so a match for the DUD1N rips is still pending.
- The DUD1N's read offset (+6 in the offset list) is unvalidated and these rips apply no offset, so even with an entry in hand a match may need `--offset 6` (the last track cannot take a positive offset on this drive: the result will be `not_computed`).

## Spec criteria (SPEC-accuraterip.md)

| # | Criterion | Result |
|---|---|---|
| 1 | Disc IDs and file name reproduce the published vectors; the DUD1N disc's ID prints offline | Pass |
| 2 | v1/v2 pass hand-computed vectors and an external reference check; streaming equals whole-buffer | Pass for v2 (16/16 tracks of a real EAC log, see above); v1 has no external value yet (hand-computed and streaming only) |
| 3 | A saved entry file gives the right per-track result for every case, offline, from `check` | Pass (fake-disc tests; `check` and `rip --accuraterip-entry`); not run with a real database file |
| 4 | Log block validates; validator rejects inconsistent claims; no "accurate"/"verified" outside the sourced field | Pass |
| 5 | Part B exists only after the owner's decision | Pass (not built) |
| 6 | Lint, format, workspace tests | Pass |

## Not demonstrated
**Closed 2026-11-05 at the owner's request. The real test vector was supplied (the owner's EAC log: v2 matched 16 of 16 tracks). Part B, the AccurateRip database lookups, is ON HOLD: it is not built and stays so until the owner has AccurateRip's permission. Accepted as not demonstrated: a v1 checksum value from outside the project, a match, no-match or not-in-database result from a real database entry, and discs with a trailing data track on a real drive.**

- Any match, no-match or disc-not-in-database result from a real database entry.
- The `check` command and `rip --accuraterip-entry` on hardware (fake disc only).
- Discs with a trailing data track on a real drive (IDs tested against the published vector only).
- `rip --all` with the new block on hardware.
