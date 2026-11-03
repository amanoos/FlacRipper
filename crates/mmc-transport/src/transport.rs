use thiserror::Error;

use crate::cancel::CancelToken;
use crate::cdb::Cdb;
use crate::sense::Sense;

/// SCSI status byte for CHECK CONDITION.
pub const STATUS_CHECK_CONDITION: u8 = 0x02;

/// A data-in command: the CDB, the buffer size to allocate, and a time limit.
#[derive(Debug, Clone)]
pub struct Command {
    pub cdb: Cdb,
    pub alloc_len: usize,
    pub timeout_ms: u32,
}

impl Command {
    pub fn new(cdb: Cdb, alloc_len: usize, timeout_ms: u32) -> Self {
        Self {
            cdb,
            alloc_len,
            timeout_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub data: Vec<u8>,
    pub scsi_status: u8,
    pub sense: Option<Sense>,
}

/// A command the device completed with a non-GOOD status.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("command failed with SCSI status {scsi_status:#04x}")]
pub struct CommandFailure {
    pub scsi_status: u8,
    pub sense: Option<Sense>,
}

impl Response {
    pub fn is_good(&self) -> bool {
        self.scsi_status == 0 && self.sense.is_none()
    }

    pub fn into_data(self) -> Result<Vec<u8>, CommandFailure> {
        if self.is_good() {
            Ok(self.data)
        } else {
            Err(CommandFailure {
                scsi_status: self.scsi_status,
                sense: self.sense,
            })
        }
    }
}

/// Failures to get a command to the device or back; a device that answers with
/// CHECK CONDITION is a successful transfer and shows up in [`Response`] instead.
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("opcode {opcode:#04x} is not on the read-only allowlist")]
    Rejected { opcode: u8 },
    #[error("command timed out after {timeout_ms} ms")]
    Timeout { timeout_ms: u32 },
    #[error("command cancelled")]
    Cancelled,
    #[error("transport I/O error: {0}")]
    Io(String),
}

pub trait Transport: Send {
    fn execute(&self, cmd: &Command, cancel: &CancelToken) -> Result<Response, TransportError>;
}
