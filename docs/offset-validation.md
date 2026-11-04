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
- The tool reads this record (see below): a rip or report on this drive model and firmware revision shows the offset as validated, with the evidence; anything else stays unvalidated.

### Status in the tool (built 2026-11-03, owner: "Yes, build it")

- **The record** is bundled as `crates/drive-characterization/data/offset-validations.json` and holds exactly the table above. A validation covers one drive **model, firmware revision and offset value**; a different revision, a different offset, or another model is not covered.
- **Rip logs (schema 1.4).** `rip --offset N` on a drive whose INQUIRY vendor, product and firmware revision match a record for `N` writes `offset.validated_for_physical_drive: true` and carries the record and its measurements in `offset.validation`. The Markdown log, the terminal summary and the FLAC `COMMENT` tag say the offset is validated for this drive by a recorded measurement and point here. Any other offset stays `false` with no `validation`.
- **Validators.** The rip-log validator rejects `true` without that record, with a record for another offset or another drive (including another firmware revision), and a record on an offset that is not validated. The drive-report validator rejects `true` unless the evidence is `confirmed` and the record with measurements is present. A hand-edited `true` is therefore rejected.
- **Drive report.** `discovery report` shows the offset finding as `confirmed` and validated, with the evidence and limits, and no longer lists `read_offset` under not tested.
- **Hardware check (2026-11-04 UTC):** `discovery rip --drive G: --track 2 --offset 6 --flac --ctdb-response ...` on the second disc: status `secure`, log schema 1.4, `validated_for_physical_drive: true` with two measurements, CTDB `matched` (confidence 766), PCM SHA-256 `41a9b845...` as in the earlier +6 rip; `discovery report` showed the offset as validated with its evidence.
- **Not covered by the tool:** it does not measure an offset itself. A new validation is a deliberate act: new measurements, the owner's decision, and a new entry in the record file.
