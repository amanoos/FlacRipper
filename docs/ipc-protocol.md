# IPC protocol between the window and the engine (version 1)

Implemented by `crates/app-core/src/ipc.rs` (the engine side, with the tests) and `frontend/src/bridge.ts` (the page side). Spec: `SPEC-desktop-ui.md`.

The page sends one JSON text per request through `window.ipc.postMessage`. The host answers each with exactly one JSON text, delivered to `window.__bridge_receive(text)`. The page can ask what the drives and disc are; it cannot do anything the command line cannot, and in this version the network requests it can cause are one MusicBrainz lookup and one Cover Art Archive lookup, each only after the confirmation described below. It can start one rip or one export at a time and cancel it.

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
| `get_profiles` | none | `{ "drives": [ { "key", "vendor", "product", "revision", "letter", "profiled_utc", "usable", "reasons": [text], "advertised": { "cd_da_commands", "c2_pointers", "stream_accurate", "cd_text" (each true, false or null = not reported), "profiles": [text] }, "disc_check": { "status": "pending" or "toc_read" or "failed", "detail" }, "offset" (samples or null), "offset_validated", "offset_note" } ] }`. The first time (no `drives.json` yet) the engine builds the profile of every optical drive from what the drive reports and saves it; later it reads it, adds a drive that is new, follows a changed drive letter, and gives a drive waiting for it a disc check when a disc is in it. `offset_validated` follows the same rule the rip uses (a recorded measurement), never the page |
| `rebuild_profiles` | none | the same as `get_profiles`, after building every drive's profile again; each drive's offset and finished disc check are kept |
| `set_offset` | `key` (text), `samples` (a whole number, or `null` for the drive's native alignment) | the same as `get_profiles`. The offset is applied when ripping with that drive and stays "not validated" unless a recorded measurement says otherwise; more than 5880 samples either way is refused |
| `get_settings` | none | `{ "out_dir", "contact" }`; `contact` is `null` until set. The only reply that ever shows the contact |
| `set_settings` | `out_dir`, `contact` (each optional, strings) | the settings after the change. `out_dir` must be a full path; an empty `contact` clears it; a contact that MusicBrainz's rules refuse is an error and nothing is saved |
| `plan_lookup` | `drive` | `{ "requests": [ { "host", "purpose" } ], "contact_set": bool }`. Sends nothing; it is what the page shows the person before asking to send |
| `lookup` | `drive`, `confirmed` | `{ "candidates": [ { "index", "source", "from", "approximate", "release_id", "title", "artist", "date", "country", "barcode", "labels", "format", "disc", "disc_total", "track_count" } ], "notes": [ text ], "keep_names": bool }`. `keep_names` is true when the disc already has other names than the only release listed, so the page does not keep that release by itself. **Refused unless `confirmed` is exactly `true`.** Asks MusicBrainz, and CTDB only if MusicBrainz fails or lists nothing; each at most one request, or none when its answer for this disc is saved. `source` is `musicbrainz` or `ctdb`, `index` counts within that source, `release_id` is `null` without a MusicBrainz release, and `notes` says why an earlier source was passed over. An error only when no source could be asked |
| `lookup_more` | `drive`, `source` (`"ctdb"`), `confirmed` | `{ "candidates": [ ...as for lookup... ] }`: that source's releases, for when the listed ones are not right. **Refused unless `confirmed` is exactly `true`** |
| `search_names` | `drive`, `text` (1 to 120 characters), `confirmed` | `{ "candidates": [ ...as for lookup... ] }`, every one `approximate: true` (found by name, not by the disc's ID). **Refused unless `confirmed` is exactly `true`.** Always sends one MusicBrainz request: a release search whose query is built by the engine from the letters and digits of the typed words (every word must be in the title, the last may be only its start) plus the disc's track count; nothing typed can add search syntax. The answer is saved as `musicbrainz-search-<tag>.json`. The page offers it when the lookup by disc ID listed nothing |
| `choose_found` | `drive`, `index` (1 to 1000, a result of the last search), `confirmed` | the same as `choose_names`. **Refused unless `confirmed` is exactly `true`.** Asks MusicBrainz once for that release's track list (none if `musicbrainz-release-<id>.json` is already saved), checks it has a medium with as many tracks as the disc, and writes `album-<tag>.json`; a file changed by hand is never replaced |
| `lookup_release` | `drive`, `text` (a musicbrainz.org release address or a release ID, 1 to 300 characters), `confirmed` | `{ "candidates": [ one ], "notes": [] }`, the candidate as for `lookup`, with `source` `musicbrainz`, `from` "MusicBrainz (by address)" and `approximate: true`. **Refused unless `confirmed` is exactly `true`.** Only the 36-character ID is taken from the text; one request goes to `musicbrainz.org` for that release (none if `musicbrainz-release-<id>.json` is already saved). A text that is not a release address, a release-group address, another host, a release with no disc of the disc's track count (the reason names both counts) and a release MusicBrainz does not know (HTTP 404) are refused with a reason; nothing is saved for a refusal |
| `choose_release` | `drive`, `release_id` (the 36 characters of a release `lookup_release` found) | the same as `choose_names`. Sends nothing: it writes `album-<tag>.json` from the saved answer; a file changed by hand is never replaced |
| `choose_names` | `drive`, `index` (1 to 1000), `source` (optional, default `musicbrainz`) | `{ "album_path", "title", "artist", "date", "tracks": [ { "number", "title" } ], "note" }`. Writes `album-<tag>.json` for this disc in the output folder from the saved answer (`<tag>` comes from the disc's table of contents, so another disc's names are never used); an album file that was changed by hand is never replaced |
| `eject` | `drive` | `{ "ejected": true }`. Opens the drive's tray through Windows (`IOCTL_STORAGE_EJECT_MEDIA`) so the disc can be changed. Refused for a drive Windows does not report as optical and while a rip runs. Moves the tray only; it reads and writes nothing on the disc, and the SCSI allowlist is unchanged. The tray is closed by hand |
| `plan_cover` | `drive` | `{ "requests": [ { "host", "purpose" } ], "have_cover": bool, "notes": [text] }`. Sends nothing. `requests` holds the one Cover Art Archive lookup when names are chosen and no cover is saved for the disc yet; empty (with a note) when no names were chosen, and `have_cover` is true when a cover is already saved, with or without names |
| `fetch_cover` | `drive`, `confirmed` | `{ "state": "saved" or "already_saved" or "none", "detail", "data_url" }`. **Refused unless `confirmed` is exactly `true`.** Gets the front cover of the chosen release now, apart from any rip, and saves it in the disc's folder; `none` means the Cover Art Archive has no front cover for the release; `data_url` is the picture (inline PNG or JPEG) when there is one to show. A cover already saved is used as it is and nothing is sent. Needs names chosen. A later rip uses the saved cover and sends no second request |
| `plan_rip` | `drive`, `cover` (bool) | `{ "requests": [ { "host", "purpose" } ], "uses_names": bool, "notes": [ text ] }`. Sends nothing. `requests` holds the cover lookup when a cover is wanted, names were chosen and no cover is saved; a saved cover is used with or without names |
| `start` | `drive`, `flac_level` (0 to 8), `cover`, `cue`, `subchannel` (bools), `confirmed` (optional bool) | `{ "started": true }` at once; the rip runs in the background and pushes events. **A start with `cover:true` is refused unless `confirmed` is exactly `true`.** Refused while another rip or an export runs, and when a cover is wanted but no contact is saved. Never replaces existing output |
| `stage_cover` | `drive` | `{ "data_url", "media_type", "width", "height", "bytes", "has_current": bool, "current": data URL or null }`. Reads and checks the file last dropped on the window (one JPEG or PNG, at most 5 MB, judged by its bytes) for the disc in the drive. Writes and sends nothing. The page cannot name a file |
| `apply_cover` | `drive`, `replace` (bool) | `{ "data_url" }`. Keeps the staged picture, exactly as staged, as the disc's `cover-<tag>.jpg` or `.png`, removing the other. **A cover already saved is replaced only with `replace:true`**, which the page sends only after showing both. Refused for another disc than the one staged for |
| `discard_cover` | none | `{}`. Forgets the staged picture |
| `remove_cover` | `drive` | `{ "removed": bool }`. Deletes this disc's saved cover (dropped or fetched). Sends nothing |
| `list_albums` | none | `{ "albums": [ { "id", "name", "tracks" } ], "unreadable" }`: the disc folders under the output folder, the last ripped one first. `name` is the folder below the output folder, `tracks` the number of FLAC files, `unreadable` how many folders could not be looked into. `Enhanced\`, `.partial` and `.replaced` folders and earlier exports are left out, and links to other folders are not followed |
| `list_sound_profiles` | none | `{ "profiles": [ { "id", "name", "neutral" } ], "invalid": [ { "file", "error" } ], "folder" }`. `neutral` is true when the profile changes nothing; `invalid` holds the person's own files that cannot be used, with the reason; `folder` is where their files go |
| `plan_export` | `album` (an id from `list_albums`), `profile` (an id), `bits` (16 or 24) | `{ "destination", "tracks", "replaces": bool, "missing_tracks": [number] }`. Writes nothing. `replaces` is true when an earlier export is there; a destination that must not be replaced, or a disc that cannot be exported, is an error with the reason |
| `start_export` | as `plan_export`, and `replace` (bool) | `{ "started": true }` at once; the export runs in the background and pushes the `export_` events. An earlier export is replaced only with `replace:true`, which the page sends only after asking. Refused while a rip or another export runs. Sends nothing over the network, and only reads the ripped files. **No export request carries a path** |
| `cancel` | none | `{ "cancelled": bool }`; true when a rip or an export was running and was asked to stop. An export leaves nothing behind. The rip stops at the next safe point and reports how far it got |
| `open_folder` | `export` (optional bool, default false) | `{ "opened": path }`: shows the folder of the last finished rip, or with `export:true` of the last finished export, in Windows Explorer. The page cannot name a path |

## Events

A running rip (and a drop on the window) pushes messages with an `event` field and no `id`, as `{ "v": 1, "event": ..., ... }`:

| event | fields |
|---|---|
| `step` | `name`, `state` (`started`, `done`, `skipped`, `needs_choice`, `failed`), `detail` |
| `track_start` | `track`, `first_lba`, `last_lba`, `sectors` |
| `progress` | `track`, `pass` (1 or 2), `done`, `total` (sectors); sent at most once per whole percent |
| `retry` | `track`, `lba` |
| `encoding` | `track` |
| `track_done` | `track`, `status` (the rip log's word) |
| `note` | `text` |
| `dropped` | none. Not part of a rip: files were dropped on the window, and the page asks about them with `stage_cover`. The paths stay in the program |
| `finished` | the end of a rip that produced a disc summary: `state`, `state_text` (fixed words from the workflow rules), `run_status` (`completed`, `cancelled`, `timed_out`, `output_failed`), `run_text` (a fixed sentence for a cancelled or timed-out run, otherwise null), `failed_tracks` (the tracks that did not come out, each `number` and `reason` in the engine's words; an empty list when every track came out), `exit_code`, `summary_path`, `album_dir`, `tracks` (`number`, `status`, `flac_ok`, `flac_check` (fixed words: `passed`, `FAILED`, or `not run (the track did not finish)` for a track still named `*.pcm.partial`), `database_match`, `file`), `steps`, `requests`, `offset_validated`, `note`, `activity` (what each finished track took, measured from the rip's own events: `tracks` of `number`, `audio_seconds`, `read_seconds` (both passes and re-reads), `encode_seconds` (making the FLAC file and decoding it again), `total_seconds`, `retries`, `speed_tenths` (seconds of audio per second of reading, in tenths of a CD multiple), `pcm_bytes`, `flac_bytes` (the file's size, null if it could not be measured), `ratio_permille` (FLAC size as thousandths of the audio's size); and `total` with the same fields for the whole rip) |
| `stopped` | the end of a rip that wrote no summary: `kind` (`needs_choice` for existing output, else `failed`), `message` |
| `export_progress` | `stage` (`measuring`, then `writing`), `track`, `track_percent`, `percent` (of the whole export, both stages); sent once per whole percent of a track |
| `export_finished` | `folder`, `profile` (its name), `bits`, `tracks` (`number`, `file`), `notes` (sentences in the engine's words: attenuation, missing tracks, what 24 bits mean), `took_seconds` |
| `export_stopped` | `kind` (`cancelled` or `failed`), `message`. No new folder was left, and an earlier export is still there |

Every export ends with exactly one `export_finished` or `export_stopped`, and every rip ends with exactly one `finished` or `stopped`. The page shows statuses and the state exactly as received and decides nothing from them.

`stage_cover`, `apply_cover` and `remove_cover` are refused while a rip or an export runs: the FLAC check compares the embedded picture with the file.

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
- A network request is accepted only with `confirmed:true`. For the cover (`fetch_cover`, `start` with a cover) the page sends it only after showing the `plan_cover` or `plan_rip` answer and the person pressing the button that says so (the page tests check that order). For the disc `lookup` (MusicBrainz, then CTDB, decided 2026-12-16) the owner decided (2026-11-07) that the page sends it by itself with `confirmed:true` each time a disc is read, without the plan screen; `plan_lookup` is still shown, with its button, when that lookup failed and the person asks to try again.
- Planned for later versions (`SPEC-desktop-ui.md`): CD-Text and a metadata file as sources of names, overwrite as an explicit choice.
