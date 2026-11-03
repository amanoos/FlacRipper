# Optical drive capability report

- **Generated:** 2026-11-02T21:30:00Z (UTC)
- **Tool:** discovery 0.1.0 (rustc 1.99.1 (test build), x86_64-pc-windows-msvc, commit abc1234)
- **System:** Windows 10.0.26300 (x86_64), elevated: no
- **Media:** Synthetic test disc
- **Run:** completed

## Summary

- Drive: **hp HLDS DVDROM DUD1N**, firmware revision (SCSI INQUIRY) **T001**.
- Windows driver 10.0.26100.9711 (Microsoft, 2006-06-21), reported by Windows and separate from the firmware revision.
- Connection: SATA (system-reported).
- Media: no media (medium not present).
- Disc: unknown (READ TOC failed: NOT READY (ASC/ASCQ 3A/00)).
- Commands: 5 sent, 4 failed.
- Read from the drive or Windows: drive identity, Windows driver, CD capabilities, media state.
- Could not be read: advertised features, table of contents.
- Assessment: no behaviour test has run, so every capability below is as advertised, not measured.

## Drive identity

| Item | Value | Evidence | Source |
|---|---|---|---|
| Vendor | hp HLDS | advertised | SCSI INQUIRY via SPTI |
| Product | DVDROM DUD1N | advertised | SCSI INQUIRY via SPTI |
| Firmware revision (SCSI INQUIRY) | T001 | advertised | SCSI INQUIRY via SPTI |
| Device type | CD/DVD (0x05) | advertised | SCSI INQUIRY via SPTI |

## Windows driver and connection

| Item | Value | Evidence | Source |
|---|---|---|---|
| Device name | hp HLDS DVDROM DUD1N | advertised | Windows device properties (SetupAPI) |
| Driver version | 10.0.26100.9711 | advertised | Windows device properties (SetupAPI) |
| Driver provider | Microsoft | advertised | Windows device properties (SetupAPI) |
| Driver date | 2006-06-21 | advertised | Windows device properties (SetupAPI) |
| Transport | SATA | advertised | Windows storage device descriptor (bus type) |
| Instance path | SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&324997BD&0&000400 | advertised | Windows device properties (SetupAPI) |

## Advertised features

unknown (GET CONFIGURATION failed: ILLEGAL REQUEST (ASC/ASCQ 20/00))

## CD capabilities (MODE SENSE page 0x2A)

Evidence: advertised (source: MODE SENSE(10) page 0x2A (CD capabilities))

- CD-DA commands: yes
- CD-DA stream accurate: yes
- C2 pointers: yes
- Audio play: yes
- Multi-session: yes

## Media

- State: no media (medium not present) (evidence: advertised, source: TEST UNIT READY / READ CAPACITY(10))

## Table of contents

unknown (READ TOC failed: NOT READY (ASC/ASCQ 3A/00))

## CD-Text

unknown (READ TOC (CD-Text) failed: NOT READY (ASC/ASCQ 3A/00))

## Read offset (database lookup)

Evidence: database (source: AccurateRip drive offsets list (https://www.accuraterip.com/driveoffsets.htm), single entry for the reference drive; snapshot 2026-11-02)

- Drive entry: hp HLDS - DVDROM DUD1N
- Correction offset: +6 samples (6 submission(s), 100% agree)
- Validated for this physical drive: no
- Note: This is the value published for the drive model. It has not been measured on this physical drive, so it is not validated.

## C2 error pointers

Evidence: unknown (source: C2 reliability has not been validated: that needs a disc with known read errors)

- Advertised by the CD Read feature: unknown
- Advertised by mode page 0x2A: yes
- Advertisements agree: unknown
- Probe read: not run
- Reliability: unknown
- Note: A clean disc produces no real C2 errors, so nothing here shows that the drive flags errors correctly.
- Recommendation: C2 pointers must never be the sole basis for deciding a rip is secure; combine them with repeat-read comparison and an independent database.

## Accurate Stream

Evidence: unknown (source: an advertisement is not a demonstration; no test of stream accuracy has run)

- Advertised by the drive: yes (MODE SENSE(10) page 0x2A, "CD-DA stream is accurate")
- Tested: no
- Conclusion: not demonstrated
- Reason: The drive's claim is recorded but not tested. Demonstrating an accurate stream needs the overlapping-read test (reads that overlap at command boundaries must agree sample for sample), which has not run.

## Pregap and hidden track one audio

unknown (the table of contents is unknown, so the pregap probe could not be placed)

## Lead-out overread

unknown (the table of contents is unknown, so the lead-out probe could not be placed)

## Commands

| Command | Result | Time (ms) |
|---|---|---|
| TEST UNIT READY | failed: NOT READY, ASC/ASCQ 3A/00 | 2 |
| GET CONFIGURATION | failed: ILLEGAL REQUEST, ASC/ASCQ 20/00 | 2 |
| MODE SENSE(10) page 0x2A | ok (30 bytes) | 2 |
| READ TOC | failed: NOT READY, ASC/ASCQ 3A/00 | 2 |
| READ TOC (CD-Text) | failed: NOT READY, ASC/ASCQ 3A/00 | 2 |

## Commands that failed

- TEST UNIT READY: failed: NOT READY, ASC/ASCQ 3A/00
- GET CONFIGURATION: failed: ILLEGAL REQUEST, ASC/ASCQ 20/00
- READ TOC: failed: NOT READY, ASC/ASCQ 3A/00
- READ TOC (CD-Text): failed: NOT READY, ASC/ASCQ 3A/00

## Not tested

- `read_offset`: the offset of this physical drive has not been measured; the offset lookup only reports the value published for the drive model
- `audio_cache`: not run by this version of the tool
- `c2_reliability`: C2 reliability needs a disc with known read errors; this report only records what the drive advertises and whether it returns C2 data
- `accurate_stream`: stream accuracy needs the overlapping-read test, which has not run
- `repeat_read_consistency`: not run by this version of the tool
- `boundary_overlap`: not run by this version of the tool
- `pregap_htoa`: not run by this version of the tool
- `lead_in_overread`: lead-in overread is not attempted: audio before the pregap cannot be addressed with READ CD; reads past the lead-out are reported under findings.lead_out_overread

## Redactions

None.
