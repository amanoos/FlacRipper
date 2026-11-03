# Optical drive capability report

- **Generated:** 2026-11-03T03:45:28Z (UTC)
- **Tool:** discovery 0.1.0 (rustc 1.99.1 (58cf8f9c3 2026-10-13), x86_64-pc-windows-msvc, commit eb710fe)
- **System:** Windows 10.0.26300 (x86_64), elevated: no
- **Media:** Clean audio CD, 7 tracks (user-supplied, label not recorded)
- **Run:** completed

## Summary

- Drive: **hp HLDS DVDROM DUD1N**, firmware revision (SCSI INQUIRY) **MDM2**.
- Windows driver 10.0.26100.9711 (Microsoft, 2006-06-21), reported by Windows and separate from the firmware revision.
- Connection: RAID (controller in RAID mode; physical link not reported) (system-reported).
- Media: present (last LBA 267414, block 2048 bytes).
- Disc: 7 audio track(s).
- Commands: 6 sent, 0 failed.
- Read from the drive or Windows: drive identity, Windows driver, advertised features, CD capabilities, media state, table of contents.
- Assessment: behaviour tests attempted: repeat-read consistency, audio cache, boundary overlap. Everything else below is as advertised or from a database, not measured on this drive.

## Drive identity

| Item | Value | Evidence | Source |
|---|---|---|---|
| Vendor | hp HLDS | advertised | SCSI INQUIRY via SPTI |
| Product | DVDROM DUD1N | advertised | SCSI INQUIRY via SPTI |
| Firmware revision (SCSI INQUIRY) | MDM2 | advertised | SCSI INQUIRY via SPTI |
| Device type | CD/DVD (0x05) | advertised | SCSI INQUIRY via SPTI |

## Windows driver and connection

| Item | Value | Evidence | Source |
|---|---|---|---|
| Device name | hp HLDS DVDROM DUD1N | advertised | Windows device properties (SetupAPI) |
| Driver version | 10.0.26100.9711 | advertised | Windows device properties (SetupAPI) |
| Driver provider | Microsoft | advertised | Windows device properties (SetupAPI) |
| Driver date | 2006-06-21 | advertised | Windows device properties (SetupAPI) |
| Transport | RAID (controller in RAID mode; physical link not reported) | advertised | Windows storage device descriptor (bus type) |
| Instance path | SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&324997BD&0&000400 | advertised | Windows device properties (SetupAPI) |

## Advertised features

Evidence: advertised (source: GET CONFIGURATION)

- Current profile: CD-ROM (0x0008)
- Profiles: DVD-ROM, CD-ROM*
- Feature list: Profile List, Core, Morphing, Removable Medium, Random Readable, Multi-read, CD Read, DVD Read, Empty descriptor (code 0x0000), Empty descriptor (code 0x0000), Unknown feature 0x0024, Unknown feature 0x002A, Unknown feature 0x002B, Unknown feature 0x003B, Power Management, S.M.A.R.T., CD Audio External Play, Microcode Upgrade, Timeout, DVD-CSS, Real-Time Streaming, Drive Serial Number, Unknown feature 0x010B, Firmware Information
- CD Read feature: C2 flags: yes, CD-Text: yes, digital audio play: no

## CD capabilities (MODE SENSE page 0x2A)

Evidence: advertised (source: MODE SENSE(10) page 0x2A (CD capabilities))

- CD-DA commands: yes
- CD-DA stream accurate: yes
- C2 pointers: yes
- Audio play: yes
- Multi-session: yes

## Media

- State: present (last LBA 267414, block 2048 bytes) (evidence: advertised, source: TEST UNIT READY / READ CAPACITY(10))

## Table of contents

Evidence: advertised (source: READ TOC (formatted TOC))

| Track | Type | Start LBA | Start MSF | Length |
|---|---|---|---|---|
| 01 | audio | 0 | 00:02:00 | 09:39.10 |
| 02 | audio | 43435 | 09:41:10 | 04:52.32 |
| 03 | audio | 65367 | 14:33:42 | 12:27.08 |
| 04 | audio | 121400 | 27:00:50 | 06:29.27 |
| 05 | audio | 150602 | 33:30:02 | 06:19.30 |
| 06 | audio | 179057 | 39:49:32 | 05:30.55 |
| 07 | audio | 203862 | 45:20:12 | 14:07.28 |

Lead-out: LBA 267415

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
- Probe read: delivered (24 sectors returned with C2 data, 0 error bit(s) set)
- Reliability: unknown
- Note: A clean disc produces no real C2 errors, so nothing here shows that the drive flags errors correctly.
- Recommendation: C2 pointers must never be the sole basis for deciding a rip is secure; combine them with repeat-read comparison and an independent database.

## Accurate Stream

Evidence: unknown (source: 27 overlapping comparisons agreed, which does not prove an accurate stream)

- Advertised by the drive: yes (MODE SENSE(10) page 0x2A, "CD-DA stream is accurate")
- Tested: yes
- Conclusion: no disagreement found in 27 comparisons; not proof
- Reason: Agreement at the tested boundaries does not prove the stream is accurate everywhere; only a counter-example can settle the question, and none was found.

## Boundary and overlap reads

Evidence: confirmed (source: 27 comparisons at 3 positions: 0 disagreed)
Media: Clean audio CD, 7 tracks (user-supplied, label not recorded)

- Result: 27 comparisons: 0 disagreed
- Note: Agreement at the tested positions does not prove the stream is accurate everywhere; one disagreement does show it is not.

## Pregap and hidden track one audio

Evidence: disproven (source: the drive rejected a read before LBA 0 (ILLEGAL REQUEST, ASC/ASCQ 21/00))

- Read at LBA -150: rejected (ILLEGAL REQUEST, ASC/ASCQ 21/00)
- Hidden track one audio possible: no
- Note: the drive refuses reads before LBA 0; this disc does not appear to hide audio there

## Lead-out overread

Evidence: disproven (source: the drive rejected a read at the lead-out (ILLEGAL REQUEST, ASC/ASCQ 21/00))

- Read at LBA 267415: rejected (ILLEGAL REQUEST, ASC/ASCQ 21/00)
- Note: the drive refuses reads past the lead-out, so with a positive read offset the last samples of the last track cannot be reached

## Repeat-read consistency

Evidence: confirmed (source: 3 passes over LBA 0..1999, compared sector by sector)
Media: Clean audio CD, 7 tracks (user-supplied, label not recorded)

- Result: identical across 3 passes (2000 sectors from LBA 0)
- Pass 1 SHA-256: 9a2bc834f3609dbf58aceba557ab122202a38b682af8624ed12cb4ae7039a721
- Pass 2 SHA-256: 9a2bc834f3609dbf58aceba557ab122202a38b682af8624ed12cb4ae7039a721
- Pass 3 SHA-256: 9a2bc834f3609dbf58aceba557ab122202a38b682af8624ed12cb4ae7039a721
- Note: Matching passes do not prove the audio is correct: the drive may answer repeated reads from its own cache, and a consistent error is still an error. Cache behaviour has not been tested by this result.

## Audio cache

Evidence: unknown (source: no speed-up was observed in 5 trials; this does not prove the drive has no audio cache)
Media: Clean audio CD, 7 tracks (user-supplied, label not recorded)

- Verdict: no speed-up observed in 5 trials (this does not prove the drive has no cache)
- Regions: target LBA 200 (52 sectors), flush LBA 452 (2500 sectors)

| Trial | Re-read after flush (ms) | Immediate re-read (ms) | Speed-up | Counted as cached | Same audio |
|---|---|---|---|---|---|
| 1 | 139.7 | 110.4 | 1.3x | no | yes |
| 2 | 140.1 | 109.2 | 1.3x | no | yes |
| 3 | 139.9 | 109.5 | 1.3x | no | yes |
| 4 | 139.6 | 109.2 | 1.3x | no | yes |
| 5 | 140.0 | 110.6 | 1.3x | no | yes |

- Note: READ CD has no forced-unit-access bit, so bypassing the cache could not be tested.

- Note: Reads are timed from the host and include seek and rotation time, so a speed-up must be at least 4x and 20 ms to count.

## Commands

| Command | Result | Time (ms) |
|---|---|---|
| TEST UNIT READY | ok (0 bytes) | 0 |
| READ CAPACITY(10) | ok (8 bytes) | 0 |
| GET CONFIGURATION | ok (224 bytes) | 3 |
| MODE SENSE(10) page 0x2A | ok (76 bytes) | 2 |
| READ TOC | ok (68 bytes) | 3 |
| READ TOC (CD-Text) | ok (4 bytes) | 6435 |

## Not tested

- `read_offset`: the offset of this physical drive has not been measured; the offset lookup only reports the value published for the drive model
- `c2_reliability`: C2 reliability needs a disc with known read errors; this report only records what the drive advertises and whether it returns C2 data
- `lead_in_overread`: lead-in overread is not attempted: audio before the pregap cannot be addressed with READ CD; reads past the lead-out are reported under findings.lead_out_overread

## Redactions

- drive serial number (GET CONFIGURATION feature 0x0108) zeroed in the feature data and in the raw bytes
