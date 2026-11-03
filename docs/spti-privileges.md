# SPTI privileges finding (Milestone 0)

**Question (SPEC.md decision 1):** can a normal, non-administrator user send read-only SCSI commands to the optical drive through Windows SPTI?

**Answer on the reference machine: yes.**

| Item | Value |
|---|---|
| Date | 2026-11-02 |
| OS | Windows 11 Pro 10.0.26300, x64 |
| Drive | `hp HLDS DVDROM DUD1N` on `G:`, internal SATA, disc loaded |
| Process elevation | **Not elevated** (`IsUserAnAdmin` = false; confirmed by `discovery probe` printing `Elevated: no`) |
| Open call | `CreateFileW(\\.\G:, GENERIC_READ \| GENERIC_WRITE, FILE_SHARE_READ \| FILE_SHARE_WRITE, OPEN_EXISTING, FILE_FLAG_OVERLAPPED)` |
| IOCTL | `IOCTL_SCSI_PASS_THROUGH_DIRECT`, data-in, page-aligned buffer |
| Commands that succeeded | INQUIRY (36 bytes), TEST UNIT READY |
| Result | Both succeeded without elevation |

## Notes
- `IOCTL_SCSI_PASS_THROUGH_DIRECT` is defined with read **and** write access bits, so the handle is opened with `GENERIC_READ | GENERIC_WRITE`. That is an access right on the device handle, not a capability to write to the disc: every command passes the opcode allowlist in `mmc-transport` first, and no write, erase, format, eject or firmware opcode can be built.
- If the open ever fails with access denied, `SptiTransport::open` reports "access denied (administrator rights may be required)". Per SPEC.md, elevation must not be required without asking first.

## Not yet verified
- Behavior on other machines, Windows builds, or USB bridges.
- The "no disc" response (NOT READY, ASC/ASCQ 3A/00) on real hardware: a disc was loaded for this run. To check, empty the tray and run:
  `FLAC_EXPECT_NO_MEDIA=1 cargo test -p mmc-transport --features hardware --test hardware -- --ignored --test-threads=1`
  The decoding itself is covered by fixture unit tests.
- A timeout on a genuinely slow or stalled command (no way to provoke one safely; the wall-clock abort path is exercised by code review only, not on hardware).
