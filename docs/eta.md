# How long a rip takes (`eta`)

Spec: `SPEC-eta.md`. Acceptance and the measurements behind it: `docs/acceptance-eta.md`.

## What you see
- **Before a rip:** under the Rip options, one sentence, for example "Expect about 17 min for a clean disc (based on this drive's last 3 rips). A scratched disc takes longer." It changes when you tick or untick the sub-channel scan, which adds a few seconds per track. With no history yet it says "typical speed; this drive has no history yet".
- **During a rip:** the overall percentage, then "Elapsed 4 min 12 s · about 8 min left · 7.9x". For the first part of a rip the figure is marked "estimating"; it then rests on what the drive is really doing, so a slow stretch (sectors being read again) raises the time left, as it should.
- **After a rip:** "Took 17 min 15 s."
- **On the command line:** `discovery eta --drive G:` prints the estimate with its parts (reading, encoding and the FLAC check, the scan) and its basis. It reads only the table of contents. `--no-scan` leaves the scan out.

## How it is worked out
- **The work** comes from the disc itself: the sector ranges of the audio tracks in its table of contents. A secure rip reads every sector at least twice (two passes), then encodes each track to FLAC, decodes it again and checks it, and optionally scans the sub-channel (about 2 seconds per track).
- **Reading is not at a constant speed.** A CD's spiral gets longer per turn towards the outside; this drive reads faster there. Measured on the HP DUD1N over three tracks of one disc: 390, 509 and 567 sectors per second. With the radius taken from the sector number (a spiral of constant pitch from 25 mm, reaching 58 mm at 333,000 sectors), the rate per millimetre of radius is the same for all three tracks to within 1% (about 12.0). So a drive's reading speed is one number, its rate per mm, and the time for a disc is the integral over the disc's own sector ranges. Where the audio sits on the disc matters, and a long disc is not in proportion to a short one.
- **Speeds come from the drive's own history**: the median of its last up to 5 clean rips (a rip counts only if every track came out `secure` first time, with no retries, and was not cancelled), per drive model and firmware, in `%APPDATA%\FlacRipper\history.json`. With none, typical figures are used, set a little below what the DUD1N measured so an unknown drive tends to finish early.
- **The live figure** starts from the estimate and hands over to what is observed over the first 10% of the work, using the speed of the last 30 seconds of reading (restarted at each change of pass, because the drive loses a few seconds seeking back to the start of the track).

## What the history file holds
Numbers and the drive's model name only: for each drive, up to 5 entries of `read_rate_per_mm`, `encode_bytes_per_sec` and `scan_seconds_per_track`. Nothing about any disc, file, title, path or contact. Delete the file to forget it. A damaged file is not silently replaced: the estimate falls back to the typical figures and says the history could not be used. `FLACRIPPER_HISTORY` points it somewhere else.

## What it cannot know
- **Sectors that need re-reading.** A scratched or dirty disc takes longer, possibly much longer. The estimate is for a clean disc and says so; the live figure corrects it as the reading goes.
- **A drive that reads at constant speed.** The shape above fits a drive that spins at constant angular speed, as the DUD1N does. A drive that reads at constant linear speed would fit it less well: its history calibrates the average, and the live figure corrects the rest.
- **Anything about the quality of the rip.** Time says nothing about it, and the estimate never changes what the rip reads or how statuses are decided.
