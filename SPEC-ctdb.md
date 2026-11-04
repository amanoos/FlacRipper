# Spec: `ctdb` (Deliverable B, fourth module)

**Depends on:** drive-discovery (TOC), secure-rip (rip log), offset-fetch (HTTP hygiene) · **Status:** draft, needs your decisions (see Open Questions)

## Objective
Give each ripped track a second, independent check: compute the CTDB (CUETools Database) disc ID from the TOC, compute CRC32 values from the ripped audio, fetch the database entries for the disc, and record in the rip log whether other people's rips of this disc produced the same CRCs. Like AccurateRip, a match means "others got the same audio"; a miss proves nothing. CTDB is a different database from AccurateRip, with a different ID and different CRCs, so the two checks are independent.

Success looks like: on the clean DUD1N disc, `discovery rip --all --ctdb` reports per track whether its CRC32 appears in the database and with what confidence, or "disc not in the database", and the log never uses "verified" or "accurate" for anything else.

## Findings that shape this spec (read, not yet exercised)
- **Access:** the [CUETools wiki](https://cue.tools/wiki/CUETools_Database) says the database contents are public domain (submission logs excepted) and the server and client code are LGPL. No prior-agreement rule and no terms of use for third-party clients were found. That is the absence of a restriction, not a granted permission; the lookup endpoint is community-documented, not an official API.
- **Lookup:** `GET https://db.cue.tools/lookup2.php?version=3&ctdb=1&fuzzy=<0|1>&metadata=none&toc=<offsets>`, where the offsets are each track start minus 150, then the lead-out, joined with `:` (data tracks are written with a leading `-`). The response is XML with `entry` elements carrying `confidence` and `trackcrcs`. (Source: the Rust `cdtoc` crate documentation; the old host `db.cuetools.net` fails its TLS certificate check, `db.cue.tools` does not.)
- **ID:** the CTDB TOC ID is a SHA-1 over the upper-case hex of each track start (relative to the first) and the lead-out, written in a base64 variant. The exact buffer layout and alphabet are fixed by a test vector we already have (below).
- **CRCs:** per the CUETools source, track CRCs are plain CRC32 over the track's 16-bit stereo samples with no sectors skipped (unlike AccurateRip), and the entry's `crc32` is a CRC32 of the whole disc's audio. Which samples count as "the disc" (pregap) is **unconfirmed** and is settled by experiment against the vector below, not by assumption.
- **Offset:** a CRC only matches at the alignment the pressing's other rips had. CTDB's own client finds the offset with a separate checksum and syndromes; this module does not (Out of scope), so it needs a rip made with the correct `--offset`. The DUD1N's +6 is unvalidated.

## Assumptions
1. The CRC32 is the usual zlib/IEEE one (init and final XOR `0xffffffff`); confirmed by the vector, not assumed.
2. Only the exact-TOC entry set matters. With `fuzzy=0` the server returns entries for this TOC only (Open Question 2).
3. A last track cannot be ripped with a positive offset on the DUD1N; its result is `not_computed` with the reason, as in AccurateRip.
4. The only thing sent to the server is the lookup URL (the TOC). No account, no drive name, no metadata, no submission.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Offline (Part 1, no network):
  discovery ctdb-id --drive G:                          # CTDB TOC ID and the lookup URL it would use
  discovery checksum --flac F --track N --of M          # now also prints crc32 (existing command, extended)
  discovery ctdb-check --log LOG --response FILE        # compare a rip log with a saved response, offline
  discovery rip ... --ctdb-response FILE                # record that comparison in the rip log
Live (Part 2, only on request, after Part 1 passes and you confirm the request):
  discovery rip ... --ctdb                              # one lookup, compare, record
```

## Behavior
1. **ID (Part 1):** `ctdb_id(toc)` and `lookup_url(toc)` as pure functions with test vectors. Data tracks are written as the format requires; unusual TOCs are refused with a reason, never guessed.
2. **CRC32 (Part 1):** streaming CRC32 per track, computed while the PCM is written (like the SHA-256 and the AccurateRip checksums). A whole-disc CRC is formed from the per-track CRCs and lengths with CRC combination, so `rip --all` needs no second pass. The pregap rule comes from the experiment above.
3. **Response parser (Part 1):** read `entry` elements, take `confidence`, `crc32` and `trackcrcs`, ignore other attributes, reject a CRC count that does not match the audio track count, malformed or truncated input, and absurd sizes. Zero CRCs count for nothing.
4. **Comparison:** per track, `matched` (highest confidence among entries with that CRC), `no_match`, `disc_not_in_database` (an empty answer for the TOC), `not_computed` (reason), or `not_looked_up`. A whole-disc result is reported only when every audio track was ripped in one `rip --all` run. The read status of each track is stated next to its result.
5. **Lookup (Part 2):** one request per disc; user agent naming the tool and version only; timeouts and a size limit as in offset-fetch; no cookies; never silent; never a retry loop; HTTPS only; only when the user passes `--ctdb`. The saved response is public-domain data and may be written next to the rip as `<name>.ctdb.xml` for offline re-checks (Open Question 4).
6. **Log (schema 1.3):** an optional `ctdb` block: the TOC ID, the lookup URL, the response source (`downloaded` or `file`), per-track CRC32 and result, and the whole-disc result. A match is recorded as `external_verification` evidence `database`, never `confirmed` (same rule as AccurateRip). The validator rejects inconsistent claims and the words "accurate" or "verified" outside that sourced field.
7. **Offset evidence:** a match on a rip made with an explicit `--offset` is recorded as evidence for that offset on that disc and pressing. Marking the drive's offset validated stays a separate step I ask you about.

## Project Structure
```
crates/ctdb/                       new library crate (no unsafe, no network): ID, CRC32, response parsing, compare
crates/ctdb/src/{lib,id,crc,response,compare}.rs
crates/ctdb/tests/                 vectors from the B. B. King EAC log, fixture responses, streaming == one pass
crates/ctdb-fetch/                 Part 2 only: the one HTTP GET, same hygiene as offset-fetch (ureq, already approved)
crates/discovery-app/src/{ctdb_cmd,rip_cmd}.rs
crates/secure-rip/src/{log,validate,markdown}.rs     optional ctdb block (schema 1.3)
docs/rip-log-schema.md, docs/acceptance-ctdb.md
```

## Code Style
Same as the other crates: small pure functions, typed errors, no `unsafe`, evidence states on facts.

```rust
pub fn ctdb_id(toc: &Toc) -> Result<String, IdError>;
pub fn lookup_url(toc: &Toc, fuzzy: bool) -> Result<String, IdError>;
pub struct Crc32Stream { /* update(&[u8]) / finish() -> u32 / combine */ }
pub fn compare(entries: &Response, track_crcs: &[u32]) -> Vec<TrackResult>;
```

## Testing Strategy
- **ID:** the TOC in the user's EAC log for B. B. King, *His Definitive Greatest Hits* CD01 must give `UHHjeKZ6VdhU_ygPSSmGF0XT_ZQ-`; hand-computed small cases; the cdtoc documentation examples.
- **CRC32:** the standard check value (`"123456789"` gives `cbf43926`), chunk-size independence, combine equals one pass, and, as the external vector, the CRC32 of the whole B. B. King disc from its 16 FLAC files against the entry id `11058cde` shown in the log (needs the files; run as an ignored test and recorded in the acceptance sheet, because the audio is not ours to commit).
- **Parser:** fixture responses built from the documented shape, a multi-entry answer, truncation at every byte, wrong CRC count, empty answer, oversized input.
- **Compare / log:** every result kind; the validator rejects `matched` without a database source; golden Markdown; no forbidden words.
- **Live (Part 2):** one request for one disc, announced to you first; the fetch code is also tested against a local fake server for timeout, size limit, status codes and redirects.

## Boundaries
- **Always:** compute locally first; report the offset used; say what a match does and does not mean; keep results per track; state it when a request is made.
- **Ask first:** every live request (each new use, not only the first); saving responses; marking an offset validated; new dependencies; log schema changes after approval; any submission to CTDB (not planned, never read-write).
- **Never:** call a track "accurate" or "verified" without a match; send anything about the disc other than the lookup URL; submit, repair, or fetch recovery data; treat a miss as proof of a bad rip; mark offset, C2, cache or Accurate Stream validated from a database.

## Success Criteria
1. The CTDB ID of the B. B. King log's TOC reproduces; the DUD1N disc's ID prints offline.
2. CRC32 passes the standard vector, streaming equals one pass, and the whole-disc CRC reproduces `11058cde` from the user's FLAC files.
3. A saved response gives the right per-track result for every case, offline, from `ctdb-check`.
4. The log block validates; the validator rejects inconsistent claims.
5. Part 2 exists only after Part 1 passes, makes one request per disc, and runs only on request with your go-ahead for the first request.
6. Lint, format and workspace tests pass.

## Open Questions (need you)
1. **SHA-1 and base64:** add the RustCrypto `sha1` crate (same family as the `sha2` already used) and hand-write the small base64 variant, CRC32 and XML attribute scan, with tests (my recommendation, one new dependency); or hand-write SHA-1 too (no new dependency, more code to test); or add more crates.
2. **Exact or fuzzy:** `fuzzy=0` (this TOC only; recommended, matches CTDB's own verification) or `fuzzy=1` (also near-matching TOCs, more entries, harder to explain)?
3. **Log:** an optional `ctdb` block as described (schema 1.3), acceptable?
4. **Saved responses:** write the response next to the rip as `<name>.ctdb.xml` (recommended; public-domain data, allows offline re-checks), or keep it out of the output folder?
5. **Scope:** no repair, no recovery records, no submissions, no offset search (the CTDB client's offset finding). Anything to add?

## Approvals so far
"i approve" (2026-11-03), given to: writing this spec, building the offline part first, one live lookup for the DUD1N disc after the offline criteria pass (each live request is still announced before it is sent), and small dependencies (the choice in Question 1 is yours).

## Decisions and changes after approval (2026-11-03)
- **Approved as drafted** (user: "Approve as drafted"): all five open questions as recommended. Built: tasks C1 to C5, the offline Part 1. Part 2 (the live lookup, C6) waits for the first-request go-ahead.
- **Dependency:** `sha1` 0.11.0 added to `ctdb`; CRC32, base64 variant and the XML attribute scan are hand-written and tested.
- **Whole-disc CRC rule (found by experiment):** CTDB leaves the first and last 5880 frames (10 sectors) out of the disc CRC32. With that rule the owner's EAC log entry `11058cde` is reproduced from its 16 FLAC files (`DiscCrc`, `discovery ctdb-crc`). The plain CRC32 of all audio (`79d98b81`) does not match.
- **Per-track CRC:** plain CRC32 of the track's audio; it equals EAC's "Copy CRC" for all 16 tracks of the same disc, and is the `output.crc32` the rip log already records. Whether the database trims the first and last track is unconfirmed (see `docs/acceptance-ctdb.md`).
- **ID layout (found by experiment):** the track starts after the first, then the lead-out, relative to track 1, 8 upper-case hex digits each, zero-padded to 800 characters, SHA-1, base64 with `+ / =` replaced by `. _ -`; reproduces the TOC ID in the same log.
- **Data tracks:** a disc with a data track is refused for the ID and URL (the layout for enhanced CDs is not confirmed), so `rip` records `not_computed` with the reason.
- **Log block as built (schema 1.3):** per track only: `toc_id`, `lookup_url`, `crc32`, `result` (`not_looked_up`, `not_computed`, `matched`, `no_match`, `disc_not_in_database`), `confidence`, `response_source` (`none`, `file`, `downloaded`), `reason`, `offset_samples`, `meaning`. There is no whole-disc result in a per-track log; the whole-disc CRC is the separate `ctdb-crc` command. Every rip records the block (result `not_looked_up`), so every new log is schema 1.3. A match adds to any AccurateRip database evidence; a miss never removes it.
- **Commands as built:** `ctdb-id`, `ctdb-crc`, `ctdb-check`, `rip --ctdb-response FILE`, and `checksum` now also prints `crc32`. A response whose number of track CRCs does not fit the disc stops `rip` before any sector is read. The response is not checked against the TOC beyond that count (the parser ignores the entry `toc` attribute).
- **First live lookup done (2026-11-03, owner's go-ahead):** one request for the DUD1N disc by hand; the disc is in CTDB (one entry, confidence 32). The real answer parses as built. Track 2 matched at offset +6 and not at offset 0 (see `docs/acceptance-ctdb.md`). The real answer is kept as `tests/fixtures/ctdb/dud1n-lookup.xml`. C6 (the tool making the request itself) is still to do.
- **First-track rule found by experiment (2026-11-04):** disc 2 track 1, ripped at +6, did not match with a plain CRC32 (`9e2831ec`), but its CRC32 without the **first 5880 frames** is `8d6bda2b`, the track-1 CRC of the entry with confidence 766 (a search over head trims 0 to 12000 frames had that one hit). So the first track is trimmed at the start of the disc like the whole-disc value. The last track is taken without the **last 5880 frames** by the same rule; that is inferred, not confirmed (the last track cannot be ripped at +6 on the DUD1N). `ctdb::TrackCrc` does this while the audio is written, and the log's `ctdb.crc32_scope` says which rule was used.
- **`rip --ctdb` built (C6, 2026-11-04):** `crates/ctdb-fetch` makes the one request (https only to `https://db.cue.tools/lookup2.php?`, no redirects, 30 s, 8 MB, user agent naming the tool, no cookies, no e-mail address). `rip --ctdb` announces it on the terminal, asks once per disc (`rip --all` once for all tracks), keeps the answer as `ctdb-<toc_id>.xml` next to the rip (an existing file stops the run before the request unless `--overwrite`), and records `response_source: downloaded`. A failed request or an unusable answer never stops the rip: it is printed and recorded in the log notes. `--ctdb` and `--ctdb-response` exclude each other. Tests use a fake fetcher and a local server; none reaches the internet.
- **Second live lookup done (2026-11-03, owner's go-ahead):** a different 3-track disc; 46 entries, track 2 matched at offset +6 (confidence 766) and not at offset 0. The real answer is kept as `tests/fixtures/ctdb/disc2-lookup.xml`. Offset +6 was left unvalidated at the owner's first answer ("Not yet"); after the second disc the owner decided "Yes, mark it": recorded in `docs/offset-validation.md` (the tool's logs and reports do not read it yet).
