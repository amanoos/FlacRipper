# flac-output acceptance (F5)

Reference drive: HP HLDS DVDROM DUD1N, normal (non-elevated) user, the same clean 7-track audio CD as before. Release build, commit 94a0696.

Commands: `discovery rip --drive G: --track 2 --flac --out reports/flac-a --media "Clean audio CD, 7 tracks (user-supplied)"`, and the same for track 4.

## Results

| Track | Read status | PCM SHA-256 | FLAC | Decode-back | Exit |
|---|---|---|---|---|---|
| 2 | secure | `87cc8844...67a3` (equal to the earlier rips and read-test) | 33 178 235 bytes | passed | 0 |
| 4 | secure | `93f5e3b1...e784` (equal to the earlier rips and read-test) | 40 059 781 bytes | passed | 0 |

Both rip logs are schema 1.1, validate, and have `flac.source_sha256 == flac.decoded_sha256 == output.sha256`. The PCM files were kept. Running `discovery encode` on the same PCM again decoded to the same hashes.

## Finding: the independent decoder was not used on real audio

Both tracks were decoded by the **encoder's own library** (flac-codec), not by claxon. The log says so in `flac.decoder`. claxon stops after two frames with "unencoded binary is not yet implemented": flac-codec writes a residual coding that claxon does not read, and it does so early in real tracks (probably the silent lead-in). The fallback path was designed for rare cases; on real discs it is the normal case, so today the decode-back check is **not independent** of the encoder. It still proves the FLAC decodes (frame CRCs checked) to the exact PCM that was read, but a bug shared by flac-codec's encoder and decoder could go unnoticed.

Options (need the owner's decision, because each adds or changes a dependency):
1. Add `rusty_flac` (pure Rust, new 0.1.0 crate) as the independent decoder.
2. Switch to libFLAC (reference implementation, `flac-bound`, needs a C build) for encoding or decoding.
3. Keep the fallback as it is and check files with the reference `flac -t` by hand (not installed on this machine).

## Spec criteria (SPEC-flac-output.md)

| # | Criterion | Result |
|---|---|---|
| 1 | `encode` and `rip --flac` give FLAC files that decode to the identical PCM | Pass (hardware, tracks 2 and 4; fake disc tests) |
| 2 | Corrupt, truncated or mismatching output is detected, exit 3, no final `.flac` | Pass (flac-output corruption tests, rip_cmd failure test) |
| 3 | Tags only as listed; log block validates; validator rejects inconsistent blocks | Pass |
| 4 | Mutation test fails the check | Pass |
| 5 | Lint, format, workspace tests; hardware hashes match | Pass for lint, format, tests and hashes. The ignored hardware suite was not re-run |
| 6 | New dependencies exactly the approved ones | Pass (flac-codec, claxon; MD5 comparison dropped to avoid a third) |

## Not demonstrated
- Independent decoding of real audio (see the finding).
- Real Ctrl-C during `rip --flac`; `--delete-pcm` on hardware (fake disc only); the reference `flac -t` (not installed).
- `rip --all --flac` on hardware.
