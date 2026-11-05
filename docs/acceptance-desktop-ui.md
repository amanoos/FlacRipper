# Acceptance: `desktop-ui`

Spec: `SPEC-desktop-ui.md`. Filled in task by task; criteria not yet reachable say so.

## U2: host skeleton and IPC (2026-11-04)
| Check | Result |
|---|---|
| Protocol dispatcher refuses bad requests (version, id, type, unknown fields, bad drive, oversize) and never reaches the backend | Pass: 5 tests in `crates/app-core/src/ipc.rs` |
| Bridge matches replies by id, rejects errors and timeouts, ignores malformed replies | Pass: 6 tests in `frontend/tests/bridge.test.ts` |
| Disc screen shows drives and tracks as text, never markup | Pass: 7 tests in `frontend/tests/disc.test.ts` (a drive name of `<img onerror>` stays text) |
| Page is served only from files in the executable; only the app's own address is navigable; policy has no remote source | Pass by test: 4 tests in `desktop/src/assets.rs` |
| Real window, real drive end to end (`flacripper --smoke`, DUD1N with the Beethoven disc) | Pass: the window loaded the page over `app://`, the page listed 1 drive and read the disc through the bridge, showing 3 track rows and the status "Read the disc in G:." |
| WebView2 runtime present | Present on this Windows 11 machine (Evergreen 156.0.4314.58). **Not checked** on a clean Windows 10 machine |

## Not demonstrated, and known gaps (U2)
- The browser actually enforcing the Content-Security-Policy, refusing a navigation, and refusing a new window were not exercised in the live window; only the rules they use are tested.
- The window was not looked at by a person or screenshotted; the smoke run reads the page's text only. Visual checks of each state come with U3 and U4.
- The release build opens a console window (no `windows_subsystem` yet); packaging (U5) decides that.
- esbuild's install script was not run by npm (npm 11 asks for approval); the build works without it.
- Names screen, rip, cancel, result, settings, packaging: not started (U3 to U5).

## U3: names and settings (2026-11-04)
| Check | Result |
|---|---|
| Settings file: defaults when absent (and nothing written), save and read back, empty contact clears, refused changes write nothing, a damaged file is an error and never overwritten, only the two keys, no temp file left | Pass: 6 tests in `crates/app-core/src/settings.rs` |
| Lookup sends one request and saves the raw answer; a second lookup or a choice reads the saved answer and sends nothing; a failed request saves nothing | Pass: tests in `crates/app-core/src/names.rs` (fake network) |
| A chosen release becomes an `album.json` the rip's metadata reader accepts; a hand-edited `album.json` is never replaced; bad indexes refused | Pass: same tests |
| The contact reaches the request header and no file | Pass: `names.rs` test checks every file written; `ipc.rs` tests check the plan and lookup replies |
| A lookup is refused unless `confirmed` is exactly `true`; nothing is asked without it | Pass: `ipc.rs` test with five wrong spellings of confirmation and a counter |
| The page asks the engine for the plan first and sends the lookup only when the person presses Send; Cancel sends nothing; no contact means no Send button | Pass: 6 tests in `frontend/tests/app.test.ts` (a fake engine records every request) |
| Screens render text as text and label their fields | Pass: 9 tests in `frontend/tests/names.test.ts` |
| Looked at: the built page against a mock engine in the built-in browser (drive and disc, the confirmation with and without a contact, candidates with an approximate warning, the chosen names, the settings form) | Done; layout and wording read correctly in a narrow dark-mode pane |
| Real window and real engine: settings read through the real settings store, names button and settings fields present (`flacripper --smoke`, DUD1N with the Beethoven disc) | Pass |

## Not demonstrated, and known gaps (U3)
- **No live MusicBrainz lookup through the app yet.** Every lookup test uses a fake network. A live one needs your go-ahead and a click in the window.
- The window itself was not screenshotted; the visual check used the same built page in the browser pane, not the WebView2 window.
- CD-Text and "use a metadata file" as sources of names are not in this screen; they come with the Rip options in U4.
- The cover request is not part of the confirmation yet (it belongs to the rip step, U4); the confirmation today lists only the MusicBrainz request.
- The settings file was exercised with fake paths; the real `%APPDATA%\FlacRipper\settings.json` was only read (it does not exist yet), never written, in the smoke run.

## U4: rip screen, cancel, result (2026-11-04)
| Check | Result |
|---|---|
| Engine: step events in order (started, outcome, runner skips), a track-done event per track, rip and auto accept a caller-owned cancel token, the lookup step can be left out even online, the disc summary and the reason a run stopped are handed back | Pass: tests in `crates/workflow/tests/run.rs`, `rip_cmd.rs`, `auto_cmd.rs`, `events.rs` (5 new) |
| Job runner: one rip at a time, a second is refused, cancel reaches the running job, a panicking job does not leave it stuck; progress passed on once per whole percent | Pass: 6 tests in `crates/app-core/src/jobs.rs` |
| Protocol: `start` needs every field; a rip with a cover is refused unless `confirmed` is exactly `true` (five wrong spellings tried); a refused start starts nothing; `cancel` and `open_folder` take no path; events are id-less JSON; every rip ends with `finished` or `stopped` | Pass: 8 new tests in `crates/app-core/src/ipc.rs` |
| Page: options and labels; the plan is shown before any cover request; Send starts with `confirmed:true`; Cancel starts nothing; no cover and nothing to tell starts straight away; live progress and the result in the engine's words; Cancel button; Open folder sends no path; a stopped rip says nothing was replaced; the Rip button is disabled while a rip runs | Pass: 30 new frontend tests (`rip.test.ts`, `rip-flow.test.ts`); 60 frontend tests in all |
| The page holds no status logic, no network calls and no markup building | Pass: `no-status-logic.test.ts` scans every source file |
| Looked at: confirmation, live progress, result with a "Recovered, unverified" state, in the built-in browser against a mock engine | Done; read correctly. One defect found there (the Rip button stayed enabled during a rip) was fixed test-first |
| **Hardware: the whole path through the real window on the DUD1N with the Beethoven disc** (`flacripper --smoke-rip`, separate settings file pointing at `reports/ui-a`, cover off so no network) | **Pass**: the page pressed Start in the real WebView2 window; 45 distinct progress readings (`pass 1: 2%` ... ) appeared; all three tracks `secure`, FLAC checks passed; the result screen showed "Securely extracted, not database verified" and the note that a missing match is not a defect; summary valid, offset not validated (native alignment), no request listed, no contact in any file |
| The window rip's audio against the earlier `discovery auto` rip of the same disc | **Pass**: all three PCM files have the same SHA-256 |

## Not demonstrated, and known gaps (U4)
- **Cancel through the window on hardware was not run.** It is covered by the job-runner test, the protocol test and the page test, and `rip_all`'s own cancel tests, but not exercised on the drive from the window.
- **The cover request through the app was not run live**, and no names were chosen in the window rip, so no CUE sheet, cover or names path ran in the window. Those paths are the same engine code as `discovery auto`, which was run live earlier.
- **"Open folder" was not exercised** (it starts Windows Explorer; only the page's request and the engine's refusal are tested).
- The first window attempt did not start the rip: with no names chosen the page asks for a confirmation ("plain track numbers, no CUE sheet") that my test driver did not press. That is the intended behaviour; the driver was fixed.
- When checked, a `flacripper.exe` from the smoke run was still alive after its result had been printed; it was stopped by hand. Whether the smoke driver's exit is reliable is not established (it is a test aid, not part of the app).
- Progress lines come at most once per whole percent; how it feels on a very fast or very slow drive was not judged.
- Still not started: CD-Text and a metadata file as sources of names, an explicit overwrite choice, packaging and the clean-machine test (U5).
