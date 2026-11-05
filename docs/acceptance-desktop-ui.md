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
