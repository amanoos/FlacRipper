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
- Media: present (last LBA 44999, block 2048 bytes).
- Disc: 3 audio track(s).
- Commands: 6 sent, 0 failed.
- Read from the drive or Windows: drive identity, Windows driver, advertised features, CD capabilities, media state, table of contents.
- Assessment: behaviour tests attempted: repeat-read consistency. Everything else below is as advertised or from a database, not measured on this drive.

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
| Instance path | SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&00000000&0&000400 | advertised | Windows device properties (SetupAPI) |

## Advertised features

Evidence: advertised (source: GET CONFIGURATION)

- Current profile: CD-ROM (0x0008)
- Profiles: DVD-ROM, CD-ROM*
- Feature list: Profile List, Core, CD Read
- CD Read feature: C2 flags: yes, CD-Text: yes, digital audio play: yes

## CD capabilities (MODE SENSE page 0x2A)

Evidence: advertised (source: MODE SENSE(10) page 0x2A (CD capabilities))

- CD-DA commands: yes
- CD-DA stream accurate: yes
- C2 pointers: yes
- Audio play: yes
- Multi-session: yes

## Media

- State: present (last LBA 44999, block 2048 bytes) (evidence: advertised, source: TEST UNIT READY / READ CAPACITY(10))

## Table of contents

Evidence: advertised (source: READ TOC (formatted TOC))

| Track | Type | Start LBA | Start MSF | Length |
|---|---|---|---|---|
| 01 | audio | 0 | 00:02:00 | 03:20.00 |
| 02 | audio | 15000 | 03:22:00 | 03:20.00 |
| 03 | audio | 30000 | 06:42:00 | 03:20.00 |

Lead-out: LBA 45000

## CD-Text

None (drive reported no CD-Text on this disc).

## Read offset (database lookup)

Evidence: database (source: AccurateRip drive offsets list (https://www.accuraterip.com/driveoffsets.htm), single entry for the reference drive; snapshot 2026-11-02)

- Drive entry: hp HLDS - DVDROM DUD1N
- Correction offset: +6 samples (6 submission(s), 100% agree)
- Validated for this physical drive: no
- Note: This is the value published for the drive model. It has not been measured on this physical drive, so it is not validated.

## C2 error pointers

Evidence: unknown (source: C2 reliability has not been validated: that needs a disc with known read errors)

- Advertised by the CD Read feature: yes
- Advertised by mode page 0x2A: yes
- Advertisements agree: yes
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

not run (the pregap probe was not run)

## Lead-out overread

not run (the lead-out probe was not run)

## Repeat-read consistency

Evidence: confirmed (source: 2 passes over LBA 0..51, compared sector by sector)
Media: Synthetic test disc

- Result: identical across 2 passes (52 sectors from LBA 0)
- Pass 1 SHA-256: 466b4fa9b6d75563aa3e5005e171b7ab237dfa00ccfd9432908ef67521ada971
- Pass 2 SHA-256: 466b4fa9b6d75563aa3e5005e171b7ab237dfa00ccfd9432908ef67521ada971
- Note: Matching passes do not prove the audio is correct: the drive may answer repeated reads from its own cache, and a consistent error is still an error. Cache behaviour has not been tested by this result.

## Commands

| Command | Result | Time (ms) |
|---|---|---|
| TEST UNIT READY | ok (0 bytes) | 2 |
| READ CAPACITY(10) | ok (8 bytes) | 2 |
| GET CONFIGURATION | ok (40 bytes) | 2 |
| MODE SENSE(10) page 0x2A | ok (30 bytes) | 2 |
| READ TOC | ok (36 bytes) | 2 |
| READ TOC (CD-Text) | ok (4 bytes) | 2 |

## Not tested

- `read_offset`: the offset of this physical drive has not been measured; the offset lookup only reports the value published for the drive model
- `audio_cache`: not run by this version of the tool
- `c2_reliability`: C2 reliability needs a disc with known read errors; this report only records what the drive advertises and whether it returns C2 data
- `accurate_stream`: stream accuracy needs the overlapping-read test, which has not run
- `boundary_overlap`: not run by this version of the tool
- `pregap_htoa`: not run by this version of the tool
- `lead_in_overread`: lead-in overread is not attempted: audio before the pregap cannot be addressed with READ CD; reads past the lead-out are reported under findings.lead_out_overread

## Redactions

None.
