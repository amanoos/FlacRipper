# Rip log schema (version 1.0, and 1.1 when a FLAC file was made)

Written by `discovery rip` next to the PCM file as `<name>.json` (this schema) and `<name>.md` (the same facts for people). Produced by `secure_rip::RipLog`, checked by `secure_rip::validate_rip_log_json`. Spec: `SPEC-secure-rip.md`.

## What the log claims, and what it does not

A track is called **secure** when every sector was read at least twice, with the drive's cache flushed between the reads, and the reads matched. That is all. It is not a database check (AccurateRip, CTDB), it does not use C2 data, and it does not show the audio is correct. The words "verified" and "accurate" are never used for a track status. `external_verification` is always `not_tested`; the validator rejects `confirmed` there.

## Top-level fields (all required)

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | string | `"1.0"`, or `"1.1"` when the log has a `flac` block. Major bump = breaking change, minor = additions |
| `run_status` | string | `completed`, `cancelled`, or `output_failed`. Anything but `completed` means the log and the output file are partial |
| `stop_reason` | string or null | Why the run stopped early |
| `tool`, `system` | object | Same shape as in the capability report |
| `generated_utc` | string | `YYYY-MM-DDTHH:MM:SSZ` |
| `media_label` | string or null | Free text given by the person running the rip |
| `drive` | object | Same shape as `drive` in the capability report (INQUIRY identity and Windows driver kept apart) |
| `track` | object | `number`, `first_lba`, `sectors`, `last_lba`, `pre_emphasis` (recorded, never applied) |
| `offset` | object | `samples`, `source` (`none` or `user-supplied`), `validated_for_physical_drive` (always `false`), `note` |
| `settings` | object | `read_first_lba`, `read_sectors` (the raw sectors read: the track, widened by an offset), `min_matches`, `max_reads_per_sector`, `chunk_sectors`, `flush_lba`, `flush_sectors` |
| `result` | object | See below |
| `output` | object | `file`, `bytes`, `sha256`, `crc32`, and `scope` (what the checksums cover) |
| `external_verification` | fact | `{value, evidence, source}`, always `not_tested` |
| `notes` | list of strings | Caveats such as incomplete cache flushes, silence written, partial output |
| `flac` | object, optional | Only in schema 1.1: the FLAC file made from the PCM and the result of decoding it back. See below |

## `result`

- `status`: `secure`, `secure_after_retries`, `uncertain`, or `incomplete`. `status_meaning` says in words what it means and does not mean.
  - `secure`: every sector verified by the first two reads.
  - `secure_after_retries`: every sector verified, some after extra reads.
  - `uncertain`: some sectors' reads disagree and no value won (most frequent value written).
  - `incomplete`: some sectors unreadable or unconfirmed (written as silence when no bytes were read), or the run did not finish.
- `counts`: `expected`, `verified_clean`, `verified_after_retries`, `inconsistent`, `unconfirmed`, `unreadable`. They add up to `expected` when the run completed.
- `issues`: every sector not verified by its first two reads, lowest LBA first: `lba`, `outcome` (`verified`, `inconsistent`, `unconfirmed`, `unreadable`), `reads`, `failed_reads`, `values` (a 16-byte digest prefix of each distinct value read, with how often), `written_as_silence`.
- `read_problems`: the first 50 failed reads with the drive's message; `read_problem_total` counts all of them.
- `flush_reads`, `flush_failures`: cache-flush reads made, and how many of them failed part-way.

## `flac` (schema 1.1, optional)

Written when `discovery rip --flac` made a FLAC file (spec: `SPEC-flac-output.md`).

- `file`, `bytes`, `level` (0 to 8), `encoder` (library and version), `decoder` (the library that decoded the file again; the independent decoder unless it cannot read the stream, in which case the name says the encoder's own library was used).
- `source_sha256`: SHA-256 of the PCM that was encoded. Always equal to `output.sha256`.
- `decoded_sha256`: SHA-256 of the audio obtained by decoding the finished file (absent if decoding failed).
- `decode_back`: `passed` (hashes and lengths equal) or `failed`. After `failed`, `file` is the `.flac.partial` left for inspection and `error` says why.
- `pcm_kept`: false only when `--delete-pcm` removed the PCM after a passed check.
- `meaning`: what the check proves and does not prove. It shows the FLAC holds exactly the PCM that was read; it does not show the PCM matches the disc as pressed.

## Validation rules

1. Every required key is present and `schema_version` is `"1.0"` or `"1.1"`.
2. `run_status` and `result.status` are from the lists above.
3. `offset.validated_for_physical_drive` is `false` and `offset.samples` is an integer.
4. `external_verification.evidence` is a valid state and is not `confirmed`.
5. The counts are non-negative integers, do not exceed `expected`, equal it for a completed run, and `expected` equals `settings.read_sectors`.
6. A `secure` status requires no retries, problems or partial run; `secure_after_retries` and `uncertain` are contradicted by worse counts.
7. `issues` has one entry per non-clean sector, each inside the sectors read, and the number of entries per outcome matches the counts.
8. A `flac` block needs schema 1.1; `flac.source_sha256` equals `output.sha256`; `decode_back` is `passed` or `failed`; `passed` needs `decoded_sha256` equal to `source_sha256`, a decoder, and no error; `failed` needs an error, unequal or absent decoded hash, and `pcm_kept` true.

## Changing the schema

New keys are additive (minor bump) and readers must ignore keys they do not know. Anything that changes the meaning of an existing key is a major bump and needs the user's approval.
