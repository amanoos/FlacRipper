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
- **Not checked against any external value for a real disc.** No EAC/CUETools log or database file for this disc was available (Open Question 3 is unanswered), so these numbers have not been compared with anything outside this project. Until a match against a real database entry happens, the checksum code is unproven against reality.
- The DUD1N's read offset (+6 in the offset list) is unvalidated and these rips apply no offset, so even with an entry in hand a match may need `--offset 6` (the last track cannot take a positive offset on this drive: the result will be `not_computed`).

## Spec criteria (SPEC-accuraterip.md)

| # | Criterion | Result |
|---|---|---|
| 1 | Disc IDs and file name reproduce the published vectors; the DUD1N disc's ID prints offline | Pass |
| 2 | v1/v2 pass hand-computed vectors and an external reference check; streaming equals whole-buffer | Partly: hand-computed and streaming pass; the external reference check is **not done** |
| 3 | A saved entry file gives the right per-track result for every case, offline, from `check` | Pass (fake-disc tests; `check` and `rip --accuraterip-entry`); not run with a real database file |
| 4 | Log block validates; validator rejects inconsistent claims; no "accurate"/"verified" outside the sourced field | Pass |
| 5 | Part B exists only after the owner's decision | Pass (not built) |
| 6 | Lint, format, workspace tests | Pass |

## Not demonstrated
- Any match, no-match or disc-not-in-database result from a real database entry.
- The `check` command and `rip --accuraterip-entry` on hardware (fake disc only).
- Discs with a trailing data track on a real drive (IDs tested against the published vector only).
- `rip --all` with the new block on hardware.
