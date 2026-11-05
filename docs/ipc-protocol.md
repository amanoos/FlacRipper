# IPC protocol between the window and the engine (version 1)

Implemented by `crates/app-core/src/ipc.rs` (the engine side, with the tests) and `frontend/src/bridge.ts` (the page side). Spec: `SPEC-desktop-ui.md`.

The page sends one JSON text per request through `window.ipc.postMessage`. The host answers each with exactly one JSON text, delivered to `window.__bridge_receive(text)`. The page can ask what the drives and disc are; it cannot do anything the command line cannot, and in this version it cannot start a rip or a network request at all.

## Request
```json
{ "v": 1, "id": 7, "type": "list_drives" }
{ "v": 1, "id": 8, "type": "read_disc", "drive": "G" }
```
- `v` must be `1`; `id` is a number the page chooses and the reply repeats; `type` is one of the two below.
- Unknown fields, a missing field, a wrong type or a text over 16 KiB are refused with an error reply. `drive` is one letter A to Z (either case), nothing else.

| type | extra fields | result |
|---|---|---|
| `list_drives` | none | `{ "drives": [ { "letter", "vendor", "product", "revision" } ] }`; the names are what the drive reports in INQUIRY, empty if it could not be asked |
| `read_disc` | `drive` | `{ "state": "audio" or "mixed" or "data", "tracks": [ { "number", "is_audio", "start_lba", "length_sectors" } ], "leadout_lba", "offset_note" }`; `offset_note` is the drive's offset situation in words |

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
- Planned for later versions (`SPEC-desktop-ui.md`): `plan`, `lookup{confirmed:true}`, `pick`, `start`, `cancel`, `open_folder`, `get_settings`, `set_settings`, and the event messages. A network request will be accepted only after the page sent `confirmed:true` following the confirmation that listed it.
