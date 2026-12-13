# Implementation Plan: manual-cover

Source spec: `SPEC-manual-cover.md` (approved 2026-12-07, all three follow-up recommendations). Tasks: `tasks/todo-manual-cover.md`.

## Overview
Drop a JPEG or PNG on the window and it becomes the disc's stored cover. The rip then embeds it, with or without names.

## Architecture decisions
- **Flow:** wry drop handler → host hands the paths to the backend → page event `dropped` (no path) → page sends `stage_cover {drive}` → engine reads and checks the file and holds the bytes with the disc's tag → page sends `apply_cover` (at once if nothing is stored, after confirmation if replacing) or `discard_cover`. `remove_cover` is separate.
- **Staged bytes, not a staged path:** what was previewed is what gets written, even if the file changes meanwhile. `apply_cover` refuses if the disc's tag no longer matches.
- **Logic in `app-core`** (testable); `desktop/` only forwards the event.
- **One place writes and deletes covers**, under a lock, removing both `.jpg` and `.png`.
- **Late lookup:** `fetch_cover` re-checks for a stored cover after the answer arrives and before writing. The `.jpg`-only overwrite refusal is not enough: a late JPEG would beat a dropped PNG.
- No new dependency, no protocol version change (only new messages), no log schema change.

## Order
1. Drop spike (the one unproven assumption).
2. Rip uses a stored cover without names.
3. Engine store, messages, page: the main path.
4. Replace and remove, names move.
5. Docs and hand check.

## Checkpoints
After T2, T4 and T7: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, frontend tests; review with the owner.

## Risks
| Risk | Impact | Mitigation |
|---|---|---|
| wry's handler does not deliver paths, or a drop still opens the file in the window | High | T1 first; stop and report if it fails |
| A late lookup overwrites a dropped picture | Medium | Re-check under the lock, test in T4 |
| 5 MB picture as a data URL is slow to hand over | Low | Measure in the T7 hand check |
| `discovery auto` behavior changes for nameless discs with a stored cover | Low | Intended (spec 8); test and document |
