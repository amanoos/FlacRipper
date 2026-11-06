# Spec: metadata (Deliverable B, fifth area): capability map and the first module, `metadata-core`

**Depends on:** drive-discovery (TOC, CD-Text), flac-output (tags), secure-rip (rip log) · **PRD:** RIP-004, RIP-012, RIP-016, RIP-042, RIP-044, RIP-046, RIP-047 (this module); RIP-010, RIP-011, RIP-013, RIP-014, RIP-015, RIP-045 (later modules, below) · **Status:** built and closed 2026-11-05 (two gaps accepted as not demonstrated, see Build notes)

## Phase 0: capability map
The PRD's "metadata and output" area bundles capabilities that can be built, tested and approved separately. This spec maps them and specifies only the first.

| Module id | Responsibility | Network | Depends on |
|---|---|---|---|
| `metadata-core` (this spec) | The metadata model; a metadata file you edit by hand (RIP-012); CD-Text as a source (RIP-004, RIP-016); Vorbis comments in the FLAC files (RIP-042); the folder and file name template (RIP-046, RIP-047); the `metadata` block in the rip log | none | flac-output, drive-discovery |
| `metadata-musicbrainz` | The MusicBrainz disc ID from the TOC; a lookup by it (RIP-010); candidate releases to choose from (RIP-011); MusicBrainz IDs as tags; attribution and rate limits (RIP-015) | one request per lookup, asked for | metadata-core |
| `metadata-artwork` | Cover Art Archive front image (RIP-013) embedded in the FLAC files (RIP-014) | one request per release, asked for | metadata-musicbrainz |
| `cue-sheet` | A CUE sheet that keeps the disc layout (RIP-045) | none | metadata-core |

Build order: `metadata-core`, then `cue-sheet` and `metadata-musicbrainz`, then `metadata-artwork`. Each later module gets its own spec and your approval; the network ones need your decision on how to identify the tool to the service (Open Question 6).

## Objective (`metadata-core`)
Give the FLAC files real tags and predictable names without any network access: from a metadata file the user writes (or fills in from a template the tool prepares), or from the disc's own CD-Text. The rip log records where every tagged fact came from. Nothing about the audio changes, and the tags never claim more than the rip log does.

Success looks like: `discovery metadata-template --drive G:` writes a metadata file prefilled with the disc's track count and any CD-Text; after editing it, `discovery rip --drive G: --all --flac --metadata album.json` writes `<out>/<Artist>/<Year> - <Album>/01 - <Title>.flac` and so on, each with complete Vorbis comments, and each rip log says the metadata came from that file, with the file's SHA-256.

## Findings that shape this spec
- **FLAC tags today** are three comments: `TRACKNUMBER`, `ENCODER`, `COMMENT`. The `COMMENT` text says "no database check made", which is **wrong whenever the rip was compared with CTDB or AccurateRip** (the FLAC is made after the comparison). Part of this module is to make the comment follow the rip log's `external_verification`.
- **CD-Text** is already read and parsed by the discovery crate (`CdText`: album title, album artist, per-track title and performer). The DUD1N takes about 6 seconds for it and failed once in several runs, so it is optional and its absence is normal.
- **`flac-codec`** (already a dependency) can write Vorbis comments and PICTURE blocks, so later artwork needs no new library.
- **MusicBrainz** ([rate limiting](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting)): about one request per second per IP, and every request needs a User-Agent that names the application and a way to contact its maintainer (a contact URL or e-mail address). Non-commercial use is free. Its [disc ID](https://musicbrainz.org/doc/Disc_ID_Calculation) is a SHA-1 of the audio TOC (data tracks excluded) in the same base64 variant as the CTDB ID. The [Cover Art Archive](https://musicbrainz.org/doc/Cover_Art_Archive/API) serves images by release ID and says it has no rate limits. These are for the later modules; nothing here uses them.

## Assumptions
1. The metadata is the user's: a hand-written or hand-corrected file is the source of truth, and the tool never overwrites it.
2. Windows is the target, so folder and file names must be valid Windows names (forbidden characters, reserved names such as `CON`, trailing dots and spaces, and the path length limit).
3. A disc can have a data track or hidden tracks; the metadata covers the audio tracks the rip would rip (`rip --all` rips all audio tracks, data tracks are skipped).
4. Tags are text. Unicode is kept as typed (no transliteration) and written as UTF-8, as Vorbis comments require.

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Run:    discovery metadata-template --drive G: [--out album.json]   # writes a metadata file to edit; reads the TOC (and CD-Text if --cd-text); no network
        discovery metadata-check --metadata album.json [--tracks 7]  # validates the file and shows the tags and the paths it would give; reads a file only
        discovery rip --drive G: --all --flac --metadata album.json   # tags and names the FLAC files from the file
        discovery rip --drive G: --all --flac --cd-text              # tags and names from the disc's CD-Text instead
```
`--metadata` and `--cd-text` exclude each other. Without either, nothing changes from today: `trackNN.flac` with the three comments.

## Behavior
1. **Metadata model.** Album: `title`, `artist` (album artist), `date` (a year or `YYYY-MM-DD`), `genre`, `disc` and `disc_total` (default 1 and 1), optional `musicbrainz_release_id` and `musicbrainz_release_group_id`. Each audio track: `number`, `title`, `artist` (optional; defaults to the album artist), optional `musicbrainz_recording_id`. Unknown fields are an error (a typo must not silently drop a tag).
2. **Metadata file.** JSON, UTF-8, one object. `metadata-template` writes it with the track numbers filled in and every other field empty (or prefilled from CD-Text with the source noted), so editing it is filling in blanks. Validation: every audio track of the disc has exactly one entry; numbers match the TOC; titles are not empty; no control characters or NUL; text no longer than 4096 bytes per field; `disc` between 1 and `disc_total`; a track entry for a data track or a missing track is refused with the reason.
3. **CD-Text source.** Album title and artist and each track's title and performer from the disc. Only what the disc has: a missing title is an error unless the user supplies a file. The log records the source as `cd-text` with evidence `advertised` (the disc says so; nobody checked).
4. **Vorbis comments.** `TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `TRACKNUMBER`, `TRACKTOTAL`, `DISCNUMBER`, `DISCTOTAL`, `DATE`, `GENRE`, `MUSICBRAINZ_ALBUMID`, `MUSICBRAINZ_RELEASEGROUPID`, `MUSICBRAINZ_TRACKID` (those that are set), plus the existing `ENCODER` and `COMMENT`. `COMMENT` states how the audio was read and the **actual** database state from the rip log (for example "CTDB matched (confidence 766)", "AccurateRip and CTDB not consulted"); it never says verified or accurate.
5. **Names.** Default template `{albumartist}/{year} - {album}/{track:02} - {title}.flac` under `--out` (the PRD layout), without a year part when there is no date, with multi-disc albums getting `Disc N` folders only when `disc_total` is above 1. Every path part is made Windows-safe (forbidden characters replaced, reserved names and trailing dots avoided, length limited) and the original text stays in the tags. A path that already exists is refused before any sector is read (RIP-047), unless `--overwrite`.
6. **What stays where.** The PCM files, rip logs and CTDB answers keep their current names in `--out` as working files (`trackNN.pcm`, `trackNN.rip.json`, `ctdb-<id>.xml`); the FLAC file goes to the template path. The log's `flac.file` records the path relative to `--out`. (Open Question 3.)
7. **Rip log (schema 1.5).** An optional `metadata` block: `source` (`file`, `cd-text`), the file path and its SHA-256 when `file`, the album fields, and per track the title and artist written, each field with the source named. A log without metadata is unchanged. The validator ties `metadata.source` to the other fields and rejects "verified" or "accurate" wording in any text the tool generates.
8. **Safety.** Metadata text goes only into tags and names, never into a command line, a URL or a format string; no network; the metadata file is read once up front and a bad file stops the run before any sector is read.

## Project Structure
```
crates/metadata/                      new library crate (no unsafe, no network): model, file parsing and validation, CD-Text mapping, tag set, name template and Windows-safe names
crates/metadata/src/{lib,model,file,cdtext,tags,names}.rs
crates/metadata/tests/                tag mapping, validation, names (reserved words, forbidden characters, long paths, Unicode), golden template
crates/flac-output/src/tags.rs        takes the tag list from the metadata crate; COMMENT built from the log state
crates/discovery-app/src/{metadata_cmd,rip_cmd,main}.rs
crates/secure-rip/src/{log,validate,markdown}.rs     optional metadata block (schema 1.5)
docs/rip-log-schema.md, docs/metadata-file.md, docs/acceptance-metadata.md
```

## Code Style
Same as the other crates: small pure functions, typed errors, no `unsafe`, every fact with its source.

```rust
pub struct Album { pub title: String, pub artist: String, pub date: Option<String>, /* ... */ pub tracks: Vec<TrackMeta> }
pub fn parse_metadata(text: &str, audio_tracks: &[u8]) -> Result<Album, MetadataError>;
pub fn tags_for(album: &Album, track: u8, status: &str, offset_note: &str, database_note: &str) -> Vec<(String, String)>;
pub fn flac_path(album: &Album, track: u8) -> PathBuf;   // relative, Windows-safe
```

## Testing Strategy
- **File:** valid and invalid files (missing track, extra track, duplicate number, unknown field, empty title, control characters, over-long text, wrong disc numbers), Unicode round trip, a golden template.
- **Names:** Windows-forbidden characters, reserved names (`CON`, `NUL`, `COM1`), trailing dots and spaces, very long titles, identical titles, `AC/DC` style slashes, empty artist; the path never escapes `--out`.
- **Tags:** every field maps to the right comment; unset fields write nothing; the tags read back from a real FLAC (claxon, already a dev-dependency); `COMMENT` follows the log (no database, CTDB match, AccurateRip match, both) and never says verified or accurate.
- **CD-Text:** mapping from the parsed structure, missing titles, partial CD-Text.
- **Rip:** a fake-disc run with `--metadata` writes the template paths, the tags, the log block and validates; an existing target stops the run before any read; a bad metadata file stops it before any read.
- **Log:** the validator accepts each source and rejects inconsistent claims.

## Boundaries
- **Always:** validate the whole metadata file before the first sector; keep the user's text as typed; name the source of every tagged fact; keep the tags consistent with the rip log.
- **Ask first:** any network request (a later module's decision); new dependencies (this module needs none); changing the rip log schema after approval; changing existing file names for rips made without metadata.
- **Never:** write a tag the user did not supply or the disc did not carry; guess a title; call a track verified or accurate in a tag or a name; overwrite an existing file without `--overwrite`; let metadata text reach a command, a URL or a format string unescaped.

## Success Criteria
1. A valid metadata file gives the right Vorbis comments and Windows-safe template paths for every audio track, and an invalid one is refused with the reason before any sector is read.
2. CD-Text, when the disc has it, gives the same model; a disc without it is refused with a message that suggests the metadata file.
3. The FLAC `COMMENT` always matches the rip log's database state.
4. The rip log's `metadata` block validates; the validator rejects inconsistent claims.
5. Without `--metadata` or `--cd-text` the output is byte-for-byte what it is today except for the corrected `COMMENT`.
6. Lint, format and workspace tests pass; a hardware run tags and names a real track of a disc in the drive.

## Open Questions (need you)
1. **Order:** `metadata-core` first, then `cue-sheet` and `metadata-musicbrainz`, then `metadata-artwork`, each with its own spec. Acceptable?
2. **File format:** JSON for the metadata file (no new dependency; fine to edit, no comments) or TOML (friendlier to edit, one new dependency)? I recommend JSON.
3. **Layout:** with `--metadata`, the FLAC files go to `<out>/<Artist>/<Year> - <Album>/NN - Title.flac` (the PRD layout) while the PCM, logs and CTDB answers stay in `--out` as working files. Or put everything for the album in that folder? I recommend the first.
4. **`COMMENT` fix:** the current comment says "no database check made" even after a CTDB match. I propose to correct it in this module (the comment will state the real state). OK?
5. **Template:** a fixed default template plus `--layout flat` (today's `trackNN`) now, and a configurable template later if you want it. OK?
6. **For the later network modules (not needed now):** MusicBrainz asks every client to identify itself with a contact URL or e-mail address in the User-Agent. The tool must not use your e-mail address unless you say so. What contact should the User-Agent carry (a project URL, or an address you choose), and is the tool allowed to use the MusicBrainz service at all under your reading of its terms (free for non-commercial use)?
7. **Scope check:** anything to add or drop (for example ReplayGain, which the PRD does not ask for and I have left out)?

## Decisions and changes after approval (2026-11-04)
- **Approved as drafted** (user: "Approve as drafted"): Questions 1 to 5 and 7 as recommended: the order `metadata-core`, then `cue-sheet` and `metadata-musicbrainz`, then `metadata-artwork`; a JSON metadata file; the PRD folder layout for the FLAC files with PCM, logs and CTDB answers staying in `--out`; the `COMMENT` correction; a fixed template with `--layout flat`. Question 6 (the contact for the MusicBrainz User-Agent, and whether to use the service) is not needed by this module and stays open for the `metadata-musicbrainz` spec.
- **Built (2026-11-04), as specified, with these details:** `crates/metadata` (model, file parsing and checks, Windows-safe names, tags, CD-Text mapping, template) with no network and one dependency beyond the project's (`sha2`, `serde`, `serde_json`, `thiserror`, all already in use); `discovery metadata-template`, `metadata-check`; `rip --metadata`, `--cd-text`, `--layout flat`; rip log schema 1.5 with the `metadata` block; `RipLog::database_summary` and `flac_output::rip_tags` so the FLAC `COMMENT` follows the log (which also corrects the old "no database check made" for every FLAC file). Details the spec left open: optional strings that are present must not be empty; `disc` and `disc_total` must be given together; a `Disc N` folder only for `disc_total` above 1; `TRACKTOTAL` is the number of audio tracks in the file; a path above 240 characters is refused; `--layout` without metadata is a usage error; CD-Text is read once before the rip and handed in, so tests need no drive; a failed metadata resolution stops the run before any sector is read, as does an existing target or a too long path, for every track of `rip --all`.
- **Not demonstrated:** a disc that carries CD-Text; `rip --all` with metadata and a multi-disc album on hardware (unit and fake-disc tests only); very long paths on a real file system. See `docs/acceptance-metadata.md`. Closed 2026-11-05 at the owner's request. Two gaps are accepted, not demonstrated: CD-Text on a real disc (the owner's discs carry none, and no second CD drive/PC is available to try others) and a real multi-disc album (the owner has none; the `Disc N` layout was shown only through an edited album file on a real rip). They stay open as limits of the evidence, not as defects.
- **Tasks:** M1 model and file parsing; M2 Windows-safe names and the layout; M3 tags and the database-aware `COMMENT`; M4 CD-Text, `metadata-template`, `metadata-check`; M5 `rip --metadata/--cd-text/--layout` and log schema 1.5; M6 hardware run, docs, acceptance.
