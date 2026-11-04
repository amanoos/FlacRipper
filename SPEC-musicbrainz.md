# Spec: `metadata-musicbrainz` (Deliverable B, seventh module)

**Depends on:** metadata (the album file and its checks), drive-discovery (TOC) · **PRD:** RIP-010 (Must: query MusicBrainz using disc identifiers derived from the TOC), RIP-011 (Must: present candidate releases when several match), RIP-012 (Must: manual correction), RIP-015 (Must: respect MusicBrainz usage policies, rate limits and attribution), RIP-016 (Must: work without online services) · **Status:** draft, needs your decisions (see Open Questions)

## Objective
Find the MusicBrainz release for the disc in the drive from its table of contents, show the candidates, and write the chosen one as the metadata file that `rip --metadata` already uses, so the album, artist, titles, date and MusicBrainz identifiers do not have to be typed. The result is a draft you review and may edit; nothing about the ripping changes, and the tool works exactly as before without this module (RIP-016).

Success looks like: `discovery musicbrainz-lookup --drive G: --contact <yours> --out album.json` prints the matching releases (artist, title, date, country, label, barcode, the position of this disc in the release); with one match it writes `album.json`, with several it waits for `--pick N`; `discovery metadata-check --metadata album.json` then accepts it and `rip --metadata album.json` tags the files with it.

## What the documentation says (and what it does not)
- **Rate limit and identification** ([MusicBrainz API rate limiting](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting)): about one request per second per IP; every request needs a User-Agent that names the application and version and gives a way to contact its maintainer, a URL or an e-mail address, in the form `Name/1.0 ( contact )`. A client that misbehaves can be throttled or blocked, and the rules can change. Applications must not poll.
- **Terms** ([MusicBrainz API](https://musicbrainz.org/doc/MusicBrainz_API)): free for non-commercial use, commercial use needs a paid plan; no key is required.
- **Data licences** ([MusicBrainz database](https://musicbrainz.org/doc/MusicBrainz_Database)): the core data (artists, releases, recordings, release groups, mediums and the like) is CC0, free to use in any way with no attribution required. The supplementary data (user tags and genres, ratings, annotations) is CC BY-NC-SA 3.0 and needs credit and share-alike. This module uses core data only and leaves the genre empty for that reason (Open Question 5).
- **Disc ID** ([Disc ID calculation](https://musicbrainz.org/doc/Disc_ID_Calculation)): a SHA-1 over the first and last track number (two hex digits each) and 100 offsets of eight upper-case hex digits (slot 0 the lead-out, slots 1 to 99 the track offsets, each offset being the sector plus 150), in the base64 variant with `+`, `/`, `=` replaced by `.`, `_`, `-` (the same variant as the CTDB ID). Data tracks are left out and the lead-out recalculated, which this module does not attempt (Open Question 6).
- **Lookup** (`/ws/2/discid/<id>`): with `fmt=json`, `inc=` as for a release lookup (artist credits, recordings, release groups, disc IDs), `cdstubs=no` to leave out CD stubs, and an optional `toc=` for a fuzzy search by track lengths when the disc ID is unknown.
- **Not confirmed by the documentation I could read:** the exact JSON shape of the disc-ID answer. The release object in a lookup is documented ([examples](https://musicbrainz.org/doc/MusicBrainz_API/Examples): `id`, `title`, `date`, `country`, `barcode`, `artist-credit` with `name` and `joinphrase`, `label-info`, and `media` with `position`, `format`, `track-count`, `discs` (with `id`) and `tracks` (with `number`, `position`, `title`, `artist-credit` and a nested `recording` with `id`)), but how the disc-ID answer wraps a list of them is not shown. As with CTDB, the parser is built from the documented release shape and the first approved live lookup settles the rest; it is kept as a fixture.

## Assumptions
1. A lookup sends the disc ID (or, with `--fuzzy`, the track offsets too) and a User-Agent with your contact: nothing else about you or the disc. The disc ID is derived from the table of contents, which is what identifies a disc.
2. The contact is yours to choose and supply at run time. The tool must not use your e-mail address unless you say so, and the repository and the logs never contain it.
3. A request is made only when you ask, once per run, announced on the terminal, and its raw answer is saved so nothing needs to be asked twice.
4. The audio tracks of the candidate's medium must equal the disc's audio tracks; a release whose matching medium has another number of tracks is not offered.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Offline:  discovery musicbrainz-id --drive G:                         # the disc ID and the lookup URL it would use; no network
          discovery musicbrainz-lookup --response FILE [--pick N] --out album.json   # from a saved answer; no network
Online (one request, only when asked):
          discovery musicbrainz-lookup --drive G: --contact "<yours>" [--fuzzy] [--pick N] --out album.json [--overwrite]
```
`--contact` may also come from the environment variable `FLACRIPPER_CONTACT`. Without a contact the online form is refused before anything is sent. The raw answer is saved as `musicbrainz-<discid>.json` next to `--out`, and `--response` reads it back, so choosing a different candidate later costs no request.

## Behavior
1. **Disc ID (offline).** Pure functions with test vectors: first and last track, the lead-out and the offsets, SHA-1, the base64 variant; the lookup URL; the `https://musicbrainz.org/cdtoc/<id>` page address for looking at the disc in a browser. Discs with data tracks are refused with the reason.
2. **Lookup (online, asked for).** One GET of the documented lookup URL, https only, no redirects followed, no cookies, a 30 second timeout, a size cap, a User-Agent `flacripper-discovery/<version> ( <contact> )`. Any status other than 200, an unusable answer, a timeout: reported, saved nothing but what arrived, and never retried by the tool (there is no loop).
3. **Candidates.** Each release in the answer that has a medium carrying this disc's ID and the same number of tracks becomes a candidate; with `--fuzzy` the approximate ones are included and marked as approximate. The list shows, per candidate: number, artist credit and title, date, country, label and catalogue number, barcode, medium format and position (`2 of 3`), and the MusicBrainz release address. Order is the answer's order; the tool does not rank.
4. **Choosing.** More than one candidate: the list is printed and nothing is written until `--pick N`. Exactly one: it is used, and the file is written as a draft to review. No candidate: the tool says so, says that a disc with no entry is normal, and points to `metadata-template`.
5. **The file.** The chosen release becomes a metadata file in the format `docs/metadata-file.md` already defines: `title`; `artist` (the artist credit with its join phrases, for example "A feat. B"); `date` (a full date, or only the year when MusicBrainz has only a year or a year and month); `disc` and `disc_total` (the medium's position and the number of media); the release and release-group identifiers; per track the `title`, the `artist` when it differs from the album artist, and the recording identifier. `genre` stays empty (Open Question 5). The file goes through the same checks as a hand-written one before it is written.
6. **Provenance.** The file format and the rip log schema do not change. The MusicBrainz identifiers in the file and the saved raw answer are the record of where it came from; the log's `metadata` block still says the metadata came from the user's file, which it did: you reviewed it.
7. **Attribution.** Only core data (CC0) is used, so no credit is required; the documentation says where the data comes from and that supplementary data is not used.

## Project Structure
```
crates/musicbrainz/                 new library crate (no unsafe, no network): disc ID, lookup URL, answer parser, candidates, release to metadata file
crates/musicbrainz/src/{lib,id,url,answer,candidates,album}.rs
crates/musicbrainz/tests/           vectors, fixture answers (hand-built, then the real one), candidate and mapping cases
crates/musicbrainz-fetch/           the one HTTPS request: https only, no redirects, size cap, timeout, User-Agent with the contact
crates/discovery-app/src/{musicbrainz_cmd,main}.rs
docs/musicbrainz.md, docs/acceptance-musicbrainz.md
```

## Code Style
Same as the other crates: small pure functions, typed errors, no `unsafe`.

```rust
pub fn musicbrainz_id(toc: &Toc) -> Result<String, IdError>;
pub fn lookup_url(id: &str, toc: Option<&Toc>) -> String;
pub fn parse_answer(json: &str, disc_id: &str, audio_tracks: usize) -> Result<Vec<Candidate>, AnswerError>;
pub fn album_file(candidate: &Candidate) -> String;     // the metadata file text, checked by metadata::parse_metadata
```

## Testing Strategy
- **ID:** an independent computation (Python's SHA-1 and base64) for several TOCs, edge cases (one track, 99 tracks, ascending checks), and the first live answer, which lists the disc ID it matched.
- **URL:** exact strings, with and without `toc=`; nothing else in the query.
- **Fetch:** a local server: the request line, the User-Agent with the contact and no cookies, an error status, a redirect (not followed), an oversized and a non-text answer, a timeout; the online command refused without a contact, before any connection.
- **Answer and candidates:** hand-built answers in the documented shape: one match, several, none, a release with two media where only one carries the disc, a medium with the wrong number of tracks (not offered), a fuzzy match (marked), a compilation with a different artist on each track, join phrases, partial dates, empty and odd text; truncated and malformed JSON.
- **File:** every candidate maps to a file that `parse_metadata` accepts, with the right tags in `metadata-check`; a release whose text the checks refuse is reported with the reason, not written.
- **Safety:** an existing output file is never replaced without `--overwrite`; the saved answer is written once; the contact appears in the request only, never in a file the tool writes.
- **Live (one request, announced, with your go-ahead):** the answer is saved as a fixture and the parser is tested against it; the ID code is confirmed by the disc ID in the answer.

## Boundaries
- **Always:** one request per run at most; announce it; send only the disc ID (and the offsets with `--fuzzy`) and the User-Agent; save the raw answer; require `--pick` when there is more than one candidate; keep the contact out of the repository, the logs and every written file.
- **Ask first:** every live request (each disc, not only the first); the contact string; use beyond personal non-commercial; fuzzy matching; cover art (a separate module); genres or other supplementary data; discs with data tracks; changing the metadata file format or the log schema.
- **Never:** retry in a loop or poll; scrape web pages; submit or edit anything on MusicBrainz; use your e-mail address unless you give it; write a file over an existing one without `--overwrite`; call a candidate verified.

## Success Criteria
1. The disc ID of the test disc is printed offline and is confirmed by the first live answer.
2. The online form refuses to run without a contact, makes exactly one request when run, and sends only what is listed.
3. Candidates are listed with the details above; with several, nothing is written without `--pick`.
4. The written file passes `metadata-check` and `rip --metadata` uses it unchanged; MusicBrainz identifiers are in it.
5. A failure, an empty answer or an unusable answer never costs anything but the lookup, and says why.
6. Lint, format and workspace tests pass; one approved live lookup is made and kept as a fixture.

## Open Questions (need you)
1. **Contact for the User-Agent:** you supply it when you run the lookup (`--contact` or `FLACRIPPER_CONTACT`), the tool refuses to look up without one, and it is never stored in the repository, a log or a written file (recommended). What contact will you use: an address you choose for this, or a URL? I will not use your e-mail unless you say to.
2. **Terms:** MusicBrainz's service is free for non-commercial use. Is this tool strictly a personal, non-commercial tool for you? (If not, the terms need a paid plan or a different source.)
3. **Exact or fuzzy:** the disc ID only by default; `--fuzzy` (the track offsets too, giving approximate matches) only when you ask (recommended).
4. **One candidate:** write the file directly as a draft to review (recommended), or always require `--pick`?
5. **Genre:** MusicBrainz genres are supplementary data (CC BY-NC-SA, credit and share-alike), so leave `genre` empty and let you type it (recommended), or include it with an attribution note?
6. **Discs with data tracks** (enhanced CDs): refused in this module, as for CTDB (recommended), until there is a real vector to test the lead-out rule against.
7. **Provenance:** no change to the file format or the log schema; the MusicBrainz identifiers in the file and the saved raw answer are the record (recommended). Or add a `source` field to the metadata file format?
8. **Cover art** stays a separate later module (it needs the release identifier this module provides). OK?

## Decisions and changes after approval (2026-11-04)
- **Approved** (user: "i approve"), with these answers: Question 1, the owner supplies a name and a GitHub account as the contact, at run time; the contact is deliberately not written in this repository. Question 2, the tool is strictly personal and non-commercial. Questions 3 to 8 as recommended: exact disc ID only (with `--fuzzy` on request), write the file directly when there is exactly one candidate, leave `genre` empty, refuse discs with data tracks, no change to the metadata file format or the rip log schema, cover art a separate later module.
- **The contact is checked:** a User-Agent must give a way to reach the maintainer, so the tool requires the contact to contain a URL or an e-mail address, rejects control characters (a line break in a header would be an injection), and refuses to look up without one.
- **Tasks:** B1 `musicbrainz` crate: disc ID and URL; B2 answer parser, candidates, album file; B3 `musicbrainz-fetch`; B4 the commands `musicbrainz-id` and `musicbrainz-lookup`; B5 docs, then the first live lookup (needs the owner's go-ahead).
- **Built (2026-11-04), as specified, with these details:** `crates/musicbrainz` (disc ID, lookup URL, answer reader, album file; the reader looks at named fields only and drops a release lacking title, artist or tracks), `crates/musicbrainz-fetch` (the contact is a validated `Contact`; only `https://musicbrainz.org/ws/2/discid/` is accepted; no redirects), `discovery musicbrainz-id` and `musicbrainz-lookup`. Details the spec left open: `--fuzzy` candidates are marked approximate; the label shows its catalogue number; an offline `--response` reads the disc from the answer's own `id` and `offsets` (or from `--drive`); existing targets are refused before the request; a file `parse_metadata` would reject is reported and not written. The real answer shape stays unconfirmed until the first approved lookup. See `docs/musicbrainz.md` and `docs/acceptance-musicbrainz.md`.
