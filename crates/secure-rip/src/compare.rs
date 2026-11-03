//! Tally of what repeated reads of one sector returned, and the rule that decides from it.

use sha2::{Digest as _, Sha256};

pub const SECTOR_BYTES: usize = 2352;

/// First 16 bytes of the SHA-256 of a sector: enough to compare reads, small enough to keep one
/// per sector of a whole disc.
pub type Digest = [u8; 16];

pub fn digest(sector: &[u8]) -> Digest {
    let full = Sha256::digest(sector);
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

/// One distinct value a sector has returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    pub digest: Digest,
    pub count: u32,
    /// The bytes, if any read of this value kept them. A value seen only in a digest-only pass
    /// has none.
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectorOutcome {
    /// One value was read at least `min_matches` times and more often than any other.
    Verified,
    /// No value qualified and the reads disagree.
    Inconsistent,
    /// Only one value was ever read, fewer than `min_matches` times, the rest of the reads failed.
    Unconfirmed,
    /// Every read failed.
    Unreadable,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectorReads {
    observed: Vec<Observed>,
    failed: u32,
}

impl SectorReads {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a successful read, keeping the bytes.
    pub fn record(&mut self, sector: &[u8]) {
        self.record_digest(digest(sector), Some(sector));
    }

    /// Record a successful read known only by its digest.
    pub fn record_digest_only(&mut self, d: Digest) {
        self.record_digest(d, None);
    }

    fn record_digest(&mut self, d: Digest, data: Option<&[u8]>) {
        match self.observed.iter_mut().find(|o| o.digest == d) {
            Some(o) => {
                o.count += 1;
                if o.data.is_none() {
                    o.data = data.map(<[u8]>::to_vec);
                }
            }
            None => self.observed.push(Observed {
                digest: d,
                count: 1,
                data: data.map(<[u8]>::to_vec),
            }),
        }
    }

    pub fn record_failure(&mut self) {
        self.failed += 1;
    }

    pub fn failed_reads(&self) -> u32 {
        self.failed
    }

    pub fn total_reads(&self) -> u32 {
        self.failed + self.observed.iter().map(|o| o.count).sum::<u32>()
    }

    pub fn observed(&self) -> &[Observed] {
        &self.observed
    }

    /// The value to accept now, if one has been read at least `min_matches` times and strictly
    /// more often than every other value.
    pub fn accepted(&self, min_matches: u32) -> Option<&Observed> {
        let top = self.observed.iter().max_by_key(|o| o.count)?;
        let leaders = self
            .observed
            .iter()
            .filter(|o| o.count == top.count)
            .count();
        (top.count >= min_matches && leaders == 1).then_some(top)
    }

    pub fn outcome(&self, min_matches: u32) -> SectorOutcome {
        if self.accepted(min_matches).is_some() {
            SectorOutcome::Verified
        } else if self.observed.is_empty() {
            SectorOutcome::Unreadable
        } else if self.observed.len() == 1 {
            SectorOutcome::Unconfirmed
        } else {
            SectorOutcome::Inconsistent
        }
    }

    /// The bytes to write for this sector: the accepted value, or for an unverified sector the
    /// most frequent value that has bytes (first seen wins a tie). `None` if nothing was read.
    pub fn chosen(&self, min_matches: u32) -> Option<&Observed> {
        self.accepted(min_matches).or_else(|| {
            self.observed.iter().filter(|o| o.data.is_some()).fold(
                None,
                |best: Option<&Observed>, o| match best {
                    Some(b) if b.count >= o.count => Some(b),
                    _ => Some(o),
                },
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sector(fill: u8) -> Vec<u8> {
        vec![fill; SECTOR_BYTES]
    }

    #[test]
    fn two_matching_reads_verify_a_sector() {
        let mut r = SectorReads::new();
        r.record(&sector(1));
        r.record(&sector(1));
        assert_eq!(r.outcome(2), SectorOutcome::Verified);
        assert_eq!(r.chosen(2).unwrap().data.as_deref(), Some(&sector(1)[..]));
    }

    #[test]
    fn one_read_is_not_enough() {
        let mut r = SectorReads::new();
        r.record(&sector(1));
        assert_eq!(r.accepted(2), None);
        assert_eq!(r.outcome(2), SectorOutcome::Unconfirmed);
    }

    #[test]
    fn two_against_one_is_decided_by_the_majority() {
        let mut r = SectorReads::new();
        r.record(&sector(1));
        r.record(&sector(2));
        assert_eq!(r.outcome(2), SectorOutcome::Inconsistent);
        r.record(&sector(1));
        assert_eq!(r.outcome(2), SectorOutcome::Verified);
        assert_eq!(r.accepted(2).unwrap().digest, digest(&sector(1)));
    }

    #[test]
    fn a_tie_is_not_accepted() {
        let mut r = SectorReads::new();
        for fill in [1, 2, 1, 2] {
            r.record(&sector(fill));
        }
        assert_eq!(r.accepted(2), None);
        assert_eq!(r.outcome(2), SectorOutcome::Inconsistent);
    }

    #[test]
    fn all_different_reads_are_inconsistent_and_keep_the_first_seen_on_a_tie() {
        let mut r = SectorReads::new();
        for fill in [7, 8, 9] {
            r.record(&sector(fill));
        }
        assert_eq!(r.outcome(2), SectorOutcome::Inconsistent);
        assert_eq!(r.chosen(2).unwrap().data.as_deref(), Some(&sector(7)[..]));
    }

    #[test]
    fn no_successful_read_is_unreadable_and_has_nothing_to_write() {
        let mut r = SectorReads::new();
        r.record_failure();
        r.record_failure();
        assert_eq!(r.outcome(2), SectorOutcome::Unreadable);
        assert_eq!(r.chosen(2), None);
        assert_eq!((r.failed_reads(), r.total_reads()), (2, 2));
    }

    #[test]
    fn failures_count_towards_the_read_total_but_not_towards_agreement() {
        let mut r = SectorReads::new();
        r.record(&sector(1));
        r.record_failure();
        r.record_failure();
        assert_eq!(r.total_reads(), 3);
        assert_eq!(r.outcome(2), SectorOutcome::Unconfirmed);
    }

    #[test]
    fn a_digest_only_read_counts_but_cannot_supply_bytes() {
        let mut r = SectorReads::new();
        r.record_digest_only(digest(&sector(1)));
        r.record(&sector(1));
        assert_eq!(r.outcome(2), SectorOutcome::Verified);
        // The bytes come from the read that kept them.
        assert_eq!(r.chosen(2).unwrap().data.as_deref(), Some(&sector(1)[..]));
    }

    #[test]
    fn a_value_without_bytes_is_never_chosen_for_writing() {
        let mut r = SectorReads::new();
        r.record_digest_only(digest(&sector(1)));
        r.record(&sector(2));
        // Tie at one read each: the value with bytes is the only one that can be written.
        assert_eq!(r.outcome(2), SectorOutcome::Inconsistent);
        assert_eq!(r.chosen(2).unwrap().digest, digest(&sector(2)));
    }

    #[test]
    fn digests_differ_for_different_sectors_and_match_for_equal_ones() {
        assert_eq!(digest(&sector(3)), digest(&sector(3)));
        assert_ne!(digest(&sector(3)), digest(&sector(4)));
    }
}
