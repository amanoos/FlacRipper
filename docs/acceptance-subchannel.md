# subchannel acceptance (in progress)

Spec: `SPEC-subchannel.md`. Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user.

## S2: hardware probe (2026-11-04)
`discovery subchannel-probe --drive G:` on the second test disc (track 1 starts at sector 33), 16 sectors from LBA 133 each way:
- READ CD raw P-W, sub-channel only (96 bytes per sector): **16 of 16 Q frames passed their CRC**; the first says track 1, index 1, absolute time 00:03:58.
- READ CD with the audio bytes (2352 + 96 per sector): 16 of 16 passed, same first frame.
- 00:03:58 is 283 frames = LBA 133 + 150, so the position decoding agrees with the LBA that was read. The CRC polynomial, the inversion and the bit layout were written from the documentation and the frames were never seen before this run; real frames passing the CRC is the independent check of that.
- Evidence state: observed on this drive and disc on 2026-11-04. It does not say that every disc returns clean Q, or anything about other drives.
- Decision point of the spec: the drive can return the sub-channel, so S3-S8 go ahead.

## S4: first hardware scan (2026-11-04)
`discovery subchannel --drive G: --out reports/sub-a/scan.json` on the second test disc (the 1985 Beethoven Violin Concerto, Mutter/Karajan; track starts 33, 119 773, 171 105; lead-out 217 340). 42 read commands, about 6.5 s, sub-channel read alone.
- **Pre-gaps:** track 1 from sector 0 (33 sectors, the hidden stretch before track 1); track 2 from sector 119 390 (**383 sectors, 5.1 s**); track 3 none. Found by binary search on the Q track number; no independent reference for this disc yet (the EAC sheet comparison is for the BB King disc, if it is available).
- **Catalogue number:** `0028941381828`, 7 frames agreeing. It equals the barcode MusicBrainz lists for the release chosen earlier from this disc's disc ID (`028941381828`, release `ad96923b-...`) once padded to 13 digits. That is an independent confirmation of the decoder and of the release choice.
- **ISRC:** every ADR 3 frame on the whole disc, in a raw dump at nine places from sector 98 to 190 600 (including across both track boundaries), is `DEF057901270`: this pressing carries a single ISRC for all three tracks. The tool therefore marks the ISRC of all three tracks `unreliable` (the same ISRC on several tracks cannot identify a recording each) and writes no ISRC tag. This rule was added after the first scan showed the repeated value (commit message of S4).
- **CRC failures:** about 1 sector in 100-200 had a Q frame that failed its CRC in the dumps; the scan ignores them and the values above did not depend on any single frame.
- The scan file validates offline (`subchannel-check`), and an existing scan file is refused without `--overwrite`.
