//! The complete set of SCSI opcodes this project is allowed to send.
//! Every entry is a data-in or no-data query; none modifies the drive or disc.

use crate::cdb::Cdb;
use crate::transport::TransportError;

pub const TEST_UNIT_READY: u8 = 0x00;
pub const INQUIRY: u8 = 0x12;
pub const READ_CAPACITY_10: u8 = 0x25;
pub const READ_10: u8 = 0x28;
pub const READ_TOC: u8 = 0x43;
pub const GET_CONFIGURATION: u8 = 0x46;
pub const GET_EVENT_STATUS_NOTIFICATION: u8 = 0x4A;
pub const READ_DISC_INFORMATION: u8 = 0x51;
pub const READ_TRACK_INFORMATION: u8 = 0x52;
pub const MODE_SENSE_10: u8 = 0x5A;
pub const READ_12: u8 = 0xA8;
pub const READ_CD: u8 = 0xBE;

const ALLOWED: [u8; 12] = [
    TEST_UNIT_READY,
    INQUIRY,
    READ_CAPACITY_10,
    READ_10,
    READ_TOC,
    GET_CONFIGURATION,
    GET_EVENT_STATUS_NOTIFICATION,
    READ_DISC_INFORMATION,
    READ_TRACK_INFORMATION,
    MODE_SENSE_10,
    READ_12,
    READ_CD,
];

pub fn is_allowed(opcode: u8) -> bool {
    ALLOWED.contains(&opcode)
}

/// Runtime guard used by every transport before a command reaches a device.
pub fn check(cdb: &Cdb) -> Result<(), TransportError> {
    if is_allowed(cdb.opcode()) {
        Ok(())
    } else {
        Err(TransportError::Rejected {
            opcode: cdb.opcode(),
        })
    }
}
