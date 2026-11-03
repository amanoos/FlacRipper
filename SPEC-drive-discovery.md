# Spec: `drive-discovery`

**Depends on:** mmc-transport · **Used by:** drive-characterization · **PRD:** DU-001–006, DU-010–013, DU-040

## Objective
Identify installed optical drives and report what each *says* about itself, with the source of every value. Strictly separates **device firmware identity (SCSI INQUIRY)** from **Windows driver identity** (the reported `10.0.26100.9711` is suspected to be the latter).

## Behavior
- **Enumerate** CD/DVD devices (drive letter, device instance path, bus type e.g. SATA/USB via storage descriptor / SetupAPI). Multiple drives supported; removal mid-scan handled without panic (DU-006).
- **Identity:** INQUIRY vendor / product / revision (SPTI) → `DriveIdentity`. Windows driver name/version/date read from device properties → `WindowsDriverInfo`. Never merged into one field.
- **Capabilities (Advertised):** GET CONFIGURATION feature list (profiles, CD Read, CD Mastering, Real-Time Streaming, etc.), parsed into typed features with raw bytes retained; READ CAPACITY/media state; supported read-command variants (READ CD sub-channel/C2 flags are *probed by DU-013 query*, reported `Advertised`/`Unknown`, not `Confirmed`).
- **Disc:** READ TOC (full TOC + session info), track list marked audio/data, mixed-mode flagged (DU-040); CD-Text if present (DU-012, Should).
- Every item = `{ value, evidence: Evidence, source: String }`; failed commands recorded with sense data (DU-014), not dropped.

## Types (sketch)
```rust
pub struct DriveInfo { pub letter: char, pub instance_path: String, pub transport: Transport Kind,
    pub identity: Evidenced<DriveIdentity>, pub windows_driver: Evidenced<WindowsDriverInfo>,
    pub features: Vec<Feature>, pub command_log: Vec<CommandRecord> }
pub struct Toc { pub tracks: Vec<TocTrack>, pub leadout_lba: u32 }   // TocTrack{number, lba_start, is_audio, pre_emphasis, copy_permitted}
```

## Testing
- Unit (fixtures): INQUIRY, GET CONFIGURATION (multi-feature, truncated, malformed), READ TOC (audio-only, mixed-mode, 99-track edge), CD-Text packs → parsed values; truncated/garbage input returns `ParseError`, never panics (add `cargo fuzz`-style property tests on parsers).
- Fake transport: no drive, no disc (NOT READY 02/3A), unsupported command (ILLEGAL REQUEST 05/20) all produce structured results.
- Hardware (gated): DUD1N identified; INQUIRY revision and driver version differ and are labeled separately; TOC of clean CD matches disc's track count.

## Boundaries
- Always: record raw response bytes (hex) alongside parsed form for auditability.
- Ask first: reading serial / vital product data pages beyond INQUIRY basics.
- Never: infer firmware from driver version; treat an advertised feature as a tested capability.

## Success Criteria
Acceptance criteria 1, 2, 3, 6, 10 of SPEC.md for the discovery portion; parsers 100% fixture-covered with no panics on fuzzed input.
