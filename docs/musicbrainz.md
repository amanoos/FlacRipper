# MusicBrainz lookup

Spec: `SPEC-musicbrainz.md`. This is the first part of the tool that can talk to the internet for album data, so what is sent and what is kept is stated plainly.

## What it does
Finds the releases MusicBrainz lists for the disc in the drive and writes the one you choose as a **metadata file** (`docs/metadata-file.md`) for you to read and correct. `rip --metadata` then tags and names the FLAC files with it. The tool never decides which release is "the" right one, and a file made this way is a draft, not a verified fact: MusicBrainz data is entered by volunteers and a disc ID can belong to several releases.

## Commands
```
discovery musicbrainz-id --drive G:
discovery musicbrainz-lookup --drive G: --contact "<name and a web address or e-mail>" [--fuzzy] [--pick N] --out album.json [--overwrite]
discovery musicbrainz-lookup --response musicbrainz-<discid>.json [--drive G:] [--pick N] --out album.json [--overwrite]
```
- `musicbrainz-id` reads the table of contents and prints the disc ID, the lookup URL and the disc's page on musicbrainz.org. **No network request.**
- `musicbrainz-lookup` with `--drive` asks MusicBrainz: **one request per run**, announced on the terminal (the full URL) before it is sent. Without `--drive`, `--response` reads a saved answer and uses **no network**; the disc is taken from the answer itself (its `id` and `offsets`), or from the drive if you give `--drive` as well.
- A lookup that has several candidates lists them and writes nothing until you run it again with `--pick N` (use `--response` on the saved answer so the second run costs no request). With exactly one candidate the file is written at once, as a draft. With none, it says so (a disc with no entry is normal) and points to `metadata-template`.
- An existing `--out` file or saved answer is never replaced without `--overwrite`; the check happens before the request.

## What is sent
To `https://musicbrainz.org/ws/2/discid/<disc id>?fmt=json&cdstubs=no&inc=artist-credits+recordings+release-groups+labels`, and nothing else:
- the **disc ID** (derived from the table of contents, which is what identifies a disc), and with `--fuzzy` also the track offsets (`&toc=...`);
- a `User-Agent` of the form `flacripper-discovery/<version> ( <your contact> )` and `Accept: application/json`.

No cookies, no account, no API key, no redirects, 30 seconds, at most 8 MB. A request goes out only when you run the online form.

## The contact
MusicBrainz asks every program to identify itself so that its operators can reach whoever runs a misbehaving client. You give the contact each time: `--contact` or the environment variable `FLACRIPPER_CONTACT`. It must contain a web address (`http://` or `https://`) or an e-mail address, fit on one line and be at most 200 characters. Without a valid contact the online form is refused before the drive is read and before anything is sent.

**The contact is never stored by the tool**: not in the repository, a rip log, a saved answer or the metadata file. It exists only in the request header. The tool never uses your e-mail address unless you give it as the contact.

## Use of the data
Only MusicBrainz's core data is used (artists, releases, recordings, identifiers), which is published under CC0. Genres, tags, ratings and annotations are not requested, so `genre` stays empty. The project is for personal, non-commercial use; MusicBrainz's terms for the web service allow that with a proper User-Agent and about one request per second, which one request per run respects. This is not legal advice.

## The candidates
A release is a candidate when one of its media carries this disc ID **and** has as many tracks as the disc has audio tracks. With `--fuzzy` a release whose media do not carry the ID but one has the right number of tracks is listed too, marked `APPROXIMATE`. The list keeps the answer's order and shows, for each: artist and title, date, country, label with catalogue number, barcode, the medium's format and position (`2 of 3`) and the release address.

## The file it writes
- `title`, `artist` (the artist credit with its join phrases, for example `A feat. B`), `date` (a partial date is reduced to its year), `disc` and `disc_total` (the medium's position and the number of media), the release and release-group identifiers.
- Per track: `title`, the recording identifier, and `artist` only when the track's credit differs from the album's.
- `genre` is left out. Before writing, the file is read back with the same checks `rip --metadata` applies; a title the format cannot hold (empty, control characters) is reported and nothing is written.
- The raw answer is saved once as `musicbrainz-<discid>.json` beside `--out`.

## Limits
- **Discs with a data track** (enhanced CDs) are refused: the disc ID rule for them has no test vector here.
- The shape of the answer was written from MusicBrainz's documentation and checked against invented data until the first approved live lookup; see `docs/acceptance-musicbrainz.md` for what has been seen for real.
- Hidden pre-gap tracks, multiple artists with separate sort names, work/recording relationships and cover art are not used. Cover art is a separate module.

## A release named by its address (2026-12-17)
When the disc lookup and the album-name search do not find the right release, the person can name it: `https://musicbrainz.org/release/<id>` or the bare ID. `musicbrainz::release_id_from_address` takes only the 36-character ID out of the text (host must be exactly `musicbrainz.org` over `https`; no userinfo, port, encoded characters or extra parts; a release-group address is refused with a reason), and the request is built from that ID alone by `release_url`: `.../ws/2/release/<id>?fmt=json&inc=artist-credits+recordings+release-groups+labels`. The pasted address itself is never fetched and nothing about the disc is sent. The answer is saved as `musicbrainz-release-<id>.json` only when one of its discs has this disc's number of tracks (otherwise the reason names both counts and nothing is saved), and the candidate is marked approximate. Window messages `lookup_release` (needs `confirmed:true`) and `choose_release` (sends nothing) are in `docs/ipc-protocol.md`; the command line is `discovery auto --online --release`. Acceptance: `docs/acceptance-musicbrainz.md`.
