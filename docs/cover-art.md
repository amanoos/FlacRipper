# Cover art

Spec: `SPEC-cover-art.md`. A cover picture is **decoration**: it says nothing about the rip, the disc or the album data, and the tool never calls it verified.

## What it does
`discovery cover-fetch` gets the front cover of a MusicBrainz release from the Cover Art Archive and saves it as a picture file. `discovery rip ... --flac --cover FILE` stores that file (or any JPEG or PNG you supply) as the **front cover** in every FLAC file of the run. Without `--cover` nothing changes. `discovery auto` and the window also use a cover already saved for the disc (`cover-<tag>.jpg` or `.png` in its folder), with or without names or `--online`; `--no-cover` leaves it out. In the window such a picture can also be given by dropping it (see `docs/desktop-ui.md`).

## Commands
```
discovery cover-check --cover FILE
discovery cover-fetch --metadata album.json --contact "<name and a web address or e-mail>" [--size 250|500|1200|original] --out cover.jpg [--overwrite]
discovery rip --drive G: --all --flac --metadata album.json --cover cover.jpg
```
- `cover-check` reads the file and says what it is (type, size, SHA-256) and that `rip --cover` would use it. **No network.**
- `cover-fetch` reads the release ID (`musicbrainz_release_id`) from the metadata file; a file without one is refused (`musicbrainz-lookup` fills it in). It makes **one announced lookup** (the full address is printed first), needs a contact (`--contact` or `FLACRIPPER_CONTACT`), and refuses before anything is sent if the contact is missing or invalid, there is no release ID, or `--out` exists (without `--overwrite`).
- `rip --cover` needs `--flac` (a parser error otherwise). The picture is read and checked **before any sector is read**.

## What is sent
To `https://coverartarchive.org/release/<release id>/front-<size>` (`front` for `original`), then along the redirect chain the Archive answers with. The Archive redirects to files on archive.org, so the tool follows redirects **by hand under strict rules**: at most 3, only `https`, only the hosts `coverartarchive.org`, `archive.org` and `*.archive.org` (no other host, no look-alike name, no port, no credentials, no relative address), and never back to an address already asked. Anything else stops the request and names the address. Each request carries the same `User-Agent` as the MusicBrainz lookup, `flacripper-discovery/<version> ( <your contact> )`; no cookies, no account. 30 seconds, at most 20 MB.

The contact is never stored: not in the repository, a rip log, the picture or the metadata file.

## What is accepted
Only a JPEG or PNG whose bytes can be measured (the server's `Content-Type` and the file name prove nothing). A GIF is refused. A picture above **5 MB** is refused because it is stored in every track; the default size `500` is typically 50-100 KB. A release with no front cover (HTTP 404) is a normal answer: nothing is written.

## Storage in the FLAC file
Each file gets one `PICTURE` block of type front cover with the picture's media type and size. The FLAC check after encoding reads the block back and requires that its bytes equal the picture; if not, that track's FLAC fails its check like any other mismatch. The audio and the other tags are unchanged.

## The rip log
Schema 1.7 adds an optional `cover` block, only in a log whose FLAC file passed its check: `file` (as given), `sha256`, `media_type`, `width`, `height`, `bytes`, `embedded` (true), `source` (always `user_supplied_file`: the log cannot know a file came from the Archive) and a `note` that it is decoration. See `docs/rip-log-schema.md`.

## Rights
Cover images are usually copyrighted artwork uploaded by MusicBrainz editors. The tool downloads one for your own library and never uploads or republishes anything. Keep it to personal use.

## Not done
No back covers, booklets or other image types, no thumbnail files, no cover written by `rip` itself, no embedding into FLAC files that already exist, no search by text when a release ID is missing.

A progressive JPEG is flagged (in `cover-check`, `cover-fetch`, the rip text, the window's cover step and the log note) because some players, Sony Walkmans among them, show only baseline JPEGs. It is embedded unchanged; nothing is converted.
