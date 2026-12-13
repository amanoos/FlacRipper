# Spec Delta: manual-cover (extends `cover-art` and `desktop-ui`)

Status: approved 2026-12-07, including the recommendation on each of the three open questions below; not yet implemented

## Objective
Let the person drag a picture from their own disk onto the window and use it as the disc's cover, the same way a fetched one is used. It matters most when the Cover Art Archive gives nothing, but it is always available.

Success looks like: the lookup says "no front cover", the person drops a JPEG or PNG on the window, sees it in the cover panel, and the rip embeds it in every track with no further request. The rip log says it came from a file the person supplied.

The picture is decoration, never evidence about the disc or the rip (unchanged from `SPEC-cover-art.md`).

## Current Behavior
- The window asks for the front cover as soon as a release is chosen. A failed request brings back **Get the cover now**; a 404 shows "no front cover" with **Try again**.
- A cover is stored in the disc's folder as `cover-<tag>.jpg` / `.png`. The rip uses a stored cover and sends no second request, **but only when names were chosen**: without names the cover step is skipped (`auto_cmd.rs`) and `plan_rip` ignores a stored cover.
- The disc's folder is `Unknown Album - <tag>` until names are chosen, then `<artist>/<year> - <album>`.
- The window shows a stored picture only up to 2 MB (`cover_view::MAX_DISPLAY_BYTES`); embedding allows 5 MB.
- The command line already takes any JPEG/PNG with `rip --cover FILE`; the log records `source: "user_supplied_file"`.
- The window accepts no files.

## Decisions (2026-12-07)
1. The file is given by **drag and drop**.
2. Available **always**, not only after a failed lookup.
3. A picture can **replace** a stored cover (with confirmation), and there is a **Remove this picture** action.
4. Size limit **5 MB**.

## New Behavior
1. **Drop target.** Whenever a disc is read and no rip is running, one picture file can be dropped anywhere on the window. The cover panel says so ("or drop your own JPEG or PNG here"), with or without a lookup having happened.
2. **Mechanism.** wry's native drag-and-drop handler (`with_drag_drop_handler`) in `desktop/`. The host keeps the dropped path and tells the page only that a file was dropped; the page asks the engine to check it for the selected drive. The page never carries a path. No new dependency, no larger IPC message. The page uses no HTML drag-and-drop today, so disabling it costs nothing.
3. **Checking.** The engine reads the file and runs `cover_art::check_image`: JPEG or PNG by its bytes, at most 5 MB. Anything else, several files, or a folder is refused with a plain sentence and nothing is written.
4. **Storing.** A valid picture is written to the disc's folder as `cover-<tag>.jpg`/`.png` by its real type. Replacing removes **both** `.jpg` and `.png` first (the `.jpg` is read first, so a leftover would win).
5. **Replacing.** If a cover is already stored, the person sees old and new and confirms before anything changes.
6. **Showing.** "Your own picture, used as the cover. Nothing was sent." with type, size and dimensions. The display limit is raised to 5 MB so every accepted picture can be seen.
7. **Remove.** Deletes only this disc's stored cover (dropped or fetched) and brings back **Get the cover now** and the drop line. Nothing is requested by removing.
8. **Rip.** A stored cover is embedded **with or without chosen names**, and no cover request is sent. This also applies to `discovery auto`, which shares the step. Log: `source: "user_supplied_file"`, no schema change.
9. **Choosing names after dropping.** A cover in the `Unknown Album` folder moves to the named folder, so it is kept and the automatic lookup does not run. If the named folder already has a cover, that one stays and nothing is moved.
10. **Own picture wins.** A lookup still in flight when a picture is stored does not overwrite it.
11. **During a rip** dropping and removing are refused (the FLAC check compares against the file on disk).

## Success Criteria
1. Dropping a JPEG/PNG shows it as the cover with no network traffic, before or after a lookup, with or without names.
2. A GIF, a text file, a truncated file, a file over 5 MB, two files and a folder are refused; nothing is written and an existing cover is untouched.
3. A drop never navigates the window away from the app.
4. The next rip embeds the picture in every track, sends no cover request, and the log validates; also for a disc with no names.
5. Choosing a release after a drop keeps the dropped picture and sends no cover request.
6. A new PNG replacing a JPEG (and the reverse) leaves exactly one cover file; nothing is replaced without confirmation.
7. Another disc's cover is never shown, replaced or removed.
8. Log schema, audio and decode-back checks unchanged. `cargo test --workspace`, clippy `-D warnings`, `cargo fmt --check` and the frontend tests pass. A real drop is tried by hand in the built window and recorded.

## Boundaries (deltas; everything else inherits `SPEC-cover-art.md`)
- **Always:** check the image by its bytes in the engine; write and delete only this disc's cover files.
- **Ask first:** a new dependency; any log schema change.
- **Never:** send the picture anywhere; call a dropped picture "from the Archive"; embed an unchecked image; let the page name a path to read, write or delete.

## Out of Scope (Deferred)
- A **Browse ...** button or file dialog (so there is no keyboard-only way to add a picture in this version).
- Pasting an image, or dragging one from a web page.
- Back covers, booklets, several pictures.
- Cropping, resizing or converting.
- Adding a cover to FLACs already ripped.

## Open Questions (recommendation first)
These follow from "always": a picture can now arrive before, or without, any release.
1. **No names:** embed the dropped picture anyway (recommended, New Behavior 8), or allow dropping only once names are chosen?
2. **Names chosen later:** move the picture to the named folder (recommended, 9), or leave it behind and run the lookup?
3. **Display limit:** raise from 2 MB to 5 MB (recommended, 6), or keep 2 MB and show only a text line for larger pictures?
