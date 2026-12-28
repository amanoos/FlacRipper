# Enhanced FLAC export

Makes a second, processed copy of a disc that was already ripped: a sound profile (gain and equaliser) is applied to every track and new FLAC files are written to a folder of their own. The ripped files are only read, never changed. "Enhanced" means processed, not better: the copy is no longer what is on the CD, and its tags say so.

It needs no drive and uses no network. Spec: `SPEC-enhanced-flac.md`.

## Use
In the window: **Export with a sound profile**. Choose the album (the last ripped one is chosen for you), the sound profile and the bits per sample; the window shows the folder it would make. **Export** starts it and **Cancel the export** stops it and leaves nothing behind. A rip and an export cannot run at the same time.

On the command line:
```
discovery.exe enhance --list-profiles
discovery.exe enhance --album "D:\Rips\Artist\1999 - Album" --profile warm
discovery.exe enhance --album "D:\Rips\Artist\1999 - Album" --profile warm --bits 16 --out E:\Other --overwrite
```
`--bits` is 24 unless you say 16. `--out` is the output folder that gets the `Enhanced` folder; without it, the output folder in the window's settings is used. Ctrl+C stops it cleanly. An album outside the output folder is placed under its own folder name alone, without the artist, so two different discs both named `Disc 1` would share a folder; the second one is then refused, and needs another `--out`.

## What you get
`<output folder>\Enhanced\<artist>\<album> [<profile id>]\`, with the file names of the original, its cover and CUE sheet, and `enhance.json`, the record of what was done: the profile, the peak, any attenuation, the dither, and hashes of the originals and of the new audio. Rip logs stay with the original.

- **24 bits / 44.1 kHz** keeps the precision of the processing. It adds no detail that was not on the CD. **16 bits / 44.1 kHz** is the CD's own format.
- **Tracks stay joined.** The disc is processed as one stream, so a gapless album stays gapless. If a track is missing, the tracks on either side of the gap are not treated as joined, and the export says so.
- **No clipping.** The processed disc is measured first. If its highest sample is above -1.0 dBFS, all tracks are lowered by one and the same amount, which keeps the balance between them; the result says by how much. Quiet audio is never turned up. Only sample values are measured, not the peaks a converter can make between them.
- **Repeatable.** The same audio and settings always give the same samples, on the command line and in the window.
- **Checked.** Every new file is decoded again, by another FLAC library than the one that wrote it, and compared with the audio that was made. The folder gets its final name only when everything is complete.

An earlier export is replaced only if you say so (`--overwrite`, or the question in the window), and only if the folder is an export of the same disc and holds nothing but that export's own files. A folder this program did not make is never replaced.

If the program is closed during an export, a folder ending in `.partial` stays behind. It is not a finished export; the next export of the same album and profile clears it, or you can delete it.

## Tags
All tags and pictures of the original are kept, except that `COMMENT` says this is a processed copy (the original comment moves to `DSP_SOURCE_COMMENT`), `ENCODER` names this program, and `REPLAYGAIN_*` tags are dropped because they describe the old audio. `DSP_` tags are added: `DSP_PROCESSED` (1, or 0 when the profile changes nothing), `DSP_PROFILE`, `DSP_PROFILE_ID`, `DSP_ENGINE_VERSION`, `DSP_CONFIG_HASH`, `DSP_SOURCE_SHA256`, `DSP_SOURCE_FORMAT`, `DSP_OUTPUT_FORMAT`, `DSP_EXPORT_DATE` and `DSP_RENDER_ID`. A file with `DSP_` tags is not exported again.

## Sound profiles
| id | What it does |
|---|---|
| `reference` | Nothing. At 16 bits the samples are those of the original |
| `warm` | Lowers everything by 3 dB, then a low shelf of +1 dB at 80 Hz, +0.5 dB around 250 Hz and a high shelf of +0.5 dB at 8000 Hz |
| `detail` | +1 dB around 3000 Hz and a high shelf of +1.5 dB at 9000 Hz |

When you compare one with the original, set both to the same loudness first: the louder of two always seems better, and `warm` is a little quieter.

### Your own
Put a `.json` file in the `sound-profiles` folder beside the program (make the folder if it is not there):
```json
{
  "schema_version": 1,
  "id": "less-bass",
  "name": "Less bass",
  "input_gain_db": 0,
  "eq": [
    { "type": "low_shelf", "frequency_hz": 100, "gain_db": -2.5, "q": 0.7 },
    { "type": "high_pass", "frequency_hz": 25, "q": 0.7 }
  ],
  "output_gain_db": 0
}
```
- `id` becomes part of the folder name: 1 to 40 of the characters a-z, 0-9 and `-`, and not one of the three above. `name` is what the lists show.
- `input_gain_db` is applied first, then the bands in the order of the file, then `output_gain_db`. Both are from -24 to 12.
- At most 10 bands. `type` is `peaking`, `low_shelf`, `high_shelf`, `low_pass`, `high_pass`, `notch` or `band_pass`. `frequency_hz` is from 20 to 20000, `gain_db` from -12 to 12, `q` from 0.1 to 10. The last four types have no gain: leave `gain_db` out.
- Every other key must be there, and no unknown one may be.

A file with a mistake is listed with the reason and cannot be used; it is never used in part.

## Limits of this version
Gain and equaliser only: no saturation, compressor, limiter or stereo effects, no other sample rates, no loudness or true-peak measurement, no playback, one album at a time.
