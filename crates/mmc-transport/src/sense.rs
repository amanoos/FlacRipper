use thiserror::Error;

/// Decoded SCSI sense data, with the raw bytes kept for audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sense {
    pub key: u8,
    pub asc: u8,
    pub ascq: u8,
    pub raw: Vec<u8>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SenseError {
    #[error("sense data truncated: need {need} bytes, got {got}")]
    Truncated { need: usize, got: usize },
    #[error("unknown sense response code {0:#04x}")]
    UnknownFormat(u8),
}

impl Sense {
    /// Parse fixed (0x70/0x71) or descriptor (0x72/0x73) format sense data.
    pub fn parse(raw: &[u8]) -> Result<Self, SenseError> {
        let first = *raw
            .first()
            .ok_or(SenseError::Truncated { need: 1, got: 0 })?;
        let (key, asc, ascq) = match first & 0x7F {
            0x70 | 0x71 => {
                if raw.len() < 14 {
                    return Err(SenseError::Truncated {
                        need: 14,
                        got: raw.len(),
                    });
                }
                (raw[2] & 0x0F, raw[12], raw[13])
            }
            0x72 | 0x73 => {
                if raw.len() < 4 {
                    return Err(SenseError::Truncated {
                        need: 4,
                        got: raw.len(),
                    });
                }
                (raw[1] & 0x0F, raw[2], raw[3])
            }
            other => return Err(SenseError::UnknownFormat(other)),
        };
        Ok(Self {
            key,
            asc,
            ascq,
            raw: raw.to_vec(),
        })
    }

    /// NOT READY / MEDIUM NOT PRESENT.
    pub fn is_no_media(&self) -> bool {
        self.key == 0x02 && self.asc == 0x3A
    }

    pub fn key_name(&self) -> String {
        match self.key {
            0x0 => "NO SENSE",
            0x1 => "RECOVERED ERROR",
            0x2 => "NOT READY",
            0x3 => "MEDIUM ERROR",
            0x4 => "HARDWARE ERROR",
            0x5 => "ILLEGAL REQUEST",
            0x6 => "UNIT ATTENTION",
            0x7 => "DATA PROTECT",
            0x8 => "BLANK CHECK",
            0x9 => "VENDOR SPECIFIC",
            0xB => "ABORTED COMMAND",
            0xE => "MISCOMPARE",
            other => return format!("UNKNOWN ({other:#04X})"),
        }
        .to_string()
    }
}
