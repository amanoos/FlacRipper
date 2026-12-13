# The CUE sheet

Spec: `SPEC-cue-sheet.md`. Nothing here uses the network.

## What it is
A text file that describes the disc's track layout for the FLAC files this tool made, so players and tools such as CUETools can treat the files as the disc. It lists only what the tool knows. It is not a quality statement: nothing in it says the rip is verified or accurate.

## Making it
```
discovery rip --drive G: --all --flac --metadata album.json --cue
discovery cue --drive G: --metadata album.json --out DIR [--layout flat] [--overwrite] [--subchannel scan.json]
```
- `--cue` works with `--all` (a sheet describes the whole disc) and needs `--flac` and either `--metadata` or `--cd-text`; otherwise the run is refused before any sector is read. An existing sheet also stops the run before any read, unless `--overwrite`.
- The sheet is written after the last track, and only if every audio track was ripped, finished and its FLAC file passed the decode-back check. A cancelled or partial run writes none and says so.
- `discovery cue` writes the sheet for FLAC files that already exist in `DIR` (it reads the table of contents only). It checks that every file the sheet names is there and names the missing ones instead of writing a sheet that would mislead.

## Where it goes
Beside the FLAC files: `<out>/<Artist>/<Year> - <Album>/<Album>.cue` with the album layout (inside the `Disc N` folder of a multi-disc album), `<out>/disc.cue` with `--layout flat`. The name is made Windows-safe like the folders, and cut if the full path would pass 240 characters.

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

## `ISRC`, `CATALOG` and the pre-gaps: only from a scan
The table of contents holds only where each track's index 01 starts, so by default the sheet has no `INDEX 00`, `ISRC` or `CATALOG` line and says so. With `--subchannel scan.json` (a scan made by `discovery subchannel`, see `docs/subchannel.md`) the sheet gets `ISRC` and `CATALOG` lines and the pre-gaps from what the disc advertises in its Q sub-channel (CRC-checked, compared with no database), and its comment says that instead:

```
REM ISRC, CATALOG and PREGAP lines are what the disc advertises in its Q sub-channel, CRC-checked and not compared with any database.
CATALOG 0028941381828
...
FILE "01 - ....flac" WAVE
  TRACK 01 AUDIO
    ...
    INDEX 01 00:00:00
FILE "02 - ....flac" WAVE
  TRACK 02 AUDIO
    ...
    REM PREGAP 26:31:32 into the previous file (INDEX 00 is not written: foobar2000 rejects it)
    INDEX 01 00:00:00
```
- **The pre-gap is a comment by default.** The pre-gap audio is at the end of the previous track's file (each file runs from its track's index 01 to the next track's index 01, as always). The way to write that in a sheet, as EAC and CUETools do for one file per track, is an `INDEX 00` placed under the previous track's `FILE`; **foobar2000 rejects such a sheet** ("Error parsing cuesheet: invalid index list", tested here with our sheet and with the lines of an EAC sheet; the same failure is reported against CUETools, <https://github.com/gchudov/cuetools.net/issues/179>). So by default every `FILE` comes before its `TRACK`, there is no `INDEX 00`, and the pre-gap is a `REM PREGAP mm:ss:ff` line inside the track: the time counted from the start of the previous file. Track 1's pre-gap is not in any file and has no line (the hidden-audio comment stays).
- **`discovery cue --subchannel scan.json --eac-index00`** writes the EAC layout instead, for a program that accepts it: the track's `TRACK`, `TITLE`, `PERFORMER` and `INDEX 00 mm:ss:ff` follow the previous track's `INDEX 01`, and the track's own `FILE` and `INDEX 01 00:00:00` come after. Not available for `rip --cue` (run `cue` afterwards with `--overwrite`). Not opened in any program here: foobar2000 refuses it, and CUETools did not start on this machine (decoder error).
- A track whose pre-gap the scan could not find, an ISRC the scan could not use, or a disc with no catalogue number gets no such line.

## The rip log
Schema 1.6 adds an optional `cue` block to the last track's log of the run: `file` (the sheet relative to `--out`, `/` between the parts), `sha256`, `tracks`, `index_00`, `isrc` and `catalog` (true only with a sub-channel scan, see `docs/subchannel.md`) and a `note`. See `docs/rip-log-schema.md`.
