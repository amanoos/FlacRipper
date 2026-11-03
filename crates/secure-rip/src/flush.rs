//! Where to read to push a range out of the drive's audio cache before re-reading it.

/// Sectors to read as a flush. 2 500 sectors is about 5.9 MB, more than the buffers of the
/// drives this project has met, and the same size the cache test uses.
pub const FLUSH_SECTORS: u32 = 2500;

/// Gap left between the range and the flush region so the flush does not touch the range.
const GAP_SECTORS: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlushRegion {
    pub lba: u32,
    pub sectors: u32,
}

/// A region of [`FLUSH_SECTORS`] that does not overlap `range_first..range_first+range_sectors`
/// and lies inside the disc (`0..leadout_lba`): after the range if it fits, otherwise before it.
/// `None` if the disc has no room for one.
pub fn choose_flush_region(
    range_first: u32,
    range_sectors: u32,
    leadout_lba: u32,
) -> Option<FlushRegion> {
    let range_end = range_first.checked_add(range_sectors)?;
    let after = range_end.checked_add(GAP_SECTORS)?;
    if after.checked_add(FLUSH_SECTORS)? <= leadout_lba {
        return Some(FlushRegion {
            lba: after,
            sectors: FLUSH_SECTORS,
        });
    }
    let before = range_first.checked_sub(GAP_SECTORS + FLUSH_SECTORS)?;
    Some(FlushRegion {
        lba: before,
        sectors: FLUSH_SECTORS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flush_goes_after_the_range_when_there_is_room() {
        let r = choose_flush_region(1000, 500, 100_000).unwrap();
        assert_eq!(
            r,
            FlushRegion {
                lba: 1564,
                sectors: 2500
            }
        );
    }

    #[test]
    fn near_the_end_of_the_disc_the_flush_goes_before_the_range() {
        let r = choose_flush_region(97_000, 2_000, 100_000).unwrap();
        assert_eq!(r.lba, 97_000 - 64 - 2500);
        assert!(r.lba + r.sectors <= 97_000);
    }

    #[test]
    fn a_flush_never_overlaps_the_range_or_leaves_the_disc() {
        for (first, len, leadout) in [
            (0, 10, 50_000),
            (47_000, 2_990, 50_000),
            (30_000, 100, 36_000),
        ] {
            let r = choose_flush_region(first, len, leadout).unwrap();
            assert!(r.lba + r.sectors <= leadout, "{r:?}");
            assert!(r.lba + r.sectors <= first || r.lba >= first + len, "{r:?}");
        }
    }

    #[test]
    fn a_disc_too_small_for_a_flush_has_none() {
        assert_eq!(choose_flush_region(0, 1000, 3000), None);
    }
}
