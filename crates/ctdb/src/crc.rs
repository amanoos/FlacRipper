//! CRC32 (the zlib/IEEE one: reflected polynomial `0xedb88320`, start and final XOR
//! `0xffffffff`), streaming, and the zlib method for combining two CRCs.

const POLY: u32 = 0xedb8_8320;

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ POLY } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// A CRC32 that takes its input in pieces.
#[derive(Debug, Clone)]
pub struct Crc32 {
    state: u32,
    len: u64,
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    pub fn new() -> Self {
        Crc32 {
            state: 0xffff_ffff,
            len: 0,
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        let mut c = self.state;
        for &b in bytes {
            c = TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
        }
        self.state = c;
        self.len += bytes.len() as u64;
    }

    /// Bytes seen so far.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The CRC of everything seen. Does not consume the stream, so more may follow.
    pub fn finish(&self) -> u32 {
        self.state ^ 0xffff_ffff
    }
}

/// CRC32 of `bytes` in one call.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut stream = Crc32::new();
    stream.update(bytes);
    stream.finish()
}

/// Frames CTDB leaves out at each end of the disc when it takes the disc's CRC32. Found by
/// experiment: with this cut the CRC32 of a real 16-track disc's audio equals the entry id
/// printed in its EAC log.
pub const DISC_SKIP_FRAMES: usize = 5_880;

/// The CRC32 CTDB keeps for a whole disc: the CRC32 of its audio (16-bit stereo, tracks in order)
/// without the first and last [`DISC_SKIP_FRAMES`] frames. A disc with no more than twice that
/// many frames has nothing left, and its value is that of empty input, zero.
///
/// It takes the audio in pieces; the last [`DISC_SKIP_FRAMES`] frames are held back until more
/// audio arrives, so they never enter the CRC.
#[derive(Debug, Clone)]
pub struct DiscCrc {
    crc: Crc32,
    head_left: usize,
    held: Vec<u8>,
    bytes: u64,
}

const BYTES_PER_FRAME: usize = 4;

impl Default for DiscCrc {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscCrc {
    pub fn new() -> Self {
        DiscCrc {
            crc: Crc32::new(),
            head_left: DISC_SKIP_FRAMES * BYTES_PER_FRAME,
            held: Vec::new(),
            bytes: 0,
        }
    }

    pub fn update(&mut self, mut bytes: &[u8]) {
        self.bytes += bytes.len() as u64;
        let drop = self.head_left.min(bytes.len());
        self.head_left -= drop;
        bytes = &bytes[drop..];
        self.held.extend_from_slice(bytes);
        let keep = DISC_SKIP_FRAMES * BYTES_PER_FRAME;
        if self.held.len() > keep {
            let release = self.held.len() - keep;
            self.crc.update(&self.held[..release]);
            self.held.drain(..release);
        }
    }

    /// All frames seen so far, including the ones left out.
    pub fn frames(&self) -> u64 {
        self.bytes / BYTES_PER_FRAME as u64
    }

    pub fn finish(&self) -> u32 {
        self.crc.finish()
    }
}

fn times(matrix: &[u32; 32], mut vector: u32) -> u32 {
    let mut sum = 0;
    let mut row = 0;
    while vector != 0 {
        if vector & 1 != 0 {
            sum ^= matrix[row];
        }
        vector >>= 1;
        row += 1;
    }
    sum
}

fn square(matrix: &[u32; 32]) -> [u32; 32] {
    let mut out = [0u32; 32];
    for (n, slot) in out.iter_mut().enumerate() {
        *slot = times(matrix, matrix[n]);
    }
    out
}

/// The CRC of `a` followed by `b`, from `crc_a = crc32(a)`, `crc_b = crc32(b)` and the length of
/// `b` in bytes (the method of zlib's `crc32_combine`).
pub fn combine_crc32(crc_a: u32, crc_b: u32, len_b: u64) -> u32 {
    if len_b == 0 {
        return crc_a;
    }
    // The operator that advances a CRC over one zero bit, then squared up to one zero byte.
    let mut odd = [0u32; 32];
    odd[0] = POLY;
    let mut row = 1u32;
    for slot in odd.iter_mut().skip(1) {
        *slot = row;
        row <<= 1;
    }
    let mut even = square(&odd); // two zero bits
    odd = square(&even); // four zero bits

    let mut crc = crc_a;
    let mut len = len_b;
    loop {
        even = square(&odd); // first pass: one zero byte
        if len & 1 != 0 {
            crc = times(&even, crc);
        }
        len >>= 1;
        if len == 0 {
            break;
        }
        odd = square(&even);
        if len & 1 != 0 {
            crc = times(&odd, crc);
        }
        len >>= 1;
        if len == 0 {
            break;
        }
    }
    crc ^ crc_b
}
