# Spec: `drive-characterization`

**Depends on:** drive-discovery, cd-extraction · **Used by:** discovery-app (later: secure-rip, app-core) · **PRD:** DU-005, 007, 020–023, 030–035, 042–046; §7.6

## Objective
Turn raw discovery and read primitives into an **honest, evidence-labeled capability profile** and a versioned report. Owns the logic that distinguishes *advertised* vs *database* vs *demonstrated* behavior.

## Behavior
- **Offset (DU-020–024):** look up (bundled dated snapshot; optional online refresh; report records snapshot date) a candidate offset for the exact vendor/product; produce `OffsetFinding { value_samples, source, submissions, convention, validated_for_physical_drive: false }`. Cannot become `validated` from database data; only a measurement procedure (DU-022, Should — needs reference media; stubbed as `NotTested` in A unless AccurateRip-matched disc is available) may set it.
- **Repeat-read consistency (DU-042):** read same LBA range N times; compare byte-exact; report mismatching LBAs and counts.
- **Cache test (DU-031):** repeatable procedure (read target range, read a distant range to flush, re-read and compare timing/behavior; plus FUA/forced-unit-access capability if supported). Output `Confirmed` / `Disproven` / `Unknown` with a confidence note and raw timings; absence of detection ≠ proof of no cache.
- **C2 (DU-032–035):** report advertised support (`Advertised`/`Unknown`); reliability stays `Unknown` unless a controlled comparison supplies evidence; never recommended as sole basis for security.
- **Accurate Stream (DU-030):** documented assessment; `Unknown` unless a test supports a conclusion.
- **Boundary/overlap (DU-044), HTOA/pregap (DU-045, Should), lead-in/out (DU-046, Could):** attempted only if safe; unsupported/failed/skipped explicitly listed.
- **Report (DU-007, §7.6):** JSON validated against `docs/drive-capability-report-schema.md` (field `schema_version`), plus Markdown rendering. Includes tool/library versions, Windows version, every command failure, skipped/untested list, and a concise compatibility assessment generated only from findings.

## Report shape (sketch)
```json
{ "schema_version": "1.0", "tool_version": "...", "timestamp_utc": "...", "windows": {...},
  "drive": { "inquiry": {...}, "windows_driver": {...}, "transport": "SATA" },
  "findings": { "read_offset": {"value":6,"source":"AccurateRip model lookup","validated_for_physical_drive":false,"evidence":"database"},
                "audio_cache": {"evidence":"unknown"}, "c2": {...}, "accurate_stream": {...} },
  "tests": [ {"id":"repeat_read","media":"user-supplied label","result":"...","details":{...}} ],
  "not_tested": [...], "command_failures": [...] }
```

## Testing
- Unit: evidence-state rules (a database offset can never serialize as validated; unknown never serializes as false); schema round-trip; Markdown golden-file test; comparator tests for repeat-read (identical, 1-byte difference, length mismatch).
- Fake-transport scenarios: caching drive (second read returns stale data), non-caching drive, C2 advertised but unreliable, read errors mid-range — each yields the expected evidence state.
- Hardware (gated): full run on DUD1N + clean CD produces a schema-valid report; media label recorded.

## Boundaries
- Always: attach media description to every read-test result; mark partial test runs as such.
- Ask first: extending schema (bump `schema_version`); adding network lookups.
- Never: promote Unknown to Disproven/Confirmed without a test; hide failed or skipped tests.

## Success Criteria
Acceptance criteria 5, 6, 7, 8, 9 of SPEC.md; a property test asserts no code path sets `validated_for_physical_drive = true` from database/advertised evidence.
