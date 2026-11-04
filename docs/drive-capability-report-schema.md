# Drive capability report schema (version 1.2)

**Changes:** 1.2 added the required `run_status` (`completed` or `cancelled`). 1.1 added the required `findings` section (results of behaviour tests). Version 1.0 reports, which have no `findings`, still validate.

`discovery report` writes two files per run into the output directory (default `reports/`):

- `drive-report-<UTC timestamp>.json` — the machine-readable report described here.
- `drive-report-<UTC timestamp>.md` — a human-readable rendering of the same data.

Files are never overwritten. The code that defines the JSON is `crates/drive-characterization` (`Report`); the rules below are enforced by `validate_report_json`.

## Principles
- **Every fact says how we know it.** A fact is `{ "value", "evidence", "source" }`.
- **Unknown stays unknown.** When `evidence` is `"unknown"`, `value` is `null` (or an object whose `state` is `"unknown"`). It is never `true` or `false`.
- **Advertised is not measured.** Version 1.0 contains only facts the drive or Windows *reported*. Behaviour that has to be demonstrated by a test is listed under `not_tested` until a test produces a result.
- **Nothing is hidden.** Failed commands are recorded with their SCSI sense data; data removed on purpose is listed under `redactions`.

## Evidence states
| State | Meaning |
|---|---|
| `confirmed` | Demonstrated by a test run against this physical drive |
| `advertised` | Reported by the device or by Windows about itself; not independently tested |
| `database` | Taken from a third-party reference (for example an offset database) |
| `disproven` | A test showed the capability is absent or unreliable |
| `unknown` | Could not be determined; `source` explains why |
| `not_tested` | Deliberately not tested |

## Top-level fields (all required)
| Field | Type | Notes |
|---|---|---|
| `schema_version` | string | `"1.2"` (`"1.0"` and `"1.1"` are still accepted). Major bump = breaking change, minor = additions |
| `tool` | object | `name`, `version`, `rustc`, `git_commit` (nullable; `-dirty` suffix if the tree had uncommitted changes), `target` |
| `generated_utc` | string | `YYYY-MM-DDTHH:MM:SSZ` |
| `system` | object | `windows_version` (nullable, `major.minor.build`), `architecture`, `elevated` (bool) |
| `media_label` | string or null | Free text supplied with `--media`; says which disc was used |
| `drive` | object | Identity of the drive, see below |
| `capabilities` | object | What the drive advertises, plus a log of every command |
| `disc` | object | Table of contents and CD-Text |
| `run_status` | string | `"completed"`, or `"cancelled"` if the user stopped the run; a cancelled report is partial (1.2+) |
| `findings` | object | Results of behaviour tests (1.1+), see below. A test that has not run is `null` |
| `command_failures` | array | Every command that failed (also present in the logs) |
| `not_tested` | array | `{ "id", "reason" }` for each behaviour test that has not run |
| `redactions` | array of strings | Data removed from the report on purpose |

## `drive`
- `letter`, `instance_path` (nullable).
- `identity` — fact; `value` is the SCSI INQUIRY: `vendor`, `product`, `revision` (the drive's **firmware** revision), `peripheral_device_type`, `raw` (hex).
- `windows_driver` — fact; `value`: `name`, `version`, `provider`, `date`. This is the **Windows driver**, deliberately separate from `identity.revision`.
- `transport` — fact; `value` is a label such as `"SATA"` or `"RAID (controller in RAID mode; physical link not reported)"`.

## `capabilities`
- `media` — fact; `value.state` is `present` (with `capacity`: `last_lba`, `block_len`, or `null`), `no_media`, `not_ready` or `unknown`.
- `configuration` — fact; `value` (nullable) is the GET CONFIGURATION result: `current_profile`, `profiles`, `features` (`code`, `version`, `persistent`, `current`, `data` hex), `complete`, `raw` (hex).
- `cd_capabilities` — fact; `value` (nullable): `audio_play`, `multi_session`, `cdda_commands_supported`, `cdda_stream_accurate`, `c2_pointers_supported`. These are **advertised** bits from MODE SENSE page 0x2A, not test results.
- `command_log` — array of `{ command, outcome, duration_ms }`.

## `disc`
- `toc` — fact; `value` (nullable): `first_track`, `last_track`, `tracks` (`number`, `lba_start`, `length_sectors` or `null`, `is_audio`, `pre_emphasis`, `copy_permitted`, `four_channel`), `leadout_lba`, `complete`, `raw` (hex).
- `cd_text` — fact; `value` is `null` both when the disc has none (`evidence: "advertised"`, source says so) and when the read failed (`evidence: "unknown"`).
- `command_log` — as above.

## `findings`
Each key is a behaviour test. The value is `null` when the test did not run (it is then listed in `not_tested`), otherwise a fact. A test that was attempted and failed is a fact with `evidence: "unknown"` and the reason in `source`; it is no longer listed in `not_tested`.

- `repeat_read_consistency` — the same sectors read several times and compared sector by sector. `value` (nullable): `first_lba`, `sectors`, `passes`, `identical`, `mismatched_sector_count` (exact), `mismatched_lbas` (capped at 200), `mismatch_ranges` (inclusive `[first, last]`, capped at 50), `lists_truncated`, `pass_sha256` (one per pass), `media_label`, and `caveat`. `evidence` is `"confirmed"` because the comparison was measured, **not** because the audio is known to be correct: matching passes can come from the drive's cache, which is a separate test.

## Command outcomes
`outcome.result` is one of:
- `ok` — `bytes`.
- `check_condition` — `key`, `asc`, `ascq`, `key_name`, `raw` (hex sense data).
- `transport_error` — `message` (timeout, cancellation, I/O error, or a status without sense data).

`duration_ms` is wall-clock time, including for failures. (On the reference DUD1N, reading CD-Text takes about 6.4 s while every other command takes milliseconds.)

## Redaction
The drive serial number (GET CONFIGURATION feature `0x0108`) is zeroed in the feature's `data` and in `raw`, keeping the byte layout, and a note is added to `redactions`. There is no option to include it in a report.

## Validation rules (`validate_report_json`)
1. Top level is an object containing every required field (`findings` only from 1.1); `schema_version` is `"1.0"`, `"1.1"` or `"1.2"`; from 1.2 `run_status` is `"completed"` or `"cancelled"`.
2. Every object with an `evidence` key has a valid state, a string `source`, and a `value` key.
3. If `evidence` is `"unknown"`, `value` is `null` or an object (never a boolean, number or string).
4. Every `raw` string is even-length hexadecimal.

## Changing the schema
Adding fields outside `findings`: bump the minor number (new keys under `findings` are additive and do not bump it). Renaming, removing or changing the meaning of a field: bump the major number and update this document, the validator and the golden Markdown files together. Ask first before doing either.

## `findings.read_offset_lookup` (added in 1.1)
The published read-offset correction for this drive **model**, looked up by `vendor - product` in a dated list. `evidence` is `"database"` when an entry was found and `"unknown"` when there is no entry or the drive identity could not be read (never zero). `value` (nullable): `correction_samples`, `submissions`, `agreement_percent`, `drive_entry`, `snapshot_date`, `convention`, `validated_for_physical_drive`, `note`, and `validation` (present exactly when validated).

`validated_for_physical_drive` is `false` for a database value. It is `true`, with `evidence` `"confirmed"`, only when a recorded validation covers exactly this drive model, firmware revision and offset value (`docs/offset-validation.md`); the finding then carries `validation` with the record (`vendor`, `product`, `firmware_revision`, `correction_samples`, `decided_by`, `decided_on`, `record`, `limits`) and its `measurements` (`database`, `disc_id`, `track`, `crc32_at_offset`, `confidence`, `matched_at_zero`). The validator rejects `true` unless the evidence is `"confirmed"` and `validation` has a `record` and non-empty `measurements`, and rejects a `validation` on a finding that is not validated. While the offset is not validated, the physical drive's offset stays listed under `not_tested` as `read_offset`; a validated offset is removed from that list.

## `findings.audio_cache` (added in 1.1)
Whether the drive answers repeated reads from a buffer. Each trial primes a small target region, re-reads it at once, reads a nearby region to flush the buffer, then re-reads the target. A re-read that is at least 4x **and** 20 ms faster counts as a speed-up; the flush region sits next to the target so head travel is comparable (comparing against a read with a long seek would mistake seek time for a cache).

- `evidence` is `"confirmed"` only when `verdict` is `"cache_detected"` (a speed-up in at least 60% of at least 3 trials). `"no_effect_observed"` and `"inconclusive"` are `"unknown"`: not seeing a speed-up cannot prove there is no cache.
- `value` (nullable) keeps the raw measurements even when the evidence is `"unknown"`: `target_lba`, `target_sectors`, `flush_lba`, `flush_sectors`, `trials` (`cold_ms` = re-read after the flush, `rewarm_ms` = immediate re-read, `speedup`, `counted_as_cached`, `data_matched`), `verdict`, `cached_trials`, `confidence`, `median_speedup`, `media_label`, `notes`.
- READ CD has no forced-unit-access bit, so bypassing the cache is not tested (stated in `notes`).

**Validation rule 3 (revised in 1.1):** an `"unknown"` fact has `value` of `null` or an object (such as the raw measurements above). It is never a boolean, number or string.

## `findings.c2_reliability` and `findings.accurate_stream` (added in 1.1)
Both are always present (they are derived from what the drive advertises) and neither can be `"confirmed"` without a test that this tool does not yet have.

**`c2_reliability`** — `value`: `advertised_cd_read_feature` and `advertised_mode_page` (each `true`, `false` or `null` if unreadable), `advertised_consistent`, `probe` (nullable: a READ CD that requested C2 pointers; `outcome` is `delivered` with `sectors`, `bytes_per_sector` and `c2_error_bits_set`, `ignored`, `rejected` or `failed`), `reliability` (always `"unknown"`), `notes`, `recommendation`. `evidence` is `"unknown"`, or `"disproven"` when the drive rejected or ignored the C2 request. A drive that *delivers* C2 data still has unknown reliability: a clean disc has no real errors for the drive to flag, so that needs a disc with known read errors. C2 pointers must never be the sole basis for deciding a rip is secure.

**`accurate_stream`** — `value`: `advertised` (MODE SENSE page 0x2A, nullable), `advertised_source`, `tested` (false), `conclusion` (`"not demonstrated"`), `reason`. `evidence` is `"unknown"`: the claim is recorded but demonstrating it needs the overlapping-read test.

New keys under `findings` are additive and do not change `schema_version`; readers must ignore keys they do not know.

## `findings.boundary_overlap`, `findings.pregap_htoa`, `findings.lead_out_overread`, and the revised `accurate_stream` (added in 1.1)
**`boundary_overlap`** (nullable: `null` if not run) — the overlap test: for several positions on the disc, reads that must agree sample for sample are compared. Kinds: `overlap` (two reads offset by half a window), `chunk_boundaries` (the same range split into 26-sector and 13-sector commands) and `after_seek` (the same window before and after a seek elsewhere). `value`: `comparisons` (`kind`, `position_lba`, `first_lba`, `sectors`, `matched`, `first_mismatch_lba`, `shift_frames`: the number of frames the second read was shifted if it is the same audio late or early), `compared`, `mismatched`, `repeats`, `media_label`, `notes`. `evidence` is `"confirmed"` (the comparison was measured); read `mismatched` for the outcome.

**`accurate_stream`** now uses the overlap result: any disagreement makes it `"disproven"` (one counter-example refutes a sample-exact stream); agreement at every tested position leaves it `"unknown"` with `tested: true` and the conclusion `no disagreement found ...; not proof`, because agreement cannot prove the stream is accurate everywhere.

**`pregap_htoa`** (always present) — a read of 24 sectors at LBA -150 (the pregap before track 1). `value`: `first_audio_track_lba`, `htoa_candidate` (the first audio track starts after LBA 0, so audio may be hidden before it), `read` (`lba`, `sectors`, `outcome` = `delivered`/`rejected`/`failed`, `all_zero`, `detail`), `notes`. `evidence`: `"confirmed"` if the drive returned data, `"disproven"` if it refused, `"unknown"` if the probe failed, `"not_tested"` if it did not run.

**`lead_out_overread`** (always present) — a read of 24 sectors at the lead-out. Same `read` record and evidence mapping. A drive that refuses cannot reach the last samples of the disc when its read offset is positive.

`not_tested` no longer lists `lead_in_out_overread`; it lists `lead_in_overread` (never attempted: audio before the pregap cannot be addressed with READ CD) instead.

## Exit codes of `discovery report`

The exit code is decided from the finished report (`drive_characterization::judge`). A report is written in every case except the first row, and the reasons for a non-zero code are printed to stderr.

| Code | Meaning |
|---|---|
| 0 | Completed; nothing wrong |
| 1 | Completed with findings: a failed command, a repeat or overlap read that disagreed, or a requested test that could not finish |
| 2 | Usage error (bad arguments); no report |
| 3 | The drive could not be opened (no report), or there is no readable disc (no media, or the table of contents could not be read; the report is written with what the drive did answer) |
| 130 | Cancelled with Ctrl-C; the report is partial and `run_status` is `cancelled`. Commands in flight are cancelled, later tests are skipped and listed under `not_tested` |

Cancellation outranks no readable disc, which outranks findings. A drive refusing an edge read (before LBA 0, past the lead-out) is a normal capability answer, not a finding.
