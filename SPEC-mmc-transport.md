# Spec: `mmc-transport`

**Depends on:** none · **Used by:** drive-discovery, cd-extraction · **PRD:** DU-014, DU-015, DU-016, Milestone 0 exit gate

## Objective
The only crate containing `unsafe` and Win32 device access. Sends SCSI CDBs to an optical drive through Windows SPTI, safely and read-only, and returns data plus decoded sense information. Everything above it depends on a `Transport` trait so it can be faked in tests.

## Interface (sketch)
```rust
pub trait Transport: Send {
    fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError>;
}
pub struct Command { pub cdb: Cdb, pub direction: DataIn, pub alloc_len: usize, pub timeout_ms: u32 }
pub struct Response { pub data: Vec<u8>, pub scsi_status: u8, pub sense: Option<Sense> }
pub struct Sense { pub key: u8, pub asc: u8, pub ascq: u8, pub raw: Vec<u8> }
```
- `SptiTransport::open(drive_letter | device_path)` using `IOCTL_SCSI_PASS_THROUGH_DIRECT` (or buffered variant, decided at M0).
- `Cdb` is built only via typed builders; raw CDB construction is private.
- **Allowlist (data-in only):** TEST UNIT READY, INQUIRY, GET CONFIGURATION, READ TOC/PMA/ATIP (incl. CD-Text format), READ CAPACITY, READ CD, READ(10/12) on audio, MODE SENSE(10) (read), GET EVENT STATUS NOTIFICATION, READ DISC INFORMATION, READ TRACK INFORMATION. Anything else is rejected at compile time (no builder) and at runtime (opcode check).
- Timeouts per command; cancellation checked between commands and honored by IOCTL timeout; no hung-handle on cancel.

## Testing
- Unit: CDB byte layouts for each builder vs fixtures; sense decoding (fixed + descriptor format) vs captured bytes; allowlist rejection test (every non-allowlisted opcode returns `Rejected`).
- Fake transport used by dependents (scripted responses, injected sense errors, delays).
- Hardware (gated): INQUIRY and TEST UNIT READY on DUD1N succeed; no-media returns NOT READY sense 02/3A decoded; cancel during a slow command returns promptly.

## Boundaries
- Always: `// SAFETY:` comment on each unsafe block; zero-initialize buffers; validate buffer lengths against `alloc_len`.
- Ask first: adding an opcode to the allowlist; switching IOCTL type.
- Never: expose a method that sends caller-supplied raw CDBs; send any write/eject/format/firmware opcode.

## Success Criteria
- Milestone 0 gate: a minimal program opens the DUD1N and returns decoded INQUIRY without admin (or documents that admin is required).
- 100% of allowlist/non-allowlist opcodes covered by tests.
- No `unsafe` outside this crate.
