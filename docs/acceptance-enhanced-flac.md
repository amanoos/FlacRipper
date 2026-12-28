# Acceptance: enhanced FLAC export

Spec: `SPEC-enhanced-flac.md`. Checked 2026-12-27 on the owner's Windows 11 PC, release build unless a test is named. The real albums came from the owner's own rips and were only read.

## Success criteria
| # | Criterion | Result |
|---|---|---|
| 1 | Reference at 16 bits equals the source | Pass: `enhance/tests/export.rs` compares the PCM hash of every track |
| 2 | EQ within 0.1 dB of theory | Pass: `audio-dsp/tests/response.rs` plays sines through all seven filter types and compares them with the analogue prototypes, computed apart from the filter's own formulas |
| 3 | A disc in tracks equals the same audio in one piece | Pass: `enhance/tests/processed.rs`, both bit depths, Warm and Detail. The test fails when the filters are reset between tracks, and the gap test fails when they never are |
| 4 | A boost on full-scale audio stays under -1.0 dBFS, by one reported gain | Pass: same file; the balance between a loud and a quiet track is kept |
| 5 | The same input and settings give the same PCM | Pass: same file, also after retagging a source and renaming the profile |
| 6 | Cover, tags, track count and lengths survive | Pass: `enhance/tests/export.rs`; title, album and 24-bit format of a real export read back by Windows |
| 7 | Sources unchanged after success, cancel and failure; nothing left after cancel or failure | Pass, except that a program closed in the middle leaves its `.partial` folder (below): `enhance/tests/safety.rs` stops the export at every point where it can be stopped; SHA-256 of every file in two real album folders, and in the copy of one used for the window, the same before and after |
| 8 | A 60-minute album in under 5 minutes | Pass: a 78-minute, 20-track disc with Detail at 24 bits took 2 min 7 s |
| 9 | Command line and window give identical PCM | Pass: `app-core/src/ipc.rs`, an export through the window's messages against the same export called directly |
| 10 | All checks pass, no new third-party dependency | Pass: `cargo test --workspace`, clippy, fmt, and the page's tests, lint and build. `Cargo.lock` gained only `audio-dsp` and `enhance`, which are this project's own |

## In the real window
`flacripper.exe` in a folder of its own with a copy of a real album (12 tracks, 46 minutes, no disc in the drive), operated through the web view's debugging port:

| Check | Result |
|---|---|
| The album is found and chosen, the folder is shown | Pass |
| Cancel while writing | Pass: "The export was cancelled", no folder left |
| Reference, 24 bits | Pass: 1 min 5 s, "The profile changes nothing" |
| Warm, 24 bits | Pass: 1 min 16 s, peak -2.1 dBFS, no attenuation needed, no clipped sample |
| Exporting the same again | Pass: asks before replacing |
| Album folder after all of this | Every file has the SHA-256 it had before |
| Keyboard only: Tab to the profile, arrow key, Tab to Export, Enter, Enter on Cancel | Pass: the focus goes to Cancel when the export starts and to the result when it ends |
| One damaged byte in a source file | Pass: "The export stopped", naming the file and the CRC error; no folder made |
| Closing the window while an export writes | The unfinished `<album> [warm].partial` folder stays; the next export of the same album and profile cleared it and finished normally |
| Every state of the screen, looked at in screenshots | Pass: ready, running, done, cancelled and failed in the real window; replace, no albums, unusable profile and refused album in Edge with a mock engine |

## In other programs
- **VLC** decoded a processed 24-bit track to exactly the samples `enhance.json` records (SHA-256 equal). It shares no code with the two libraries used here.
- **Windows' own FLAC decoder** opened and played two processed tracks (muted) with the right lengths and no error.

## Not demonstrated, and known gaps
- **Listening was one person's judgement.** The owner listened to Warm and Detail on 2026-12-28 and kept both as they are (Checkpoint C); how they compared was not recorded. A later change to them changes the audio of later exports, and the configuration hash with it.
- A program that is killed or closed during an export cannot clean up: its `.partial` folder stays until the next export to the same place. It is never taken for a finished one.
- The screen was not tried with a screen reader.
- Peaks between samples (true peak) are not measured; a converter can go slightly above the -1.0 dBFS ceiling.
- Rip and export refusing each other is tested with a stand-in for the rip, not with a real disc being read.
- A full disk or a drive that disappears during an export was not tried, and no test makes a write fail. What the tests do make happen: a damaged source, a source or cover that changes or vanishes between the passes, the destination taken by someone else, and a panic inside the program; each leaves no new folder.
