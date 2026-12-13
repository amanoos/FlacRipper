# The metadata file and the tagging commands

Spec: `SPEC-metadata.md` (module `metadata-core`). Nothing here uses the network.

## What it does
`rip --flac --metadata album.json` (or `--cd-text`) gives each FLAC file real tags and a predictable name. The audio is unchanged. Without either option nothing changes: `trackNN.flac` with `TRACKNUMBER`, `ENCODER` and `COMMENT` only.

## Making and checking the file
```
discovery metadata-template --drive G: [--cd-text] [--out album.json] [--overwrite]
discovery metadata-check --metadata album.json [--tracks 7] [--out DIR]
discovery rip --drive G: --all --flac --metadata album.json
discovery rip --drive G: --all --flac --cd-text
```
- `metadata-template` reads the disc's table of contents (and the CD-Text with `--cd-text`; some drives take several seconds for it) and writes a file with every audio track listed and the fields to fill in. It never replaces a file unless `--overwrite`. If the disc has no CD-Text it says so and writes an empty template.
- `metadata-check` validates the file the way `rip` will and shows, for every track, the file path it would get and the tags it would write. It reads a file only and needs no drive. `--tracks N` says the disc has audio tracks 1 to N; without it the tracks the file lists are taken as the disc.
- `--metadata` and `--cd-text` exclude each other. `--layout flat` keeps the plain `trackNN.flac` names (the tags are still written); `--layout` without metadata is refused.
- A bad file, a track without an entry, an existing target file or a path that is too long stops `rip` **before any sector is read**.

## The file
JSON, UTF-8, one object. Unknown fields are an error (a typo must not silently drop a tag).

```json
{
  "title": "His Definitive Greatest Hits",
  "artist": "B. B. King",
  "date": "1999-05-04",
  "genre": "Blues",
  "disc": 1,
  "disc_total": 2,
  "musicbrainz_release_id": null,
  "musicbrainz_release_group_id": null,
  "tracks": [
    { "number": 1, "title": "The Thrill Is Gone", "artist": null, "musicbrainz_recording_id": null },
    { "number": 2, "title": "Paying The Cost To Be The Boss", "artist": "B. B. King & Friends", "musicbrainz_recording_id": null }
  ]
}
```
- `title` and `artist` (the album artist) are required. A track without its own `artist` takes the album artist.
- `date` is a year (`1999`) or a date (`1999-05-04`). `genre` is optional.
- `disc` and `disc_total` go together (default 1 and 1); `disc` is at least 1 and not above `disc_total`.
- The MusicBrainz identifiers are optional UUIDs and are only written as tags; nothing looks them up.
- Every audio track of the disc has exactly one entry, with `number` and `title`; an entry for a data track or a track the disc does not have is refused.
- Text may not be empty, contain control characters (a newline or tab counts) or exceed 4096 bytes. Unicode is kept exactly as typed.

## The tags
`TITLE`, `ARTIST`, `ALBUM`, `ALBUMARTIST`, `TRACKNUMBER`, `TRACKTOTAL` (the number of audio tracks in the file), `DISCNUMBER`, `DISCTOTAL`, then `DATE`, `GENRE` and `MUSICBRAINZ_ALBUMID`, `MUSICBRAINZ_RELEASEGROUPID`, `MUSICBRAINZ_TRACKID` when set, then `ENCODER` and `COMMENT`.

`COMMENT` states how the audio was read, what the databases said and which offset was applied, taken from the rip log itself, for example:
`Secure read, rip status secure; CTDB matched (confidence 766); sample offset 6 applied by user request; validated for this drive by a recorded measurement (docs/offset-validation.md)`.
Without any database check it says `no database was consulted`. It never says verified or accurate. (Before this module the comment said "no database check made" even after a database match; that was wrong and is corrected for every FLAC file, with or without metadata.)

## The names
With metadata the FLAC files go to `<out>/<albumartist>/<year> - <album>/NN - <title>.flac`, with no year part when there is no date and a `Disc N` folder inside the album folder only when `disc_total` is above 1. The PCM files, rip logs and CTDB answers keep their `trackNN` names in `<out>` as working files. The log's `flac.file` is the path relative to `<out>`, with `/` between the parts.

Names are made valid for Windows and cannot leave their folder: the characters `< > : " / \ | ? *` and control characters become `_`; surrounding white space and trailing dots go; device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`) get a `_`; a part is cut at 80 characters (artist and album folders) or 100 (title); an empty result becomes `_`. The tags keep the text as typed. A full path may be at most 240 characters. When a track or `.cue` file name would pass that, the title in the file name is cut further until it fits (the track number stays; folder names, tags and the sheet's text are not changed). If the folders alone leave no room, the run is refused before any sector is read: use a shorter output folder. A target that already exists is refused unless `--overwrite`.

## The rip log
Schema 1.5 adds an optional `metadata` block: `source` (`file` or `cd-text`), `evidence` (`user_supplied` for a file, `advertised` for CD-Text: the disc says so, nobody checked), `file` and `file_sha256` (the file as given and the SHA-256 of its text; only for a file), `layout`, the album fields and this track's fields. See `docs/rip-log-schema.md`.

## What it does not do
This module itself looks nothing up. A file can come from a MusicBrainz lookup (`discovery musicbrainz-lookup`, see `docs/musicbrainz.md`), a CUE sheet can be written from it (`docs/cue-sheet.md`), and a cover picture can be fetched and stored in the FLAC files (`discovery cover-fetch`, `rip --cover`, see `docs/cover-art.md`). It never guesses a title: CD-Text with a missing title is refused and you are pointed to the template.
