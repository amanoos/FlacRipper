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
