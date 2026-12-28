# Spec: Enhanced FLAC export, V1

Status: approved 2026-12-27, including the recommendation on each of the five questions below; implemented 2026-12-27 (`docs/acceptance-enhanced-flac.md`). The owner listened to Warm and Detail and kept both as they are (2026-12-28)

Source: "Product Requirements & Technical Specifications: Rust-Based CD Ripping & Audiophile DSP Application", v1.0, 2026-12-27 (called "the PRD" below; section and FR numbers are its own). This spec covers only its Workflow C (§4.4, §11) and the parts of §9, §13 and §17 that workflow needs. It extends the existing ripper; where the PRD and the existing code disagree, this spec says which wins.

## Objective
Make a second, processed copy of an album that FlacRipper has already ripped: apply a chosen DSP profile (gain and parametric EQ) and write new FLAC files to a separate folder. The ripped files are never changed.

The user is the person who ripped the CD and wants a version tuned to their own taste or equipment, while keeping the original.

Success looks like: pick an album, pick a profile, press Export (or run one command), and get a folder of FLAC files with the same names, tags and cover, each one decoded back and checked, with a record of exactly what was done to it. The original folder is byte-identical to before.

"Enhanced" means processed, not better. A 24-bit export keeps the precision of the processing; it adds no detail that was not on the CD. No file, screen or message calls the result accurate, verified or higher resolution.

## Decisions already made (2026-12-27)
1. V1 effects are **gain and parametric EQ** only, plus clipping protection.
2. Available from the **command line and the window**.

## Assumptions
1. Input is one disc's folder (a multi-disc set has a `Disc N` folder per disc) of FlacRipper's FLAC files: 16-bit, 44.1 kHz, stereo. Anything else is refused. Files from other rippers that match the format are accepted by the command line but not tested in V1.
2. Output keeps 44.1 kHz. No resampling in V1.
3. The unit of export is the **whole disc folder**, so that track balance and track joins stay right. Each disc of a set is exported on its own.
4. No new third-party dependencies: `rusty_flac` decodes, `flac-codec` encodes, `serde_json` and `sha2` are already used. Filters and dither are written in the project.
5. The PRD's Topcoat, Tokio, CPAL, Symphonia, TOML and `cd-audiophile/` layout do not apply. The existing `wry` window, threads and `crates/` layout are kept.
6. Export reads only files. It needs no drive and sends nothing over the network.

## Module map and build order

| Module id | Responsibility | Depends on |
|---|---|---|
| `audio-dsp` (new crate) | Gain, biquad EQ, peak measurement, dither and quantising. Pure computation: no files, no UI | none |
| `flac-output` (extended) | Read 16-bit FLAC with its tags and pictures; write and check 16 or 24-bit FLAC | none |
| `enhance` (new crate) | Profiles, album selection, two-pass render, tags, manifest, safe folder commit | audio-dsp, flac-output |
| `app-core` / `discovery-app` | `discovery enhance` command, progress events, cancel | enhance |
| `desktop-ui` | Export screen and IPC messages | app-core |

Build order: (`audio-dsp` and `flac-output`) then `enhance` then command line then window.

## Behaviour

### Profiles
JSON, one file per profile, read strictly (unknown keys, wrong types and out-of-range values are errors).

```json
{
  "schema_version": 1,
  "id": "warm",
  "name": "Warm",
  "input_gain_db": -3.0,
  "eq": [
    { "type": "low_shelf",  "frequency_hz": 80.0,   "gain_db": 1.0, "q": 0.7 },
    { "type": "peaking",    "frequency_hz": 250.0,  "gain_db": 0.5, "q": 1.0 },
    { "type": "high_shelf", "frequency_hz": 8000.0, "gain_db": 0.5, "q": 0.7 }
  ],
  "output_gain_db": 0.0
}
```

- Filter types (PRD §9.2): `peaking`, `low_shelf`, `high_shelf`, `low_pass`, `high_pass`, `notch`, `band_pass`, using the RBJ Audio EQ Cookbook equations. The last four have no gain: `gain_db` is left out, and a value other than 0 is refused.
- Limits: at most 10 bands; frequency 20 to 20000 Hz; band gain -12 to +12 dB; Q 0.1 to 10; input and output gain -24 to +12 dB.
- Built in: **Reference** (no processing), **Warm** (above: the EQ and input gain of the PRD's Appendix A, without its saturation and limiter) and **Detail** (peaking 3000 Hz +1.0 dB Q 0.8; high shelf 9000 Hz +1.5 dB Q 0.7). The owner listened to the last two and kept these values (2026-12-28).
- A profile that changes nothing (no band with gain or filtering, 0 dB gains) behaves exactly like Reference. They are called *sound profiles* in the program, because it already has drive profiles.
- Your own profiles go in `sound-profiles\` beside the program. An invalid one is listed with its error, never silently skipped. A file cannot take a built-in id.

### Signal path
Decode, 32-bit float samples, input gain, EQ bands in file order (64-bit coefficients and state), output gain, headroom gain, dither, quantise, encode.

- **Track joins.** Tracks are processed in track number order; filter and dither state carry from one track into the next, so gapless albums get no click. The filters are reset (changed while building: the dither runs on, so that it stays one stream) at the start of the disc and at a gap in the track numbers (a track the rip gave up on); the gap is reported and the rest is exported.
- **Length.** Every output track has exactly as many sample frames as its source.
- **Clipping protection.** A first pass renders the whole album and measures the highest sample peak. If it is above -1.0 dBFS, one attenuation is applied to **all** tracks so it lands on -1.0 dBFS; it is reported and recorded. It never turns audio up. The ceiling is applied before dither, so the written samples may pass it by up to 2 steps of the output depth. This limits sample peaks only; peaks between samples (true peak) are not measured in V1.
- **Dither.** TPDF at the output bit depth whenever samples were changed. The random seed is derived from the SHA-256 of the disc's source PCM taken as one continuous stream and the configuration hash (the profile's processing, bit depth, ceiling and dither; not its id or name). The same audio and settings therefore give the same PCM, however the audio is split into tracks and whatever its tags say.
- **Reference.** No gain, no filters, no attenuation, no dither. 16-bit output has samples identical to the source; 24-bit output is the same values scaled by 256.

### Output
- Formats: **24-bit / 44.1 kHz** (default) or 16-bit / 44.1 kHz.
- Folder: `<output folder>\Enhanced\<album path> [<profile id>]`, with the source's file names.
- Cover image files and the CUE sheet are copied (the sheet describes the disc layout and holds no rip status, and names and lengths are unchanged). Rip logs stay with the original.
- Everything is written into `<folder>.partial` and renamed only when every track has been encoded, decoded back and matched against the rendered PCM, and the manifest is written. A cancelled or failed export never leaves the final folder.
- An existing destination is refused unless overwrite is chosen, and only a folder holding this tool's manifest is ever replaced. Added while building: it must also be of the same disc (equal lengths for every track number both have) and hold no file the export did not put there (files Windows makes by itself do not count), so that neither another disc's export nor a person's own files are ever deleted. To replace: the old one is moved aside, the new one renamed into place, then the old one deleted.
- Refused: a destination equal to, inside or containing the source (compared after resolving the real paths); a source already carrying `DSP_` tags; a file without a track number, or two with the same one.

### Tags and record
All tags and embedded pictures are kept, unknown ones included, except:
- `COMMENT` is replaced by a sentence saying this is a processed copy and naming the profile; the original goes to `DSP_SOURCE_COMMENT`, so the rip status is not lost and not claimed for the new audio.
- `ENCODER` is the tool and version.
- `REPLAYGAIN_*` tags are removed, because they describe the old audio.

Added (PRD §13.2): `DSP_PROCESSED` (`0` for Reference), `DSP_PROFILE`, `DSP_PROFILE_ID`, `DSP_ENGINE_VERSION`, `DSP_CONFIG_HASH` (profile, bit depth, ceiling and dither), `DSP_SOURCE_SHA256`, `DSP_SOURCE_FORMAT`, `DSP_OUTPUT_FORMAT`, `DSP_EXPORT_DATE` (UTC), `DSP_RENDER_ID`.

`enhance.json` in the output folder holds the frozen profile, the headroom attenuation, peak levels, engine version, and per track the source file hash and PCM hashes. It uses file names only, no full paths.

### Window
A new **Export** screen: a list of disc folders found under the output folder (the last ripped one preselected; `Enhanced\`, `.partial` folders and files with `DSP_` tags are left out), the profile, the bit depth, the destination shown as text, Export and Cancel, per-track progress, and a result that lists the files, any attenuation and any error. The page sends album ids, never paths. A rip and an export cannot run at the same time.

## Tech Stack
Stable Rust (edition 2021), Windows 10/11 x64, `flac-codec` 1.3.3, `rusty_flac` 0.2.2, `serde`/`serde_json`, `sha2`, `thiserror`; window: `wry`/`tao` and TypeScript built with esbuild, tested with Vitest.

## Commands
```
Build:   npm --prefix frontend run build
         cargo build --release -p desktop -p discovery-app
Test:    cargo test --workspace
         npm --prefix frontend test
Lint:    cargo clippy --workspace --all-targets -- -D warnings
         cargo fmt --all --check
         npm --prefix frontend run lint
Run:     discovery enhance --list-profiles
         discovery enhance --album <folder> --profile <id> [--bits 16|24] [--out <folder>] [--overwrite]
```

## Project Structure
```
crates/audio-dsp/src/{lib,biquad,chain,peak,dither}.rs
crates/enhance/src/{lib,profile,album,render,tags,manifest}.rs
crates/flac-output/src/            generalised encode and decode paths
crates/app-core/src/enhance_cmd.rs new command; events and ipc extended
crates/discovery-app/src/main.rs   `enhance` subcommand
frontend/src/screens/              Export screen
docs/enhanced-flac.md, docs/acceptance-enhanced-flac.md, docs/ipc-protocol.md (updated)
```

## Code Style
As in the other crates: small pure functions, typed errors with `thiserror`, no `unsafe`, names that carry units.

```rust
/// One second-order section, transposed direct form II. State is per channel.
pub struct Biquad {
    coefficients: Coefficients,
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn process(&mut self, samples: &mut [f32]) {
        let c = self.coefficients;
        for sample in samples {
            let x = f64::from(*sample);
            let y = c.b0 * x + self.z1;
            self.z1 = c.b1 * x - c.a1 * y + self.z2;
            self.z2 = c.b2 * x - c.a2 * y;
            *sample = y as f32;
        }
    }
}
```

## Testing Strategy
Tests first. Audio fixtures are generated in code (impulses, sines, noise, full-scale square waves); no copyrighted material.
- **`audio-dsp`:** each filter type against reference coefficients and measured sine response within 0.1 dB; stability at the parameter limits; block size does not change the result; dither statistics and quantiser edges.
- **`flac-output`:** 16 and 24-bit round trips, tags and pictures read back; all existing rip-path tests pass unchanged.
- **`enhance`:** Reference identity; split-across-tracks equals one continuous render; headroom attenuation; determinism of PCM; strict profile parsing; every refusal above; cancel and injected failures leave no final folder; source hashes unchanged.
- **App and window:** event order, cancel, rejected IPC messages; screen states against a mock bridge.
- **By hand:** export one real album both ways, play it, compare by ear, and record it in the acceptance doc. Sound quality is not inferred from tests.

## Boundaries
- **Always:** open sources read-only; decode back and compare before keeping output; record every change made to the audio.
- **Ask first:** any new dependency; any change to the rip's behaviour, log schema or `settings.json`; any further effect.
- **Never:** write into, rename or delete anything in a source folder; change audio in the rip path; use the network; call the output accurate, verified or higher resolution.

## Success Criteria
1. A Reference 16-bit export has PCM SHA-256 equal to the source for every track.
2. EQ response matches the cookbook values within 0.1 dB at the test frequencies.
3. Audio split across two tracks and exported gives sample-identical output to the same audio rendered in one piece.
4. A boosting profile on a full-scale signal produces no sample above -1.0 dBFS (plus at most 2 output steps of dither) and reports the attenuation.
5. Two exports with the same input and settings give identical PCM.
6. Cover, tags and track count survive; output tracks have the source frame counts.
7. After success, cancel and failure, every source file hash is unchanged, and no final folder exists after cancel or failure.
8. A 60-minute album exports in under 5 minutes (release build, this PC). Proposed target.
9. Command line and window give identical PCM for the same choices.
10. Tests, clippy, fmt and frontend checks pass; no new third-party dependency.

## Out of Scope (Deferred)
- Saturation, stereo width, compressor, limiter, oversampling (PRD M6), and so the Warm Analog saturation, Wide Soundstage and Dynamic/Punchy profiles.
- Real-time playback and A/B comparison (PRD §10, FR-011 to FR-013).
- Loudness, true peak, spectrum analysis and ReplayGain (FR-008, §9.6).
- 48 and 96 kHz output, which needs a resampler.
- An EQ editor in the window; profiles are edited as files.
- Single tracks or several albums in one go.
- De-emphasis of pre-emphasised discs.

## Open Questions (all settled 2026-12-27 as recommended)
1. **Default bit depth:** 24-bit (recommended, keeps the processing precision) or 16-bit?
2. **Profile format:** JSON (recommended, no new dependency) instead of the PRD's TOML?
3. **Destination:** an `Enhanced` folder under the output folder (recommended)?
4. **Clipping ceiling:** -1.0 dBFS, one gain for the whole album (recommended)?
5. **Built-in profiles:** are Reference, Warm and Detail enough to start?
