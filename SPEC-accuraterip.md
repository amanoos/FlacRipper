# Spec: `accuraterip` (Deliverable B, third module)

**Depends on:** secure-rip, drive-discovery (TOC) · **PRD:** the AccurateRip/CTDB result-checking requirements (see the PRD for IDs) · **Status:** draft, needs your decisions (see Open Questions)

## Objective
Give each ripped track an independent check: compute AccurateRip's disc IDs and per-track checksums from the audio we ripped, compare them with the AccurateRip database's entry for the same disc, and record the result honestly in the rip log. A match means "other people's rips of this pressing produced the same checksum"; it is the only evidence in this project that the audio (and the read offset) is right. No match means nothing is proven, not that the rip is wrong.

Success looks like: on the clean DUD1N disc, `discovery rip --all --accuraterip` reports for each track which AccurateRip checksum (v1 or v2) matched and with what confidence, or "disc not in the database", and the log never uses "verified" or "accurate" for anything else.

## An access restriction you need to decide on
AccurateRip's [third-party access page](https://www.accuraterip.com/3rdparty-access.htm) says that access to the database from third-party applications, including open-source access routines, "requires prior agreement", that the database is copyrighted and "access is restricted to approved programs", and that commercial use needs a commercial licence. Its only route is an email contact (via the dBpoweramp site). It publishes no non-commercial terms. Other rippers query the server openly, but that is not permission for this tool. So:

- **Part A (offline, no network):** disc IDs and checksums computed locally. No permission is needed. This can be built now.
- **Part B (lookup):** fetching the database entry. Per the standing rule (network access needs your approval) and the page above, I will not build or run the client until you decide how to proceed (Open Question 1).

## Assumptions
1. The URL and file layout come from third-party descriptions (for example the Rust `cdtoc` crate's documentation), not an official specification: the file is `http(s)://www.accuraterip.com/accuraterip/<last hex digit of id1>/<second last>/<third last>/dBAR-<tracks:03>-<id1:08x>-<id2:08x>-<cddb:08x>.bin`; a missing disc answers 404; the body is one or more chunks of a 13-byte disc header (track count, id1, id2, cddb id) followed by 9 bytes per track (confidence, checksum, and a second 4-byte value). Every detail is checked against fixtures before use.
2. The exact checksum rules (which samples are skipped at the disc's first and last track, how v2 differs from v1) are also from third-party code. They must be confirmed against independent test vectors before this module is trusted (Open Question 3).
3. A checksum only matches when the audio is aligned the way the pressing's other ripped copies were. Our default rip applies no offset (drive's native alignment); the DUD1N's database offset is +6 and unvalidated. So a match on an offset-0 rip will normally fail on a drive with a non-zero offset, and a match on a rip made with the right `--offset` is itself what validates that offset (this is the "pending media" check from earlier). The module reports the offset used with every result.
4. The last track cannot be ripped with a positive offset on this drive (it cannot read past the lead-out), so its checksum cannot be computed with the right alignment there. The result says `not_computed` with the reason, not a mismatch.
5. The disc ID needs the TOC of the whole disc, including data tracks of an enhanced CD. Single-track rips can still be checked, because the disc ID comes from the TOC, not from the audio.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Run (Part A):  discovery accuraterip-ids --drive G:          # prints disc IDs and the database file name; no network
               discovery checksum --pcm track02.pcm --track 2 --of 7   # v1 and v2 checksums of a PCM file
Run (Part B, after your decision):  discovery rip ... --accuraterip      # lookup and compare after each track
               discovery check --log track02.rip.json --entry dBAR-....bin   # compare against a saved entry file, offline
```
`check` against a saved entry file works without the network and is how the comparison logic is tested end to end.

## Behavior
1. **Disc IDs (Part A):** from the TOC (every track's start, data tracks included, plus the lead-out): `id1`, `id2`, the CDDB id, the track count, and the lookup file name. Pure functions with test vectors.
2. **Checksums (Part A):** AccurateRip v1 and v2 for a track's PCM (16-bit stereo), with the rule for the first and last track of the disc (skipped sectors). Streaming (computed while writing, like the SHA-256), so no second pass over a 70 MB file.
3. **Entry parsing (Part A):** parse a `dBAR` file into entries (disc header and per-track confidence and checksums), reject malformed or truncated files, support several chunks. Pure, tested on fixture bytes built from the documented layout.
4. **Comparison:** for each track, the result is one of `matched_v1`, `matched_v2` (with the highest confidence among entries with that checksum), `no_match` (disc in the database, none of its entries has our checksum), `disc_not_in_database`, `not_computed` (with reason: partial rip, last track with a positive offset, data track), or `not_looked_up`. A track whose read status is not `secure` or `secure_after_retries` is still checked, and the result states that status.
5. **Lookup (Part B, only after your decision):** one request per disc, same hygiene as the offset-list fetch: user agent naming the tool, timeouts, size limit, no cookies, never silent, only when the user passes `--accuraterip`. Whether the raw entry may be saved next to the rip for offline re-checks depends on the database's copyright terms (to be settled with Question 1).
6. **Log (schema 1.2):** an optional `accuraterip` block with the disc IDs, the file name, the entry's source (`downloaded` or `file`), and per-track results, each with an evidence state. `external_verification` stays `not_tested` unless a lookup or an entry file was used; after a match it becomes `confirmed` with source "AccurateRip v1/v2 checksum, confidence N". The validator rejects `confirmed` without a match, and any wording like "accurate" or "verified" outside that field.
7. **Offset evidence:** if (and only if) a rip made with an explicit `--offset` matches, the log may record "offset N matched the AccurateRip entry for this pressing" as evidence for that offset on this drive (one disc, one pressing). Marking the offset validated for the physical drive stays a separate, explicit step I will ask you about.

## Project Structure
```
crates/accuraterip/                 new library crate (no unsafe, no network): ids, checksums, entry parsing, compare
crates/accuraterip/src/{lib,ids,checksum,entry,compare}.rs
crates/accuraterip/tests/           test vectors, fixture entries, streaming equals whole-buffer
crates/discovery-app/src/{accuraterip_cmd,rip_cmd}.rs   commands, hooks into the rip
crates/secure-rip/src/{log,validate,markdown}.rs        optional accuraterip block (schema 1.2)
Part B client: in offset-fetch or a new crate (decided with Question 1)
docs/rip-log-schema.md, docs/acceptance-accuraterip.md
```

## Code Style
Same as existing crates: small pure functions, typed errors, no `unsafe`, evidence states on facts.

```rust
pub fn disc_ids(toc: &Toc) -> Result<DiscIds, IdError>;           // id1, id2, cddb, track count
pub struct TrackChecksum { pub v1: u32, pub v2: u32 }
pub fn checksum_stream(position: TrackPosition) -> ChecksumStream; // update(&[u8]) / finish()
pub fn compare(entry: &Entry, track: u8, ours: TrackChecksum) -> TrackResult;
```

## Testing Strategy
- IDs and file name: the published example from the `cdtoc` documentation (`dBAR-004-0002189a-00087f33-1f02e004.bin`, path `a/9/8/`), hand-computed cases, edge cases (data track, one track, 99 tracks).
- Checksums: tiny hand-computed buffers for v1 and v2, skipped-sector boundaries (first track, last track, one-track disc), streaming in arbitrary chunk sizes equals one pass, wrap-around, `not_computed` cases.
- Entry parser: multi-chunk file, truncated at every byte, wrong track count, round trip through a builder in the tests.
- Compare: v1-only match, v2-only match, both, none, disc absent, highest confidence wins.
- Log: validator rejects `confirmed` without a match and accepts every result kind; golden Markdown; no "accurate" or "verified" in generated text.
- External check (needs you): the checksum code is only trustworthy once it reproduces real values from outside this project (Open Question 3).

## Boundaries
- Always: compute locally first; report the offset used; say what a match does and does not mean; keep results per track.
- Ask first: any network request to the database; saving or redistributing database entries; marking an offset validated; new dependencies; log schema changes after approval.
- Never: call a track "accurate" or "verified" without a match; send anything about the disc other than the lookup URL; query the database without the agreement you decide on; treat a miss as proof of a bad rip.

## Success Criteria
1. Disc IDs and the file name reproduce the published test vectors; the disc ID of the clean DUD1N disc is printed offline.
2. v1 and v2 checksums pass hand-computed vectors and the external reference check; streaming equals whole-buffer.
3. A saved entry file gives the right per-track result for every case above, offline, from `check`.
4. The log block validates; the validator rejects inconsistent claims; no log or tag text says "accurate" or "verified" except the matched, sourced `external_verification` field.
5. Part B exists only after your decision, and then runs only when asked.
6. Lint, format and workspace tests pass.

## Open Questions (need you)
1. **Database access:** (a) build Part A now and hold Part B until you have asked AccurateRip for permission (I recommend this; the page's contact is via dBpoweramp's email form); (b) build Part B too and test it with one request for your own disc, accepting that the access is unapproved; (c) use CTDB (the CUETools database) instead, whose terms I would have to look up first.
2. **Scope of Part A:** disc IDs, checksums, entry parsing, `check` against a saved file, and the log block as listed. Anything to drop or add?
3. **Test vectors:** can you provide an EAC or CUETools log (or a dBAR file) for a disc you have ripped, ideally the clean 7-track disc, so the checksum code can be checked against real values? Without one, the checksum rules rest on third-party descriptions alone.
4. **Log wording:** result names `matched_v1`, `matched_v2`, `no_match`, `disc_not_in_database`, `not_computed`, `not_looked_up`, and `external_verification` becoming `confirmed` only on a match: acceptable?

## Decisions and changes after approval (2026-11-03)
- **Part A only (user: "Offline part first"):** Part B, the database lookup, is not built and waits for AccurateRip's permission. Questions 2 and 4 were accepted as drafted; Question 3 (a real test vector) is still open.
- **Enhanced CDs are supported for the IDs:** the first published vector has a trailing data track. `id1`, `id2` and the track count use only the audio tracks and the disc's real lead-out; the CDDB id counts all tracks. A data track before an audio track is still refused.
- **Match evidence is `database`, not `confirmed`:** `confirmed` keeps its meaning (demonstrated by a test on the physical drive). A match records `external_verification` as `database` evidence with a value naming the checksum version and confidence; any other result leaves the value empty. The validator ties the two together.
- **Every rip records its checksums** in an `accuraterip` block (schema 1.2, result `not_looked_up` unless an entry file was given), because it costs nothing and needs no network.
- **Commands as built:** `accuraterip-ids`, `checksum`, `check` (read-only; prints the comparison of a rip log with a saved entry) and `rip --accuraterip-entry FILE` (records the comparison in the log). An entry file for another disc is a usage error before any sector is read. The result `disc_not_in_database` exists for Part B (a 404) and is not produced offline. `not_computed` is used when the run did not finish or the IDs cannot be computed.
- **Open Question 3, partly answered (2026-11-03):** the owner supplied an EAC log with FLAC files for another disc; all 16 v2 checksums reproduced (see `docs/acceptance-accuraterip.md`). v1 and the DUD1N disc remain without an external value.
- **`checksum --flac` added (2026-11-03):** `discovery checksum` takes either `--pcm` or `--flac` (16-bit stereo 44.1 kHz, decoded with rusty_flac) so any ripper's FLAC tracks can be checked against that ripper's log.
- **Zero-confidence entries count for nothing**, and a first or last track shorter than five sectors counts nothing (the reference tool's unsigned arithmetic is ambiguous there).
