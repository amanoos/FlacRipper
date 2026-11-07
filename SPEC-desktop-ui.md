# Spec: `desktop-ui` (Deliverable B, eleventh module): the Windows desktop application

**Depends on:** every earlier module, mainly `workflow` and the commands behind `discovery auto` · **PRD:** section 13 (architecture), Milestone 6 ("a user can complete the full workflow without command-line interaction"), section 11.6 (result states), section 12 (defaults), decision 10 in section 17 (WebUI Desktop or direct WebView2) · **Status:** draft, needs your decisions (see Open Questions)

## Framework validation gate (PRD 13.2), checked 2026-11-04
The PRD names "Microsoft WebUI Desktop" with the link `github.com/webui-dev/webui`. What that link is:
- **Not a Microsoft project.** It belongs to the `webui-dev` organisation, MIT licensed, current README "WebUI v2.5.0-beta.4". By default it needs an installed web browser at run time (WebView2 is an optional alternative), talks to the page over a WebSocket protocol, and its Rust wrapper is a separate repository. Beta status, a browser dependency and an undocumented IPC make it a poor base for a tool whose job is not to surprise its owner.
- The PRD's own fallback applies: **"evaluate a Rust host with WebView2 directly."** `wry` (the WebView library behind Tauri) does that: Apache-2.0 OR MIT, stable 0.57.1 (updated 2026-10-23), WebView2 on Windows 10/11, a custom-protocol handler for serving the page, an IPC handler (page to Rust) and `evaluate_script` (Rust to page). It is used with a window crate (`tao` or `winit`).
- **Tauri 2** (stable 2.12.5, same licences) is the bigger alternative: bundler and installer built in, but a permission system, its own command layer and many more dependencies.
- Not checked: the exact `tao`/`wry` API details beyond their READMEs, and whether the WebView2 Evergreen runtime is present on a clean Windows 10 machine (it ships with Windows 11). Both are checked in task U2 and recorded.

## Objective
A small Windows desktop app that does what `discovery auto` does, for a person who does not use a command line: pick the drive, see the disc, review what was found about it, rip it, see the honest result.

Success looks like: on the DUD1N with the Beethoven test disc, a user opens the app, sees the disc and the drive, approves the two online lookups, picks the release, presses Rip, watches per-track progress, can cancel, and ends on a result screen with the disc state, the per-track statuses and a button that opens the album folder, with the same output files as `discovery auto` gives for the same choices.

## Assumptions
1. **The frontend is only presentation** (PRD 13.1). Everything that reads the drive, talks to the network, decides a status or writes a file stays in Rust and is the code the CLI already uses. The UI cannot do anything the CLI cannot.
2. **The CLI keeps working unchanged.** `discovery` stays a separate executable; the app is a second executable over the same library code.
3. **The engine is not a library yet.** The command logic lives inside the `discovery-app` binary crate and prints to the terminal. A library with a progress/event interface has to be extracted first (task U1); that is the largest and riskiest part of this module, so it comes first and is done without any UI.
4. Windows 10/11 only, one drive and one disc at a time, no administrator rights, read-only toward the drive.
5. Threads and channels, not Tokio: the engine is synchronous and cancelable today. (The PRD's table lists Tokio; nothing in this module needs it. Open Question 4.)

## What the app shows (screens)
1. **Disc.** Drive picker (letter, model, firmware from INQUIRY), disc state (no disc, audio disc with N tracks, data disc, mixed), the table of contents, the drive's offset status in plain words (validated for this model, not applied by default because of the lead-out limit).
2. **Names.** Where the names come from: a CD-Text read, a metadata file, or an online lookup. The online lookup is a button that first lists exactly the requests it will send (host, purpose) and the contact in use; nothing is sent before the user confirms, and the confirmation is per disc. Candidates are shown as a list (artist, title, date, label, barcode, "approximate" flag); one is chosen. The chosen names are shown as read-only text with the statement that they are a draft not checked against the disc.
3. **Rip.** Options limited to meaningful choices (output folder, FLAC level, cover on/off, CUE on/off, sub-channel scan on/off). A single Rip button. Per-track progress (sectors read, re-reads, current phase: reading, encoding, checking), overall progress, a Cancel button that stops cleanly like Ctrl+C does.
4. **Result.** The PRD 11.6 state in words, per-track status, the note that a missing database match is not a defect, which files were written, a button to open the folder, a link to the disc summary and rip logs. Nothing on this screen says "accurate" or "verified" except the fixed state texts the workflow module defines.
5. **Settings.** Output folder, FLAC level, the MusicBrainz contact (Open Question 3), whether online lookups are offered at all. Nothing about low-level extraction; no diagnostics view in this module.

## Commands
```
Build (engine):   cargo build --release -p app-core
Build (frontend): npm --prefix frontend run build      # TypeScript to static files, no runtime Node
Build (app):      cargo build --release -p desktop
Test:             cargo test --workspace ; npm --prefix frontend test
Lint:             cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check ; npm --prefix frontend run lint
Run:              target\release\flacripper.exe
```

## Project Structure
```
crates/app-core/                 engine library extracted from discovery-app: Job (rip a disc), events, cancel, settings model; no UI, no printing
crates/app-core/src/{lib,events,job,disc,settings}.rs
crates/app-core/tests/           events in order, cancel, fake transport and fake network (the existing fakes)
crates/discovery-app/            keeps the CLI; its commands call app-core and print the events as text
desktop/                         new crate `desktop` (bin `flacripper`): window, WebView2, IPC bridge; no logic
desktop/src/{main,bridge,assets}.rs
frontend/                        TypeScript, HTML, CSS; builds to frontend/dist, embedded into the executable
frontend/src/{app.ts,bridge.ts,screens/,components/,styles/}
docs/desktop-ui.md, docs/ipc-protocol.md, docs/acceptance-desktop-ui.md
```

## IPC contract (the part that must not drift)
JSON messages, versioned, validated on both sides.
- **Page to Rust (requests):** `list_drives`, `read_disc{drive}`, `plan{...options}` (returns the requests the run would send, no side effects), `lookup{confirmed:true}`, `pick{index}`, `start{...options}`, `cancel`, `open_folder`, `get_settings`, `set_settings`.
- **Rust to page (events):** `disc`, `candidates`, `step{name,state,detail}`, `progress{track,sectors_done,sectors_total,phase}`, `track_done{track,status}`, `finished{state,summary_path}`, `error{message}`.
- Every request has an id and gets exactly one reply. The page can only trigger network requests by sending `lookup` with `confirmed:true` after the user clicked the confirmation that listed them; Rust refuses the message otherwise.
- The page is served by a custom protocol from files embedded in the executable; it loads nothing from the network (a Content-Security-Policy with no remote sources), and navigation away from the app is blocked.

## Behavior rules carried over (they apply here as they do to the CLI)
- Read-only toward the drive; no admin. The window has an Eject button (owner request, 2026-11-07) that opens the tray through Windows' own call, outside the SCSI allowlist and never while a rip runs.
- Network only after the per-disc confirmation, hosts limited to MusicBrainz and Cover Art Archive (and archive.org redirects); each request recorded in the disc summary.
- The contact is never written to a rip log, a summary or any file next to the output; it is not shown in the result screen.
- Existing output is never replaced without an explicit choice in the UI (the equivalent of `--overwrite`, off by default).
- Statuses and the disc state come from the rip logs and the workflow rules, never computed or reworded in the frontend.
- Cancel leaves partial outputs marked as partial, as `rip` does.

## Code Style
Rust as in the other crates (typed errors, no `unsafe` outside `mmc-transport`; the host crate needs none). TypeScript with `strict`, no frameworks, Web Components for the few reusable parts, state in one small store; every IPC message has a type in `bridge.ts` that mirrors `docs/ipc-protocol.md`.

```rust
pub enum Event { Disc(DiscView), Candidates(Vec<Candidate>), Step { name: String, state: StepState, detail: String },
                 Progress { track: u8, sectors_done: u32, sectors_total: u32, phase: Phase },
                 TrackDone { track: u8, status: String }, Finished { state: String, summary: PathBuf } }
pub fn run_job(ports: Ports, options: JobOptions, sink: &mut dyn FnMut(Event), cancel: &CancelToken) -> Result<JobEnd, Failure>;
```

## Testing Strategy
- **app-core:** the same fake transport and fake network tests as today, now asserting the event sequence, the cancel path and that nothing is sent without confirmation. The CLI tests must still pass unchanged after the extraction (this is the safety net for U1).
- **Bridge:** every request/reply and event has a round-trip test against the JSON schema; unknown fields and out-of-order requests are rejected.
- **Frontend:** unit tests for the store and bridge parsing (a small runner, Open Question 2); screens rendered in the built-in browser against a mock bridge with screenshots of each state (empty drive, audio disc, candidates, running, cancelled, result for each of the five states).
- **Hardware:** the Beethoven disc through the app, compared with the `auto` output (audio SHA-256 and sheet identical), recorded in `docs/acceptance-desktop-ui.md`. A cancel in the middle of track 2. Clean-machine launch on a Windows install without developer tools.
- Honest gaps stay listed: no screen-reader pass in the first version unless Open Question 6 says otherwise; a second drive and a scratched disc are untested.

## Tasks (proposed order)
- **U1: `app-core` extraction** (L, split if needed): move the job logic out of the CLI crate, events instead of printing, CLI prints events; all existing tests green before and after.
- **U2: host skeleton and IPC** (M): window with WebView2, embedded page, bridge, `list_drives` and `read_disc` working; records the WebView2 runtime check.
- **U3: names screen** (M): plan/confirm/lookup/pick with the fake network, then live with your go-ahead.
- **U4: rip screen, cancel, result** (L): progress events, cancel, result states, open folder.
- **U5: settings, packaging, clean-machine test, docs, acceptance** (M).
Checkpoints after U1, U2 and U4.

## Boundaries
- **Always:** tests first; the CLI keeps its behaviour; validate every IPC message; no remote content in the page.
- **Ask first:** new dependencies (expected: `wry`, `tao`, an asset-embedding crate, and the frontend toolchain), the IPC protocol and settings file format, any live request, installer/signing choices.
- **Never:** put ripping, status or state logic in the frontend; store the contact in a log, summary or output folder; let the page start a network request by itself; write to the drive.

## Success Criteria
1. After U1, `cargo test --workspace` passes unchanged and `discovery auto` output is byte-identical for the fake-disc tests.
2. The app starts on a clean Windows 11 machine without installing anything but the app.
3. No network request is sent before the confirmation listing it; a `lookup` message without `confirmed:true` is refused (tested).
4. The Beethoven disc ripped through the app gives the same audio and CUE sheet as `discovery auto`.
5. Cancel in the middle of a track stops within a few seconds and marks the output partial.
6. Each of the five disc states renders with its fixed text; the frontend contains no status logic (checked by test and review).
7. Lint, format, all tests pass; hardware and clean-machine runs recorded.

## Open Questions
1. **Host.** Proposed: `wry` + `tao` directly, because the PRD's own rule says to fall back to WebView2 when the named framework does not fit, and the app is one window. The alternative is Tauri 2: more dependencies and a permission system, but a ready installer pipeline. WebUI is rejected for the reasons above.
2. **Frontend toolchain.** Proposed: TypeScript, Web Components, plain CSS with design tokens, esbuild to bundle, Vitest for tests, no Tailwind in the first version (the PRD lists Tailwind; it adds a build step for little at this size). Say if you want Tailwind.
3. **The MusicBrainz contact.** The CLI never stores it. A GUI cannot ask on every launch without annoying you. Proposed: store it in a per-user settings file under `%APPDATA%\FlacRipper\settings.json`, never next to the output, never in a log, and say so on the Settings screen; or keep it only in memory and ask once per launch. Your call, because it breaks the "never stored in any file the tool writes" rule for settings.
4. **Tokio.** Proposed: not used; engine stays on threads and channels.
5. **Scope of the first version.** Proposed: the `auto` workflow only, one disc at a time, no multi-disc, no metadata editing beyond choosing a candidate (a metadata file can still be loaded), no diagnostics view, no AccurateRip lookup (still held).
6. **Accessibility.** Proposed: semantic HTML, keyboard operation and visible focus from the start (cheap now, costly later), no formal screen-reader audit in the first version.
7. **Packaging.** Proposed: a portable folder or zip first (exe plus assets embedded), installer and code signing as a separate later task once you decide on signing.

## As-built notes
- **U1 (2026-11-04):** the command modules moved unchanged into the `app-core` library (`discovery-app` keeps only argument parsing; same 990 tests passed before and after, plus the hardware-feature tests still build). Progress and notices now go through an `EventSink` carried by `RipContext` (`TrackStart`, `Pass`, `Retry`, `Encoding`, `Note`); the CLI's sink prints exactly the lines it always printed (formatter tests). **Not done in U1, moved to U4:** a single `run_job(ports, options, sink, cancel)` entry point and a cancel token owned by the caller rather than by the Ctrl-C handler inside `run_all`; they are built with the Rip screen that needs them. Other `print!` calls in the lookup and report commands (the announcements before a request) stay as they are; the UI shows its own confirmation instead.
- **U2 (2026-11-04):** the protocol (`list_drives`, `read_disc`) is in `app_core::ipc` with a `Backend` trait; the page is in `frontend/` (TypeScript, plain DOM, esbuild, Vitest with jsdom, `tsc --noEmit` as lint); the host is the new `desktop` crate (`flacripper`, `wry` 0.57.1 and `tao` 0.37.2, no asset-embedding crate: three files are embedded with `include_bytes!` through `build.rs`, which uses a stand-in page when `frontend/dist` is missing so `cargo build --workspace` needs no Node). Details: `docs/ipc-protocol.md`, `docs/acceptance-desktop-ui.md`.
- **U3 (2026-11-04):** protocol grew by `get_settings`, `set_settings`, `plan_lookup`, `lookup` (refused without `confirmed:true`) and `choose_names`; the settings file (`app_core::settings`, `%APPDATA%\FlacRipper\settings.json`, only `out_dir` and `contact`) and the structured lookup (`app_core::names`, saved raw answer reused so a disc is asked about once) are in `app-core`; the page has the Names and Settings screens. The names screen offers the online lookup only; CD-Text and a metadata file move to U4 with the rip options. The confirmation lists the MusicBrainz request; the cover request joins the confirmation in U4.
- **U4 (2026-11-04):** `run_job` as one entry point was not built; the window uses `auto_cmd::run_auto_with(drive, args, events, cancel, print_report)`, which already is that (events and a caller-owned cancel token in, a summary out), wrapped by `app_core::jobs::JobRunner` (one job at a time) and `ipc::DriveBackend::start_job`. New protocol requests: `plan_rip`, `start` (refused with a cover unless `confirmed:true`), `cancel`, `open_folder`, plus pushed events ending in `finished` or `stopped`. The names step is excluded from the window's rip (`no_lookup`), because the Names screen does it with its own confirmation. The result screen shows the engine's state wording and statuses without judging them (a test scans the page for status words).
- **U5 (2026-11-04):** packaged as a portable folder and zip by `scripts/package.ps1` (`flacripper.exe`, `discovery.exe`, README, SHA-256 sums; no installer, no signing, as Open Question 7 proposed). The release host is a GUI-subsystem program; start-up failures go to `%LOCALAPPDATA%\FlacRipper\error.txt` and Notepad. Success criterion 2 (clean machine) and the missing-runtime path are not demonstrated: only a fresh folder and profile on the development machine were tried.
