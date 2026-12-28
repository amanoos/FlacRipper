# Task List: enhanced-flac

Spec: `SPEC-enhanced-flac.md`. Plan: `tasks/plan-enhanced-flac.md`. Tests first for T1 to T10. "SC" is the spec's success criterion.

- [x] **T1. Read tags, read and write 24-bit FLAC** (M, `flac-output/src/{lib,encode,verify}.rs`, new `read.rs` and `write.rs`, new `tests/hires.rs`; done 2026-12-27, the two libraries agree on 24-bit)
  - Acceptance: a 24-bit and a 16-bit file written by `flac-codec` decode in `rusty_flac` to the exact samples written, including full scale, noise and a last short block; every comment (repeated and unknown fields too) and every picture (type, description, bytes) is read back; samples are streamed in blocks; existing `flac-output` tests pass unedited.
  - Verify: `cargo test -p flac-output`.
  - Depends on: none. **Stop and report if the libraries disagree.**
- [x] **T2. Sound profiles** (done 2026-12-27; M, new crate `enhance`: `Cargo.toml`, `src/lib.rs`, `src/profile.rs`, `tests/profile.rs`)
  - Acceptance: Reference, Warm and Detail load with the spec's values; unknown keys, wrong types, out-of-range values, an 11th band and a built-in id are refused with the field named; a profile that changes nothing is recognised as neutral; the configuration hash ignores key order and spacing and changes with any value, bit depth or ceiling.
  - Verify: `cargo test -p enhance`.
  - Depends on: none.

**Checkpoint A**

- [x] **T3. Reference export of a disc folder** (done 2026-12-27; M, `enhance/src/{album,render,tags,manifest}.rs`, `tests/export.rs`)
  - Acceptance: 16-bit output PCM hashes equal the source (SC1) and 24-bit is the source times 256; frame counts, tags and pictures follow the spec, the cover file and CUE are copied (SC6); `enhance.json` is complete and holds no full path; source file hashes are the same before and after.
  - Verify: `cargo test -p enhance` on generated discs.
  - Depends on: T1, T2.
- [x] **T4. Refusals, cancel and folder commit** (done 2026-12-27; M, `enhance/src/{album,render}.rs`, new `commit.rs`, `tests/safety.rs`)
  - Acceptance: every refusal in the spec, and a path that is too long, is reported before anything is written, including a destination that reaches the source through a junction; cancel and an injected failure at each stage leave no final or partial folder and unchanged sources (SC7); overwrite replaces only a folder with this tool's manifest and puts the old one back if the swap fails; a gap in track numbers is accepted and reported.
  - Verify: `cargo test -p enhance`.
  - Depends on: T3.
- [x] **T5. `discovery enhance`** (done 2026-12-27; Reference export of a real 12-track album in 1 minute, originals unchanged; M, new `app-core/src/enhance_cmd.rs`, `events.rs`, `portable.rs`, `discovery-app/src/main.rs`, `tests/cli.rs`)
  - Acceptance: `--list-profiles` shows built-in and own profiles, and an invalid one with its error; `--album` with `--profile`, `--bits`, `--out` and `--overwrite` exports and prints what was done and where; Ctrl+C stops cleanly; a profile that needs processing is refused as "not available yet" until T8, never exported unprocessed.
  - Verify: `cargo test -p app-core -p discovery-app`; Reference export of one real album.
  - Depends on: T4.

**Checkpoint B: review with the owner (Reference export of a real album, originals unchanged)**

- [x] **T6. EQ and gain** (done 2026-12-27; M, new crate `audio-dsp`: `Cargo.toml`, `src/{lib,biquad,chain}.rs`, `tests/response.rs`)
  - Acceptance: all seven filter types match independently computed cookbook coefficients and a measured sine response within 0.1 dB (SC2); stable at every parameter limit; output does not depend on block size; channels do not leak into each other.
  - Verify: `cargo test -p audio-dsp`.
  - Depends on: none.
- [x] **T7. Peak, dither and quantising** (done 2026-12-27; S, `audio-dsp/src/{peak,dither}.rs`, `tests/dither.rs`)
  - Acceptance: TPDF noise has the expected mean, spread and range at 16 and 24 bits; a fixed seed gives a recorded fixed sequence; values past full scale are clamped and counted, never wrapped.
  - Verify: `cargo test -p audio-dsp`.
  - Depends on: T6.
- [x] **T8. Processed export** (done 2026-12-27; a 78-minute disc took 2 min 7 s; M, `enhance/src/{render,manifest,tags}.rs`, `app-core/src/enhance_cmd.rs`, `enhance/tests/processed.rs`)
  - Acceptance: a disc split into tracks equals the same audio in one piece, and state resets at a gap (SC3); a boost on full-scale audio stays under the ceiling with one gain for all tracks, reported and recorded (SC4); two runs give identical PCM, also after retagging a source (SC5); neutral profiles still behave as Reference.
  - Verify: `cargo test --workspace`; time a real album of about 60 minutes in a release build (SC8).
  - Depends on: T5, T7.

**Checkpoint C: review with the owner (listen to Warm and Detail against the original, adjust the presets): done 2026-12-28, both kept as they are**

- [x] **T9. IPC for export** (done 2026-12-27; M, `app-core/src/{ipc,jobs}.rs`, new `album_list.rs`, `docs/ipc-protocol.md`)
  - Acceptance: albums are listed by id, newest rip first, without `Enhanced\`, `.partial` folders or files with `DSP_` tags; unknown ids, unknown keys and bad values are refused, and no request carries a path; export and rip refuse to run together with wording that fits both; events arrive in order and end in exactly one `export_finished` or `export_stopped`; the PCM matches the command line's (SC9).
  - Verify: `cargo test -p app-core`.
  - Depends on: T8.
- [x] **T10. Export screen** (done 2026-12-27; M, new `frontend/src/screens/export.ts`, `app.ts`, `bridge.ts`, `styles.css`, new `tests/export.test.ts`)
  - Acceptance: choose album, sound profile and bit depth, see the destination, export, watch per-track progress, cancel, and see files, attenuation, gaps or the error; replacing an earlier export needs a confirmation; empty list and invalid profile are explained; works by keyboard; a 24-bit choice says it adds no detail from the CD.
  - Verify: `npm --prefix frontend test`, `run lint`, `run build`; screenshots of each state against a mock bridge.
  - Depends on: T9.

**Checkpoint D**

- [x] **T11. Docs and hand check** (done 2026-12-27, listening by the owner 2026-12-28, see Checkpoint C; M, new `docs/enhanced-flac.md`, new `docs/acceptance-enhanced-flac.md`, `README.md`, `desktop/package/README.txt`, `SPEC.md`)
  - Acceptance: profile format, output layout, tags and limits documented; a real album exported from the window with Reference and Warm, played in a normal player, originals' hashes unchanged, results and timing recorded; `Cargo.lock` shows no new third-party crate (SC10); spec marked implemented and added to the module map.
  - Verify: full checks plus the hand check.
  - Depends on: T10.

**Checkpoint E: done**
