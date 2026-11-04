# subchannel acceptance (in progress)

Spec: `SPEC-subchannel.md`. Reference drive: HP HLDS DVDROM DUD1N (firmware MDM2), normal (non-elevated) user.

## S2: hardware probe (2026-11-04)
`discovery subchannel-probe --drive G:` on the second test disc (track 1 starts at sector 33), 16 sectors from LBA 133 each way:
- READ CD raw P-W, sub-channel only (96 bytes per sector): **16 of 16 Q frames passed their CRC**; the first says track 1, index 1, absolute time 00:03:58.
- READ CD with the audio bytes (2352 + 96 per sector): 16 of 16 passed, same first frame.
- 00:03:58 is 283 frames = LBA 133 + 150, so the position decoding agrees with the LBA that was read. The CRC polynomial, the inversion and the bit layout were written from the documentation and the frames were never seen before this run; real frames passing the CRC is the independent check of that.
- Evidence state: observed on this drive and disc on 2026-11-04. It does not say that every disc returns clean Q, or anything about other drives.
- Decision point of the spec: the drive can return the sub-channel, so S3-S8 go ahead.
