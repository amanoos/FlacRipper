use crc32fast::Hasher as Crc;
use sha2::{Digest, Sha256};

/// CRC-32 (IEEE) and SHA-256 of a run of PCM bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmChecksums {
    pub crc32: u32,
    pub sha256: [u8; 32],
}

impl PcmChecksums {
    pub fn sha256_hex(&self) -> String {
        self.sha256.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Incremental hasher, so a whole track never has to sit in memory.
pub struct PcmHasher {
    crc: Crc,
    sha: Sha256,
}

impl PcmHasher {
    pub fn new() -> Self {
        Self {
            crc: Crc::new(),
            sha: Sha256::new(),
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.crc.update(bytes);
        self.sha.update(bytes);
    }

    pub fn finish(self) -> PcmChecksums {
        PcmChecksums {
            crc32: self.crc.finalize(),
            sha256: self.sha.finalize().into(),
        }
    }
}

impl Default for PcmHasher {
    fn default() -> Self {
        Self::new()
    }
}
