use mmc_transport::{CancelToken, Cdb, Command, CommandFailure, Transport, TransportError};
use serde::{Serialize, Serializer};
use thiserror::Error;

const INQUIRY_LEN: usize = 36;
const INQUIRY_TIMEOUT_MS: u32 = 5_000;
/// SCSI peripheral device type for CD/DVD devices.
const PERIPHERAL_CD_DVD: u8 = 0x05;

/// Standard INQUIRY data: the drive's own identity, not the Windows driver's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Inquiry {
    pub peripheral_device_type: u8,
    pub vendor: String,
    pub product: String,
    /// Product revision level as reported by the device (firmware identifier).
    pub revision: String,
    /// The response bytes exactly as received, kept for audit and serialized as hex.
    #[serde(serialize_with = "serialize_hex")]
    pub raw: Vec<u8>,
}

pub(crate) fn serialize_hex<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    s.serialize_str(&hex)
}

impl Inquiry {
    pub fn is_optical(&self) -> bool {
        self.peripheral_device_type == PERIPHERAL_CD_DVD
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("response truncated: need {need} bytes, got {got}")]
    Truncated { need: usize, got: usize },
    #[error("unexpected content: {0}")]
    Unexpected(String),
}

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    CommandFailed(#[from] CommandFailure),
    #[error(transparent)]
    Parse(#[from] ParseError),
}

pub fn parse_inquiry(data: &[u8]) -> Result<Inquiry, ParseError> {
    if data.len() < INQUIRY_LEN {
        return Err(ParseError::Truncated {
            need: INQUIRY_LEN,
            got: data.len(),
        });
    }
    Ok(Inquiry {
        peripheral_device_type: data[0] & 0x1F,
        vendor: ascii_trim(&data[8..16]),
        product: ascii_trim(&data[16..32]),
        revision: ascii_trim(&data[32..36]),
        raw: data.to_vec(),
    })
}

/// Send INQUIRY and parse the standard response.
pub fn read_inquiry<T: Transport + ?Sized>(
    transport: &T,
    cancel: &CancelToken,
) -> Result<Inquiry, DiscoveryError> {
    let cmd = Command::new(
        Cdb::inquiry(INQUIRY_LEN as u8),
        INQUIRY_LEN,
        INQUIRY_TIMEOUT_MS,
    );
    let data = transport.execute(&cmd, cancel)?.into_data()?;
    Ok(parse_inquiry(&data)?)
}

/// Printable ASCII only (anything else becomes `?`), with padding trimmed.
fn ascii_trim(bytes: &[u8]) -> String {
    let s: String = bytes
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '?'
            }
        })
        .collect();
    s.trim().to_string()
}
