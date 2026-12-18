# metadata-musicbrainz acceptance

Spec: `SPEC-musicbrainz.md`; reference: `docs/musicbrainz.md`. Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user.

**Status (2026-11-04): built, tested offline, and run once successfully against musicbrainz.org** (after a first request answered HTTP 400; see the end).

## What was run
- `discovery musicbrainz-id --drive G:` on the second test disc (3 audio tracks, track 1 at sector 33, lead-out 217 340; no network): disc ID `TpR_G7JiCujOrukJb2G0ZszWBbE-`. The same ID came out of a separate Python implementation of the documented algorithm run on that table of contents before the code was written.
- Offline tests: the five independently computed disc IDs (16-track, 6-track, 3-track, 1-track, 99-track layouts); URL strings; refusal of data tracks, an incomplete table of contents, a missing lead-out, a non-ascending layout; an invented answer in the documented shape with exact, partial-date, two-medium, wrong-track-count, approximate and error cases; every written file read back by `parse_metadata`; the request tested against a throwaway local server (User-Agent with an invented contact, `Accept`, no cookies, no redirects, size and time limits, only the MusicBrainz address accepted); the commands tested with a fake fetcher (no request without a valid contact, no request when a target file exists, one request when allowed, the raw answer saved, the contact absent from every written file, a failed request writes nothing).
- Whole workspace: 861 tests pass, clippy and format clean.

## Spec criteria (SPEC-musicbrainz.md)
| # | Criterion | Result |
|---|---|---|
| 1 | The disc ID equals independent computations | Pass for five layouts and for the real disc in the drive. **Confirmed by MusicBrainz itself:** the live lookup by this ID returned three releases that list it (second live request). The same release's barcode (`028941381828`) also equals the catalogue number read from the disc's own sub-channel (`0028941381828`, see `docs/acceptance-subchannel.md`), an independent confirmation of the release choice |
| 2 | One request, announced, with a contact; refused without one | Pass (fake fetcher and local server), and against musicbrainz.org: two owner-approved requests, each announced with its URL; the first was answered HTTP 400 (nothing written), the second succeeded |
| 3 | The answer becomes candidates; several need `--pick`; one is written as a draft | Pass on invented data and on the real answer: three candidates, nothing written until `--pick 3`; the real answer is kept as a fixture and a test parses it |
| 4 | The written file passes `metadata-check` and `rip --metadata` | Pass: `metadata-check` accepted `reports/mb-a/album.json`, and rips on the drive used it (`rip --track 3` with the cover, and the full three-track rip with `--subchannel`: all `secure`, FLAC decode-back passed). The tags in those files were not read back with an independent parser in these runs (that was done for a hand-made file in `docs/acceptance-metadata.md`) |
| 5 | Existing files are never replaced; the contact is in no file | Pass |
| 6 | Lint, format, workspace tests | Pass (861 tests when written; 1115 on 2026-11-05) |

## Not demonstrated, and known gaps
**Closed 2026-11-05 at the owner's request. Accepted as not demonstrated: the cause of the first live request's HTTP 400 (`discids` in `inc` was dropped and the second request worked; not confirmed), `--fuzzy` against the real service, discs with a data track (refused by design), a gap between separate runs (the tool makes one request per run and nothing enforces a pause), and an independent read-back of the tags in the rips made from the MusicBrainz file. No MusicBrainz license is needed: personal, non-commercial use of the free service, core data only (CC0).**

- **No real MusicBrainz answer has been read.** Field names come from the documentation. After the first approved lookup its answer is kept as a fixture and the parser is checked against it.
- Whether the real answer for the test disc lists any release at all (the second test disc may not be in MusicBrainz).
- `--fuzzy` against the real service.
- Discs with a data track (refused by design).
- Rate limit: one request per run, nothing enforces a gap between separate runs.

## First live request (2026-11-04)
One request, approved by the owner, for the second test disc (`TpR_G7JiCujOrukJb2G0ZszWBbE-`) with `inc=artist-credits+recordings+release-groups+discids+labels`: **MusicBrainz answered HTTP 400**; nothing was written. The tool then threw the error text away, so the cause was not seen. Changes after it: a rejected request now reports the server's message; `discids` was dropped from `inc` (the likely cause, unconfirmed), and an answer whose media list no discs falls back to the medium with the right track count. A second request needs the owner's approval.

## Second live request (2026-11-04): success
Owner-approved, URL `.../discid/TpR_G7JiCujOrukJb2G0ZszWBbE-?fmt=json&cdstubs=no&inc=artist-credits+recordings+release-groups+labels`, run by the tool itself (`musicbrainz-lookup --drive G: --contact ... --out reports/mb-a/album.json`). MusicBrainz answered with three releases for the second test disc: a 10-disc Karajan box (this disc is medium 10 of 10) and two Beethoven Violin Concerto releases (Mutter, Karajan; 2007 and 1985). The tool listed them and, as there were several, wrote nothing until `--pick`.
- The answer is kept as `crates/musicbrainz/tests/fixtures/real-answer-second-test-disc.json` and a test parses it (3 candidates, none approximate, medium 10 of 10 for the box, every album file accepted by `parse_metadata`).
- The real answer does list `discs` per medium even without `discids` in `inc`, so exact matching works; the fallback for answers without disc lists was not needed here.
- Offline from the saved answer: `--pick 3` wrote `album.json`; `metadata-check` accepted it and showed the tags and a path of the form `<artist credit>985 - Violin Concerto - Concerto for Violin and Orchestra in D major, Op. 61_ I. Allegro ma non troppo.flac`.
- The contact appears in no file in the repository or in the written files.
- Not done: a tagged rip from this file; `--fuzzy` live; which of the three releases is this physical disc's pressing is for the owner to judge (the tool does not rank). The first-request 400 cause (`discids` in `inc`) is still unconfirmed, only avoided.

## Built-in contact (2026-11-06, owner decision)
MusicBrainz's API page says no key is needed for lookups ("you must have a meaningful user-agent string"), and its rate-limiting page asks for `Application name/<version> ( contact-url )` so it can reach the application's maintainers. The Cover Art Archive's API page states no User-Agent, key or rate-limit requirement (it mentions no rate limiting at present). Decision: every request, MusicBrainz and Cover Art Archive, sends `flacripper-discovery/<version> ( https://github.com/amanoos/FlacRipper )` unless the person gives their own contact (`--contact`, `FLACRIPPER_CONTACT` or the optional Settings field). A contact that is given but unusable is refused, never replaced. This supersedes the earlier rule that a contact had to be supplied at run time; the built-in value is the project's public page only (no name, no e-mail). Still true: nothing is sent without the person's confirmation, requests are announced first, a contact the person enters is never written to a log, summary or output folder, MusicBrainz data is for personal, non-commercial use only.
- Tests: `Contact::project()` (`crates/musicbrainz-fetch/tests/fetch.rs`), `Settings::effective_contact` (`settings.rs`), the three command helpers (`auto_cmd.rs`, `musicbrainz_cmd.rs`, `cover_cmd.rs`) and the window protocol (`ipc.rs`): no contact now means the project page, a bad one still refuses; page tests in `frontend/tests/names.test.ts`.
- Not demonstrated: a live request with the new User-Agent (none made in this change; needs the owner's per-request approval).

## A release named by its address (2026-12-17)
Spec `SPEC-release-url.md`, success criteria one by one. Checked by tests (no live request made):
1. **Accepted and refused forms:** `crates/musicbrainz/tests/address.rs` (full address, trailing page/query/fragment, bare ID, surrounding spaces; other hosts, `userinfo@`, ports, `%`-encoded text, extra IDs, control characters, release-group addresses refused with a reason that never repeats the text).
2. **One request, for the ID only:** `names::lookup_release` tests (one request, the release URL for the extracted ID, no disc ID in it; the contact goes only in the header, as for every request).
3. **Wrong track count and 404:** `a_release_with_no_disc_of_the_right_length_says_both_lengths` and the `names` tests (nothing saved on a refusal; "no release has that ID (HTTP 404)").
4. **Window shows, does not keep, writes on Use:** `ipc.rs` tests for `lookup_release` / `choose_release`, `frontend/tests/app.test.ts` ("sends the pasted text...", "keeps the release only when Use this release is pressed"); `choose_release` uses only the saved answer, so it sends nothing.
5. **`auto --release`:** `auto_cmd.rs` tests (one request then the draft; saved answer sends nothing; bad address, no `--online`: usage error before the drive is opened, exit code 2; wrong track count and a hand-edited album file: exit code 2, nothing written or replaced; dry-run plan names the request) and `crates/discovery-app/tests/cli.rs`.
6. **Confirmation:** `a_release_lookup_is_refused_unless_confirmed_and_given_a_sensible_text`.
7. **Test, Lint, Page:** green at the last commit of the branch (see the pull request for CI).

**Hand check in the window (2026-12-17, owner's go-ahead for each request).** A real enhanced CD (12 audio tracks plus data track 13, so its own lookup fails) was in the drive; the window ran with a settings file of its own and no contact of the owner's (the project page is sent).
1. First, **Look up this release** stopped without sending anything: the disc has a data track, so no disc ID, and the release path wanted one. Fixed: a named release is checked against the audio tracks only (`disc_for_release`).
2. One request for release `ce07f7e5-...`: MusicBrainz answered, the release has one 11-track disc, the disc has 12 audio tracks, so it was refused and nothing was saved. The message was worded as a bad answer shape; it now reads "that release does not fit this disc: this disc has 12 tracks, but its disc has 11 tracks".
3. One request for release `4a8cc19e-...`: answered with one 12-track disc ("Backstreet Boys", 1998); the window listed it, marked approximate, and kept nothing; `musicbrainz-release-4a8cc19e-....json` was saved and no album file existed.
4. **Use this release**: `album-<tag>.json` was written (12 titles, release and release-group IDs, curly apostrophes intact); no new saved answer appeared, so it sent nothing.
Criterion 7 is met. Not demonstrated: the rip itself from this file (the owner did not ask for one), and the cover lookup after choosing.
