use crate::allowlist as op;

/// A SCSI command descriptor block. Only the typed constructors below can
/// create one, so every `Cdb` in production code uses an allowlisted opcode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cdb {
    bytes: Vec<u8>,
}

impl Cdb {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn opcode(&self) -> u8 {
        self.bytes[0]
    }

    /// Test-only escape hatch for proving that forbidden opcodes are rejected.
    #[cfg(test)]
    pub(crate) fn from_raw(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.to_vec(),
        }
    }

    fn cdb6(opcode: u8) -> [u8; 6] {
        let mut b = [0u8; 6];
        b[0] = opcode;
        b
    }

    fn cdb10(opcode: u8) -> [u8; 10] {
        let mut b = [0u8; 10];
        b[0] = opcode;
        b
    }

    fn from_array<const N: usize>(b: [u8; N]) -> Self {
        Self { bytes: b.to_vec() }
    }

    pub fn test_unit_ready() -> Self {
        Self::from_array(Self::cdb6(op::TEST_UNIT_READY))
    }

    pub fn inquiry(alloc_len: u8) -> Self {
        let mut b = Self::cdb6(op::INQUIRY);
        b[4] = alloc_len;
        Self::from_array(b)
    }

    /// GET CONFIGURATION returning all features at or after `start_feature`.
    pub fn get_configuration(start_feature: u16, alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::GET_CONFIGURATION);
        b[2..4].copy_from_slice(&start_feature.to_be_bytes());
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }

    /// READ TOC/PMA/ATIP. `format` is the low nibble of byte 2 (0 = TOC, 2 = full TOC, 5 = CD-Text).
    pub fn read_toc(format: u8, msf: bool, track_or_session: u8, alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::READ_TOC);
        b[1] = u8::from(msf) << 1;
        b[2] = format & 0x0F;
        b[6] = track_or_session;
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }

    pub fn read_capacity10() -> Self {
        Self::from_array(Self::cdb10(op::READ_CAPACITY_10))
    }

    /// READ CD for CD-DA sectors, user data only (2352 bytes/sector).
    /// With `c2` set, C2 error pointer bits are also requested.
    ///
    /// # Panics
    /// If `blocks` does not fit in 24 bits.
    pub fn read_cd(lba: u32, blocks: u32, c2: bool) -> Self {
        assert!(blocks <= 0x00FF_FFFF, "READ CD transfer length is 24 bits");
        let mut b = [0u8; 12];
        b[0] = op::READ_CD;
        b[1] = 0x01 << 2; // expected sector type: CD-DA
        b[2..6].copy_from_slice(&lba.to_be_bytes());
        b[6..9].copy_from_slice(&blocks.to_be_bytes()[1..]);
        b[9] = 0x10 | if c2 { 0x02 } else { 0 }; // user data [+ C2 error pointers]
        Self::from_array(b)
    }

    /// READ CD for CD-DA sectors with the raw P-W sub-channel (96 bytes per sector). With
    /// `user_data` the 2352 audio bytes come first in each sector; without, only the 96
    /// sub-channel bytes are returned. Same opcode as [`Cdb::read_cd`].
    ///
    /// # Panics
    /// If `blocks` does not fit in 24 bits.
    pub fn read_cd_sub(lba: u32, blocks: u32, user_data: bool) -> Self {
        assert!(blocks <= 0x00FF_FFFF, "READ CD transfer length is 24 bits");
        let mut b = [0u8; 12];
        b[0] = op::READ_CD;
        b[1] = 0x01 << 2; // expected sector type: CD-DA
        b[2..6].copy_from_slice(&lba.to_be_bytes());
        b[6..9].copy_from_slice(&blocks.to_be_bytes()[1..]);
        b[9] = if user_data { 0x10 } else { 0x00 };
        b[10] = 0x01; // sub-channel selection: raw P-W
        Self::from_array(b)
    }

    pub fn read10(lba: u32, blocks: u16) -> Self {
        let mut b = Self::cdb10(op::READ_10);
        b[2..6].copy_from_slice(&lba.to_be_bytes());
        b[7..9].copy_from_slice(&blocks.to_be_bytes());
        Self::from_array(b)
    }

    /// MODE SENSE(10), current values, block descriptors disabled.
    pub fn mode_sense10(page: u8, alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::MODE_SENSE_10);
        b[1] = 0x08;
        b[2] = page & 0x3F;
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }

    /// GET EVENT STATUS NOTIFICATION, polled, media class.
    pub fn get_event_status_media(alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::GET_EVENT_STATUS_NOTIFICATION);
        b[1] = 0x01;
        b[4] = 0x10;
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }

    pub fn read_disc_information(alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::READ_DISC_INFORMATION);
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }

    pub fn read_track_information_by_track(track: u8, alloc_len: u16) -> Self {
        let mut b = Self::cdb10(op::READ_TRACK_INFORMATION);
        b[1] = 0x01;
        b[2..6].copy_from_slice(&u32::from(track).to_be_bytes());
        b[7..9].copy_from_slice(&alloc_len.to_be_bytes());
        Self::from_array(b)
    }
}
