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
- Read-only toward the drive; no administrator rights. The one thing it does besides reading is the Eject button (decided 2026-11-07): the engine asks Windows to open the tray (`IOCTL_STORAGE_EJECT_MEDIA`, only for a drive Windows reports as optical, never while a rip runs). The SCSI opcode allowlist is unchanged, and the program does not close the tray (the reference drive refuses a software close).
- The network use is one MusicBrainz lookup, one CTDB names lookup when MusicBrainz cannot name the disc or the person presses "Try other sources" (approved 2026-12-16, `SPEC-lookup-fallback.md`), and one Cover Art Archive lookup. By the owner's decision of 2026-11-07 the MusicBrainz lookup goes out by itself each time a disc is read, and a single exact (non-approximate) release is chosen by the page at once (several, or an approximate one, still need the person's choice) (nothing is sent when the answer for that disc is saved; if it fails, the "Look up names online" button appears and shows the plan and asks first). When that lookup lists nothing, a field to search by album name appears (owner's request, 2026-11-07): Search sends one release-search request (the typed words as a pattern plus the disc's track count) and choosing a result sends one release lookup for its track list; both are sent with `confirmed:true` only because the person typed and pressed the button, and results are marked approximate. The Cover Art Archive lookup (on its own under Names, or before a rip with a cover when none is saved yet) is sent only after the person has seen the request and pressed the button that sends it. The engine refuses either message without `confirmed:true`; the page sends it by itself only for the disc lookup.
- No contact has to be entered: MusicBrainz and the Cover Art Archive need no account or key, and every request identifies the program with the built-in project page (`https://github.com/amanoos/FlacRipper`) in its User-Agent (decided 2026-11-06; MusicBrainz asks for a way to reach the application's maintainers, not each user). A contact entered in Settings is an optional override. It is stored only in `settings.json` beside the program (see "Portable layout" below) and shown only on the Settings screen. It is not in any log, summary, album file or output folder.
- Existing output is never replaced; the rip stops and says so.
- The `.pcm` working files are deleted when the album is done (owner's request, 2026-11-07), and only then: every audio track must have been ripped to the end and its FLAC file must have decoded back to the same audio. If any track falls short, all the `.pcm` files stay. The track logs (`.rip.json`, `.rip.md`) are rewritten with `pcm_kept: false`. The command line keeps its files unless `rip --delete-pcm` is used.
- The page loads nothing from the network (Content-Security-Policy with no remote source), builds no markup from text, and cannot navigate away from its own address or open windows.
- Statuses and the disc's state come from the engine in fixed words; the page shows them as received.

## Checking the host without a person
`flacripper --smoke` opens the window, waits for the page to list the drives and read the disc, prints what the page shows and exits. `flacripper --smoke-rip` also presses Start (cover off, no network) and prints progress until the result is on screen. `FLACRIPPER_SMOKE_OUT=<file>` also appends the output to a file (the release build has no console). `FLACRIPPER_SETTINGS=<file>` and `FLACRIPPER_HISTORY=<file>` point those files somewhere else, so a test never touches the real ones; a normal run needs neither and nothing on the command line.

## When it cannot start
The release build has no console. If the window or the WebView2 runtime cannot start, the reason is written to `error.txt` beside the program (the temporary folder if that is read-only) and opened in Notepad, with what to install.

## The look
"Vinyl and light": dark by default, light when the system asks, an amber-to-coral accent, numbered step cards, and a record graphic that shows the album cover on its label once there is one. The record turns only while a rip is running, and the ring around it fills with the engine's real progress. Motion is switched off for people who ask for reduced motion, and colour never carries a verdict about a rip. The cover is decoration: the engine hands the page the picture stored for the disc in the chosen drive (`get_cover`) and the page shows it only if it is an inline PNG or JPEG.

## The cover before ripping
The cover can be asked for on its own, apart from the rip, so the picture is seen right away. By the owner's decision of 2026-11-07 the page sends it by itself (`fetch_cover` with `confirmed:true`, no plan screen) as soon as a release is chosen, whether the person chose it, the page kept the one exact match, or it came from the album-name search; the engine sends nothing when a cover is already saved. If that request fails, "Get the cover now ..." appears under Names: it asks the engine what would be sent (`plan_cover`), shows it, and sends the one Cover Art Archive request only when the person presses "Send this request". The picture that came back then shows beside "Cover received from the Cover Art Archive.", with the engine's detail line (which carries the progressive-JPEG warning when it applies), and becomes the record's label. If the archive has no front cover for the release the page says so and shows no picture. When a disc is read the page also asks `plan_cover` (no network): a cover saved earlier is shown at once, and if names were already chosen the offer appears without choosing them again. The rip's own cover step finds the saved cover and uses it as it is, so no second request is sent (the rip plan says so); the "cover" option in the rip still fetches when none is saved.

## A picture of your own
One JPEG or PNG of at most 5 MB can be dropped anywhere on the window once an audio disc is read, before, after or without any lookup (`SPEC-manual-cover.md`). The host takes the drop (`wry`'s drag-and-drop handler), so the page gets no path and the web view opens no file. The engine checks the bytes, and the picture becomes the disc's cover where a fetched one would be, so the rip embeds it and sends no cover request, with or without names. A cover already there is replaced only after both are shown and the person chooses; **Remove this picture** deletes it. A picture dropped before the names are chosen moves from the `Unknown Album` folder to the named one. A lookup still on its way never overwrites it. Nothing is sent by any of this. There is no file dialog, so a picture cannot be added with the keyboard alone.

## The cover while ripping
When the rip's cover step finishes with `done` (the Cover Art Archive answered and a front cover was saved), the page asks the engine for the stored picture (`get_cover`) and shows it in the progress panel, 120 px square, with the line "Cover received from the Cover Art Archive." It also becomes the record's label, as before. A step that was skipped (no cover exists, one was already saved) or failed shows no picture, and neither does a `done` step for which the engine hands over nothing; the step line says what happened. The picture is the engine's, shown only if it is an inline PNG or JPEG.

## The window icon
A vinyl record with an amber-to-coral label, in the same colours as the page, drawn in code (`desktop/src/icon_pixels.rs`, no image file) and given to Windows as both the window icon (title bar) and the task bar icon (also Alt+Tab). The same drawing is also embedded in the `.exe` file itself (decided 2026-11-07): `desktop/build.rs` writes an `.ico` (16 to 128 px) and `winresource` (a build dependency, using the Windows SDK's `rc.exe`) links it in, so Explorer, a pinned task bar button, a shortcut and the Start menu show it. If the resource compiler is missing the build warns and the `.exe` keeps the generic icon.

## Portable layout (2026-11-06)
The program keeps every file it makes in the folder that holds `flacripper.exe` (found from the executable's own path, not the process's current directory, so a shortcut's "start in" cannot move the files). Nothing is written to `%APPDATA%`, `%LOCALAPPDATA%` or the registry, and nothing is passed on the command line.

| File | What | When it appears |
|---|---|---|
| `settings.json` | output folder and the MusicBrainz contact | the first time a setting is saved |
| `drives.json` | the profile of the optical drives (see `docs/drive-profile.md`) | the first time the program starts |
| `history.json` | per-drive speed numbers for the time estimate | after a clean, finished rip |
| `WebView2Data\` | the window's cache and profile | when the window starts |
| `error.txt` | why the window could not start (temp folder if this one is read-only) | only on a start-up failure |
| `Rips\` | the default output folder, until the person chooses another | when a rip is started with the default |

Earlier versions used `%APPDATA%\FlacRipper\settings.json` and `history.json`; those are not read or migrated (the contact is never copied silently), so a folder starts with the defaults. Moving the folder keeps its settings, but a chosen output folder is stored as a full path and stays where it was. The folder must be writable; in a read-only place saving a setting reports the error and nothing else is lost.
