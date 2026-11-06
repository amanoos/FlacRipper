# Deliverable A acceptance (T18)

Reference drive: HP HLDS DVDROM DUD1N, firmware MDM2, Windows driver 10.0.26100.9711, normal (non-elevated) user, one clean 7-track audio CD. Sample run: [`samples/dud1n-report.md`](samples/dud1n-report.md) and [`.json`](samples/dud1n-report.json) (schema 1.2, `run_status: completed`, exit code 0).

Command used:

```
discovery report --drive G: --out reports --media "Clean audio CD, 7 tracks (user-supplied, label not recorded)" \
  --repeat-track 1 --repeat-passes 3 --repeat-sectors 2000 --cache-trials 5 --overlap-repeats 3
```

| # | Criterion (SPEC.md) | Result | Evidence |
|---|---|---|---|
| 1 | `probe` detects the DUD1N | Pass | `discovery probe` lists "Drive G: hp HLDS DVDROM DUD1N"; hardware tests in `mmc-transport` and `drive-discovery` |
| 2 | INQUIRY revision and Windows driver version are separate fields | Pass | Sample report sections "Drive identity" (MDM2) and "Windows driver and connection" (10.0.26100.9711); golden test `firmware_revision_and_windows_driver_are_never_conflated` |
| 3 | TOC shown and written to the report | Pass | Sample report "Table of contents": 7 audio tracks, lead-out LBA 267415 |
| 4 | A track extracted to raw PCM with CRC/SHA-256 | Pass | `discovery read-test` (T9), checksummed in earlier hardware runs; SHA-256 per pass in the sample's repeat-read section |
| 5 | Repeat reads compared; mismatches by LBA | Pass | Sample: 3 passes identical over 2000 sectors; `first_mismatch_lba` and the repeat tests cover the mismatch path with a fake transport |
| 6 | Read errors reported with sense key/ASC/ASCQ | Pass | Sample: pregap and lead-out reads "rejected (ILLEGAL REQUEST, ASC/ASCQ 21/00)"; sense parsing fixtures in `tests/fixtures/sense` |
| 7 | Offset is a candidate with source and confidence; `validated_for_physical_drive: false` | Pass | Sample "Read offset": +6 (database, 6 submissions, 100% agree), validated: no; the validator rejects `true` without `confirmed` evidence |
| 8 | C2, caching, Accurate Stream each Confirmed / Disproven / Unknown with evidence | Pass | Sample: C2 unknown (advertised yes, probe delivered, reliability needs bad media), cache unknown (no speed-up in 5 trials, not proof), Accurate Stream unknown (27 overlap comparisons agreed, which cannot prove it) |
| 9 | Valid JSON matching the versioned schema, plus Markdown | Pass | `tests/samples.rs` validates `docs/samples/*.json`; schema in `docs/drive-capability-report-schema.md` |
| 10 | Fails safely: no drive, no disc, unreadable disc, unsupported command, cancel | Pass | Exit codes 3 / 3 / 3 / 1 / 130 with a report preserved (except when the drive cannot be opened); fake-transport tests in `report_cmd.rs` and `drive-characterization/tests/outcome.rs`; real Ctrl-C verified earlier (exit 130, partial file kept) |

## Not demonstrated (listed as unknown in the report)
**Checkpoints 0 to 3 closed 2026-11-05 at the owner's request (the Deliverable A gates). Evidence: 1115 workspace tests, clippy and fmt clean (2026-11-05); the hardware suite on the DUD1N, 17 tests, 0 failed (`cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1`; offset-fetch's ignored test needs a saved copy of AccurateRip's page and was left out). The unexplained intermittent re-read mismatch below was never explained and has not recurred: the 58 rip logs kept in `reports/` hold 3,436,206 sectors, each read at least twice, every rip `secure`, none needing a retry, none with an inconsistent, unconfirmed or unreadable sector (one drive, the discs used here). The warning below is kept as written when this sheet was made.**


- C2 reliability, drive offset of this physical unit, and cache bypass: need known-bad media or an AccurateRip-matched disc. **Pending media:** a scratched disc and a second drive for comparison.
- The unexplained intermittent re-read mismatch (once in about 140 cache-test trials, not reproduced in later runs) is open. Do not trust this drive for secure ripping until it is explained or ruled out.
- Reading CD-Text (READ TOC format 5) is slow (about 6.4 s) and failed once in three full runs with an I/O device error (0x8007045D) after about 8 s. The tool recorded it, kept everything else and exited 1; a rerun was clean.

## Personal-data review of the sample

The report contains the Windows version, the driver version, the device instance path (`SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&...`, a machine-specific hardware identifier) and the free-text media label. The drive serial number is redacted by the tool. No user name, file path or email address appears.
