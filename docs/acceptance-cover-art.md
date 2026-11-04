# cover-art acceptance

Spec: `SPEC-cover-art.md`; reference: `docs/cover-art.md`. Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user.

**Status (2026-11-04): built, tested offline, and run once against the real Cover Art Archive and on the drive.**

## What was run
- Unit tests for the decisions: the front-cover address for every size, release IDs that are not UUIDs, redirects the Archive really uses (`s3.us.archive.org`, `ia800000.us.archive.org`) and 17 refused shapes (other hosts, `http`, `archive.org.evil.example`, `evilarchive.org`, credentials, ports, relative and protocol-relative addresses, white space and header injection, an IP address), the three-hop limit, JPEG and PNG accepted, text, truncated, GIF and 5 MB+1 refused.
- The redirect-following rules with a stand-in network: the real chain ends in the image; a 404 at any step is "no cover"; a redirect to another host is never requested; a start address off the allowed hosts is refused before any request; a loop and a fourth redirect are stopped; a redirect without a location and other statuses are errors.
- The single request against a throwaway local server: the redirect is returned without being followed, the User-Agent names the tool and the (invented) contact, no cookies, the body limit, plain http to another machine refused.
- FLAC: a PNG is stored as the front cover and reads back byte for byte with the tags and audio check unchanged; without a picture no block is written; non-image bytes stop the encode before any file is made.
- Rip log schema 1.7: valid block, nothing lowers the schema, and the validator rejects another source, `embedded` false, a GIF media type, a bad hash or size, an empty note, a missing `flac` block, an older schema.
- Commands: `cover-check`; `cover-fetch` with a fake network (one request with the exact address and contact, nothing sent without a valid contact, a release ID or with an existing target, no cover and non-picture answers write nothing, the contact absent from every output); `rip --cover` with the fake disc (picture in the FLAC and the log, no sector read when the picture is bad or `--flac` is missing); parser-level CLI tests.
- Whole workspace: 902 tests pass, clippy and format clean.

## Spec criteria (SPEC-cover-art.md)
| # | Criterion | Result |
|---|---|---|
| 1 | `cover-check` reports a JPEG/PNG and refuses anything else, offline | Pass |
| 2 | `cover-fetch` makes one announced lookup, follows only allowed https hops, saves a valid image or reports no cover | Pass offline; **not yet against the real service** |
| 3 | A forbidden redirect, loop, oversized or non-image answer never produces a file | Pass |
| 4 | `rip --cover` embeds the picture in every track, the FLAC check confirms it, audio and tags unchanged | Pass with the fake disc; not run on the drive |
| 5 | A bad cover stops the rip before any sector is read | Pass |
| 6 | Schema 1.7 records the cover and the validator rejects inconsistent claims | Pass |
| 7 | Lint, format, workspace tests; one approved live lookup recorded honestly | Offline part passes; live lookup pending |

## Not demonstrated, and known gaps
- No real Archive answer: whether the redirect chain really stays within the allowed hosts and hop limit, and how large the 500 px picture is, is untested until the first approved lookup.
- No tagged rip with a cover on the drive; no third-party player has displayed the embedded picture.
- `rip --all --cover` on a multi-disc album.

## Live lookup and drive rip (2026-11-04)
- **Lookup (owner-approved, run by the tool):** `cover-fetch --metadata reports/mb-a/album.json --contact ... --out reports/mb-a/cover.jpg` for release `ad96923b-54ba-353a-9c22-7703743dbfaf` (the 1985 Beethoven Violin Concerto, Mutter/Karajan, chosen from the MusicBrainz candidates). It asked `https://coverartarchive.org/release/<id>/front-500`, was redirected once to `dn721807.ca.archive.org` (an `*.archive.org` host, accepted by the rule) and saved a **JPEG 500x498, 69 669 bytes**, SHA-256 `c3319beb...e51a4`. The picture is the Deutsche Grammophon cover of that release (viewed). The cover file is not in the repository (`reports/` is ignored).
- **Rip on the DUD1N:** `rip --drive G: --track 3 --flac --metadata reports/mb-a/album.json --cover reports/mb-a/cover.jpg --out reports/mb-a/rip`: track 3 `secure` (46 235 sectors, FLAC decode-back passed); the terminal says the cover was stored and calls it decoration.
- **Independent check:** a separate Python parser of the FLAC metadata blocks (not the tool's reader) finds exactly one PICTURE block, type 3 (front cover), `image/jpeg`, 500x498, 24 bits, whose data equals the file byte for byte. The log is schema 1.7 with a `cover` block (`embedded` true, `source` `user_supplied_file`) whose SHA-256 equals the file's.
- The answer from the Archive was one hop within the allowlist; no forbidden redirect was met, so that refusal is still exercised only by the offline tests.

## Still not demonstrated
- No third-party player or tag editor displayed the embedded picture.
- `rip --all --cover` and multi-disc albums on hardware; the 1200 px and original sizes against the real service.
