# ctdb Part 1 acceptance (offline)

Reference drive: HP HLDS DVDROM DUD1N, normal (non-elevated) user, the same clean 7-track audio CD. Release build. Nothing in Part 1 uses the network. Part 2 (the live lookup, task C6) is not built: it waits for the owner's go-ahead for the first request (`SPEC-ctdb.md`).

## External test vector (the owner's EAC log and FLAC files)

B. B. King, *His Definitive Greatest Hits* CD01: EAC V1.0 beta 3 log (secure mode, read offset correction +667, CUETools DB plugin 2.1.3) and the 16 FLAC files it produced. A different disc from the DUD1N one.

| What | Our value | The log's value | Result |
|---|---|---|---|
| CTDB disc ID from the log's TOC (`ctdb_id_from_starts`) | `UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-` | `[CTDB TOCID: UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-]` | Equal |
| Plain CRC32 of each of the 16 decoded tracks (`checksum --flac`) | e.g. track 1 `8ecdca1e`, track 16 `7e19918d` | "Copy CRC" of each track, e.g. `8ECDCA1E`, `7E19918D` | 16 of 16 equal |
| Whole-disc CRC32 with the first and last 5880 frames left out (`ctdb-crc --flac` on the 16 files) | `11058cde` | `[11058cde] (09/11) Accurately ripped` | Equal |
| AccurateRip v2 checksum of each track (earlier, `docs/acceptance-accuraterip.md`) | 16 values | 16 values | 16 of 16 equal |

How the whole-disc rule was found: a first attempt with the plain CRC32 of all audio gave `79d98b81`, not `11058cde`. The CTDB client source says its disc CRC leaves out a prefix and a suffix tied to its repair block size, so a search over start cuts (0 to 11760 frames) and end cuts (0 to 12000 frames) was run. It had exactly one hit: 5880 frames (10 sectors) at each end. That rule is now `DiscCrc` and the command `discovery ctdb-crc`.

The ID layout was found the same way: the cdtoc crate description left the buffer layout open, and a search over the plausible layouts reproduced the log's ID with exactly one (tracks 2 to n, then the lead-out, relative to track 1, 8 upper-case hex digits each, zero-padded to 800 characters, SHA-1, base64 with `+` `/` `=` replaced by `.` `_` `-`). An independent Python computation gives the other test values.

## What was run on the DUD1N

| Command | Result |
|---|---|
| `discovery ctdb-id --drive G:` | `OPx6wzVZgUlfhWkZcASkRoGgMzA-`; lookup URL `https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=0:43435:65367:121400:150602:179057:203862:267415`. TOC only, no network. |
| `discovery rip --drive G: --track 2 --out reports/ctdb-a` | status `secure`, exit 0, SHA-256 `87cc8844...67a3` (the same as every earlier rip of this track), log schema 1.3, `ctdb.result` `not_looked_up`, `ctdb.crc32` `4827de72`; `checksum --pcm` on the finished file prints the same crc32. `external_verification` stays `not_tested`. |

## Spec criteria (SPEC-ctdb.md)

| # | Criterion | Result |
|---|---|---|
| 1 | The CTDB ID of the B. B. King log's TOC reproduces; the DUD1N disc's ID prints offline | Pass |
| 2 | CRC32 passes the standard vector, streaming equals one pass, the whole-disc CRC reproduces `11058cde` from the owner's FLAC files | Pass |
| 3 | A saved response gives the right per-track result for every case, offline, from `ctdb-check` | Pass on fixture responses and fake-disc rips; **not run on a real server response** (none seen yet) |
| 4 | The log block validates; the validator rejects inconsistent claims | Pass |
| 5 | Part 2 exists only after Part 1 passes, one request per disc, only on request with the owner's go-ahead for the first request | Not built (waiting for the go-ahead) |
| 6 | Lint, format, workspace tests | Pass |

## Not demonstrated, and known gaps
**Closed 2026-11-05 at the owner's request. The first live request was made on 2026-11-03 with the owner's go-ahead (a second disc later); `rip --ctdb` followed, and +6 matched on two discs (confidence 32 and 766). Accepted as not demonstrated: the last track's CRC rule (inferred; the last track cannot be ripped at +6 on this drive), discs with data tracks, and a whole-disc comparison in the log (by design the log is per track). The first bullet below (no real response seen) predates the live lookups described further down.**


- **The real response format.** The parser follows the shape other clients document (`entry` elements with `confidence`, `crc32`, `trackcrcs`). No real answer from the server has been seen, so the parser, `ctdb-check` and `rip --ctdb-response` have only run on fixtures built from that description. The first live request will test it.
- **First and last track CRCs.** Middle tracks are plain CRC32 (track 2 of two discs matched the database). The first track is taken without the first 5880 frames of the disc (confirmed on disc 2 track 1, see below). The last track is taken without the last 5880 frames by the same rule; that is inferred and not confirmed, because the last track cannot be ripped at +6 on this drive.
- **No whole-disc comparison in the rip log.** A log is per track, so the whole-disc CRC is offered as `ctdb-crc` (files in, value out) and is not stored in the log or compared by `rip --all`.
- **Discs with data tracks** (enhanced CDs) are refused for the ID, because their ID layout was not confirmed.
- **Offsets.** A CRC only matches at the alignment of the entry's other rips. The DUD1N's +6 is unvalidated; the last track cannot take a positive offset on this drive (it will report `not_computed`).
- **No `rip --all` hardware run with the new block**, and the ignored hardware suite was not re-run.

## First live lookup (2026-11-03, with the owner's go-ahead)

One request, made by hand with curl (not yet by the tool): `GET https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=0&metadata=none&toc=0:43435:65367:121400:150602:179057:203862:267415` (the URL `ctdb-id` prints for the DUD1N disc), user agent naming this tool, HTTPS only, no redirects, 30 s timeout, 8 MB cap. Answer: HTTP 200, 404 bytes, `text/xml`, saved as `tests/fixtures/ctdb/dud1n-lookup.xml` (the contents of the database are public domain). Nothing but the table of contents was sent.

- **The disc is in CTDB:** one entry, confidence 32, `crc32` `2d082750`, seven track CRCs. The parser read the real answer correctly without changes (the real shape: an `entry` element with `confidence`, `crc32`, `trackcrcs`, `toc`, `syndrome`, `npar`, `stride` and `hasparity` attributes, and an empty `metadata` element).
- **Track 2, no offset:** CRC32 `4827de72` against the entry's `a4109ef1`: `no_match`. Expected, because the alignment differs.
- **Track 2, offset +6** (`rip --track 2 --offset 6 --ctdb-response ...`, secure, 21 933 sectors): CRC32 `a4109ef1` equals the entry's track 2 CRC. Result `matched`, confidence 32, recorded as `database` evidence in a schema 1.3 log that validates. This is the first match against a real database entry in the project.
- **What it shows:** other people's rips of this pressing, at their alignment, produced the same audio as this rip at offset +6. That is independent evidence that +6 is the right offset for this drive and this pressing. It does not validate the offset: the log still says `validated_for_physical_drive: false`, because one disc and one pressing is the only evidence, and marking an offset validated is a separate step for the owner to decide.
- **What it settles about the rules:** the per-track CRC for a middle track is the plain CRC32 of its audio (track 2 matched). First and last tracks are still unconfirmed, and the last track cannot be ripped at +6 on this drive.
- **Not done:** the tool does not make this request itself yet (C6). The AccurateRip checksums of this +6 rip (v1 `8e585eeb`, v2 `887223ce`) have no database entry to be compared with.

## Second disc (2026-11-03, owner swapped the disc, then gave a go-ahead for one more request)

A different 3-track audio CD in the same DUD1N. CTDB ID `jFwwdqmGV6Yx3O1W5ZrR_.CdbQk-`, AccurateRip ID `003-0007c15b-0018c0ee-280b5103`, TOC `33:119773:171105:217340` (track 1 starts at LBA 33). One request by hand, same hygiene as the first: HTTP 200, 9 601 bytes, 46 entries, saved as `tests/fixtures/ctdb/disc2-lookup.xml`.

| Rip of track 2 (a middle track, 51 332 or 51 333 sectors, both `secure`) | CRC32 | Against the answer |
|---|---|---|
| Offset 0 | `69abec22` | `no_match` |
| Offset +6 | `0a594d21` | `matched`, confidence 766 (the best of the many entries that list this CRC for track 2) |

- Two discs (7 tracks and 3 tracks, different pressings) now agree: the DUD1N's output matches the database at +6 and not at 0. The first disc's entry had confidence 32, this one 766.
- The rip logs for this disc were made before the lookup, so they say `not_looked_up`; the comparison above was made with `ctdb-check` against the saved answer. `rip --ctdb-response` would record it in the log.
- Offset +6: the owner first said "Not yet" (one disc). After this second disc the owner said "Yes, mark it", so it is now recorded as **validated for this drive** in `docs/offset-validation.md` (two discs, one middle track each; limits stated there). The tool's logs and reports still print `validated_for_physical_drive: false` until a change to read that record is approved.
- The parser handled a 46-entry answer unchanged; the answer's other entries (many with confidence 1 and different CRCs) are other rippers' differing results and say nothing about this rip.

## First track rule (2026-11-04)

Disc 2 track 1 (LBA 33..119772, 119 740 sectors) ripped securely at `--offset 6` (SHA-256 `941d5239...8837`, 70 407 120 frames): the plain CRC32 is `9e2831ec`, which is not in the database answer. A search over trims of 0 to 12 000 frames at the start (and 0 to 12 000 at the end for several start trims) found exactly one hit: **leaving out the first 5880 frames gives `8d6bda2b`**, the track-1 CRC of the entry with confidence 766 (27 distinct track-1 CRCs are in the answer). So the database takes the first track the way it takes the whole disc: without the first 5880 frames of the disc. The tool now does this (`TrackCrc`, `ctdb.crc32_scope`). By the same rule the last track is taken without the last 5880 frames: inferred, not confirmed.

## `rip --ctdb` (2026-11-04)

The tool makes the request itself (`crates/ctdb-fetch`): https only to `https://db.cue.tools/lookup2.php?`, no redirects, a 30 s timeout, an 8 MB cap, a user agent that names the tool, no cookies, no account, no e-mail address. It is announced on the terminal, made once per disc (once for all tracks with `--all`), the answer is kept as `ctdb-<toc_id>.xml` next to the rip, and a failure or an unusable answer never stops the rip (printed and noted in the log). All tests use a fake fetcher or a throwaway local server; the tool has not yet made a live request itself (the two live requests so far were made by hand with curl).

**Hardware confirmation of the first-track rule (2026-11-04):** disc 2 track 1 ripped again at `--offset 6` with the corrected tool (`rip --track 1 --offset 6 --ctdb-response ...`): status `secure`, **`ctdb.result` `matched`, CRC32 `8d6bda2b`, confidence 766**, `ctdb.crc32_scope` "without the first 5880 frames of the disc", PCM SHA-256 `941d5239...8837` as in the first rip. The first-track rule is now confirmed end to end on the DUD1N; the last-track rule stays inferred.
