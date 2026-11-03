# Secure rip log

- **Generated:** 2026-11-03T12:00:00Z (UTC)
- **Tool:** discovery 0.1.0 (rustc 1.99.1, x86_64-pc-windows-msvc, commit abc1234)
- **System:** Windows 10.0.26300 (x86_64), elevated: no
- **Media:** Synthetic test disc
- **Run:** completed

## Result

**Track 2: secure**

secure: every sector was read at least twice, with the drive's cache flushed between the reads, and the reads matched. This is not a database check, it does not use C2 data, and it does not show the audio is correct.

- Database verification: not_tested (no database check (AccurateRip, CTDB) is part of this module)

## Sectors

Track 2: LBA 43435..43534 (100 sectors)

| Outcome | Sectors |
|---|---|
| Verified by the first two reads | 100 |
| Verified after extra reads | 0 |
| Inconsistent (reads disagree) | 0 |
| Unconfirmed (read once, then failed) | 0 |
| Unreadable | 0 |
| **Expected** | 100 |

## How it was read

- A sector is accepted when one value is read at least 2 times and more often than any other, up to 8 reads per sector.
- The drive cache is flushed by reading 2500 sectors at LBA 43599 between the passes and before each retry (1 flush read(s), 0 failed).
- Chunk size: 26 sectors.
- C2 error pointers were not used, and no database was consulted.

## Offset

- Applied: 0 samples (none). Validated for this physical drive: no.
- no offset applied: the audio is in the drive's native alignment
- Pre-emphasis flag in the TOC: not set (recorded only; no de-emphasis was applied).

## Output

- File: track02.pcm
- Size: 235200 bytes
- SHA-256: 7c8975e1e60a5c8337f28edf8c33c3b180360b7279644a9bc1af3c51e6220bf5
- CRC-32: 0bcd6aaf
- Scope: raw PCM as written, 100 sector(s) of track audio from LBA 43435, offset not applied

## Drive

- hp HLDS DVDROM DUD1N, firmware revision T001 (SCSI INQUIRY, advertised)
- Windows driver 10.0.26100.9711 (reported by Windows, separate from the firmware revision)
