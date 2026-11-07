# The drive profile

The first time the program starts it builds a profile of the optical drives it can rip with and keeps it in `drives.json` beside the program (see `docs/desktop-ui.md`, "Portable layout"). It is shown in the window under "Your drives".

## What it is, and what it is not

A **record**, not a test. For each drive it holds what the drive reports about itself:

- identity from INQUIRY (vendor, product, firmware revision), which is also the drive's key, so a profile follows the drive model and firmware and not its drive letter (the letter last seen is kept for display);
- the CD capabilities and features it **advertises**: CD-DA read commands, C2 error pointers, stream accurate, CD-Text, and the disc types it lists. Every one is "advertised": the drive said so and nothing was demonstrated. `not reported` means the drive did not say;
- a verdict, `usable`, with every reason when it is "no": the drive could not be opened, did not answer INQUIRY, is not an optical drive, or says it does not support the CD-DA read commands;
- a **disc check**: `pending` until a disc has been in the drive, then `toc_read` (the table of contents was read; the number of audio tracks is recorded) or `failed`. It is done automatically the first time the window sees a disc in that drive;
- an optional **read offset** in samples that the person set (see below).

It does **not** hold the results of the heavy tests (does the cache hide errors, can the drive read into the lead-out, speed, C2 reliability). Those are `discovery report`'s job, they need a disc, and the profile says so by saying "advertised, not tested". It holds nothing about any disc, album, contact or person.

## When it is built and changed

- **First start** (no `drives.json`): every optical drive is probed read-only (INQUIRY, GET CONFIGURATION, MODE SENSE page 2A; no disc needed, nothing is written to the drive) and the profile is saved.
- **Later starts:** the file is read. A drive whose model and firmware are not in it is added; a drive whose letter changed keeps its profile and gets the new letter; a drive waiting for its disc check gets it if a disc is in it.
- **"Build the profile again"** probes every drive again. Each drive's offset and its finished disc check are kept; a drive that is not connected now keeps its old profile.
- A file that cannot be read or understood is shown as an error and is never silently replaced.

## The read offset

Under "Your drives" the person may enter, for a drive, the number of samples its audio is shifted by. It is applied when ripping with that drive (an empty field is the drive's native alignment, which is the default). It is **never called validated** unless a recorded measurement says so: whether it is validated is decided by the same rule the rip uses (`docs/offset-validation.md`), and the window shows which. The DUD1N's measured +6 is recorded for that unit only. Because that drive cannot read into the lead-out, the +6 cannot be applied to a disc's last track, and `rip` refuses rather than lose the end of the disc, so setting +6 on that drive makes the window's rip stop at the last track.

An offset typed here is only as good as its source; it is not checked against a database (no AccurateRip lookup is made, which needs AccurateRip's permission).

## File format (`drives.json`, schema 1.0)

```
{
  "schema_version": "1.0",
  "drives": [
    {
      "key": "hp HLDS | DVDROM DUD1N | MDM2",
      "vendor": "hp HLDS", "product": "DVDROM DUD1N", "revision": "MDM2",
      "last_letter": "G",
      "profiled_utc": "2026-11-07T04:07:33Z",
      "usable": true,
      "reasons": [],
      "advertised": { "cd_da_commands": true, "c2_pointers": true, "stream_accurate": true,
                      "cd_text": true, "profiles": ["DVD-ROM", "CD-ROM"] },
      "disc_check": { "status": "toc_read", "detail": "...", "checked_utc": "2026-11-07T04:07:34Z" },
      "offset": null
    }
  ]
}
```

The file is read strictly: an unknown key, a wrong type, a duplicate key, an unknown schema version, an unknown disc check status or an offset beyond 5880 samples either way is an error. It is written whole, through a temporary file. `FLACRIPPER_DRIVES=<file>` points it somewhere else (tests and hardware checks).

## What was and was not shown

See `docs/acceptance-desktop-ui.md`, "Drive profile".
