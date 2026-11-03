# Secure rip log

- **Generated:** 2026-11-03T12:18:07Z (UTC)
- **Tool:** discovery 0.1.0 (rustc 1.99.1 (58cf8f9c3 2026-10-13), x86_64-pc-windows-msvc, commit 57c01b9)
- **System:** Windows 10.0.26300 (x86_64), elevated: no
- **Media:** Clean audio CD, 7 tracks (user-supplied)
- **Run:** completed

## Result

**Track 2: secure**

secure: every sector was read at least twice, with the drive's cache flushed between the reads, and the reads matched. This is not a database check, it does not use C2 data, and it does not show the audio is correct.

- Database verification: not_tested (no database check (AccurateRip, CTDB) is part of this module)

## Sectors

Track 2: LBA 43435..65366 (21932 sectors)

| Outcome | Sectors |
|---|---|
| Verified by the first two reads | 21932 |
| Verified after extra reads | 0 |
| Inconsistent (reads disagree) | 0 |
| Unconfirmed (read once, then failed) | 0 |
| Unreadable | 0 |
| **Expected** | 21932 |

## How it was read

- A sector is accepted when one value is read at least 2 times and more often than any other, up to 8 reads per sector.
- The drive cache is flushed by reading 2500 sectors at LBA 65431 between the passes and before each retry (1 flush read(s), 0 failed).
- Chunk size: 26 sectors.
- C2 error pointers were not used, and no database was consulted.

## Offset

- Applied: 0 samples (none). Validated for this physical drive: no.
- no offset applied: the audio is in the drive's native alignment
- Pre-emphasis flag in the TOC: not set (recorded only; no de-emphasis was applied).

## Output

- File: track02.pcm
- Size: 51584064 bytes
- SHA-256: 87cc884447f1abb1b470a0d48d5745ac174e40320f7ee78b4b864df8492b67a3
- CRC-32: 4827de72
- Scope: raw PCM as written, 21932 sector(s) of track audio from LBA 43435, offset not applied

## Drive

- hp HLDS DVDROM DUD1N, firmware revision MDM2 (SCSI INQUIRY, advertised)
- Windows driver 10.0.26100.9711 (reported by Windows, separate from the firmware revision)
