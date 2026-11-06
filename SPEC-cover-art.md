# Spec: cover-art (module `cover-art`, built and closed 2026-11-05)

Depends on: `metadata-core` (album file with `musicbrainz_release_id`), `metadata-musicbrainz` (where that identifier usually comes from), `flac-output`. Next module after this one: `subchannel` (not part of this spec).

## Objective
Give the ripped FLAC files a front cover picture, with the picture's origin stated honestly.

Success looks like:
```
discovery cover-fetch --metadata album.json --contact "<yours>" --out cover.jpg
discovery rip --drive G: --all --flac --metadata album.json --cover cover.jpg
```
`cover-fetch` makes **one announced lookup** to the Cover Art Archive for the release named in `album.json` and saves the front image; `rip --cover` embeds that file (or any JPEG/PNG you supply) as a FLAC `PICTURE` block (type "front cover") in every track and records what it embedded in the rip log. Without `--cover` nothing changes.

The user is the owner, ripping their own discs for personal use. A cover picture is decoration: it is **never** evidence about the rip or the disc.

## Findings (documentation read 2026-11-04; nothing fetched yet)
- `GET https://coverartarchive.org/release/<mbid>/front-<250|500|1200>` (or `/front` for the original) answers **307** to a file on archive.org (`s3.us.archive.org` or `archive.org/download/...`, which may redirect again to a storage host `*.archive.org`). `404`: no such release or no front image; `400`: not a UUID; `503`: rate limit. The documentation states no rate limit and no User-Agent rule.
- `flac-codec` (already used) can build a `PICTURE` block from JPEG, PNG or GIF bytes and read its dimensions; the encoder takes pictures as options. **No new dependency.**
- The two existing fetch crates refuse every redirect. This module needs a controlled exception (below).
- Cover images are mostly copyrighted works uploaded by users; the Archive hosts them for use alongside MusicBrainz data. This tool only downloads for the owner's own library and never uploads or republishes.

## Assumptions (correct me now)
1. The release comes from `musicbrainz_release_id` in the album file; no release ID, no lookup (the tool does not search by text).
2. Only the **front** image is wanted: the community-chosen front, as the service picks it.
3. One image per disc, embedded in every track.
4. The same contact rule as MusicBrainz: given at run time, never stored (the Archive asks for none, but a User-Agent that names the tool and a way to reach its owner is courteous and costs nothing).
5. JPEG and PNG only (GIF refused: not a cover format worth supporting).

## Commands
```
Build:  cargo build --workspace
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check

Offline: discovery cover-check --cover FILE                 # type, size, dimensions, what would be embedded; no network
Online:  discovery cover-fetch --metadata album.json --contact "<yours>" [--size 500|1200|original] --out cover.jpg [--overwrite]
Rip:     discovery rip ... --flac --metadata album.json --cover FILE
```
`--contact` may come from `FLACRIPPER_CONTACT`. Without a contact, or if `album.json` has no release ID, `cover-fetch` refuses before anything is sent.

## Behavior
1. **Lookup.** One logical request: `https://coverartarchive.org/release/<mbid>/front-<size>`, announced with the full URL first. The tool follows the redirect chain by hand: at most **3 hops**, every hop **https**, every host exactly `coverartarchive.org`, `archive.org` or a subdomain of `archive.org`; anything else (another host, plain http, a loop, a fourth hop) stops the request with the offending address shown. No cookies, no credentials; the same limits as MusicBrainz (30 s overall, answer at most 20 MB).
2. **No cover** (404) is a normal outcome: the tool says so and writes nothing.
3. **Checking the image.** The bytes must be a JPEG or PNG that `flac-codec` can measure (the server's `Content-Type` is not trusted), at most 20 MB for the download and **at most 5 MB to embed** (a FLAC picture block is part of every track). The image is written to `--out` once, never over an existing file without `--overwrite`.
4. **Embedding.** `rip --cover FILE` is checked **before any sector is read** (readable, valid, size) and needs `--flac`. Each FLAC gets one `PICTURE` block: type front cover, the file's media type, dimensions, color depth. The FLAC check after encoding also confirms the block is there and its bytes equal the file. The audio and the other tags are unchanged; the decode-back check of the audio is unchanged.
5. **The record.** The rip log gets a `cover` block: `file` (as given), `sha256`, `media_type`, `width`, `height`, `bytes`, `embedded: true`, `source: "user_supplied_file"` and a note that it is decoration. `cover-fetch` does not change this: the log cannot know a file came from the Archive, and says so rather than guess.
6. **Nothing else.** No thumbnails files, no `cover.jpg` written by `rip`, no back cover or booklet scans, no embedding into already-ripped FLACs.

## Project structure
```
crates/cover-art/            src/{lib,image,url}.rs            image check, URL, redirect-policy decisions (pure, offline)
crates/cover-art-fetch/      src/lib.rs                        the request with the hand-followed, allowlisted redirects
crates/flac-output/          picture option on EncodeOptions + check
crates/secure-rip/           log schema 1.7 `cover` block + validator
crates/discovery-app/        src/{cover_cmd,main,rip_cmd}.rs
docs/cover-art.md   docs/acceptance-cover-art.md
```

## Code style
Same as the repository: small pure functions with tests first, `thiserror` errors that say what to do, no `unsafe`.
```rust
pub fn front_url(release_id: &str, size: Size) -> Result<String, UrlError>;
pub fn check_redirect(from: &str, location: &str, hop: usize) -> Result<String, RedirectError>;
pub fn check_image(bytes: &[u8]) -> Result<ImageInfo, ImageError>;
```

## Testing strategy
- Pure unit tests: the URL for each size; a release ID that is not a UUID is refused; `check_redirect` accepts the real shapes (to `s3.us.archive.org`, to `ia800000.us.archive.org`) and refuses another host, `http://`, a look-alike (`archive.org.evil.example`, `evilarchive.org`), a relative or credentialed address and a fourth hop.
- The fetch against throwaway local servers (as for the other fetch crates): a 307 chain that ends in an image, a loop, a hop to a forbidden host, a 404, an oversized answer, a non-image answer. The test server stands in for the allowed hosts through a test-only host mapping, never by relaxing the production rule.
- Image tests with tiny hand-made JPEG and PNG files: accepted; a text file, a truncated file, a GIF, a 6 MB file refused.
- `flac-output`: a file with a picture decodes to the same audio, the picture reads back byte for byte, and without a picture nothing changes.
- Rip-level tests with the fake disc: a bad `--cover` stops before any read; every track gets the block; the log validates and rejects an inconsistent `cover` block.
- One owner-approved live lookup at the end, with the result and its image kept (the image only if you agree: it is someone's artwork).

## Boundaries
- **Always:** one logical request per run, announced; allowlisted https hosts only; verify the image by its bytes; refuse before any read; never overwrite a file silently; say that the picture is decoration, not evidence.
- **Ask first:** each live lookup (each disc); the log schema change (below); any new dependency; widening the host list.
- **Never:** upload or edit anything on MusicBrainz or the Archive; follow a redirect outside the allowlist; embed an image the tool did not check; call the cover "verified"; store the contact.

## Success criteria
1. `cover-check` reports a JPEG/PNG's type, dimensions and size, and refuses anything else, offline.
2. `cover-fetch` makes one announced lookup, follows only allowlisted https hops, and saves a valid image or reports "no cover".
3. A forbidden redirect, a loop, an oversized or non-image answer never produces a file.
4. `rip --cover` embeds the picture in every track, the FLAC check confirms it byte for byte, and the audio and tags are unchanged.
5. A bad cover stops the rip before any sector is read.
6. The rip log (schema 1.7) records the cover and the validator rejects inconsistent claims.
7. Lint, format and workspace tests pass; one approved live lookup is done and recorded honestly in the acceptance sheet.

## Open questions (my recommendation first)
1. **Redirect policy:** hand-followed, at most 3 hops, https only, hosts `coverartarchive.org` / `archive.org` / `*.archive.org` (recommended), or no automatic redirects at all (you would paste the final address yourself)?
2. **Default size:** `500` px (about 50-100 KB, enough for any player; recommended), `1200` or the original (can be several MB per track, times every track)?
3. **Embedding limit:** 5 MB per picture (recommended)?
4. **Log schema 1.7** with a `cover` block as described (recommended), or no log change?
5. **Source in the log:** always `user_supplied_file` (recommended, honest), or have `cover-fetch` write a small sidecar recording the Archive address and hash so `rip` can state the provenance?
6. **Contact:** reuse the MusicBrainz rule (required, never stored; recommended)?
7. **GIF:** refuse (recommended)?
8. **Scope:** front only, embedded only (recommended); back covers and booklets later if wanted?

## Tasks (proposed, ordered)
- V1 `cover-art` crate: URL, redirect decisions, image check (S)
- V2 `cover-art-fetch`: hand-followed allowlisted redirects, limits, local-server tests (M)
- V3 `flac-output`: picture option and read-back check (M)
- V4 log schema 1.7 `cover` block and validator (S)
- V5 commands `cover-check`, `cover-fetch` and `rip --cover` (M)
- V6 docs, acceptance sheet, then one live lookup with your go-ahead (S)

## Decisions and changes after approval (2026-11-04)
- **Approved as drafted** (user: "Approve as drafted"): all eight recommendations stand (hand-followed redirects, at most 3 hops, https only, hosts `coverartarchive.org` / `archive.org` / `*.archive.org`; default size 500; 5 MB embedding limit; log schema 1.7 `cover` block; source always `user_supplied_file`; contact required and never stored; GIF refused; front only, embedded only).
- The live lookup still needs the owner's go-ahead at V6.
- **Built (2026-11-04), as specified, with these details:** `crates/cover-art` (URL, `check_redirect`, `check_image`), `crates/cover-art-fetch` (`follow` with the redirect rules separate from `get_once`; `Contact` is reused from `musicbrainz-fetch`), `flac-output` (`EncodeOptions.picture`, read back and compared before the file is kept), rip log schema 1.7 `cover` block, `discovery cover-check`, `cover-fetch`, `rip --cover`. Details the spec left open: `check_redirect` takes the location and the hop number only (a relative address is refused outright); `--cover` without `--flac` is a parser error; the `cover` block is attached only when the FLAC check passed; `--size` is `250`, `500` (default), `1200` or `original`. No live request has been made yet. See `docs/cover-art.md` and `docs/acceptance-cover-art.md`.
