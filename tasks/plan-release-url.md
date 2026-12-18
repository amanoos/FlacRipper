# Implementation Plan: release-url

Source spec: `SPEC-release-url.md` (approved 2026-12-17, all recommendations). Tasks: `tasks/todo-release-url.md`.

## Overview
Let the person paste a musicbrainz.org release address (or ID) and use that release's names for the disc, in the window and with `auto --release`. Most of the path exists: `release_url`, `fetch_release`, `parse_release`, saved `musicbrainz-release-<id>.json`, draft protection and the cover step. New: parsing the address, a lookup that does not need a saved search, one window message, one page field, one `auto` flag.

## Architecture decisions
- **The address is parsed by hand into a 36-character ID** in the `musicbrainz` crate (pure, no network, no dependency). Everything else about the pasted text is dropped, so only `release_url(id)` can reach the network.
- **A new core function, not a change to `choose_found`.** `names::lookup_release` fetches (or reads the saved answer), parses with the disc's track count, saves the answer and returns the candidate. A second step, `names::choose_release`, writes the draft from the saved answer with no request, like `choose_found` after its fetch. Both share the draft rules already in `write_draft`.
- **Wrong track count gets a clear reason.** `parse_release` today says only that no medium fits; the new error lists the release's disc sizes next to the disc's own.
- **Window: two messages.** `lookup_release {drive, text, confirmed:true}` returns one candidate (source `musicbrainz`, marked approximate, with its release ID); `choose_release {drive, release_id}` writes the draft and needs no confirmation because it sends nothing. The page reuses `renderCandidates` and `choose`.
- **`auto`:** `AutoArgs.release` replaces the lookup chain for the names step when set; it needs `--online` and never replaces a hand-edited file.
- **Branch and PR:** one, `feat/release-url`.

## Order and dependencies
```
T1 address parser ─> T2 core lookup/choose ─┬─> T3 window message ─> T4 page field
                                            └─> T5 auto --release
T3, T4, T5 ─> T6 docs + hand check
```

## Risks
| Risk | Impact | Mitigation |
|---|---|---|
| A pasted address carries something that reaches the network | High | Only the ID is kept; `release_url` builds the URL; hostile-input tests (T1) |
| The page shows the field in places that already hold a form | Low | One helper used in every names step; page tests for each state |
| A release without track titles or artist is refused by `parse_release` | Low | The reason is shown; nothing is written |
| Choosing a pasted release over names picked earlier | Medium | `write_draft` already refuses to replace hand-edited files; test that a CTDB or MusicBrainz draft may be swapped |

## Needs you
- A go-ahead for the one live request in the hand check (T6).
