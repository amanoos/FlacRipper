//! Reads at the edges of the disc: before LBA 0 (the pregap, where hidden-track audio can live)
//! and past the lead-out. They are ordinary read-only READ CD commands with a short timeout;
//! a drive that refuses them is giving an answer, not failing.

use mmc_transport::{CancelToken, Cdb, Command, Transport, TransportError};

use crate::units::BYTES_PER_SECTOR;

/// Edge reads are expected to fail on some drives, so do not wait long for them.
const TIMEOUT_MS: u32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeRead {
    /// The drive returned the requested sectors. `all_zero` is true for silence.
    Delivered { sectors: u32, all_zero: bool },
    /// The drive refused the read (for example an address out of range).
    Rejected { key_name: String, asc: u8, ascq: u8 },
    /// The read did not complete: timeout, cancellation, I/O error, or a short answer.
    Failed(String),
}

/// Read `sectors` sectors starting at `lba`, which may be negative (the pregap) or past the
/// lead-out. Negative addresses go to the drive as 32-bit two's complement.
pub fn probe_edge_read<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
    lba: i64,
    sectors: u32,
) -> EdgeRead {
    let expected = sectors as usize * BYTES_PER_SECTOR;
    let cmd = Command::new(
        Cdb::read_cd(lba as i32 as u32, sectors, false),
        expected,
        TIMEOUT_MS,
    );
    let response = match transport.execute(&cmd, cancel) {
        Ok(r) => r,
        Err(TransportError::Cancelled) => return EdgeRead::Failed("cancelled".to_string()),
        Err(e) => return EdgeRead::Failed(e.to_string()),
    };
    if !response.is_good() {
        return match response.sense {
            Some(s) => EdgeRead::Rejected {
                key_name: s.key_name(),
                asc: s.asc,
                ascq: s.ascq,
            },
            None => EdgeRead::Failed(format!(
                "SCSI status {:#04x} without sense data",
                response.scsi_status
            )),
        };
    }
    if response.data.len() != expected {
        return EdgeRead::Failed(format!(
            "short answer: expected {expected} bytes, got {}",
            response.data.len()
        ));
    }
    EdgeRead::Delivered {
        sectors,
        all_zero: response.data.iter().all(|&b| b == 0),
    }
}
