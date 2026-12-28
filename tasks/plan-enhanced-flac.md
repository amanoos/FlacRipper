# Implementation Plan: enhanced-flac

Source spec: `SPEC-enhanced-flac.md` (approved 2026-12-27, all five recommendations). Tasks: `tasks/todo-enhanced-flac.md`.

## Overview
Export a ripped disc folder as a processed copy: decode, gain and EQ, protect against clipping, dither, encode to 24 or 16-bit FLAC, check, and commit the whole folder at once. Command line first, then the window. The rip path keeps its behaviour.

## Architecture decisions
- **Thin path first.** A Reference export (no processing) works end to end from the command line before any filter exists. It proves the file handling, which is where the originals could be put at risk.
- **Two passes, streamed.** Pass 1 decodes the disc, runs the profile, and collects the peak, the PCM hashes and the source file hashes. Pass 2 repeats it with the headroom gain and dither, straight into the encoder. No intermediate PCM file, and no whole track of decoded audio in memory. Reference skips the DSP in both.
- **One chain for the disc.** `audio-dsp` has a `Chain` that takes blocks of interleaved stereo `f32` and keeps its state between calls. The renderer, not the chain, decides when to reset (start of disc, gap in track numbers).
- **Dither seed** comes from the disc's source PCM as one stream plus the configuration hash, so it is known only after pass 1. The generator is written in the project, so a library update cannot change the audio.
- **`flac-output` grows beside the rip path.** New functions read a file (format, tags, pictures, streamed samples) and write one at 16 or 24 bits. `encode_and_verify`, `decode_digest` and `decode_pcm` keep their signatures and their strict 16/44.1 check. As today, the encoder and the checking decoder are different libraries.
- **`enhance` does not know about drives or windows.** It takes a "should I stop?" callback and a progress callback, so it does not depend on `mmc-transport`. `app-core` connects them to `CancelToken` and `EventSink`.
- **Folder commit.** Tracks go to `<folder>.partial`; the source hashes are checked again; then the folder is renamed. A failed or cancelled run deletes its `.partial` folder. A leftover one from a crash is replaced only if it carries this tool's marker file, written first.
- **Separate messages for export.** New IPC requests `list_albums`, `list_sound_profiles`, `plan_export`, `start_export`, and events `export_progress`, `export_finished`, `export_stopped`, so the rip screen cannot mistake an export's end for its own. `cancel` and `open_folder` are reused. No protocol version change.
- **One job at a time.** Export uses the existing `JobRunner`; its refusal is reworded to fit either job.
- **Destination on the command line.** `--out` is the output folder that receives `Enhanced\`; without it, the output folder in the saved settings is used. An album under that folder keeps its relative path; one from elsewhere uses its own folder name.
- **"Last ripped" in the window** is the folder with the newest `disc-summary.json`. No new saved state and no `settings.json` change.

## Dependency graph
```
T1 flac-output read/write 24-bit ─┐
                                  ├─ T3 Reference export ─ T4 refusals, commit ─ T5 command line ─┐
T2 sound profiles ────────────────┘                                                               │
T6 biquad and chain ─ T7 peak, dither, quantise ──────────────── T8 processed export ◄────────────┘
                                                                        │
                                        T9 IPC ─ T10 Export screen ─ T11 docs and hand check
```
T6 and T7 touch only `audio-dsp`, so they can run beside T3 to T5.

## Checkpoints
After T2, T5, T8, T10 and T11: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`; from T10 also the frontend tests, lint and build. Review with the owner at B (Reference export on a real album) and C (first processed export, by ear).

## Risks
| Risk | Impact | Mitigation |
|---|---|---|
| A bug touches the original rip | High | Sources opened read-only; path refusals and before/after hashes in T3 and T4, before any DSP |
| The two FLAC libraries disagree on 24-bit files | High | Their APIs accept 24-bit, but no file has been tried; T1 does this first. Stop and report if it fails; a new library needs your approval |
| `Enhanced\`, `[id]` and `.partial` push a path over the program's length limit | Medium | Check every path, partial names included, before writing; refuse with a plain message. Test in T4 |
| Windows refuses the folder rename because a player or indexer has a file open | Medium | On overwrite, put the old folder back if the second rename fails; report which folder; test with an open file |
| Clicks at joins or results that depend on block size | Medium | Split-versus-continuous and random-block-size tests in T6 and T8 |
| Slower than 5 minutes for a 60-minute album | Low | Measure in T8 in a release build; optimise only if it misses |
| Warm and Detail do not sound good | Low | Listen at checkpoint C; they are data, so changing them is cheap |
