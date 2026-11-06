# subchannel acceptance (in progress)

Spec: `SPEC-subchannel.md`. Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user.

## S2: hardware probe (2026-11-04)
`discovery subchannel-probe --drive G:` on the second test disc (track 1 starts at sector 33), 16 sectors from LBA 133 each way:
- READ CD raw P-W, sub-channel only (96 bytes per sector): **16 of 16 Q frames passed their CRC**; the first says track 1, index 1, absolute time 00:03:58.
- READ CD with the audio bytes (2352 + 96 per sector): 16 of 16 passed, same first frame.
- 00:03:58 is 283 frames = LBA 133 + 150, so the position decoding agrees with the LBA that was read. The CRC polynomial, the inversion and the bit layout were written from the documentation and the frames were never seen before this run; real frames passing the CRC is the independent check of that.
- Evidence state: observed on this drive and disc on 2026-11-04. It does not say that every disc returns clean Q, or anything about other drives.
- Decision point of the spec: the drive can return the sub-channel, so S3-S8 go ahead.

## S4: first hardware scan (2026-11-04)
`discovery subchannel --drive G: --out reports/sub-a/scan.json` on the second test disc (the 1985 Beethoven Violin Concerto, Mutter/Karajan; track starts 33, 119 773, 171 105; lead-out 217 340). 42 read commands, about 6.5 s, sub-channel read alone.
- **Pre-gaps:** track 1 from sector 0 (33 sectors, the hidden stretch before track 1); track 2 from sector 119 390 (**383 sectors, 5.1 s**); track 3 none. Found by binary search on the Q track number; no independent reference for this disc yet (the EAC sheet comparison is for the BB King disc, if it is available).
- **Catalogue number:** `0028941381828`, 7 frames agreeing. It equals the barcode MusicBrainz lists for the release chosen earlier from this disc's disc ID (`028941381828`, release `ad96923b-...`) once padded to 13 digits. That is an independent confirmation of the decoder and of the release choice.
- **ISRC:** every ADR 3 frame on the whole disc, in a raw dump at nine places from sector 98 to 190 600 (including across both track boundaries), is `DEF057901270`: this pressing carries a single ISRC for all three tracks. The tool therefore marks the ISRC of all three tracks `unreliable` (the same ISRC on several tracks cannot identify a recording each) and writes no ISRC tag. This rule was added after the first scan showed the repeated value (commit message of S4).
- **CRC failures:** about 1 sector in 100-200 had a Q frame that failed its CRC in the dumps; the scan ignores them and the values above did not depend on any single frame.
- The scan file validates offline (`subchannel-check`), and an existing scan file is refused without `--overwrite`.

## S6/S8: full rip with the scan (2026-11-04)
`discovery rip --drive G: --all --flac --metadata reports/mb-a/album.json --cover reports/mb-a/cover.jpg --cue --subchannel reports/sub-a/scan.json --out reports/sub-b` on the DUD1N: tracks 1-3 `secure` (119 740, 51 332 and 46 235 sectors), FLAC decode-back passed, exit 0.
- **Sheet:** `CATALOG 0028941381828`; `TRACK 02` with `INDEX 00 26:31:32` at the end of file 1's section, then `FILE 02` with `INDEX 01 00:00:00` (EAC's layout). 26:31:32 is 119 357 sectors = scan pre-gap start 119 390 minus track 1's start 33, inside a file of 119 740 sectors, so the pre-gap is the last 383. No `ISRC` lines and the hidden-audio comment is kept. The sheet's comment says the values are what the disc advertises.
- **Logs (read with a separate script):** all three are schema 1.8 with a `subchannel` block (track 2: pre-gap 119 390, 383 sectors; every track: `mcn` 0028941381828; `isrc` null because the disc's single ISRC is refused); the last log's `cue` flags are `index_00` true, `isrc` false, `catalog` true; the cover block is present in all three.
- **FLAC:** no `ISRC=` tag in any file (nothing usable), the cover picture is in all three.

## Spec criteria (SPEC-subchannel.md)
| # | Criterion | Result |
|---|---|---|
| 1 | The probe states what the DUD1N supports | Pass (raw sub-channel, alone and with audio, 16/16 CRC-clean) |
| 2 | Decoding rejects bad CRC, accepts good; ISRC/MCN checks | Pass (every single-bit flip rejected; real frames pass) |
| 3 | Scan finds pre-gaps in bounded reads; ISRC/MCN need 2+ agreeing frames | Pass (fake disc and hardware) |
| 4 | Sheet has `INDEX 00`, `ISRC`, `CATALOG` in EAC's layout; reader agrees | **Changed after a third-party test (2026-11-05, see "foobar2000" below).** The EAC layout is written only with `cue --eac-index00`. The default sheet has `ISRC`, `CATALOG` and the pre-gaps as `REM PREGAP` comments, no `INDEX 00`, and foobar2000 loads it (owner-reported) |
| 5 | FLAC `ISRC` tag; audio and other tags unchanged | Pass with the fake disc (ISRC on track 2 only); on the real disc no ISRC was usable, so no tag was written |
| 6 | Log 1.8 and validator; no `--subchannel`, no change | Pass |
| 7 | A hardware scan is recorded, with any comparison against EAC | Scan and rip recorded. **No comparison against an EAC sheet was possible**: that needs the BB King disc in the drive |
| 8 | Lint, format, workspace tests | Pass (961 tests) |

## Not demonstrated, and known gaps
**Closed 2026-11-05 at the owner's request. foobar2000 loads the default sheet (after the layout change, f3e3fce). Accepted as not demonstrated: pre-gap positions against an independent reference (no EAC sheet for a disc the owner holds), a usable per-track ISRC written by a real rip (the tag path ran on the fake disc only), the EAC layout (`cue --eac-index00`) in any program (foobar2000 refuses it; CUETools did not start here), and why 12 of 16 pre-gap searches on the 16-track disc answered "unknown" (not investigated).**

- Pre-gap positions have no independent reference yet (the owner's EAC sheet for the BB King disc could provide one; that disc has not been scanned).
- An ISRC that is usable (distinct per track) has not been read from a real disc; the tag path is tested with the fake disc only.
- The formatted-Q fallback was not built (the drive returns raw); a drive that cannot return raw sub-channel is reported, not worked around.
- About 1 sector in 100-200 fails its Q CRC on this drive; the scan tolerates it, but a badly scratched disc may give "unknown" pre-gaps.
- The EAC layout (`cue --eac-index00`) has been read by no program here: foobar2000 refuses it, and CUETools did not start on this machine (decoder error).

## Third hardware scan: a 16-track disc (2026-11-04)
Scan file `reports/bb/scan.json` (not in the repository), DUD1N MDM2, 225 read commands, sub-channel read alone.
- **It was not the disc the owner's EAC sheets describe.** Its track starts (0, 12007, 29255, ...; lead-out 317385) match neither the BB King `CD01` nor the `CD02` EAC log, so the comparison with the EAC `INDEX 00` values could not be made. Which disc this is was not established.
- **Per-track ISRCs, first time from a real disc:** all 16 tracks carry a different, well-formed ISRC (`USMC16449162`, `USMC16449163`, `USMC16348806`, ...), 2 or 3 agreeing frames each. The tag path with distinct real ISRCs was not exercised by a rip; only the scan read them.
- **Catalogue number:** none seen.
- **Pre-gaps:** found for 2 tracks (7 and 12, 268 sectors each); track 13 and track 1 have none; for 12 tracks the scan answered `unknown`: the Q time disagreed with the sector it had read by thousands of sectors (for example Q says sector 6022 where 11895 was read), so the tool refused to place a pre-gap. Why the drive returns such Q times on this disc is not known (not investigated); the refusal is the designed behaviour, but it means pre-gaps are often unavailable on this disc.
- Still open: a pre-gap compared with an independent reference.
- The owner does not have the BB King disc (the EAC sheet and log came with an album ripped earlier), so that comparison cannot be made. A pre-gap reference needs a disc the owner holds that also has an EAC (or similar) sheet from the same pressing.

## foobar2000 and the sheet layout (2026-11-05)
The owner loaded the sheet from the full rip above (`Violin Concerto.cue`, EAC layout, `INDEX 00 26:31:32` under file 1) in foobar2000 and it refused: "Error parsing cuesheet: invalid index list (line 21)", the line after the `FILE` of track 3. Owner-reported results of a bisection, each loaded as a `.cue` file in foobar2000:

| Sheet | Result |
|---|---|
| Our sheet without any `INDEX 00` (the control) | loads |
| Our sheet with `INDEX 00` for track 2 (the original) | fails |
| `TRACK` before `FILE` for track 3 | fails |
| Zero-length `INDEX 00` for track 3 (a track with no pre-gap given one) | fails |
| Header `REM` and `CATALOG` lines removed | fails |
| Cut after track 2 | fails (no line number) |
| Track 2's pre-gap shortened to 1.8 s like EAC's, or set to EAC's own value `05:25:05` | fails |
| File names written `.wav` like EAC's sheet | fails |
| EAC's own sheet (BB King CD01, first two tracks, in a scratch folder next to two copied FLAC files), with `.wav` names as EAC wrote them, and with `.flac` names | both fail |

So foobar2000 rejects any `INDEX 00` that is in another file than the track's `INDEX 01`, whatever the values and names, including EAC's own lines. The same failure is reported against CUETools' per-track output (<https://github.com/gchudov/cuetools.net/issues/179>), where the maintainer calls it a known foobar2000 limit. **Unexplained:** earlier the full `BB King ... CD01.cue` in the owner's library had loaded and played in foobar2000 without a message; the cut-down copy of the same lines did not. Why was not found.

**The change (commit f3e3fce):** by default every `FILE` comes before its `TRACK` and the pre-gap is `REM PREGAP mm:ss:ff into the previous file` inside the track; `INDEX 00` in the EAC layout only with `cue --eac-index00`. Regenerated for the Beethoven disc from the existing scan and files (`discovery cue --subchannel reports/sub-a/scan.json --overwrite`; no new rip): the sheet has `CATALOG 0028941381828`, track 2 `REM PREGAP 26:31:32`, no `INDEX 00`. **foobar2000 loads it with no error (owner-reported)**; what it listed was not reported, so only "no error" is confirmed.
