# The CUE sheet

Spec: `SPEC-cue-sheet.md`. Nothing here uses the network.

## What it is
A text file that describes the disc's track layout for the FLAC files this tool made, so players and tools such as CUETools can treat the files as the disc. It lists only what the tool knows. It is not a quality statement: nothing in it says the rip is verified or accurate.

## Making it
```
discovery rip --drive G: --all --flac --metadata album.json --cue
discovery cue --drive G: --metadata album.json --out DIR [--layout flat] [--overwrite]
```
- `--cue` works with `--all` (a sheet describes the whole disc) and needs `--flac` and either `--metadata` or `--cd-text`; otherwise the run is refused before any sector is read. An existing sheet also stops the run before any read, unless `--overwrite`.
- The sheet is written after the last track, and only if every audio track was ripped, finished and its FLAC file passed the decode-back check. A cancelled or partial run writes none and says so.
- `discovery cue` writes the sheet for FLAC files that already exist in `DIR` (it reads the table of contents only). It checks that every file the sheet names is there and names the missing ones instead of writing a sheet that would mislead.

## Where it goes
Beside the FLAC files: `<out>/<Artist>/<Year> - <Album>/<Album>.cue` with the album layout (inside the `Disc N` folder of a multi-disc album), `<out>/disc.cue` with `--layout flat`. The name is made Windows-safe like the folders.

## What is in it
```
REM GENRE "Blues"
REM DATE 1999-05-04
REM DISCID 4F0DED07
REM COMMENT "discovery 0.1.0"
REM No INDEX 00, ISRC or CATALOG lines: this tool does not read the sub-channel.
REM Hidden audio before track 1, 33 sectors (00:00:33), was not ripped.
REM Data track(s) not ripped: 3.
PERFORMER "B. B. King"
TITLE "His Definitive Greatest Hits"
FILE "01 - The Thrill Is Gone.flac" WAVE
  TRACK 01 AUDIO
    TITLE "The Thrill Is Gone"
    PERFORMER "B. B. King"
    INDEX 01 00:00:00
```
- `REM GENRE`, `REM DATE`, `REM DISCNUMBER` and `REM TOTALDISCS` (the last two only for an album of more than one disc) come from the metadata; `REM DISCID` is the CDDB disc ID computed from the table of contents.
- One `FILE` per track, `WAVE` as players expect even for FLAC, named relative to the sheet; `TRACK NN AUDIO`; `TITLE`; `PERFORMER` (the track's artist, which defaults to the album artist); `FLAGS PRE` when the table of contents says the track has pre-emphasis; `INDEX 01 00:00:00`.
- A comment says when track 1 starts after sector 0 (that audio is not ripped) and which data tracks were not ripped.
- Times are `MM:SS:FF`, 75 frames to the second. The file is UTF-8 without a byte-order mark, with Windows line ends. A double quote in a title becomes a single quote (the format has no escape); the tags in the FLAC files keep the original text.

## What it never has
**`INDEX 00`, `ISRC`, `CATALOG`.** The table of contents holds only where each track's index 01 starts. The pre-gap positions (index 00), the ISRC of each track and the disc's catalogue number come from the sub-channel, which this tool does not read; the sheet says so instead of guessing. Each track is read from its own start to the next track's start, so a pre-gap's audio is at the end of the previous track (gaps appended to the previous track). Reading the sub-channel would be a new capability with its own spec.

## The rip log
Schema 1.6 adds an optional `cue` block to the last track's log of the run: `file` (the sheet relative to `--out`, `/` between the parts), `sha256`, `tracks`, `index_00`, `isrc` and `catalog` (all false) and a `note`. See `docs/rip-log-schema.md`.
