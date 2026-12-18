# Spec Delta: Name a disc from a MusicBrainz release address

Status: implemented (2026-12-17)

**Changes:** `SPEC-musicbrainz.md` (Behavior 2 to 4) and the window's names step in `SPEC-desktop-ui.md`. Everything not listed here is inherited, including `SPEC-lookup-fallback.md`.

## Objective
When no source finds the disc, or the releases listed are not the right one, let the person paste the address of the release they found on musicbrainz.org (or its ID) and use that release's names for the disc. Today the only way out is a search by album name, which needs the title to match and may list many releases.

Success looks like: paste `https://musicbrainz.org/release/<id>`, see that release's artist, title and track names, pick it, and get the same album file as any other pick, with the cover available as for any MusicBrainz release.

## Current Behavior
- The window looks the disc up by its ID, then asks CTDB. If nothing fits, it offers a search by album name (one request). Choosing a hit asks once for that release's track list (`choose_found`), checks it has a medium with the disc's number of tracks, and writes it as a draft marked approximate.
- Asking for a release by its ID already exists (`musicbrainz::release_url`, `fetch_release`, `parse_release`); only a saved search can lead to it.

## New Behavior

### What can be pasted
- `https://musicbrainz.org/release/<36-character ID>`, with or without a trailing path, query or fragment (for example `/disc-ids` or `?tport=8000`), or the bare 36-character ID.
- Spaces around it are ignored.
- Anything else is refused before any request, saying what is accepted. Two cases get their own sentence: a **release-group** address ("that is a group of releases; open one release and copy its address") and an address on **another host**.
- Only the 36-character ID is taken from what was pasted. The request is built from it by the existing `release_url`, so no other part of the pasted text can reach the network.

### In the window
- The names step always shows a second field, "MusicBrainz release address", beside the search by album name, not only after a failure.
- Pressing **Look up this release** shows the request first and waits for confirmation, as the search does: one request to `musicbrainz.org` for that release, with the program name and contact in the header, nothing about the disc.
- The release is shown as one candidate, "From MusicBrainz (by address)", marked approximate, with its track titles. It is **not** kept automatically; **Use this release** writes the draft. The answer is saved as `musicbrainz-release-<id>.json`, so choosing asks nothing more.
- A release with no medium of the disc's track count is refused with the reason ("that release has discs of 12 and 14 tracks; this disc has 10"). A release MusicBrainz does not know is reported as such (HTTP 404). Other failures are listed as for the search; nothing is retried.
- Everything after the pick is unchanged: draft protection for hand-edited files, cover lookup (the release ID is present), rip.

### On the command line
- `discovery auto --online --release <address-or-id>` uses that release instead of the lookups. It still needs `--online`. Without a usable medium, the run stops with the reason and exit code 2, as for an unusable pick. The release is not kept silently over a hand-edited file.
- The summary lists `musicbrainz.org` (release lookup) among the hosts asked.
- `musicbrainz-lookup` is unchanged.

### Known limit
A release with several discs of the same track count gives the first such disc, as the search does today; the candidate shows "disc 1 of 2" so you can see which.

## Success Criteria
1. Every accepted form (full address, address with trailing parts, bare ID, surrounding spaces) yields the same release URL; every other input is refused with no request. Hostile input (other hosts, `userinfo@`, ports, encoded slashes, extra IDs, control characters) is refused.
2. With a faked fetch, one request is sent, to the release URL for the extracted ID, with the contact in the header only.
3. A release with the wrong track count is refused with both counts; a 404 and other failures give a clear message.
4. The window shows the candidate, does not keep it by itself, and writes the draft on **Use this release**; the saved answer is reused with no second request.
5. `auto --release` writes the draft and continues; a refusal stops with exit code 2.
6. Without confirmation (`confirmed:true`) the window request is refused, as for the search.
7. Test, Lint, Page and CI pass; one hand check in the window with a real disc (your go-ahead for its one request).

## Boundaries
- **Always:** one request per lookup; the request shows its host before it is sent; only the ID leaves the program.
- **Ask first:** every live request; adding a dependency (none expected: the address is parsed by hand).
- **Never:** fetch the pasted address itself; follow redirects; send anything but the ID and the usual header; scrape a web page.

## Out of Scope (Deferred)
- **Release-group addresses** (listing its releases to choose from): one more request and a list; add if pasting groups turns out to be common.
- **Other sites** (Discogs and others): same reasons as in `SPEC-lookup-fallback.md`.
- **Choosing which disc of a multi-disc release:** first matching disc, as today.
- **Attaching the disc's ID to a MusicBrainz release** (submitting): the program never submits.

## Decisions at approval (2026-12-17, user: "all as recommended")
1. Release-group addresses are refused with an explanation.
2. The window and `auto --release`; `musicbrainz-lookup` unchanged.
3. The pasted release is shown first and kept only on **Use this release**.
4. The address field is shown in every names step.

## Found while building
A disc with a data track has no MusicBrainz ID in this tool, and such a disc is the one most likely to need this feature. A named release is therefore checked against the disc's audio tracks only (`musicbrainz_cmd::disc_for_release`); the disc ID is empty and nothing that needs it is looked for. Found by the hand check.
