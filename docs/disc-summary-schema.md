# Disc summary schema (version 1.0)

Written by `discovery auto` as `disc-summary.json` (this schema) and `disc-summary.md` (the same facts for people), in the album folder, only when tracks were ripped. Produced by `workflow::DiscSummary`, checked by `workflow::parse_summary`. Spec: `SPEC-workflow.md`.

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | string | `"1.0"` |
| `tool` | object | `name`, `version` |
| `generated_utc` | string | when the run ended, `YYYY-MM-DDTHH:MM:SSZ` |
| `drive` | string | vendor, product and firmware revision, or the drive letter |
| `state` | string | `needs_attention`, `recovered_unverified`, `securely_extracted_not_database_verified`, `matches_database_entry` or `failed` |
| `state_text` | string | the words for the state, fixed per state |
| `offset_validated` | bool | the offset used is validated by a recorded measurement for this drive model and firmware |
| `audio_tracks_expected` | number | audio tracks on the disc |
| `run_status` | string | `completed`, `cancelled`, `output_failed`, `timed_out` (worst of the tracks, in that order) |
| `tracks` | array | `{number, status, flac_ok, database_match, file}` per ripped track; `status` is the rip log's track status |
| `steps` | array | `{name, outcome, detail, files}`; `outcome` is `done`, `skipped`, `needs_choice` or `failed` |
| `requests` | array | `{host, purpose}` for each network request sent: a plain host name, never an address or the contact |
| `note` | string | that a missing match is not a defect, and what "secure" means |

## Validator rules
1. Unknown fields are an error (`deny_unknown_fields` everywhere).
2. `schema_version` is `1.0`; `generated_utc`, `drive` and `note` have text; `run_status` is one of the three.
3. Track numbers increase; each `status` is `secure`, `secure_after_retries`, `uncertain` or `incomplete` (no "verified").
4. Each step `outcome` is one of the four; each request `host` is only letters, digits, dots and hyphens.
5. `state` and `state_text` must equal what the rules give for the tracks, `run_status`, `audio_tracks_expected` and `offset_validated` (see `docs/workflow.md`). A summary that claims a better state than its tracks support is rejected, and so is one that claims a database match with an offset that is not validated.
