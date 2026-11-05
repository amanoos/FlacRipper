# The desktop app (`flacripper.exe`)

Spec: `SPEC-desktop-ui.md`. Protocol: `docs/ipc-protocol.md`. Acceptance: `docs/acceptance-desktop-ui.md`. The user-facing README that goes in the package is `desktop/package/README.txt`.

## What it is
A small Windows window over the same engine as `discovery.exe`. The window (WebView2, through `wry` and `tao`) shows a page built from TypeScript; the page only presents. It asks the engine questions over a versioned JSON protocol and shows the answers. Everything that reads the drive, uses the network, decides a status or writes a file is Rust code in `crates/app-core`, the code the command line uses.

```
frontend/        the page (TypeScript, plain DOM, plain CSS), built by esbuild to frontend/dist
desktop/         the host: window, embedded page, bridge, start-up errors (no logic)
crates/app-core/ the engine: ipc.rs (protocol), jobs.rs (one rip at a time), names.rs (MusicBrainz),
                 settings.rs, events.rs, auto_cmd.rs (the whole-disc workflow) and the commands
```

## Building and testing
```
npm --prefix frontend install        # once
npm --prefix frontend run build      # the page into frontend/dist (the host embeds it)
npm --prefix frontend test           # page tests (Vitest, jsdom)
npm --prefix frontend run lint       # tsc --noEmit
cargo build --release -p desktop     # target\release\flacripper.exe
cargo test --workspace
powershell -ExecutionPolicy Bypass -File scripts\package.ps1    # the portable zip under dist\
```
`cargo build --workspace` works without Node: if `frontend/dist` is missing the host embeds a stand-in page that says to build it.

## Rules the app keeps
- Read-only toward the drive; no eject; no administrator rights.
- The network is used only after the person has seen the requests and pressed the button that sends them: one MusicBrainz lookup (Names screen) and one Cover Art Archive lookup (before a rip with a cover). The engine refuses the messages without `confirmed:true`; the page sends it only after showing the plan.
- The contact is stored only in `%APPDATA%\FlacRipper\settings.json` and shown only on the Settings screen. It is not in any log, summary, album file or output folder.
- Existing output is never replaced; the rip stops and says so.
- The page loads nothing from the network (Content-Security-Policy with no remote source), builds no markup from text, and cannot navigate away from its own address or open windows.
- Statuses and the disc's state come from the engine in fixed words; the page shows them as received.

## Checking the host without a person
`flacripper --smoke` opens the window, waits for the page to list the drives and read the disc, prints what the page shows and exits. `flacripper --smoke-rip` also presses Start (cover off, no network) and prints progress until the result is on screen. `FLACRIPPER_SMOKE_OUT=<file>` also appends the output to a file (the release build has no console). `FLACRIPPER_SETTINGS=<file>` points the settings somewhere else, so a test never touches a real profile.

## When it cannot start
The release build has no console. If the window or the WebView2 runtime cannot start, the reason is written to `%LOCALAPPDATA%\FlacRipper\error.txt` and opened in Notepad, with what to install.

## The look
"Vinyl and light": dark by default, light when the system asks, an amber-to-coral accent, numbered step cards, and a record graphic that shows the album cover on its label once there is one. The record turns only while a rip is running, and the ring around it fills with the engine's real progress. Motion is switched off for people who ask for reduced motion, and colour never carries a verdict about a rip. The cover is decoration: the engine hands the page the picture stored for the disc in the chosen drive (`get_cover`) and the page shows it only if it is an inline PNG or JPEG.
