# IPC protocol between the window and the engine (version 1)

Implemented by `crates/app-core/src/ipc.rs` (the engine side, with the tests) and `frontend/src/bridge.ts` (the page side). Spec: `SPEC-desktop-ui.md`.

The page sends one JSON text per request through `window.ipc.postMessage`. The host answers each with exactly one JSON text, delivered to `window.__bridge_receive(text)`. The page can ask what the drives and disc are; it cannot do anything the command line cannot, and in this version it cannot start a rip, and the only network request it can cause is one MusicBrainz lookup, after the confirmation described below.

## Request
```json
{ "v": 1, "id": 7, "type": "list_drives" }
{ "v": 1, "id": 8, "type": "read_disc", "drive": "G" }
```
- `v` must be `1`; `id` is a number the page chooses and the reply repeats; `type` is one of those below.
- Unknown fields, a missing field, a wrong type or a text over 16 KiB are refused with an error reply. `drive` is one letter A to Z (either case), nothing else.

| type | extra fields | result |
|---|---|---|
| `list_drives` | none | `{ "drives": [ { "letter", "vendor", "product", "revision" } ] }`; the names are what the drive reports in INQUIRY, empty if it could not be asked |
| `read_disc` | `drive` | `{ "state": "audio" or "mixed" or "data", "tracks": [ { "number", "is_audio", "start_lba", "length_sectors" } ], "leadout_lba", "offset_note" }`; `offset_note` is the drive's offset situation in words |
| `get_settings` | none | `{ "out_dir", "contact" }`; `contact` is `null` until set. The only reply that ever shows the contact |
| `set_settings` | `out_dir`, `contact` (each optional, strings) | the settings after the change. `out_dir` must be a full path; an empty `contact` clears it; a contact that MusicBrainz's rules refuse is an error and nothing is saved |
| `plan_lookup` | `drive` | `{ "requests": [ { "host", "purpose" } ], "contact_set": bool }`. Sends nothing; it is what the page shows the person before asking to send |
| `lookup` | `drive`, `confirmed` | `{ "candidates": [ { "index", "approximate", "release_id", "title", "artist", "date", "country", "barcode", "labels", "format", "disc", "disc_total", "track_count" } ] }`. **Refused unless `confirmed` is exactly `true`.** Sends one MusicBrainz request, or none if the answer for this disc is already saved in the output folder; refused when no contact is set |
| `choose_names` | `drive`, `index` (1 to 1000) | `{ "album_path", "title", "artist", "date", "tracks": [ { "number", "title" } ], "note" }`. Writes `album.json` in the output folder from the saved answer; an `album.json` that was changed by hand is never replaced |

## Reply
```json
{ "v": 1, "id": 7, "ok": true,  "result": { ... } }
{ "v": 1, "id": 8, "ok": false, "error": "no table of contents: ..." }
```
`id` is `null` when the request was too broken to have one.

## Rules
- Every request gets exactly one reply, in any order; the page matches by `id` and times out after 30 s.
- Text from drives and discs is shown by the page as text, never as markup.
- The page is served from files inside the executable at `app://localhost/` with a Content-Security-Policy that allows no remote source; the window refuses to navigate anywhere else and refuses new windows.
- A network request is accepted only with `confirmed:true`, which the page sends only after showing the `plan_lookup` answer and the person pressing the button that says so (the page test checks that order).
- Planned for later versions (`SPEC-desktop-ui.md`): `start`, `cancel`, `open_folder`, the cover request, and the event messages.
