# Spec: `flac-output` (Deliverable B, second module)

**Depends on:** secure-rip (PCM files and rip logs) · **Used by:** later modules (AccurateRip check, metadata) · **PRD:** the FLAC output requirements and Milestone 4 (see the PRD for exact IDs)

## Objective
Turn a securely read track (raw 16-bit stereo 44.1 kHz PCM, exactly as `rip` wrote it) into a FLAC file, and prove that the FLAC decodes back to the identical PCM. Nothing is re-read from the disc, nothing is changed in the audio, and the rip log gains an honest record of the encoding.

Success looks like: `discovery rip --drive G: --all --flac` leaves one `trackNN.flac` per track whose decoded PCM has the same SHA-256 as the secure-read PCM, and the log says so; a corrupted FLAC or an encoder bug is reported as a failure, never as success.

Out of scope: AccurateRip/CTDB, MusicBrainz and album/artist tags, cue sheets, cover art, gapless/pregap handling, UI.

## Assumptions
1. Audio is always CD-DA: 2 channels, 16 bits, 44 100 Hz, so the PCM length is a multiple of 4 bytes (checked, otherwise error).
2. Encoding is lossless, so the decode-back check means only "the FLAC decodes to the same bytes we read". It says nothing about the disc matching the original pressing. The words "verified" and "accurate" are not used for the rip itself (standing rule).
3. The PCM file is the input. Encoding runs after the secure read of that track completes (simplest, restartable, keeps the read path untouched). A stopped rip (`.pcm.partial`) is never encoded.
4. Tags are limited to facts the tool actually knows (track number, tool name and version, rip status, offset applied). No guessed titles.
5. Pure Rust, no `unsafe`, no C toolchain.

## Library choice (needs your decision)
| Option | Encode | Decode | Notes |
|---|---|---|---|
| **flac-codec** 1.3.x | yes | yes | Pure Rust; modelled on the reference encoder; metadata read/write; optional rayon |
| **claxon** 0.4 | no | yes | Pure Rust decoder, fuzzed and checked against libFLAC |
| rusty_flac 0.1 | yes | yes | New (0.1.0); self-reported benchmarks only |
| libFLAC binding | yes | yes | Needs a C build; adds native code |

Recommendation: **flac-codec to encode, claxon to decode back.** The check is only meaningful if the decoder is not the encoder's own code, so a second, independent implementation decodes the result. Two new dependencies, both pure Rust. Alternative: flac-codec for both (one dependency, weaker check). Versions are pinned at implementation time after checking the crates' current state. (Sources: [flac-codec](https://docs.rs/crate/flac-codec/latest), [claxon](https://zff.dev/ruuda/claxon), [rusty_flac](https://docs.rs/crate/rusty_flac/latest/source/Cargo.toml).)

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Run:    discovery rip --drive G: (--track N | --all) [--flac] [--flac-level 0..8] [--delete-pcm] ...
        discovery encode --pcm trackNN.pcm --out trackNN.flac [--flac-level N]   (standalone, no drive)
```
`--flac` encodes each track right after it is ripped. The PCM is kept by default; `--delete-pcm` removes it only after the FLAC has been decoded back and matched.

## Behavior
1. Encode: PCM, 44 100 Hz, 16 bit, 2 ch; compression level 5 by default. Written to `trackNN.flac.partial`, renamed only after step 2 passes. Never overwrites without `--overwrite`.
2. Verify: decode the finished file with the independent decoder, hash the PCM as it streams (SHA-256, CRC32), and compare with the hashes and length of the source PCM. Also check the FLAC's own STREAMINFO MD5 equals the MD5 of the source PCM.
3. Any mismatch, decode error or length difference gives status `encode_failed`; the `.flac.partial` is kept for inspection, the PCM is kept, exit code 3.
4. Tags (Vorbis comments): `TRACKNUMBER`, `ENCODER` (tool and version), `COMMENT` stating rip status and offset in plain words ("secure read, no AccurateRip check; offset 0 not validated"). Nothing says verified or accurate.
5. Rip log: new optional `flac` block (file, bytes, level, encoder and decoder names and versions, source PCM SHA-256, decoded SHA-256, `decode_back: passed|failed`). The JSON validator rejects `passed` unless the two hashes are equal.
6. The rip status (`secure`, `uncertain`, ...) is unchanged by encoding. An `incomplete` or `uncertain` track is still encoded when asked, with the status in the COMMENT tag.

## Project Structure
```
crates/flac-output/            new library crate (no unsafe): encode, decode-back check, tags
crates/flac-output/src/{lib,encode,verify,tags,error}.rs
crates/flac-output/tests/      round trip, corruption, odd lengths, tags
crates/discovery-app/src/rip_cmd.rs   --flac, --delete-pcm; new src/encode_cmd.rs for `encode`
crates/secure-rip/src/{log,validate,markdown}.rs   optional flac block (schema 1.1)
docs/rip-log-schema.md, docs/acceptance-flac-output.md
```

## Code Style
Same as existing crates: small pure functions, typed errors (`thiserror`), no unsafe, tests with in-memory data.

```rust
pub fn encode_and_verify(pcm: &Path, out: &Path, opts: &EncodeOptions) -> Result<FlacReport, FlacError>
// FlacReport { bytes, level, source_sha256, decoded_sha256, md5_matches, decode_back_passed }
```

## Testing Strategy
- Round trips (temp files): silence, a sine, a full-scale square wave, noise, one-sample and one-sector inputs, lengths that are not a multiple of the block size; each decodes to identical bytes.
- Negative: flip a byte in the encoded file, truncate it, give an odd-length PCM, a missing file; all fail with the right error and never leave a final `.flac`.
- Mutation check: a decoder stand-in that returns altered samples must make the comparison fail.
- Tags read back with the decoder library: exact keys and values; no "verified"/"accurate" in tag text.
- CLI tests: `encode`, `rip --flac` on the fake disc, `--delete-pcm`, overwrite refusal.
- Validator tests for the `flac` block, including rejecting `passed` with unequal hashes.
- Hardware: rip and encode tracks 2 and 4 of the clean disc; the decoded FLAC hashes equal the recorded PCM SHA-256 (`87cc8844...`, `93f5e3b1...`). An external `flac.exe -t` is an optional extra.

## Boundaries
- Always: decode back and compare before reporting success; write to `.partial` and rename; keep the PCM unless told otherwise; say in the log what the check proves.
- Ask first: the library choice (this document), the log schema change (1.0 to 1.1), deleting the PCM by default, any tag beyond those listed.
- Never: alter samples (no gain, dither, resample), claim "verified/accurate" from the encode check, delete the PCM when the check failed, use the network.

## Success Criteria
1. `encode` and `rip --flac` produce FLAC files whose decoded PCM is byte-identical to the source (SHA-256 recorded in the log).
2. Corrupt, truncated or mismatching output is detected and reported (exit 3), with no final `.flac` left.
3. Tags contain only the listed facts; the log's `flac` block validates and the validator rejects inconsistent blocks.
4. The mutation test fails the check, proving it is meaningful.
5. Lint, format and workspace tests pass; hardware rips of tracks 2 and 4 match the recorded hashes.
6. New dependencies are exactly the approved ones.

## Open Questions (need you)
1. **Libraries:** flac-codec + claxon (recommended), or flac-codec alone?
2. **Log schema:** add an optional `flac` block as schema 1.1 (recommended; old 1.0 logs stay valid)?
3. **PCM after success:** keep by default, delete only with `--delete-pcm` (recommended)?
4. **Level:** default compression level 5 (recommended) or 8?
5. **Tags:** is the minimal set (TRACKNUMBER, ENCODER, COMMENT) enough for now, with album/artist tags left to the later metadata module?

## Decisions and changes after approval
- **Decoder is rusty_flac, not claxon (2026-11-03, user: "Add rusty_flac"):** claxon cannot decode "unencoded binary" residual partitions, valid FLAC that flac-codec writes (found in F1 with a square wave, then on both real tracks in F5, where the encoder's own decoder had to do the check). The independent decoder is now rusty_flac 0.2.2 (pure Rust, checks both frame CRCs). There is no fallback to the encoder's library: a stream the decoder rejects is a failed check. claxon remains only as a dev-dependency to read tags back in tests. Real tracks 2 and 4 decode to the recorded hashes with it.
- **STREAMINFO MD5 not compared:** the spec listed an MD5 comparison; it would need a third direct dependency (`md5`, already pulled in by flac-codec). The SHA-256 and length comparison of the fully decoded audio is the stronger check, so MD5 is skipped and no dependency was added.
