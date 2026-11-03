# Secure rip log

- **Generated:** 2026-11-03T12:00:00Z (UTC)
- **Tool:** discovery 0.1.0 (rustc 1.99.1, x86_64-pc-windows-msvc, commit abc1234)
- **System:** Windows 10.0.26300 (x86_64), elevated: no
- **Media:** Synthetic test disc
- **Run:** completed

## Result

**Track 2: incomplete**

incomplete: some sectors could not be read or confirmed, or the run did not finish. Unreadable sectors were written as silence and are listed under issues.

- Database verification: not_tested (no database check (AccurateRip, CTDB) is part of this module)

## Sectors

Track 2: LBA 43435..43534 (100 sectors)

| Outcome | Sectors |
|---|---|
| Verified by the first two reads | 96 |
| Verified after extra reads | 1 |
| Inconsistent (reads disagree) | 1 |
| Unconfirmed (read once, then failed) | 1 |
| Unreadable | 1 |
| **Expected** | 100 |

## Sectors that needed attention

| LBA | Outcome | Reads | Failed reads | Values seen (digest x count) | Written as |
|---|---|---|---|---|---|
| 43450 | verified | 3 | 0 | 50a67a54 x2, 122d3168 x1 | audio |
| 43460 | inconsistent | 8 | 0 | 50a67a54 x4, 122d3168 x4 | audio |
| 43470 | unconfirmed | 8 | 7 | 50a67a54 x1 | silence |
| 43500 | unreadable | 8 | 8 | none | silence |

## Read problems

- LBA 43500: READ CD failed at LBA 43500: MEDIUM ERROR, ASC/ASCQ 11/00
- ... 9 in total

## How it was read

- A sector is accepted when one value is read at least 2 times and more often than any other, up to 8 reads per sector.
- The drive cache is flushed by reading 2500 sectors at LBA 43599 between the passes and before each retry (12 flush read(s), 1 failed).
- Chunk size: 26 sectors.
- C2 error pointers were not used, and no database was consulted.

## Offset

- Applied: 6 samples (user-supplied). Validated for this physical drive: no.
- given on the command line; not measured on this drive
- Pre-emphasis flag in the TOC: not set (recorded only; no de-emphasis was applied).

## Output

- File: track02.pcm
- Size: 235200 bytes
- SHA-256: 7c8975e1e60a5c8337f28edf8c33c3b180360b7279644a9bc1af3c51e6220bf5
- CRC-32: 0bcd6aaf
- Scope: raw PCM as written, 100 sector(s) of track audio from LBA 43435, offset 6 samples

## Drive

- hp HLDS DVDROM DUD1N, firmware revision T001 (SCSI INQUIRY, advertised)
- Windows driver 10.0.26100.9711 (reported by Windows, separate from the firmware revision)

## Notes

- 1 cache-flush read(s) failed part-way; the head still moved away from the range, but the flush was incomplete for those reads
- sectors written as silence are not audio from the disc; see issues
- 9 read problems occurred; the first 1 are listed
