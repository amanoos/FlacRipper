# Spec: `eta` (Deliverable B, twelfth module): how long a rip will take, and a progress panel that shows it

**Depends on:** secure-rip (the two passes and their progress events), the TOC, app-core (events, jobs, protocol), the desktop UI · **Status:** draft, needs your decisions (see Open Questions)

## Objective
Before a rip starts, say roughly how long **this particular disc** will take on **this drive**. While it runs, show elapsed time, time remaining, and read speed, and keep the remaining-time figure honest as the real speed becomes known. After it ends, show how long it really took and remember it, so the next estimate on this drive is better.

Success looks like: for the Beethoven disc the window says "About N min, based on this drive's last 3 rips" before Start, shows a panel with elapsed, remaining and speed during the rip, and the remaining time converges on the real finish; the final time is within a stated margin of the early estimate on a clean disc.

## What an estimate is made of (all of it measurable)
- **Work to do** comes from the disc itself: the audio tracks' sector counts from the table of contents. A secure rip reads **every sector at least twice** (pass 1 and pass 2), so reading is `2 x sectors`, plus re-reads that bad sectors cause.
- **Read speed** is a property of the drive (and the disc's condition): sectors per second. An 80-minute disc is about 360,000 sectors; at 8x (600 sectors/s) one pass is 10 minutes.
- **Encoding and the FLAC check** per track: CPU time, roughly proportional to the audio size and the compression level.
- **The sub-channel scan**, when asked for: a fixed cost of a few dozen seconds, measured.
- **What cannot be known beforehand:** how many sectors will need re-reads. A scratched disc can take many times longer. The estimate says so instead of pretending: it is for a clean disc, and the live figure corrects it.

## Assumptions
1. Estimates are labelled "about" and come with their basis in words ("based on this drive's last 3 rips" or "typical speed; this drive has no history yet"). They are never shown as a promise and never as a precise number.
2. The estimate never changes what the rip does. It reads nothing from the disc beyond what the table of contents already gave (see Open Question 1 for the optional speed test).
3. History is local, per drive model and firmware, holds only numbers (no titles, no paths, no contact), and can be deleted by deleting one file.
4. All arithmetic lives in Rust (`app-core`) and is unit-tested; the page only formats what it is sent.

## Behavior
1. **Before the rip (`plan_rip` gains an `estimate`).** `{ total_seconds, read_seconds, encode_seconds, scan_seconds, sectors, basis }` where `basis` is `history` (median of the last up to 5 rips on this drive) or `typical` (a fixed default). The window shows it on the Rip card as one sentence, and again as a breakdown on demand.
2. **During the rip (a new `eta` event, about once a second).** `{ elapsed_seconds, remaining_seconds, speed_x, overall_fraction }`. Remaining time is the remaining reading work divided by the **observed** speed (smoothed), plus the remaining encoding and scan estimates. Early in the rip, before enough has been read for a stable speed, the figure is the pre-rip estimate minus elapsed time, and the panel says "estimating". A slow stretch (re-reads) lowers the speed and so raises the remaining time, as it should.
3. **After the rip.** The final event carries the actual `total_seconds`. The result screen shows "Took 11 min 42 s". If the rip was clean (all tracks finished, not cancelled), its measured read speed and encode speed are added to the history for this drive. A cancelled or failed rip adds nothing.
4. **The panel.** A progress component with: overall progress bar, "Elapsed", "About N min left" (or "estimating"), the current speed as a CD multiple ("8.2x", 1x = 75 sectors per second) and the current track and pass. It replaces the plain "Overall: N%" line. It uses real numbers only; it does not animate a made-up speed.
5. **Disc differences.** A short disc gets a short estimate and a long one a long estimate because the work comes from its own table of contents. A disc with a data track estimates the audio tracks only.

## Commands (new)
```
Run:  discovery eta --drive G:      # prints the estimate for the disc in the drive; reads the table of contents only
```
The window needs no command: `plan_rip` carries the estimate.

## Project Structure
```
crates/app-core/src/estimate.rs     Throughput, History (strict file), estimate(), LiveEta (smoothing and remaining time)
crates/app-core/src/{events,jobs,ipc,auto_cmd}.rs    the eta event, plan_rip estimate, recording a clean rip's speeds
frontend/src/screens/timing.ts      the progress component (formatting only)
docs/eta.md, docs/acceptance-eta.md
```
History file: `%APPDATA%\FlacRipper\history.json`, next to `settings.json` (strict read like it; a damaged file is shown as an error and not overwritten).

## Code Style
Same as the other crates: pure functions, typed errors, no `unsafe`.
```rust
pub struct Throughput { pub read_sectors_per_sec: f64, pub encode_bytes_per_sec: f64, pub scan_seconds: f64 }
pub fn estimate(sectors: u32, level: u8, scan: bool, t: &Throughput) -> Estimate;
pub struct LiveEta { /* observed speed, smoothing, remaining work */ }
impl LiveEta { pub fn on_pass(&mut self, now: Instant, track: u8, pass: u8, done: u32, total: u32); pub fn snapshot(&self, now: Instant) -> EtaSnapshot; }
```

## Testing Strategy
- **Pure maths:** the estimate for known sector counts and speeds; two discs of different length give proportionally different estimates; a data track is excluded; the encode and scan terms; `typical` versus `history` basis.
- **History:** median of the last 5; a bad sample (zero or absurd speed) is rejected; per-drive keys do not mix; a damaged file is an error and untouched; only numbers are written (no titles, paths or contact).
- **LiveEta:** with a scripted stream of progress events at a steady speed the remaining time converges to zero at the true finish; a slow stretch raises the remaining time; before enough data it reports "estimating" and uses the pre-rip estimate; pass 1 to pass 2 and track changes do not make the figure jump backwards by more than the smoothing allows. Injected clock, no sleeping.
- **Protocol and page:** `plan_rip` carries the estimate; `eta` events are id-less JSON and throttled; the panel shows the given numbers and the right words for `typical` and `history`, never an exact-sounding figure; the guard test still passes (no status logic).
- **Hardware:** a timed rip of the Beethoven disc through the window: record the early estimate, the final live estimate over time and the real duration in `docs/acceptance-eta.md`, with the honest error. Without history the first estimate uses the typical speed, which is measured on this drive as part of task E0.

## Tasks (proposed order)
- **E0: measure** (S): time a clean rip on the DUD1N (read speed per pass, encode time per track, scan time) to set honest typical defaults and to learn the real shape of the speed (outer tracks read faster than inner ones on a CD).
- **E1: `estimate.rs`: estimate and history with tests** (M)
- **E2: `LiveEta` with tests** (M)
- **E3: protocol and engine wiring: `plan_rip` estimate, `eta` event, recording a clean rip** (M)
- **E4: the progress panel and the Rip card sentence, with tests and a visual check** (M)
- **E5: `discovery eta`, docs, hardware timing run, acceptance** (S)
Checkpoint after E3 and at the end.

## Boundaries
- **Always:** tests first; estimates say "about" and their basis; numbers only in the history file.
- **Ask first:** the history file and its format (this spec proposes them), anything that reads the disc beyond the table of contents (Open Question 1), a new dependency (none expected).
- **Never:** promise a time; hide that a scratched disc will take longer; let the page compute or reword the estimate; store anything but numbers in the history; change what the rip reads or how it decides statuses.

## Success Criteria
1. Two discs of different lengths on the same drive give estimates in proportion to their audio sectors (test).
2. With a history of earlier rips the estimate uses it and says so; with none it uses the typical speed and says so (test).
3. The live remaining time converges to zero at the true finish in the scripted-event test and rises when speed drops (test).
4. A clean rip adds one sample to the drive's history; a cancelled or failed one adds none; the file holds only numbers (test).
5. The window shows the sentence before Start and the panel during the rip; the page contains no estimate arithmetic (guard test).
6. On the Beethoven disc, the early estimate is within a margin recorded in the acceptance sheet (the margin is reported as measured, not promised).
7. Lint, format, whole workspace tests pass; the hardware timing run is recorded.

## Open Questions
1. **Where does the pre-rip estimate come from?** (a) The drive's own history, falling back to a measured typical speed (proposed: it reads nothing extra and gets better with use). (b) A short speed test before each rip that reads a few seconds from the middle of the disc (a better first estimate on a new drive, but it reads extra sectors and takes seconds). (c) No estimate before Start; live only.
2. **History file.** Proposed: `%APPDATA%\FlacRipper\history.json`, numbers only, last 5 clean rips per drive model and firmware. Alternative: keep nothing between runs and use the typical speed every time.
3. **Scratched discs.** Proposed: the estimate is for a clean disc and the panel says so; the live figure corrects it. No attempt to predict damage from the table of contents.
4. **Command line.** Proposed: add `discovery eta` and show the same live line in the CLI's progress output. Alternative: the window only.

## As-built notes
- **E0/E1 (2026-11-04):** the measurement (see `docs/acceptance-eta.md`) showed the drive's read rate rising strongly with position on the disc (390, 509 and 567 sectors per second over three tracks), so the model is not "sectors divided by a flat speed". It integrates over each audio track's own sector range with a drive constant, the rate per millimetre of radius (about 12.0 on the DUD1N, within 1% on all three tracks), and the history stores that constant. The sub-channel scan is modelled per track (about 2 s each). `estimate(ranges, scan, speeds, basis)` takes the disc's audio sector ranges instead of a sector count. Typical figures for a drive with no history are set below the measured ones (10.0 per mm, 9 MB/s, 2.5 s per track).
- **E5 (2026-11-05):** three window runs on the DUD1N. Early estimate from typical figures was 19.5% high (cautious by design); with history 17 min 15 s against 17 min 14 s and 17 min 15 s (same disc, not independent). The live figure has a median error of about 3% from 2 minutes on. A pass-change over-estimate of 17 to 20% for about 40 s remained after two fixes (window restart, then a 20 s settling period); the second passed its scripted test but made no difference on hardware. Hypothesis: the cumulative-rate fallback counts the seek as read time. Fixed in E6 (last settled rate used while the window is empty; run 4 on the drive: +1% and -5% where runs 2 and 3 had +17% and +20%); see `docs/acceptance-eta.md`.
