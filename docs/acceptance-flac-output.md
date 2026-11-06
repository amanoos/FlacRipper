# flac-output acceptance (F5)

Reference drive: HP HLDS DVDROM DUD1N, normal (non-elevated) user, the same clean 7-track audio CD as before. Release build, commit 94a0696.

Commands: `discovery rip --drive G: --track 2 --flac --out reports/flac-a --media "Clean audio CD, 7 tracks (user-supplied)"`, and the same for track 4.

## Results

| Track | Read status | PCM SHA-256 | FLAC | Decode-back | Exit |
|---|---|---|---|---|---|
| 2 | secure | `87cc8844...67a3` (equal to the earlier rips and read-test) | 33 178 235 bytes | passed | 0 |
| 4 | secure | `93f5e3b1...e784` (equal to the earlier rips and read-test) | 40 059 781 bytes | passed | 0 |

Both rip logs are schema 1.1, validate, and have `flac.source_sha256 == flac.decoded_sha256 == output.sha256`. The PCM files were kept. Running `discovery encode` on the same PCM again decoded to the same hashes.

## Finding (resolved): the first independent decoder could not read real audio

The first run (commit 94a0696) was checked by the encoder's own library, because claxon stops after two frames on real tracks ("unencoded binary is not yet implemented"). The owner chose to add `rusty_flac` as the independent decoder. Re-encoding the same two PCM files with it (`discovery encode`, release build) decoded to the recorded hashes: `87cc8844...67a3` (51 584 064 bytes) and `93f5e3b1...e784` (68 683 104 bytes), both reported as decoded by `rusty_flac 0.2.2`. The two FLAC files made during the rip (first run) were not re-decoded with rusty_flac; they came from the same encoder and settings.

Then a fresh `rip --flac` of track 2 on the DUD1N with the release build (`reports/flac-b`): status `secure`, exit 0, rip log schema 1.1, `flac.decoder` = `rusty_flac 0.2.2`, `decode_back` passed, decoded SHA-256 equal to the PCM's `87cc8844...67a3`. Track 4 was not ripped again with the new decoder.

## Spec criteria (SPEC-flac-output.md)

| # | Criterion | Result |
|---|---|---|
| 1 | `encode` and `rip --flac` give FLAC files that decode to the identical PCM | Pass (hardware, tracks 2 and 4; fake disc tests) |
| 2 | Corrupt, truncated or mismatching output is detected, exit 3, no final `.flac` | Pass (flac-output corruption tests, rip_cmd failure test) |
| 3 | Tags only as listed; log block validates; validator rejects inconsistent blocks | Pass |
| 4 | Mutation test fails the check | Pass |
| 5 | Lint, format, workspace tests; hardware hashes match | Pass for lint, format, tests and hashes. The ignored hardware suite was not re-run |
| 6 | New dependencies exactly the approved ones | Pass: flac-codec, rusty_flac (added on the owner's decision); claxon only as a dev-dependency for reading tags in tests; the MD5 comparison was dropped to avoid another |

## Not demonstrated
**Closed 2026-11-05 at the owner's request; the owner accepted a real FLAC log (`reports/auto-c/track01.rip.json`: encoder flac-codec 1.3.3, decoder rusty_flac 0.2.2, decode_back passed, source and decoded SHA-256 equal) as the review; the ignored hardware suite on the DUD1N ran green on 2026-11-05 (17 tests, 0 failed). Accepted as not demonstrated: a real Ctrl-C during `rip --flac`, `--delete-pcm` on hardware, the reference `flac -t` (not installed; a separate Python reader compared each file's stored audio MD5 with the PCM instead).**

- Real Ctrl-C during `rip --flac`; `--delete-pcm` on hardware (fake disc only); the reference `flac -t` (not installed).
- `rip --all --flac` on hardware.
