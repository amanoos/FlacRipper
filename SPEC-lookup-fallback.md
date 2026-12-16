# Spec Delta: Fallback sources for album names

Status: approved (2026-12-16)

**Changes:** `SPEC-musicbrainz.md` (and the `--online` decision in `SPEC-workflow.md`). Everything not listed here is inherited.

## Objective
When MusicBrainz cannot give names for the disc, try another source, so a disc still gets an album, artist and track titles without typing them. MusicBrainz stays the primary source.

Success looks like: with MusicBrainz unreachable or knowing nothing about the disc, the window shows candidates from a second (or third) source, says which source each came from, and writes the one you pick as the same metadata file as today.

## Current Behavior
- One disc-ID lookup at `musicbrainz.org`. The window sends it by itself when a disc is loaded. The command line sends it only with `--online`.
- HTTP 404 means "no releases" and offers a search by album name (window). Any other failure is reported, with a button to try again.
- The raw answer is saved and reused. Nothing is retried.

## New Behavior

### Source order
| Order | Source | How it finds the disc | Account or key | Requests |
|---|---|---|---|---|
| 1 | MusicBrainz | disc ID (as today) | none | 1 |
| 2 | CTDB metadata (`db.cue.tools`) | table of contents | none | 1 |
| 3 | gnudb (`gnudb.gnudb.org`) | CDDB disc ID and track offsets | none, but see Open Question 2 | 1 query, then 1 read for the entry you pick |

Build order: the chain with CTDB first, then gnudb. Each can ship and be tested alone.

### When the next source is tried
- On a connection error, a timeout, a status other than 200, an answer that cannot be read, **or no release with the disc's number of audio tracks**.
- Not when the previous source gave one or more usable candidates, even if none looks right to you; then you ask with **Try other sources** (below).
- Each source is asked at most once. No retries and no parallel requests.
- Timeouts: MusicBrainz 30 s as today, CTDB 20 s (its server caps slow queries at 15 s), gnudb 15 s. The window and terminal say which host is being asked.
- A saved answer from any source is used before any request to that source. Failures and empty answers are not saved, so they are asked again next time.
- When every source fails, each one is listed with its own reason, followed by the album-name search and the try-again button as today. The search stays MusicBrainz only.

### Try other sources
When a source has answered but none of its releases is right, **Try other sources** (window) asks the next source in the order and adds its candidates to the list, keeping the earlier ones. It is offered while a source is left. The press is the confirmation. On the command line, `auto --pick ctdb:N` or `gnudb:N` picks only from a list an earlier run showed and saved. Without one, that source is asked even when MusicBrainz has candidates, its list is printed and the run stops with exit code 2.

### gnudb setting
Settings has an optional gnudb email address, empty by default. While it is empty gnudb is skipped, with that reason shown, and nothing is sent to it. The command line takes `--gnudb-email` or `FLACRIPPER_GNUDB_EMAIL`. The address is stored only in `settings.json`.

### Choosing and writing
- Fallback candidates are never kept automatically, even a single one. They were matched by a weaker ID or by a third-party copy, so you pick.
- Each candidate shows its source, and for CTDB the original provider too, for example "CTDB (Discogs)". A CTDB result without a title for every track is not offered. Links point to the source's own page; a `musicbrainz.org/release/...` link appears only for a MusicBrainz release ID.
- The metadata file format and rip log schema do not change. The saved raw answer (named with the source and the disc tag) records where the names came from.
- `genre` stays empty. Release identifiers are written only when the source gives a MusicBrainz release ID.
- A draft written from any source can be swapped for another. A file edited by hand is never replaced (today only MusicBrainz drafts are recognised).
- With no MusicBrainz release ID there is no automatic cover: the window says so and does not ask the Cover Art Archive. Dropping your own picture still works.
- gnudb text: `DTITLE` splits into artist and album at ` / `; a repeated `TTITLEn` line is joined; on a compilation `Artist / Title` splits per track. An answer that is not UTF-8 is read as ISO-8859-1.

### Naming a choice
A number alone can point at a different list on the next run, since failed sources are asked again. So a choice names its source:
- Command line: `--pick ctdb:2`, `--pick gnudb:1`. A bare number still means MusicBrainz.
- Window: `choose_names` carries `source`. A gnudb pick sends the read request, so it needs `confirmed:true`, like `choose_found`.
- A gnudb entry whose track count differs from the disc's is refused with the reason (CDDB IDs collide between discs).
- In `auto`, fallback candidates without a `--pick`, even a single one, stop the run with exit code 2.

### Consent and privacy
- CTDB receives the table of contents. gnudb receives the CDDB ID, offsets, disc length, and a `hello` string with the program name, version and contact.
- gnudb requests are sent by POST, so the contact is in the body and never in a URL that could be printed or appear in an error message.
- `hello` has no separate email field: it is `user host program version`. Its user and host are the two halves of the address you entered (`user@host`), never your Windows user or computer name. T7 confirms gnudb accepts this.
- The window's request list and the `auto` summary name every host that may be or was asked.
- `--online` covers MusicBrainz, the two fallbacks and the Cover Art Archive. This widens the decision in `SPEC-workflow.md`.
- The window sends the fallback requests by itself when a disc is loaded, as for MusicBrainz.

## What the documentation says (and what it does not)
Checked 2026-12-16. No request has been made to either lookup service.

**CTDB** ([unofficial API notes](https://github.com/bmwalters/python-cuetoolsdb/blob/main/api.org))
- `lookup2.php?version=3&toc=...&metadata=fast|default|extensive`. Our existing CTDB request sends `metadata=none`.
- Providers named: MusicBrainz, Discogs and freedb. Each result has `source`, `artist`, `album`, `year`, `discnumber`, `disccount`, `barcode`, `discogs_id` and `track` elements with `name` and `artist`.
- **Not documented:** whether results include track titles, which providers each level asks, an example of the XML, terms, rate limits, data licence.
- **Reliability:** metadata lookups failed with 500/502 in November 2026 ([cuetools.net #416](https://github.com/gchudov/cuetools.net/issues/416), [db.cue.tools #36](https://github.com/gchudov/db.cue.tools/issues/36)). Both are closed; recovery is not confirmed. CTDB keeps its own copy of the data, so it may still answer when MusicBrainz is down.

**gnudb** ([developer page](https://gnudb.org/howtognudb.php), [terms](https://gnudb.org/privacy.php))
- `GET /~cddb/cddb.cgi?cmd=cddb+query+...&hello=...&proto=6`, then `cmd=cddb+read+<category>+<id>` with the ID the query returned. HTTPS on port 443 is listed.
- The page's codes disagree (200 and 210 both shown for a match), so both are accepted, with 211 (inexact) and 202 (no match).
- The page says new apps **must** put a valid email address in `hello`, but its examples show none and it does not say how.
- Free for non-commercial, individual use; no numeric rate limit. The terms also forbid robots and downloading, which sits awkwardly with their own API offer. No data licence or caching rule is stated.

**Discogs, direct: not in this change.** Its official pages refused automated fetching, so this is second-hand: search needs a personal token; there is no lookup by disc ID or table of contents (text, barcode or catalogue number only); and its terms reportedly forbid showing data over 6 hours old, which conflicts with reusing saved answers. CTDB may pass on Discogs data without a token; what terms attach to that data is unknown.

## Assumptions
1. This stays a personal, non-commercial tool.
2. Both the window and `discovery auto` get the fallback.
3. CTDB metadata is asked for at level `default`, in its own request, separate from rip verification.
4. `ureq` fetches, and the CDDB ID already exists (`accuraterip::DiscIds.cddb`). CTDB metadata is nested XML with escaped text, which the current hand-written `<entry>` scanner in `ctdb` does not handle, and the project has no XML library. The plan is to try `type=json` (read with `serde_json`, already used) on the first live request; its format is undocumented, so if it is unusable, adding an XML library is an **ask first**.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Page:   npm test   (in frontend/)
Use:    discovery auto --drive G: --out DIR --online       # fallbacks included
```
`musicbrainz-lookup` is unchanged and asks only MusicBrainz. `auto --pick` also takes `source:N`.

## Project Structure
```
crates/ctdb/            add: metadata request URL and metadata answer parser (no network)
crates/gnudb/           new, no network: query/read URLs, response and entry parsers, album file
crates/*-fetch/         one HTTPS request per call, restricted to its own host
crates/app-core/        the source chain (names.rs, auto_cmd.rs, ipc.rs)
frontend/src/           source labels, messages that no longer say only "MusicBrainz"
docs/, README.md, desktop/package/README.txt    the hosts the programs talk to
```

## Code Style
As the other crates: small pure functions, typed errors, no `unsafe`, network injected so tests never use it.
```rust
pub enum Source { MusicBrainz, Ctdb, Gnudb }
/// Ask each source in turn until one gives a usable candidate.
pub fn lookup_chain(disc: &Disc, sources: &mut [&mut dyn NameSource]) -> ChainResult;
```

## Testing Strategy
- **Chain (fake sources):** each failure kind moves on; a usable answer stops; saved answers send nothing; all failing lists every reason.
- **Parsers:** hand-built answers for one, several, none, wrong track count, compilation, non-UTF-8, truncated and hostile input. The first live answers are saved as fixtures.
- **Fetch:** local server, as for MusicBrainz: no redirects, size cap, timeout, host guard.
- **Privacy:** a marker contact appears in the gnudb request body and nowhere else: printed text, errors, saved answers, request lists, summaries.
- **Page:** source shown; a single fallback candidate is not chosen automatically.

## Boundaries
Changes only; the rest of `SPEC-musicbrainz.md` applies.
- **Always:** one request per source per run, plus one gnudb read for a picked entry; say which host is about to be asked.
- **Ask first:** every live test request; the email or contact sent to gnudb.
- **Never:** send your email address unless you give it for this; submit anything to gnudb or CTDB; scrape web pages; use cover art links from CTDB results.

## Success Criteria
1. With the MusicBrainz fetch faked to fail or to return nothing, CTDB candidates appear; with CTDB also failing, gnudb's do.
2. With a usable MusicBrainz answer, no other host is contacted.
3. A picked fallback candidate writes a file that `metadata-check` accepts and `rip --metadata` uses unchanged.
4. Every candidate shows its source, and a single fallback candidate waits for your choice.
5. Without `--online`, no request is possible (as today).
6. The contact never appears in printed text, error messages, saved answers, request lists or the summary.
7. Lint, format, Rust and page tests pass; one approved live lookup each for CTDB and gnudb is kept as a fixture.

## Out of Scope (Deferred)
- **Discogs direct:** token, terms and text-only search; revisit if CTDB's Discogs results are not enough.
- **Search by album name on other sources:** this change is about the disc lookup.
- **Cover art from other sources:** restricted or unstated licences.
- **Merging fields across sources, or ranking them:** candidates are shown as each source gave them.
- **Submitting missing discs anywhere.**

## Decisions at approval (2026-12-16, user: "all as recommended")
1. CTDB metadata, then gnudb. Direct Discogs deferred.
2. gnudb email entered in Settings (or on the command line); gnudb is off until then. A spare address, not a personal one.
3. The window sends fallback requests by itself.
4. A "Try other sources" button is included.
5. The unstated data licences and gnudb's download wording are accepted for personal, non-commercial use.
6. Discs with data tracks stay out of this change.
7. `--online` includes the fallbacks.
