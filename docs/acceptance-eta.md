# Acceptance: `eta` (rip time estimate and progress panel)

Spec: `SPEC-eta.md`. Filled in task by task.

## E0: measurement on the DUD1N (2026-11-04)
Real rips of the Beethoven/Mutter disc (3 tracks, 217,307 audio sectors), one track at a time with `discovery rip --flac --flac-level 8`, every progress line stamped with the clock. Drive: hp HLDS DVDROM DUD1N, firmware MDM2. Nothing else was running.

| track | sectors | read, both passes | read speed | encode and FLAC check | rate per mm of radius |
|---|---|---|---|---|---|
| 2 (middle) | 51,332 | 202 s | 509 sectors/s (6.8x) | 11.5 s (10.5 MB/s) | 11.9 |
| 3 (outer end) | 46,235 | 163 s | 567 sectors/s (7.6x) | 10.9 s (10.0 MB/s) | 12.05 |
| 1 (innermost) | 119,740 | 613 s | 390 sectors/s (5.2x) | 27.5 s (10.2 MB/s) | 12.0 |
| whole disc | 217,307 | 978 s (16.3 min) | 444 sectors/s (5.9x) | 50 s (10.2 MB/s) | 12.0 |

- **Shape:** this drive reads faster towards the outside. Within a pass each 10% step took about 9% less time at the end than at the start; track 1's first 10% took 39 s against 12 s for track 2's and 8 s for track 3's. Taking the radius from the sector number (a spiral of constant pitch from 25 mm, reaching 58 mm at 333,000 sectors) the rate per millimetre of radius is the same for all three tracks to within 1%. That is the model `estimate.rs` uses: time = the integral of 1 / (rate per mm x radius) over each track's own sector range.
- **Sub-channel scan:** 6.5 s and 5.0 s for the 3-track disc, about 2 s per track.
- **Whole run:** about 17 minutes for this 48-minute disc (read and encode), plus the scan.
- **What this is not:** one drive, one disc, one afternoon. Other drives may read at constant speed (the model would fit them less well; their history calibrates the average and the live estimate corrects the rest). A scratched disc was not measured.

## E1: `estimate.rs` (2026-11-04)
| Check | Result |
|---|---|
| The model reproduces the measured disc: tracks 2, 3 and 1 within 2%, the whole read within 1% | Pass (a regression anchor built from the real measurements) |
| The rate per mm is recovered from a timed read | Pass |
| The same number of sectors takes less time further out; a longer disc takes longer but not in proportion to its sectors | Pass |
| Encoding and a per-track scan are added; a faster drive reads proportionally faster; empty or backwards ranges cost nothing; data tracks are not counted | Pass |
| History: median of the samples, per drive, last 5 kept, no history gives the typical figures and says so, absurd samples refused, damaged file is an error and untouched, file holds only numbers and the drive name | Pass: 21 tests |
| The typical figures are below the measured ones, so an unknown drive tends to finish early | Pass (10.0 against the measured 12.0 per mm) |
