# Rip log schema (version 1.0; 1.1 with a FLAC file; 1.2 with an AccurateRip block; 1.3 with a CTDB block; 1.4 with a validated offset; 1.5 with metadata; 1.6 with a CUE sheet; 1.7 with a cover picture; 1.8 with a sub-channel scan)

Written by `discovery rip` next to the PCM file as `<name>.json` (this schema) and `<name>.md` (the same facts for people). Produced by `secure_rip::RipLog`, checked by `secure_rip::validate_rip_log_json`. Spec: `SPEC-secure-rip.md`.

## What the log claims, and what it does not

A track is called **secure** when every sector was read at least twice, with the drive's cache flushed between the reads, and the reads matched. That is all. It is not a database check (AccurateRip, CTDB), it does not use C2 data, and it does not show the audio is correct. The words "verified" and "accurate" are never used for a track status. `external_verification` is always `not_tested`; the validator rejects `confirmed` there.

## Top-level fields (all required)

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | string | `"1.0"`; `"1.1"` when the log has a `flac` block; `"1.2"` when it has an `accuraterip` block (with or without `flac`); `"1.3"` when it has a `ctdb` block (with or without the others); `"1.4"` when the offset is validated (`offset.validation` present; the other blocks may be present too); `"1.5"` when the tags and names came from album metadata (`metadata` present); `"1.6"` when the run wrote a CUE sheet (`cue` present, in the last track's log); `"1.7"` when a cover picture was stored in the FLAC file (`cover` present); `"1.8"` when a sub-channel scan was used (`subchannel` present). Major bump = breaking change, minor = additions |
| `run_status` | string | `completed`, `cancelled`, `timed_out` (the time allowed for the track, or for the disc, ran out and the track was given up on; the sectors written so far stay valid), or `output_failed`. Anything but `completed` means the log and the output file are partial. `timed_out` was added without a version bump, because the schema version follows the blocks a log holds; a validator from before it rejects such a log |
| `stop_reason` | string or null | Why the run stopped early |
| `tool`, `system` | object | Same shape as in the capability report |
| `generated_utc` | string | `YYYY-MM-DDTHH:MM:SSZ` |
| `media_label` | string or null | Free text given by the person running the rip |
| `drive` | object | Same shape as `drive` in the capability report (INQUIRY identity and Windows driver kept apart) |
| `track` | object | `number`, `first_lba`, `sectors`, `last_lba`, `pre_emphasis` (recorded, never applied) |
| `offset` | object | `samples`, `source` (`none` or `user-supplied`), `validated_for_physical_drive` (`false`, or `true` only with `validation`), `note`, and `validation` (schema 1.4, present exactly when validated). See `offset.validation` below |
| `settings` | object | `read_first_lba`, `read_sectors` (the raw sectors read: the track, widened by an offset), `min_matches`, `max_reads_per_sector`, `chunk_sectors`, `flush_lba`, `flush_sectors` |
| `result` | object | See below |
| `output` | object | `file`, `bytes`, `sha256`, `crc32`, and `scope` (what the checksums cover) |
| `external_verification` | fact | `{value, evidence, source}`, always `not_tested` |
| `notes` | list of strings | Caveats such as incomplete cache flushes, silence written, partial output |
| `accuraterip` | object, optional | Only in schema 1.2 or later: the AccurateRip disc IDs, this track's checksums and the comparison result. See below |
| `ctdb` | object, optional | Only in schema 1.3 or later: the CTDB disc ID, this track's CRC32 and the comparison result. See below |
| `metadata` | object, optional | Only in schema 1.5 or later: where this track's tags and file name came from (a metadata file or the disc's CD-Text). See below |
| `subchannel` | object, optional | Only in schema 1.8, in the log of every track of a run with `--subchannel`: what the scan gave this track and the disc. See below |
| `cover` | object, optional | Only in schema 1.7, only with a `flac` block that passed: the cover picture stored in the FLAC file. See below |
| `cue` | object, optional | Only in schema 1.6, only in the last track's log of a `rip --all --cue` run: the CUE sheet written for the album. See below |
| `flac` | object, optional | Only in schema 1.1 or later: the FLAC file made from the PCM and the result of decoding it back. See below |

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

- `file`, `bytes`, `level` (0 to 8), `encoder` (library and version), `decoder` (the library that decoded the file again, an implementation separate from the encoder).
- `source_sha256`: SHA-256 of the PCM that was encoded. Always equal to `output.sha256`.
- `decoded_sha256`: SHA-256 of the audio obtained by decoding the finished file (absent if decoding failed).
- `decode_back`: `passed` (hashes and lengths equal) or `failed`. After `failed`, `file` is the `.flac.partial` left for inspection and `error` says why.
- `pcm_kept`: false only when `--delete-pcm` removed the PCM after a passed check.
- `meaning`: what the check proves and does not prove. It shows the FLAC holds exactly the PCM that was read; it does not show the PCM matches the disc as pressed.

## `accuraterip` (schema 1.2, optional)

Spec: `SPEC-accuraterip.md` (Part A, offline; nothing here comes from a network request).

- `disc`: `track_count`, `id1`, `id2`, `cddb` (eight lowercase hex digits each) and `file_name` (the database file for this disc). Absent only when `result` is `not_computed`.
- `checksum`: `v1` and `v2`, eight hex digits each; absent only when `result` is `not_computed`.
- `result`: `not_looked_up` (checksums computed, no database entry consulted), `not_computed` (with `reason`, for example a last track at a positive offset), `matched_v1`, `matched_v2`, `matched_v1_and_v2`, `no_match` (the disc is in the entry, no submission has this checksum) or `disc_not_in_database`.
- `v1_confidence`, `v2_confidence`: the highest number of agreeing submissions behind a matching entry; present exactly for the versions that matched, always above zero.
- `entry_source`: `none` when no entry was consulted, otherwise `file`.
- `offset_samples`: the offset applied to this output. A checksum only matches at the right one.
- `meaning`: what a match shows, and that a miss shows nothing either way.

A match is the only thing that changes `external_verification`: it becomes `database` evidence (a third-party reference agrees) with a value naming the version and confidence. It is never `confirmed`, which stays reserved for tests on the physical drive. No match leaves the value empty with evidence `unknown`.

## `ctdb` (schema 1.3, optional)

Spec: `SPEC-ctdb.md` (offline; a `downloaded` response source exists only after the live lookup is built).

- `toc_id`: the CTDB disc ID (28 characters, ending in `-`); `lookup_url`: the https URL a lookup uses (the TOC is the only thing it sends); `crc32`: this track's CRC32 as CTDB takes it, eight lowercase hex digits; `crc32_scope`: what `crc32` covers, in words (`all frames of the track`, or without the first 5880 frames of the disc for the first track, the last 5880 frames of the disc for the last track, both for a one-track disc). All four are absent only when `result` is `not_computed`. The plain CRC32 of the whole track is `output.crc32`.
- `result`: `not_looked_up` (CRC computed, no response consulted), `not_computed` (with `reason`), `matched`, `no_match` (the disc has entries, none lists this CRC for this track) or `disc_not_in_database`.
- `confidence`: the highest number of submissions behind an entry with this track's CRC; present exactly for `matched`, always above zero.
- `response_source`: `none` when no response was consulted, otherwise `file` (a saved answer given with `--ctdb-response`) or `downloaded` (fetched by `rip --ctdb`, which keeps the answer as `ctdb-<toc_id>.xml` next to the rip). A lookup that failed, or an answer that was not usable, leaves `not_looked_up` with `none` and a note in `notes`.
- `offset_samples`: the offset applied to this output. A CRC only matches at the right one.
- `meaning`: what a match shows, and that a miss shows nothing either way.

A match changes `external_verification` the same way an AccurateRip match does: `database` evidence naming the CTDB entry and confidence, added to any earlier database evidence. It is never `confirmed`. A miss never removes evidence an earlier check established.

## `metadata` (schema 1.5, optional)

Spec: `SPEC-metadata.md`; the file format is in `docs/metadata-file.md`.

- `source`: `file` (a metadata file the user wrote) or `cd-text` (the disc's own CD-Text).
- `evidence`: `user_supplied` for a file; `advertised` for CD-Text (the disc says so, nobody checked).
- `file`, `file_sha256`: the metadata file as given and the SHA-256 of its text; present only for `file`, so the exact text that produced the tags can be told apart later.
- `layout`: `album` (`artist/year - album/NN - title.flac` under the output folder) or `flat` (`trackNN.flac`). When there is a `flac` block, its `file` is the path relative to the output folder with `/` between the parts.
- `album`: `title`, `artist`, `date`, `genre`, `disc`, `disc_total`, `musicbrainz_release_id`, `musicbrainz_release_group_id` as written to the tags (the optional ones may be empty).
- `track`: this log's track: `number`, `title`, `artist`, `musicbrainz_recording_id`.

The tags in the FLAC file are the album and track fields plus `ENCODER` and a `COMMENT` that states the read status, what the databases said (the same words as in this log) and the offset; the text is kept exactly as typed, only the file name is made safe for Windows.

## `subchannel` (schema 1.8, optional)

Spec: `SPEC-subchannel.md`; see `docs/subchannel.md`. What the disc advertises in its Q sub-channel, CRC-checked and compared with no database.

- `file`: the scan file as given to `--subchannel`; `sha256`: the SHA-256 of its bytes.
- `pregap_start_lba`, `pregap_sectors`: where the pre-gap before this track starts and its length (the track's start minus that sector), or both `null` when the scan found none or could not tell. They go together.
- `isrc`: this track's ISRC as tagged, or `null`. Only an ISRC the scan found well-formed, agreed by at least two frames and not shared with another track is used.
- `mcn`: the disc's catalogue number (13 digits, valid EAN-13 check digit), or `null`.
- `evidence`: always `advertised_by_disc_crc_checked`. `note`: what the values are.

## `cover` (schema 1.7, optional)

Spec: `SPEC-cover-art.md`; see `docs/cover-art.md`. A picture is decoration, not evidence.

- `file`: the picture file as given to `--cover`; `sha256`: the SHA-256 of its bytes; `media_type`: `image/jpeg` or `image/png`; `width`, `height`: pixels (at least 1); `bytes`: its size, 1 to 5 242 880.
- `embedded`: always `true`. The block exists only when the FLAC file was read back and holds exactly these bytes as its front cover.
- `source`: always `user_supplied_file`. The log cannot know whether the file came from the Cover Art Archive, so it does not say.
- `note`: that the picture is decoration.

## `cue` (schema 1.6, optional)

Spec: `SPEC-cue-sheet.md`; the sheet itself is described in `docs/cue-sheet.md`.

- `file`: the sheet relative to the output folder, with `/` between the parts (it ends in `.cue`); `sha256`: the SHA-256 of the sheet's bytes; `tracks`: the number of audio tracks it lists.
- `index_00`, `isrc`, `catalog`: whether the sheet has `INDEX 00` lines (only with `cue --eac-index00`; by default the pre-gaps are `REM PREGAP` comments and this is `false`), `ISRC` lines and a `CATALOG` line. They are `false` unless a `subchannel` block (a scan of the sub-channel) backs them: without a scan the tool cannot know pre-gaps, ISRCs or the catalogue number, and the validator rejects a `true` with no scan behind it.
- `note`: what the sheet leaves out, in words.

The sheet is written once, after the last track, so only that track's log carries the block (its files are written again once the sheet exists). A run that did not finish writes no sheet and no block.

## `offset.validation` (schema 1.4, present exactly when the offset is validated)

An offset is validated only when it equals one that a recorded measurement has validated for this exact drive model and firmware revision (`docs/offset-validation.md`; the record is bundled as `crates/drive-characterization/data/offset-validations.json`). The log then carries the record that was used:

- `vendor`, `product`, `firmware_revision`: the drive the record covers; must equal the drive in this log (case and white space ignored).
- `correction_samples`: the validated offset; must equal `offset.samples`.
- `decided_by`, `decided_on`: who accepted the validation and when. `record`: the document that explains it. `limits`: what the evidence does not cover, in words.
- `measurements`: one entry per accepted match with a database: `database`, `disc_id`, `track`, `crc32_at_offset`, `confidence` (above zero) and `matched_at_zero` (false: the same track ripped with no offset did not match).

An offset given on the command line that does not equal a recorded one, or any offset on another drive model or firmware revision, stays `validated_for_physical_drive: false` with no `validation`. The tool never sets `true` by itself from a database value.

## Validation rules

1. Every required key is present and `schema_version` is `"1.0"`, `"1.1"`, `"1.2"`, `"1.3"`, `"1.4"`, `"1.5"`, `"1.6"`, `"1.7"` or `"1.8"`.
2. `run_status` and `result.status` are from the lists above.
3. `offset.samples` is an integer and `offset.validated_for_physical_drive` is a boolean. `false` needs no `offset.validation`. `true` needs schema 1.4, an `offset.validation` with a `record` and non-empty `measurements`, `correction_samples` equal to `offset.samples`, and a vendor, product and firmware revision equal to the drive in the log (a log whose drive identity is unknown cannot be validated). A bare `true` is rejected.
4. `external_verification.evidence` is a valid state and is not `confirmed`.
5. The counts are non-negative integers, do not exceed `expected`, equal it for a completed run, and `expected` equals `settings.read_sectors`.
6. A `secure` status requires no retries, problems or partial run; `secure_after_retries` and `uncertain` are contradicted by worse counts.
7. `issues` has one entry per non-clean sector, each inside the sectors read, and the number of entries per outcome matches the counts.
8. A `flac` block needs schema 1.1 or later; `flac.source_sha256` equals `output.sha256`; `decode_back` is `passed` or `failed`; `passed` needs `decoded_sha256` equal to `source_sha256`, a decoder, and no error; `failed` needs an error, unequal or absent decoded hash, and `pcm_kept` true.
9. An `accuraterip` block needs schema 1.2 or later and a known `result`. Every result except `not_computed` carries the three IDs, the file name and both checksums as hex; `not_computed` carries a `reason`. `entry_source` is `none` exactly for `not_looked_up` and `not_computed`. Confidences are positive for the matched versions and empty otherwise. 
10. A `ctdb` block needs schema 1.3 and a known `result`. Every result except `not_computed` carries a 28-character `toc_id`, an https `lookup_url`, an 8-digit hex `crc32` and its `crc32_scope`; `not_computed` carries a `reason`. `response_source` is `none` exactly for `not_looked_up` and `not_computed`, otherwise `file` or `downloaded`. `confidence` is positive for `matched` and empty otherwise.
11. When either block is present, `external_verification` is `database` evidence with a value exactly when the AccurateRip result or the CTDB result is a match.
13. A `cue` block needs schema 1.6. `file` names a `.cue` file, `sha256` is 64 hexadecimal digits, `tracks` is at least 1, `index_00`, `isrc` and `catalog` are booleans that may be `true` only when a `subchannel` block is present (otherwise `false`), and `note` has text.
15. A `subchannel` block needs schema 1.8. `file` has text, `sha256` is 64 hexadecimal digits, `pregap_start_lba` and `pregap_sectors` are both `null` or a start with a length of at least 1, `isrc` is `null` or a well-formed ISRC, `mcn` is `null` or 13 digits with a valid check digit, `evidence` is `advertised_by_disc_crc_checked` and `note` has text.
14. A `cover` block needs schema 1.7 and a `flac` block. `file` has text, `sha256` is 64 hexadecimal digits, `media_type` is `image/jpeg` or `image/png`, `width` and `height` are at least 1, `bytes` is between 1 and 5 242 880, `embedded` is `true`, `source` is `user_supplied_file`, and `note` has text.
12. A `metadata` block needs schema 1.5. `source` is `file` or `cd-text`. A `file` source carries `file` and a 64-digit hex `file_sha256` and has evidence `user_supplied`; a `cd-text` source has neither and evidence `advertised`. `layout` is `album` or `flat`. The album has a title and an artist and `1 <= disc <= disc_total`. The track number is this log's track number, and its title and artist have text.

## Changing the schema

New keys are additive (minor bump) and readers must ignore keys they do not know. Anything that changes the meaning of an existing key is a major bump and needs the user's approval.
