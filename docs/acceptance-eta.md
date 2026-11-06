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

## E2-E4: the live tracker, the wiring and the page (2026-11-04)
| Check | Result |
|---|---|
| `LiveEta` (events plus a clock reading in, remaining time out): with a right estimate the figure runs down to zero and never rises; halfway it is within 5% of what is really left; a pessimistic estimate converges as reading goes on; a slow stretch raises the time left and lowers the shown speed; "estimating" until 3% of the work or 10 s of reading; the fraction never goes backwards; odd input does not panic | Pass: 16 tests in `crates/app-core/src/live_eta.rs` with a scripted rip on the measured disc (injected clock, no sleeping) |
| A finished rip yields a believable history sample close to the drive it ran on; a cancelled one yields nothing | Pass |
| Protocol: `plan_rip` carries the estimate (whole seconds, the basis kind and its words) and now requires the scan flag; the `eta` event is id-less JSON with plain numbers, at most once a second; the finished event carries `took_seconds` | Pass: tests in `ipc.rs`, `live_eta.rs` |
| Page: the estimate sentence after the disc is read, asked again when the scan option changes (the scan changes the time); no sentence when the engine has none; the timing panel from the engine's eta numbers; "Took 11 min 42 s" on the result; no estimate arithmetic in the page (the guard test bans the model's names) | Pass: 20 new frontend tests, 97 in all |
| Looked at: the sentence under the options and the live panel in the built-in browser against a mock engine | Done |
| `discovery eta`: the text, the parts, the basis, "not included" without the scan, a history problem mentioned without stopping it, help text, usage error | Pass: 7 unit tests and 2 CLI tests |

## E5: the window timing runs on the DUD1N (2026-11-05)
Beethoven/Mutter disc (3 audio tracks, 217,307 sectors), ripped through the real window (`flacripper --smoke-rip`: the page presses Start with the cover off, the CUE sheet and the sub-channel scan on, no names), with the history, settings and output folders isolated under `reports/`. Each run's page text was captured every 20 s.

### Run 1: no history (typical figures)
- **Estimate before the rip:** "Expect about 21 min ... (typical speed; this drive has no history yet)", worked out as 20 min 37 s. **Real time: 17 min 15 s (1,035 s).** The early figure was 19.5% too high. That is by design (the typical figures are set below what the DUD1N measured), and the sentence said "typical speed".
- **Live figure:** at 15 s (still "estimating") the remaining time was 17.6% too high; from about 2 minutes on it stayed within about 1% of what was really left (readings every 20 s). The figures near the end that look 20 to 25% off are the page's own "about N min" rounding (for example "about 2 min" shown for 96 s), not the estimator.
- **One real flaw:** at the change from pass 1 to pass 2 on track 1 (about 316 to 355 s), "time left" jumped 17 to 29% too high for about 40 s (840 and 900 s shown against 718 and 699 s real). The shown speed fell from 6.3x to 3.5x: the drive seeks back to the start of the track and reads slowly for a while.
- **Saved to the history:** read rate 12.01 per mm (E0 measured 12.0), encode 9.77 MB/s, scan 2.18 s per track.

### Run 2: history of one rip
- **Estimate before the rip:** "about 17 min (based on this drive's last 1 rip)", 17 min 15 s. **Real time: 17 min 14 s (1,034 s).** This agreement is **not independent evidence**: the history came from the same disc on the same drive a few minutes earlier. What it shows is that the model, calibrated by one rip, reproduces that disc to the second.
- **Live figure:** the same pattern: first reading (estimating) 1,035 s against 1,034 s; median absolute error 3.2% over the run (with the page's rounding); the same pass-change transient (+17 to +20% at 316 to 336 s).
- **A first fix did not cure it.** Restarting the observation window at a pass change (committed, with a test that passed) left the real transient unchanged, because the slow reading is the drive's own for about 30 s after its seek, not a window artefact. This was found only by the second hardware run.

### The second fix
Ignore the drive's speed for the first 20 s after a pass or a track starts (use the long-run speed until the recent window has settled data). Test first: a scripted drive that loses 6 s seeking and then reads at 75% speed for 20 s; the old code was 28.6% off at the worst point, the new code is within 10% of what is left or 12 s (the seek and settling of the last pass cannot be known beforehand). 16 tests pass; whole workspace 1,111 Rust and 97 frontend tests.

### Run 3: history of two rips, with the settling fix (2026-11-05)
- **Estimate before the rip:** "about 17 min (based on this drive's last 2 rips)". **Real time: 17 min 15 s (1,035 s).** Same disc again, so again not independent evidence.
- **Live figure:** 51 readings every 20 s. From 2 min on, median absolute error 3.3% of what was really left (this includes the page's "about N min" rounding); worst 20.2%.
- **The pass-change transient is NOT gone.** Track 1, pass 1 to pass 2:

| Elapsed | Shown left | Really left | Error |
|---|---|---|---|
| 296 s | about 12 min | 739 s | -3% |
| 316 s | about 14 min | 719 s | +17% |
| 336 s | about 14 min | 699 s | +20% |
| 355 s | about 12 min | 680 s | +6% |
| 377 s | about 11 min | 658 s | +0% |

  These are the same figures as run 2 (840 s shown at both 316 s and 336 s). The shown speed fell from 6.3x to 3.5x and recovered to 4.2x, then 6x by about 10 min. **The second fix passed its scripted test and did nothing measurable on the real drive.**
- **Other readings over 12% off (with at least 60 s really left):** 878 s (+15%), 938 s (+24%) and 957 s (+54%, "about 2 min" against 78 s really left). These are in track 3 where the pass changes (speed dips to 6.5x at 957 s) and where the rounding to whole minutes is coarse; not analysed further.
- **Likely cause (a hypothesis, not measured):** while the recent window is empty after a pass change, the estimator falls back to the cumulative rate, and that rate includes the seek and the slow settling as read time with no sectors read. The scripted drive did not reproduce that because its seek was too small relative to the elapsed time. Not tested.

### What E5 shows, and what it does not
Shown on the DUD1N with one disc (Beethoven/Mutter, 3 tracks, clean):
- the model reproduces the real duration to within about 1% once its speed is calibrated, and within 19.5% from typical figures (cautious by design);
- the live figure is within about 3% (median) from 2 minutes on;
- the estimate sentence, the live panel and the "Took ..." line work through the real WebView2 window.

**Closed 2026-11-05 at the owner's request. The pass-change over-estimate (E6) is fixed and was confirmed on the drive in run 4. The owner decided to leave the remaining late-rip inconsistency (partly the page's rounding to whole minutes). Accepted as not demonstrated: history-based estimates on a different disc than the one they were calibrated on, a second drive, a scratched or slow disc, and the seek and settle time per pass (about 11 s) which is not in the model.**

**Not demonstrated:**
- the pass-change over-estimate (+17 to +20% for about 40 s per track) was still present at the time of run 3 (this list was written before the fix); it was fixed as E6 and run 4 on the drive shows it gone (see "Run 4" below);
- history-based estimates were only checked on the disc they were calibrated on; no second, different disc;
- only one drive; the model assumes a drive whose speed follows the radius (CAV) and was not checked on another kind;
- a scratched or slow disc was not measured; the estimate says it takes longer and does not predict by how much;
- the seek and settling time per pass (about 11 s) is not in the model;
- cancel from the window on hardware, the live cover through the window, a screenshot of the real window, the clean-PC run, the missing-WebView2 path and reduced motion were not tried.

### Run 4: the E6 fix (2026-11-05)
Change: while the recent-speed window is empty after a pass or track change, the figure uses the last settled speed instead of the average over the whole run (which counted the seek as reading). Found by reasoning about the page asking every second during the seek, not by the earlier scripted test; new test with a 60 s seek was red (106 s above allowance), then green.
- **Estimate before the rip:** about 17 min (history). **Real time: 17 min 12 s (1,032 s).** Same disc again; not independent.
- **Live figure:** 51 readings; from 2 min on the median absolute error was 3.0% of what was really left, worst 16.1%.
- **The pass-change transient is gone on the drive.** Track 1, pass 1 to pass 2:

| Elapsed | Shown left | Really left | Error |
|---|---|---|---|
| 296 s | about 12 min | 736 s | -2% |
| 316 s | about 12 min | 716 s | +1% |
| 336 s | about 11 min | 696 s | -5% |
| 355 s | about 12 min | 677 s | +6% |
| 377 s | about 11 min | 655 s | +1% |

  (Runs 2 and 3 showed +17% and +20% at 316 s and 336 s.)
- **Readings still over 12% off with at least 60 s left:** 818 s (+12%), 877 s (+16%), 937 s (+26%: "about 2 min" against 95 s). They are in the last track; the page rounds to whole minutes there, so "about 2 min" covers 90 to 150 s. Not a modelled defect, but not separated from one either.
- **Same limits as before:** one disc, one drive; a single run per change, so run-to-run spread is not known.
