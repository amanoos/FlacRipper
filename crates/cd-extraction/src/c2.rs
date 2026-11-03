//! C2 error-pointer probe: does the drive actually return C2 data when asked for it?
//!
//! This shows only that the drive *delivers* C2 pointers. Whether it flags real errors
//! correctly cannot be shown on a clean disc, so reliability is assessed elsewhere and stays
//! unknown without known-bad media.

use mmc_transport::{CancelToken, Cdb, Command, Transport};

use crate::units::BYTES_PER_SECTOR;

/// One bit per byte of the 2352-byte sector.
pub const C2_BYTES_PER_SECTOR: usize = 294;
/// 24 sectors with C2 data is 63,504 bytes, which fits in one 64 KiB transfer.
pub const C2_PROBE_SECTORS: u32 = 24;
const TIMEOUT_MS: u32 = 15_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum C2Outcome {
    /// The drive returned user data plus C2 pointers. `c2_error_bits_set` counts the set bits.
    Delivered {
        sectors: u32,
        c2_error_bits_set: u64,
        bytes_per_sector: usize,
    },
    /// The command succeeded but the drive returned plain audio, as if C2 had not been requested.
    Ignored { bytes_per_sector: usize },
    /// The drive refused the command.
    Rejected { key_name: String, asc: u8, ascq: u8 },
    /// The probe could not be completed (timeout, I/O error, or an unexpected response size).
    Failed(String),
}

/// Read [`C2_PROBE_SECTORS`] sectors from `lba` asking for user data plus C2 error pointers.
pub fn probe_c2<T: Transport + ?Sized>(transport: &T, cancel: &CancelToken, lba: u32) -> C2Outcome {
    let with_c2 = BYTES_PER_SECTOR + C2_BYTES_PER_SECTOR;
    let expected = C2_PROBE_SECTORS as usize * with_c2;
    let plain = C2_PROBE_SECTORS as usize * BYTES_PER_SECTOR;

    let cmd = Command::new(
        Cdb::read_cd(lba, C2_PROBE_SECTORS, true),
        expected,
        TIMEOUT_MS,
    );
    let response = match transport.execute(&cmd, cancel) {
        Ok(r) => r,
        Err(e) => return C2Outcome::Failed(e.to_string()),
    };
    if !response.is_good() {
        return match response.sense {
            Some(s) => C2Outcome::Rejected {
                key_name: s.key_name(),
                asc: s.asc,
                ascq: s.ascq,
            },
            None => C2Outcome::Failed(format!(
                "SCSI status {:#04x} without sense data",
                response.scsi_status
            )),
        };
    }

    let len = response.data.len();
    if len == expected {
        let (sectors, _) = response
            .data
            .as_chunks::<{ BYTES_PER_SECTOR + C2_BYTES_PER_SECTOR }>();
        let bits = sectors
            .iter()
            .flat_map(|sector| &sector[BYTES_PER_SECTOR..])
            .map(|b| u64::from(b.count_ones()))
            .sum();
        C2Outcome::Delivered {
            sectors: C2_PROBE_SECTORS,
            c2_error_bits_set: bits,
            bytes_per_sector: with_c2,
        }
    } else if len == plain {
        C2Outcome::Ignored {
            bytes_per_sector: BYTES_PER_SECTOR,
        }
    } else {
        C2Outcome::Failed(format!(
            "unexpected response length of {len} bytes (expected {expected} with C2 data or \
             {plain} without)"
        ))
    }
}
