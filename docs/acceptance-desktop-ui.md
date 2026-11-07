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
| The page sends the MusicBrainz lookup by itself, with `confirmed:true`, when a disc is read (also after Look again), and sends no cover request; a failed lookup shows the reason and the button, whose plan must be seen and confirmed; Cancel sends nothing (changed 2026-11-07 at the owner's request, replacing the plan-first rule for this lookup) | Pass: tests in `frontend/tests/app.test.ts` (a fake engine records every request). Not demonstrated: a live automatic lookup in the real window |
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

## U5: packaging, start-up errors, docs (2026-11-04)
| Check | Result |
|---|---|
| Start-up error text says what failed and, for the web view, what to install; file location rule; plain Notepad text | Pass: 4 tests in `desktop/src/startup.rs` |
| Release build has no console window | Pass: the PE subsystem of the packaged `flacripper.exe` is 2 (GUI); `discovery.exe` stays 3 (console) |
| `scripts/package.ps1` builds the page (and runs its tests), both release executables, a README and SHA-256 sums, and zips them | Pass: `dist\FlacRipper-0.1.0.zip`, 4.1 MB (`flacripper.exe` 4.6 MB, `discovery.exe` 5.1 MB); the script refuses to overwrite an existing package |
| The shipped checksums match the shipped files after extraction | Pass (all three files) |
| First run of the extracted package from a fresh folder, with a profile that has no settings file and the output redirected to a file (`flacripper --smoke`, DUD1N with the Beethoven disc) | Pass: the window listed 1 drive, read the disc (3 rows), showed the names button and the two settings fields; it exited 0; no settings file was created by merely running it; no `error.txt` was written |
| Whole workspace after U5 | Pass: 1050 Rust tests and 60 frontend tests; lint and format clean |
| Docs: `docs/desktop-ui.md` (what it is, build and test commands, the rules it keeps, the smoke modes), `desktop/package/README.txt` (for whoever opens the package), `docs/ipc-protocol.md` | Written |

## Not demonstrated, and known gaps (U5)
- **No clean machine.** The check was a fresh folder and a fresh settings profile on the development machine, which has Node, Rust and the WebView2 runtime installed. Success criterion 2 (starts on a clean Windows 11 machine with nothing installed but the app) is **not demonstrated**, and a clean Windows 10 machine was not tried.
- **The missing-runtime path was not exercised.** The start-up error text and file are tested, but no machine without WebView2 was available to show that the window really fails there and that Notepad opens the message.
- The package is **not code-signed**; Windows may show a SmartScreen warning. `flacripper.exe` carries the record icon as a resource (since 2026-11-07); no version resource is embedded.
- Settings polish was limited to what U3 built (output folder and contact as text fields with validation messages). There is no folder-picker dialog (it needs native dialog code); the output folder is typed.
- No installer; the package is a folder and a zip, as the spec's first version said.
- The CD-Text and metadata-file sources of names and an explicit overwrite choice, listed as planned in the protocol doc, are not built.
- Cancel from the window on hardware and the live cover lookup through the app (also listed under U4) are still not demonstrated.

## Clean-machine test: how to run it, and what is and is not done (2026-11-04)
I could not run this myself: there is no second PC reachable from here, and Windows Sandbox is not installed on the development machine (enabling it needs administrator rights and a reboot, which I did not do). What exists instead is a check the owner (or anyone) can run on a clean PC.

**To run it:** copy `dist\FlacRipper-0.1.0.zip` to the other PC (a Windows 10 or 11 PC with no developer tools is the test), extract it, open PowerShell in the extracted folder and run
`powershell -ExecutionPolicy Bypass -File check-this-pc.ps1`. It changes nothing on that PC (settings and output go to a temporary folder it removes), takes about 10 seconds, and writes `check-this-pc-result.txt` next to itself with: the Windows version, whether the WebView2 runtime is installed, whether Node/Rust are present (a clean PC has neither), the optical drives found, whether the window started and loaded its page, and a one-line RESULT. Send that file back, plus a screenshot of the window if you can open `flacripper.exe` yourself with a CD in a drive.

| Check | Result |
|---|---|
| The checker reports a pass on a package that works | Pass: run from a fresh extraction on the development machine ("the window started, loaded its page and talked to the engine") |
| The checker reports a failure when the program does not start | Pass: run with a program that runs but shows no window ("did NOT start cleanly"); and with no program next to it ("flacripper.exe is not next to this script", exit 1). This test also caught and fixed a false failure in the checker's own title match |
| `scripts\package.ps1 -Force` rebuilds the package including the checker | Pass: 4.1 MB zip with `check-this-pc.ps1`, README updated |
| **A run on an actual clean PC** | **Not done. Waiting for the owner's result file.** Until it exists, success criterion 2 stays "not demonstrated" |

## Fix found while polishing the UI (2026-11-04): names, cover and scan are bound to the disc
**Defect:** the window (and `discovery auto`) stored the chosen names, the cover and the sub-channel scan under fixed names (`album.json`, `cover.jpg`, `subchannel-scan.json`) in the one output folder. After ripping disc A, inserting disc B and pressing Rip without choosing names would have tagged B with A's names (if the track counts matched) and embedded A's cover; a leftover scan made the rip fail. None of the live runs recorded in this sheet hit it (each used one disc), but the design allowed it.
**Fix:** the files carry a tag taken from a hash of the disc's own table of contents (`album-<tag>.json`, `cover-<tag>.jpg|png`, `subchannel-scan-<tag>.json`); the window asks the engine for the cover of the disc in the chosen drive only. Tests: another disc's names, cover and scan in the same folder are not used (`auto_cmd`), tags are stable per disc and differ between discs, a cover for another disc is never returned (`cover_view`), `get_cover` takes a drive. Files written by the earlier builds under the old names are simply not picked up.

## UI redesign: "vinyl and light" (2026-11-04)
Requested by the owner while waiting for AccurateRip's reply (look: vinyl-and-light; the album cover shown). Presentation only; no ripping, status or network logic changed (apart from the per-disc fix recorded above and one new read-only request, `get_cover`).

| Check | Result |
|---|---|
| Disc graphic (`DiscArt`): label shows the cover or the accent colour; only an inline PNG or JPEG is ever accepted as a label picture (http, https, file, javascript, SVG and non-image data URLs are refused); spins only while a rip runs; the ring fills with the engine's real counts and stays within 0 to 100% | Pass: 8 tests in `frontend/tests/art.test.ts` |
| Overall progress is worked out from the engine's own counts (tracks done plus the two passes of the current track) and shown as "Overall: N%" | Pass: `overallFraction` and page-flow tests |
| The page asks for the cover of the disc in the chosen drive, puts it on the label and on the result, and refreshes it when the rip's cover step finishes; no cover for this disc means no picture | Pass: 5 new page-flow tests, 2 result tests |
| `get_cover`: returns the stored cover as a `data:` URL only for this disc; refuses files that are not JPEG/PNG, empty, or over 2 MB; takes a drive and no path | Pass: 7 tests in `cover_view.rs` and `ipc.rs` |
| The guard test still holds: no status words, no network calls, no markup building, no remote address (the SVG namespace name is the one allowed string) | Pass |
| Looked at in the built-in browser against a mock engine, dark and light themes: header and logo, numbered step cards, the disc with the progress ring and "Overall" while a rip runs, the cover on the disc label and large on the result | Done. Read well in both themes. One change came out of it (the plain label is now the accent colour) |
| Real window with the new page (`flacripper --smoke`): drive, disc rows, names button and settings fields present, `get_cover` answered by the real engine | Pass |
| Whole workspace | Pass: 1062 Rust tests, 76 frontend tests, lint and format clean |

## Not demonstrated, and known gaps (UI redesign)
- **No screenshot of the real WebView2 window**, only of the same page in the browser pane. The smoke run reads the page's text. Rendering differences between the two are not ruled out (the page uses `color-mix()` and `:has()`, which the WebView2 runtime on this machine supports; an older runtime on another PC might not, in which case the colours and the result layout fall back to plainer ones).
- **A real cover through the window:** the cover step on real hardware was not run for this redesign; the cover shown in the visual check was a generated picture from the mock. The real-cover path is the one `discovery auto` used earlier, plus the new `get_cover`.
- **Reduced motion** is implemented in the stylesheet but was not observed (the browser pane cannot emulate it).
- Keyboard focus rings and contrast were checked by eye only, not with an accessibility tool.
- Nothing here changes any status wording: colour and motion carry no verdict, the state and statuses are shown exactly as the engine words them.

## Cancel through the real window on the DUD1N (2026-11-06)
Beethoven/Mutter disc, output folder `reports\ui-try`, then `reports\ui-try3`. The owner pressed Start (cover, CUE sheet and sub-channel scan on) and then Cancel a few seconds into track 1.
- Folder after the cancel: no finished FLAC, a 0-byte `track01.pcm.partial`, a rip log "Run: cancelled (cancelled by the user); this log and the output file are partial", a disc summary with the rip step "run cancelled, exit code 130", no network requests, `contact: null` in settings. The pre-existing files (scan, history, saved MusicBrainz answer) were untouched. The cancelled run added nothing to the timing history.
- The window returned to a usable state with Open folder and the summary path shown.
- **Two wording faults found and fixed (commit 61ec5e9):** the page said nothing about the run having been cancelled, and the FLAC check column said FAILED for a check that never ran. The engine now sends `run_status`, `run_text` and a per-track `flac_check` in fixed words; the page only shows them. Tests in `crates/workflow/tests/summary.rs`, `crates/app-core/src/ipc.rs`, `frontend/tests/rip.test.ts`. Rebuilt app tried by the owner: "Cancelled by you. The rip stopped before it finished; unfinished files are marked partial." and "not run (the rip was cancelled)", no FAILED.

**Checkpoints 15, 16 and 17 closed 2026-11-06 at the owner's request. Accepted as not demonstrated:** a run on a clean PC (no spare PC; the missing-WebView2 path with it), reduced-motion behaviour, focus-ring and contrast checks with tooling, a long (non-cancelled) rip through the window beyond the E5 runs, the live cover lookup through the app, and a cancel late in a track or during encoding. The cancel was exercised once, early in track 1; "Open folder" was not separately confirmed by the owner.

## Portable layout (2026-11-06)
Change: settings, history, the start-up error file and the WebView2 cache now live beside `flacripper.exe` (the executable's own folder), nothing is read from or written to `%APPDATA%`/`%LOCALAPPDATA%`, and nothing is passed on the command line (`docs/desktop-ui.md`, "Portable layout").
- Unit tests: `crates/app-core/src/portable.rs` (folder from the executable path, fallback to the current folder, every file directly in it), `settings.rs` (default output folder is `Rips` beside the program and a full path), `desktop/src/startup.rs` (error file beside the program, temp folder when it is read-only). 1124 workspace tests pass, clippy and fmt clean.
- Run on the DUD1N machine: the release exe copied alone into a fresh temp folder and started from a different working directory with no environment overrides: the window started, read the drive and the disc, created only `WebView2Data` beside the exe, nothing in the working directory, no `FlacRipper` folder under `%LOCALAPPDATA%`. The package zip was unzipped into another folder and `check-this-pc.ps1` run from there (which now runs a copy of the exe in a temporary folder): "the window started, loaded its page and talked to the engine", the extracted folder unchanged apart from the result file.
- Not demonstrated: saving a setting and a finished rip's history through the real window in a moved folder (covered by unit tests only); a read-only folder; Windows 10; a clean PC. Old `%APPDATA%` settings are not migrated by design (the contact is never copied silently).

## Drive profile (2026-11-06, owner request)
Request: when the application runs the first time it builds a profile of the CD drives it can use for ripping. Owner's decisions: the first run records identity and what each drive advertises (no disc needed) and adds the disc check the first time a disc is in the drive; an optional per-drive read offset is part of the profile, applied when ripping and always labelled not validated unless a recorded measurement says so. New file `drives.json` (schema 1.0, approved by the owner's choices; `docs/drive-profile.md`); protocol requests `get_profiles`, `rebuild_profiles`, `set_offset`; a "Your drives" section in the window.
- Tests: `crates/app-core/src/profile.rs` (the verdict and every reason, merge keeps offsets and disc checks, strict file, offset range, two drives of one model), `ipc.rs` (the three requests, strict arguments, validated vs not validated), `frontend/tests/profile.test.ts` and `app.test.ts` (shown from the engine's words, key and offset sent, non-numbers refused, rebuild only when asked). 1161 Rust and 112 page tests pass, clippy and fmt clean.
- On the DUD1N, first start of the built `flacripper.exe` copied alone into a fresh folder (no `drives.json`): it created `drives.json` beside the exe with the drive `hp HLDS | DVDROM DUD1N | MDM2` usable, advertised CD-DA commands, C2 pointers, stream accurate and CD-Text, disc types DVD-ROM and CD-ROM, and a disc check `toc_read` (3 audio tracks; the Beethoven disc was in the drive).
- Not demonstrated: a second drive or a drive that cannot be used (the reasons are covered by unit tests only); a rip through the window with an offset set (the offset reaches the rip through `AutoArgs.offset` and `resolve_offset`, tested separately, not run end to end); a second start of the same folder (covered by unit tests, not re-run); the look of the new section in the real window. The advertised "stream accurate: yes" is the drive's own claim; the project still records Accurate Stream behaviour as unknown (`docs/prd-17-decisions.md`).

## Window icon (2026-11-07)

Shown: the running release window answers WM_GETICON with a non-empty small icon (title bar) and big icon (task bar, Alt+Tab); an enlarged render of the pixels was looked at (record, warm label, spindle hole, readable at 16, 32 and 48 px). Not shown: the icon in a screenshot of the real title bar and task bar; the .exe file icon: since 2026-11-07 it is embedded (`winresource`), and the icon Windows extracts from the release `flacripper.exe` was looked at (the record, 32 px); not looked at in a real pinned task bar button or the Start menu.

## Cover shown when the lookup succeeds (2026-11-07)

Shown: page tests with a fake engine (the picture appears in the progress panel when the cover step reports done and the engine hands over a picture; nothing when the step is skipped or failed or when there is no picture). Not shown: the panel in the real window (layout and size), and a live Cover Art Archive request through the window.

## Separate cover lookup (2026-11-07)

Shown: engine tests (the protocol refuses fetch_cover without confirmed:true, plan_cover sends nothing, a saved cover means no request, the shared cover code uses a cover already in the folder without asking); page tests with a fake engine (offer after names, plan shown first, request only after Send, picture and label shown at once, already-saved cover shown without a request, no-cover and failure wording, cancel sends nothing); the real window starts and reads the disc with the new page. Not shown: a live Cover Art Archive request through the window (needs the owner's approval of the request), the panel and its layout in the real window, a rip that reuses a cover fetched this way.

## Eject button (2026-11-07)

Shown: engine tests (the protocol takes one drive letter and nothing else; the tray is never opened while a rip runs; the Windows call refuses a non-optical letter such as the system drive); page tests (Eject asks for the chosen drive, clears what belonged to the old disc, is switched off during a rip, keeps the screen and shows the reason when refused). Hardware: on the DUD1N (G:) the eject call opened the tray; the same drive answers a software close (IOCTL_STORAGE_LOAD_MEDIA) with "Incorrect function", so the tray is closed by hand and the button does not try. Not shown: the button in the real window (look and feel), Eject with a drive in use by another program, a second drive.
