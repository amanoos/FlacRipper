# PRD section 17: decisions after the discovery utility

Written 2026-11-05 for Checkpoint 4 (the Deliverable A gate: "real DUD1N report reviewed against the section 17 decisions"). Section 17 of `docs/Secure_CD_to_FLAC_Ripper_PRD.md` lists ten requirements that stayed provisional until a real drive report existed. This sheet says what the evidence now says for each. Reference drive: HP HLDS DVDROM DUD1N, firmware MDM2, normal (non-elevated) user, Windows 11. Nothing here is a claim about any other unit or model.

Sources: the sample report `docs/samples/dud1n-report.md`, `docs/acceptance-deliverable-a.md`, `docs/offset-validation.md`, `docs/spti-privileges.md`, `docs/acceptance-secure-rip.md`, `SPEC-desktop-ui.md`, and the 58 rip logs kept in `reports/` (git-ignored, this machine only).

| # | Decision | What the evidence says |
|---|---|---|
| 1 | Is the DUD1N suitable as the primary supported drive? | It works for secure ripping: 58 rip logs hold 3,436,206 sectors, each read at least twice, every rip `secure`, none needing a retry, none with an inconsistent, unconfirmed or unreadable sector. Its limits: it cannot read into the lead-out, so the validated +6 offset cannot be applied to a disc's last track (native alignment is the default). One drive, the discs used here. **The decision is the owner's.** |
| 2 | The validated read offset and its sign convention | **+6, validated for this physical unit** by the owner's decision of 2026-11-03 (`docs/offset-validation.md`). Two discs, a middle track ripped at offset 0 and at +6: the +6 CRC matched CTDB entries (confidence 32 and 766), the offset-0 CRC matched none. The record does not cover another unit of the same model. |
| 3 | Whether the drive exhibits Accurate Stream behavior | **Unknown.** The 27 overlap comparisons agreed, which cannot prove it. |
| 4 | Whether audio caching is present and how to defeat it | **Unknown.** No speed-up was seen (5 trials in the Deliverable A run; 1.2x in 3 trials on 2026-11-05), which does not prove there is no cache. The engine reads a distant range between the two reads of a sector regardless. |
| 5 | Whether C2 is available and trustworthy | **Advertised; reliability unknown.** Proving it needs known-bad media. The tool does not use C2 data. |
| 6 | Which MMC commands work through Windows SPTI | As a normal user: INQUIRY, TEST UNIT READY, GET CONFIGURATION, READ TOC (including CD-Text), READ CAPACITY, READ CD (audio, and with the raw sub-channel). Reads of the pregap (before sector 0) and at the lead-out start are rejected with ILLEGAL REQUEST, ASC/ASCQ 21/00. No write, erase, format, eject or firmware opcode can be built. |
| 7 | Whether HTOA and boundary overreading can be supported | The sample report says hidden track-one audio is not possible with this drive and overreading into the lead-out is refused. The ripper does not read audio before track 1; a sheet says so in a comment. |
| 8 | The practical retry and overlap strategy | **Settled and in use:** two flush-separated matching reads, up to 8 reads in all for a questionable sector, in chunks of 26. The overlap test agreed on all 27 comparisons. |
| 9 | Whether a second, known-compatible drive should be recommended | **Open.** The owner has no second drive, so nothing has been cross-checked. |
| 10 | WebUI Desktop or a direct WebView2 host | **Decided:** a direct WebView2 host (wry and tao), `SPEC-desktop-ui.md`. |

Unknown or open after this review: 3, 4, 5 and 9. The acceptance sheets say what would settle them (known-bad media, an AccurateRip-matched disc, a second drive).
