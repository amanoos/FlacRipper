//! Reading CD audio: sector and sample arithmetic, the read-offset contract, and plain reads.
//!
//! A *frame* is one stereo sample pair (4 bytes, what AccurateRip calls a "sample"); a CDDA
//! sector holds 588 of them. The offset convention is documented in `docs/offset-convention.md`.

mod c2;
mod checksum;
mod edge;
mod offset;
mod read;
mod units;

pub use c2::{probe_c2, C2Outcome, C2_BYTES_PER_SECTOR, C2_PROBE_SECTORS};
pub use checksum::{PcmChecksums, PcmHasher};
pub use edge::{probe_edge_read, EdgeRead};
pub use offset::{plan_read, DatabaseConvention, ReadPlan, SampleOffset, Unavailable};
pub use read::{read_range, ReadError, ReadFailure, ReadOptions, ReadSummary};
pub use units::{
    frame_to_lba, frames_to_bytes, lba_to_frame, lba_to_msf, msf_to_lba, Msf, BYTES_PER_FRAME,
    BYTES_PER_SECTOR, FRAMES_PER_SECTOR,
};
