# `discovery auto`: one command for a whole disc

Spec: `SPEC-workflow.md`. Nothing here is a new way of reading the disc or of using the network: `auto` runs the commands that already exist, in a fixed order, and stops at the first thing that needs you.

## Command
```
discovery auto --drive G: --out DIR [--online --contact "..."] [--metadata album.json | --cd-text]
               [--pick N|ctdb:N] [--release ADDRESS|ID] [--no-cover] [--no-subchannel] [--no-cue] [--dry-run] [--overwrite]
               [--offset N] [--max-reads N] [--flac-level 0-8]
               [--accuraterip-entry FILE] [--ctdb-response FILE]
```
- `--dry-run` reads only the table of contents and prints the plan: the steps, the files each would write, the requests each would send.
- Without `--online` nothing touches the network. The MusicBrainz and cover steps are recorded as skipped ("run with --online"); the disc, scan and rip steps still run. Names then come from `--metadata` or `--cd-text`; with neither, the files get plain `trackNN` names and no CUE sheet.
- With `--online` the two network steps run, each announced before it is sent. `--online` is consent for exactly those requests for that disc: one MusicBrainz lookup, one CTDB names lookup at `db.cue.tools` only if MusicBrainz cannot name the disc (or `--pick ctdb:N` asks for it), and one Cover Art Archive lookup (with its redirects to archive.org). It does not include AccurateRip or CTDB's rip results; use `rip --ctdb` or `ctdb-fetch` for those. The contact is `--contact` or `FLACRIPPER_CONTACT` if given (checked before the drive is touched), else the project's web page; a contact you give is never written to any file.

## The steps, in order
| Step | What it does | Network |
|---|---|---|
| `disc` | reads the table of contents, refuses a disc with no audio track, picks the offset | no |
| `musicbrainz` | disc-ID lookup, then CTDB's names if needed; writes `album-<tag>.json` and keeps the raw answers `musicbrainz-<id>.json` and `ctdb-metadata-<tag>.xml` | yes |
| `cover` | front cover of the chosen release, saved as `cover-<tag>.jpg` or `.png` | yes |
| `subchannel` | Q sub-channel scan, saved as `subchannel-scan-<tag>.json` | no |
| `rip` | `rip --all --flac` with the metadata, cover, scan and CUE sheet that exist | no |

**The disc folder (since 2026-11-06).** Every disc gets its own folder under `--out`, made before anything is written into it, and everything made for the disc goes there: the FLAC files, the CUE sheet, `trackNN.pcm` and `trackNN.rip.json`/`.md`, the scan, the cover, the saved CTDB answer and `disc-summary.json`/`.md`. With names it is `<out>/<albumartist>/<year> - <album>/`, plus a `Disc N` sub-folder when the album has more than one disc (`<out>/Herbert von Karajan/2007 - Master Recordings/Disc 10/`); each part is made valid for Windows (`< > : " / \ | ? *` and control characters become `_`, surrounding spaces and trailing dots go, long names are cut). Without names (no lookup, no CD-Text) it is `<out>/Unknown Album - <tag>/`, so two unnamed discs never share a folder and a second disc no longer stops at the first one's `track01.rip.json`. Only what the lookup found stays directly in `--out`: `album-<tag>.json` and `musicbrainz-<id>.json`, because the folder cannot be known before they exist. With `--cd-text` the album is read while ripping, so that one case keeps everything directly in `--out` as before. `rip` on its own (without `auto`) is unchanged. `<tag>` is twelve hex digits taken from a hash of the disc's own table of contents, so one `--out` folder can hold many discs and a disc never picks up another's names, cover or scan (earlier builds used the fixed names `album.json`, `cover.jpg` and `subchannel-scan.json`, which could carry one disc's names onto the next).

## What it never guesses
- **Offset.** Only `--offset N` applies one. By default none is applied (the drive's native alignment) and the output says so: the DUD1N MDM2's validated +6 cannot be applied to a disc's last track (the drive cannot read into the lead-out; `rip` refuses rather than lose the end of the disc), so `auto` does not use it by itself (owner's decision, 2026-11-04). A disc ripped without a validated offset can never reach the database-match state.
- **Several MusicBrainz candidates.** The run stops after the lookup, lists them and exits with code 2. Nothing is ripped. Run again with `--pick N`: the saved raw answer is read again, so no second request is sent.
- **Names from CTDB.** When MusicBrainz fails or lists nothing, CTDB's releases are listed and the run exits with code 2, even for a single one. Run again with `--pick ctdb:N`. A `--pick ctdb:N` for a list no run has shown yet only shows it. If MusicBrainz cannot be asked and CTDB names nothing, the run stops and gives both reasons; if MusicBrainz answers that it does not know the disc, the run goes on without names, even when CTDB cannot be asked.
- **A release you name (`--release`).** `--online --release https://musicbrainz.org/release/<id>` (or the bare 36-character ID) skips the disc lookups and asks MusicBrainz for that one release (one request to `musicbrainz.org`; only the ID is sent, never the rest of what you pasted and nothing about the disc). The release must have a disc with this disc's number of tracks; it is then written as the draft `album-<tag>.json` and the run goes on. The answer is saved as `musicbrainz-release-<id>.json`, so a second run sends nothing. An address that is not a release address (a release-group page, another site, anything with extra parts) and `--release` without `--online` or beside `--metadata`/`--cd-text` are refused before the drive is opened (exit code 2). A release that does not fit (the message names both track counts), an ID MusicBrainz does not know (HTTP 404) and an album file edited by hand (never replaced) stop the run with exit code 2 and write nothing. The summary and `--dry-run` list the request as `musicbrainz.org` (release lookup).
- **Existing output.** An existing `album.json`, cover or scan is used as it is (a scan must be valid for this disc, else the run stops); existing rip output stops the run with code 2 and nothing is replaced. `--overwrite` allows replacing.
- **A scan that cannot be had** (the drive cannot return Q) is recorded as skipped and the rip goes on without it.
- **Any other failed step** stops the run, with what was finished left in place and listed.

## Time limits
A track that cannot be read does not hold the rip up for ever. The rip stops reading a track after **30 minutes** (counted from its first sector) and the whole disc after **10 hours** (counted from the start of the rip step, not from the lookups and the scan before it).
- A track that runs out of time is **given up on**: it stays `trackNN.pcm.partial`, its log says `run_status: timed_out`, no FLAC file is made for it, and the rip goes on with the next track. The sectors read so far are kept and valid; the rest of the track was not read.
- When the **disc's** time runs out, the track being read is stopped the same way and no further track starts; those are listed as not started.
- The time is checked between reads, so a read that is already running finishes first (a read command is given up on after 15 seconds plus 5 seconds' grace at the most); a limit is therefore met a little late, never early.
- A track that cannot be started for a reason of its own (its working file cannot be made) is reported and skipped too; the others are still ripped, and a run in which every track fails ends with that error as before.
- At the end the run lists **the tracks that failed**, each with why: given up on for time, sectors that could not be read (written as silence), a FLAC file that failed its decode-back check, an error, or never started because the disc's time ran out. In a terminal this is the "Tracks that failed" block, in the window the "tracks failed" list on the result screen (`failed_tracks` in the `finished` event). A track you cancelled is not a failure, and neither is one whose reads merely disagreed (`uncertain`); that one is already a reason for "Needs attention". The `.pcm` files are kept unless every track came out.
- The limits are constants of the program (`TRACK_TIME_LIMIT`, `DISC_TIME_LIMIT` in `rip_cmd.rs`); there is no setting for them.

## Exit codes
0 every step finished and every track `secure`; 1 a track `uncertain`, `incomplete`, given up on or not started for time; 2 a choice is needed (candidates, existing output); 3 a step failed, an output could not be written, or a track could not be started; 130 cancelled (`rip`'s codes, passed through).

## The disc summary
`<disc folder>/disc-summary.json` and `.md`, written only when tracks were ripped. See `docs/disc-summary-schema.md`. The state follows fixed rules from the per-track rip logs:

| State | When |
|---|---|
| Needs attention | any track `uncertain` or `incomplete`, a FLAC file that failed its decode-back check, fewer tracks than the disc has, or a cancelled, timed-out or failed run |
| Recovered, unverified | some track `secure_after_retries`, none worse |
| Securely extracted, not database verified | all tracks `secure`, no database match on every track |
| Securely extracted; every track matches a database entry | all tracks `secure`, a saved AccurateRip or CTDB answer matched **every** track, and the offset is validated |
| Failed | no track was produced |

A missing database match does not mean the rip is defective. "Secure" means every sector was read at least twice with the cache flushed and the reads matched; it is not a statement that the audio is accurate, and the words "verified" and "accurate" are never used for it.

## What it does not do
No multi-disc runs, no AccurateRip lookup, no live fetch of CTDB's rip results, no fuzzy MusicBrainz lookup, no eject, nothing that writes to the drive.
