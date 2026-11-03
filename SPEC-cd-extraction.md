# Spec: `cd-extraction`

**Depends on:** mmc-transport · **Used by:** drive-characterization (later: secure-rip, verification) · **PRD:** DU-041, 042 (primitives), 043, 044, 047; RIP-020, 028, 029

## Objective
Read CDDA sectors as raw 16-bit / 44.1 kHz / stereo PCM, unmodified, and provide the sample-offset abstraction and checksums that later modules build on. This is a *single-pass read primitive*, not secure ripping (that is the deferred `secure-rip`).

## Behavior
- `read_sectors(lba, count, opts) -> SectorBlock { pcm: Vec<u8> (2352 B/sector), status, sense }` using READ CD (expected sector type CD-DA, user data only; C2 flag optional and off by default). Fall back/reporting if READ CD is rejected.
- `read_track(track, range)` → PCM stream to memory/file with progress + cancellation; chunk size configurable (default conservative).
- **Offset convention (documented in `docs/offset-convention.md`, tested):** `offset_samples` is the number of samples by which the drive's output is shifted relative to the true disc position; positive = drive reads later (audio appears late) matching AccurateRip's published sign. Applying a correction shifts the sample window; reads outside the readable area are reported as *unavailable*, never silently zero-filled. All translation between database conventions and the internal one goes through one function.
- **Checksums:** CRC32 and SHA-256 of PCM ranges; the checksum *type and scope* (e.g. "sha256, LBA 0–N, offset-corrected: no") is part of the result (RIP-050 groundwork).
- Pass-through only: no normalization, resampling, de-emphasis, or other DSP (RIP-029). Pre-emphasis flag from TOC is surfaced, not applied.

## Testing
- Unit: offset math (positive, negative, zero, >1 sector, track edges), sector↔sample↔MSF conversions, checksum known-answer vectors, window shifting against synthetic PCM (ramp signal) to prove exact sample alignment.
- Fake transport: partial reads, CHECK CONDITION mid-range (medium error 03/11), timeouts, cancel mid-track → partial result retains already-read data and reports the failing LBA.
- Hardware (gated): extract track 1 of clean CD twice; PCM length == `sectors * 2352`; checksums recorded.

## Boundaries
- Always: return failures with LBA + sense; verify returned byte length equals request.
- Ask first: changing default chunk size/timeouts; enabling C2 pointer request in reads.
- Never: zero-fill or interpolate missing audio; apply offset silently without recording it in the result.

## Success Criteria
Acceptance criteria 4 and 6 of SPEC.md; offset-alignment property tests pass for ±2000 samples; reads of an unreadable range produce a structured error, not a crash.
