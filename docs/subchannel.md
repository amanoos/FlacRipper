# The sub-channel scan

Spec: `SPEC-subchannel.md`. Nothing here uses the network, writes to the disc or needs administrator rights. It uses READ CD, the command that already reads audio, asking for the raw P-W sub-channel (96 bytes per sector).

## What it is for
Each CD sector carries a few bytes of "sub-channel" beside the audio. Its Q channel says which track and index the sector belongs to, and now and then the disc's catalogue number (MCN) or the ISRC of the track. From it the tool can find three things the table of contents cannot give:

- where each track's **pre-gap** starts (`INDEX 00` in a CUE sheet),
- each track's **ISRC**,
- the disc's **catalogue number**.

**Everything it reports is what the disc advertises**, read from frames whose CRC-16 passed and compared with no database. A disc may carry no ISRC, no catalogue number, or odd ones; the tool says so instead of guessing.

## Commands
```
discovery subchannel-probe --drive G:
discovery subchannel --drive G: [--out scan.json] [--overwrite]
discovery subchannel-check --scan scan.json
discovery rip ... --flac --subchannel scan.json [--cue]
discovery cue ... --subchannel scan.json
```
- `subchannel-probe` reads 16 sectors in the first audio track, each way the drive might return the sub-channel (sub-channel alone, or after the audio bytes), and says how many Q frames passed their CRC. It decides whether a scan is possible at all.
- `subchannel` scans the disc: about 40 reads and a few seconds. It prints a table (pre-gap start and length per track, ISRC, catalogue number) and, with `--out`, saves a **scan file**. An existing scan file is refused unless `--overwrite`, before anything is read.
- `subchannel-check` validates a saved scan and shows it. It reads the file only.
- `rip --subchannel` and `cue --subchannel` use a saved scan. The scan must be of the disc in the drive: if its track starts or lead-out differ it is refused **before any sector is read**. `rip --subchannel` needs `--flac`.

## How the scan decides
- **Pre-gap.** In a pre-gap the Q channel names the *upcoming* track with index 0. For each track the tool searches, by halving the range between the previous track's start and this track's start, for the first sector whose Q already says this track. That sector is where the pre-gap starts, found to the sector in about 15 reads. If no sector before the track's start says so there is none. For track 1 the stretch from sector 0 to its start is its index 0. If the frames around the boundary cannot be read, if the Q time disagrees with the sector that was read, or if the reads run out, the answer is **unknown with the reason**, never a guess.
- **ISRC.** Read from about 250 sectors in the middle of each track. It is used only if at least two frames agree, it is a well-formed ISRC (`CCOOOYYNNNNN`), and **no other track shows the same value**: an ISRC identifies one recording, so one value repeated on several tracks (some pressings carry a single ISRC for the whole disc) is marked unreliable for all of them and not used.
- **Catalogue number.** Collected from all the windows read (about one frame in a hundred carries it, more windows are read if none was seen). It is used only if it is 13 digits with a correct EAN-13 check digit and at least two frames agree; all zeros means the disc carries none.

## The scan file
JSON with its own `schema_version` ("1.0"), the tool, the drive, how the sub-channel was asked for, the disc's audio track starts and lead-out, and for each track the pre-gap (`none`, `starts` with the sector, or `unknown` with a reason) and ISRC (`absent`, `present` with the value and the number of agreeing frames, or `unreliable` with a reason), plus the catalogue number the same way. It is validated on reading: a value must be well-formed and backed by at least two frames, a pre-gap start must lie between the previous track's start and this track's, and unknown fields are an error.

## What it changes
- **FLAC files:** an `ISRC=` tag for a track whose scan value may be used. Nothing else about the audio or the tags changes.
- **CUE sheet** (`rip --all --cue`, `cue`): `CATALOG`, `ISRC` lines and, for a track that follows the previous audio track and has a pre-gap, `INDEX 00` in the layout EAC writes for one file per track: the track's `TRACK`, `TITLE`, `PERFORMER` and `INDEX 00` come at the end of the previous track's `FILE` section (the pre-gap audio is at the end of that file), then the track's own `FILE` and `INDEX 01 00:00:00`. The files themselves are cut exactly as before. See `docs/cue-sheet.md`.
- **Rip log:** schema 1.8 adds a `subchannel` block to the log of every track of a run with `--subchannel`; see `docs/rip-log-schema.md`.

## What it does not do
No ripping of the pre-gap or of hidden audio before track 1 (the sheet still says it was not ripped), no CD-TEXT from the sub-channel, no R-W data, no write command, no network, no comparison with MusicBrainz or any other database. A disc whose data track sits between audio tracks is scanned for its audio tracks only.
