# Offset validation record

## DUD1N, read offset +6: validated for this drive (owner decision, 2026-11-03)

**Decision.** The owner approved marking the read offset **+6 validated for this physical drive** ("Yes, mark it", after seeing the evidence below). Earlier, with one disc, the owner answered "Not yet"; the second disc is what changed the evidence.

**Drive.** HP HLDS DVDROM DUD1N, firmware revision MDM2 (SCSI INQUIRY), the one unit used for every rip in this project. The serial number is redacted by design (`docs/Secure_CD_to_FLAC_Ripper_PRD.md`, SPEC.md), so the record names the model and the revision, not the unit. Another unit of the same model is **not** covered.

**Convention.** The offset is in the project's convention (`docs/offset-convention.md`): the drive returns its audio `o` frames late, and `rip --offset 6` reads the raw window shifted by 6 frames and drops the first 6. The numbers in the AccurateRip list and the value that matched are the same number with the same sign, so the sign question left open in `offset-convention.md` is answered for this drive.

### What was measured

Method: rip a whole middle track securely (every sector read at least twice, cache flushed, status `secure`), once with no offset and once with `--offset 6`, take the CRC32 of the PCM that was written, and look the CRC up in the CUETools database (CTDB) entries for the same disc, which hold the CRCs that other people's rips of that pressing produced. The lookup sends only the disc's table of contents.

| | Disc 1 (7 tracks) | Disc 2 (3 tracks) |
|---|---|---|
| CTDB ID | `OPx6wzVZgUlfhWkZcASkRoGgMzA-` | `jFwwdqmGV6Yx3O1W5ZrR_.CdbQk-` |
| Track ripped | 2 (a middle track) | 2 (a middle track) |
| Offset 0: CRC32 | `4827de72` | `69abec22` |
| Offset 0: result | no match | no match |
| Offset +6: CRC32 | `a4109ef1` | `0a594d21` |
| Offset +6: result | **matched**, confidence 32 | **matched**, confidence 766 |
| Rip status (+6) | secure, 21 933 sectors | secure, 51 333 sectors |
| Saved answer | `tests/fixtures/ctdb/dud1n-lookup.xml` | `tests/fixtures/ctdb/disc2-lookup.xml` |
| Rip logs (git-ignored) | `reports/ctdb-b/` | `reports/disc2-b/` |

Both rips were made with tool 0.1.0 (build `cb7f2dc`, working tree with changes), unprivileged, on 2026-11-04 UTC. The CRC32 of the PCM is the one the rip log records (`output.crc32`) and was cross-checked with `discovery checksum`.

### Why this counts as a measurement

- The audio was read from the physical drive by this tool, and only the +6 alignment gave the audio that other rippers got; offset 0 on the same tracks did not. A wrong sign or a wrong value would not produce the same CRC32 as an independent rip on two different pressings.
- The reference (the database) supplied the other rippers' result; it did not supply the conclusion. The conclusion rests on the comparison made on this drive.

### Limits of this validation

- **Two discs, one middle track each.** First and last tracks were not checked, and the last track cannot be ripped at +6 on this drive at all (it cannot read into the lead-out), so the audio of the last 6 frames of a disc stays unreachable.
- **One unit.** The record covers this unit of the model, not the model.
- **Only +6, only positive.** Nothing was measured for other offsets.
- **Database evidence.** A match means other people's rips agreed; it is strong evidence, and it is the same kind of evidence AccurateRip would give. No AccurateRip lookup was made.
- The tool's own reports and rip logs **still say `validated_for_physical_drive: false`**, because no code reads this record yet (see below). Until that is built, this file is the record.

### Status in the tool

The rip-log validator and the drive report validator reject `validated_for_physical_drive: true` by design, and several tests assert it (`secure-rip/tests/log.rs`, `drive-characterization/tests/*`, `offset-fetch/tests/parse.rs`). Turning the record above into `true` in logs and reports needs a deliberate change to those rules (a way for a measured, recorded validation to be read, bound to the drive's model and revision, and shown with its evidence). That change is proposed to the owner and is not built.
