//! Parsers for what the drive advertises: GET CONFIGURATION features and MODE SENSE page 0x2A.
//! Everything parsed here is *advertised*, not demonstrated by a test.

use serde::Serialize;

use crate::inquiry::{serialize_hex, ParseError};

const HEADER_LEN: usize = 8;
const FEATURE_PROFILE_LIST: u16 = 0x0000;
const FEATURE_CD_READ: u16 = 0x001E;
const FEATURE_DRIVE_SERIAL_NUMBER: u16 = 0x0108;
const MODE_PAGE_CD_CAPABILITIES: u8 = 0x2A;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub number: u16,
    pub current: bool,
}

impl Profile {
    pub fn name(&self) -> String {
        profile_name(self.number)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Feature {
    pub code: u16,
    pub version: u8,
    pub persistent: bool,
    pub current: bool,
    #[serde(serialize_with = "serialize_hex")]
    pub data: Vec<u8>,
}

impl Feature {
    pub fn name(&self) -> String {
        // Some drives emit zero-length descriptors with code 0x0000; the real Profile List
        // always carries at least one profile.
        if self.code == FEATURE_PROFILE_LIST && self.data.is_empty() {
            return "Empty descriptor (code 0x0000)".to_string();
        }
        feature_name(self.code)
    }
}

/// The CD Read feature (0x001E): what the drive says about reading CDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CdRead {
    pub c2_flags: bool,
    pub cd_text: bool,
    pub digital_audio_play: bool,
}

/// Parsed GET CONFIGURATION response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Configuration {
    pub current_profile: u16,
    pub profiles: Vec<Profile>,
    pub features: Vec<Feature>,
    /// False if the drive reported more data than was returned (our buffer was too small).
    pub complete: bool,
    #[serde(serialize_with = "serialize_hex")]
    pub raw: Vec<u8>,
}

impl Configuration {
    pub fn current_profile_name(&self) -> String {
        profile_name(self.current_profile)
    }

    /// Zero the drive serial number (feature 0x0108) in the parsed feature and in the raw bytes,
    /// keeping the layout intact. Returns whether such a feature was present.
    pub fn redact_serial_number(&mut self) -> bool {
        let mut found = false;
        let mut pos = HEADER_LEN;
        for feature in &mut self.features {
            let body = pos + 4..pos + 4 + feature.data.len();
            if feature.code == FEATURE_DRIVE_SERIAL_NUMBER {
                feature.data.fill(0);
                if let Some(raw) = self.raw.get_mut(body.clone()) {
                    raw.fill(0);
                }
                found = true;
            }
            pos = body.end;
        }
        found
    }

    /// `None` if the drive did not list the CD Read feature at all.
    pub fn cd_read(&self) -> Option<CdRead> {
        let feature = self.features.iter().find(|f| f.code == FEATURE_CD_READ)?;
        let flags = *feature.data.first()?;
        Some(CdRead {
            c2_flags: flags & 0x02 != 0,
            cd_text: flags & 0x01 != 0,
            digital_audio_play: flags & 0x80 != 0,
        })
    }
}

pub fn parse_configuration(data: &[u8]) -> Result<Configuration, ParseError> {
    if data.len() < HEADER_LEN {
        return Err(ParseError::Truncated {
            need: HEADER_LEN,
            got: data.len(),
        });
    }
    let declared = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let declared_total = declared.saturating_add(4);
    let current_profile = u16::from_be_bytes([data[6], data[7]]);
    let end = declared_total.clamp(HEADER_LEN, data.len());

    let mut features = Vec::new();
    let mut profiles = Vec::new();
    let mut pos = HEADER_LEN;
    while pos < end {
        if pos + 4 > end {
            return Err(ParseError::Truncated {
                need: pos + 4,
                got: end,
            });
        }
        let code = u16::from_be_bytes([data[pos], data[pos + 1]]);
        let flags = data[pos + 2];
        let additional = usize::from(data[pos + 3]);
        let next = pos + 4 + additional;
        if next > end {
            return Err(ParseError::Truncated {
                need: next,
                got: end,
            });
        }
        let body = data[pos + 4..next].to_vec();
        if code == FEATURE_PROFILE_LIST {
            let (entries, _) = body.as_chunks::<4>();
            profiles.extend(entries.iter().map(|e| Profile {
                number: u16::from_be_bytes([e[0], e[1]]),
                current: e[2] & 0x01 != 0,
            }));
        }
        features.push(Feature {
            code,
            version: (flags >> 2) & 0x0F,
            persistent: flags & 0x02 != 0,
            current: flags & 0x01 != 0,
            data: body,
        });
        pos = next;
    }

    Ok(Configuration {
        current_profile,
        profiles,
        features,
        complete: declared_total <= data.len(),
        raw: data.to_vec(),
    })
}

fn profile_name(number: u16) -> String {
    match number {
        0x0000 => "None",
        0x0002 => "Removable disk",
        0x0008 => "CD-ROM",
        0x0009 => "CD-R",
        0x000A => "CD-RW",
        0x0010 => "DVD-ROM",
        0x0011 => "DVD-R",
        0x0012 => "DVD-RAM",
        0x0013 => "DVD-RW (restricted overwrite)",
        0x0014 => "DVD-RW (sequential)",
        0x001A => "DVD+RW",
        0x001B => "DVD+R",
        0x0040 => "BD-ROM",
        0x0041 => "BD-R (sequential)",
        0x0043 => "BD-RE",
        _ => return format!("Unknown profile {number:#06X}"),
    }
    .to_string()
}

fn feature_name(code: u16) -> String {
    match code {
        0x0000 => "Profile List",
        0x0001 => "Core",
        0x0002 => "Morphing",
        0x0003 => "Removable Medium",
        0x0004 => "Write Protect",
        0x0010 => "Random Readable",
        0x001D => "Multi-read",
        0x001E => "CD Read",
        0x001F => "DVD Read",
        0x0100 => "Power Management",
        0x0101 => "S.M.A.R.T.",
        0x0102 => "Embedded Changer",
        0x0103 => "CD Audio External Play",
        0x0104 => "Microcode Upgrade",
        0x0105 => "Timeout",
        0x0106 => "DVD-CSS",
        0x0107 => "Real-Time Streaming",
        0x0108 => "Drive Serial Number",
        0x010C => "Firmware Information",
        _ => return format!("Unknown feature {code:#06X}"),
    }
    .to_string()
}

/// CD capability bits from MODE SENSE page 0x2A, as advertised by the drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CdCapabilities {
    pub audio_play: bool,
    pub multi_session: bool,
    pub cdda_commands_supported: bool,
    pub cdda_stream_accurate: bool,
    pub c2_pointers_supported: bool,
}

/// Parse a MODE SENSE(10) response (block descriptors disabled) for page 0x2A.
pub fn parse_cd_capabilities(data: &[u8]) -> Result<CdCapabilities, ParseError> {
    if data.len() < HEADER_LEN {
        return Err(ParseError::Truncated {
            need: HEADER_LEN,
            got: data.len(),
        });
    }
    let block_descriptors = usize::from(u16::from_be_bytes([data[6], data[7]]));
    let page = HEADER_LEN + block_descriptors;
    if data.len() < page + 6 {
        return Err(ParseError::Truncated {
            need: page + 6,
            got: data.len(),
        });
    }
    let code = data[page] & 0x3F;
    if code != MODE_PAGE_CD_CAPABILITIES {
        return Err(ParseError::Unexpected(format!(
            "mode page {code:#04x}, expected {MODE_PAGE_CD_CAPABILITIES:#04x}"
        )));
    }
    let (b4, b5) = (data[page + 4], data[page + 5]);
    Ok(CdCapabilities {
        audio_play: b4 & 0x01 != 0,
        multi_session: b4 & 0x40 != 0,
        cdda_commands_supported: b5 & 0x01 != 0,
        cdda_stream_accurate: b5 & 0x02 != 0,
        c2_pointers_supported: b5 & 0x10 != 0,
    })
}
