//! The offset contract, tested against a simulated drive.
//!
//! Convention (see docs/offset-convention.md): with offset `o`, the drive's audio appears
//! `o` frames late. True frame `j` is found at raw position `j + o`, so
//! `raw[r] == true[r - o]`.

use cd_extraction::{
    plan_read, DatabaseConvention, ReadPlan, SampleOffset, Unavailable, BYTES_PER_SECTOR,
    FRAMES_PER_SECTOR,
};

const SECTORS: i64 = 40;
const DISC_FRAMES: i64 = SECTORS * FRAMES_PER_SECTOR as i64;
const JUNK: [u8; 4] = [0xEE; 4];

/// Every frame of the "true" audio is unique, so any misalignment is visible.
fn true_frame(i: i64) -> [u8; 4] {
    (i as u32).to_le_bytes()
}

fn true_audio(start: i64, frames: u32) -> Vec<u8> {
    (start..start + i64::from(frames))
        .flat_map(true_frame)
        .collect()
}

/// A drive with the given offset reading whole sectors. Raw frame `r` carries true frame
/// `r - offset`; where that falls outside the disc the drive returns junk.
fn simulated_drive_read(first_lba: i64, sectors: u32, offset: i32) -> Vec<u8> {
    let first = first_lba * i64::from(FRAMES_PER_SECTOR);
    let last = first + i64::from(sectors) * i64::from(FRAMES_PER_SECTOR);
    let mut out = Vec::with_capacity(sectors as usize * BYTES_PER_SECTOR);
    for raw in first..last {
        let t = raw - i64::from(offset);
        if (0..DISC_FRAMES).contains(&t) {
            out.extend(true_frame(t));
        } else {
            out.extend(JUNK);
        }
    }
    out
}

fn plan(start: i64, frames: u32, offset: i32) -> Result<ReadPlan, Unavailable> {
    plan_read(start, frames, SampleOffset(offset), 0..DISC_FRAMES)
}

#[test]
fn every_offset_from_minus_2000_to_plus_2000_aligns_exactly_or_is_unavailable() {
    const LEN: u32 = 1200; // more than two sectors
    let last_start = DISC_FRAMES - i64::from(LEN);
    let starts = [
        0,
        1,
        587,
        588,
        1000,
        3 * 588 + 5,
        DISC_FRAMES / 2,
        last_start,
    ];

    for offset in -2000..=2000i32 {
        for &start in &starts {
            let raw_start = start + i64::from(offset);
            let raw_end = raw_start + i64::from(LEN);
            let reachable = raw_start >= 0 && raw_end <= DISC_FRAMES;
            match plan(start, LEN, offset) {
                Ok(p) => {
                    assert!(
                        reachable,
                        "offset {offset} start {start} should be unavailable"
                    );
                    let raw = simulated_drive_read(p.first_lba, p.sector_count, offset);
                    let got = p.window(&raw).expect("window fits the sectors read");
                    assert_eq!(
                        got,
                        true_audio(start, LEN).as_slice(),
                        "offset {offset} start {start}"
                    );
                }
                Err(u) => {
                    assert!(
                        !reachable,
                        "offset {offset} start {start} should be readable"
                    );
                    let len = i64::from(LEN);
                    assert_eq!(u.frames_before as i64, (-raw_start).clamp(0, len));
                    assert_eq!(u.frames_after as i64, (raw_end - DISC_FRAMES).clamp(0, len));
                }
            }
        }
    }
}

#[test]
fn positive_offset_skips_into_the_first_sector_and_cannot_reach_the_end() {
    let p = plan(0, 588, 6).unwrap();
    assert_eq!((p.first_lba, p.skip_frames, p.sector_count), (0, 6, 2));

    // The last 100 frames of the disc sit 6 frames beyond the readable area: needs lead-out.
    let err = plan(DISC_FRAMES - 100, 100, 6).unwrap_err();
    assert_eq!((err.frames_before, err.frames_after), (0, 6));
}

#[test]
fn negative_offset_cannot_reach_the_start_and_reads_earlier_sectors() {
    // The first 6 frames sit before the readable area: needs lead-in.
    let err = plan(0, 588, -6).unwrap_err();
    assert_eq!((err.frames_before, err.frames_after), (6, 0));

    let p = plan(588, 588, -6).unwrap();
    assert_eq!((p.first_lba, p.skip_frames), (0, 582));
}

#[test]
fn reads_starting_exactly_on_a_track_boundary_use_the_right_sectors() {
    let boundary = 15_000 * i64::from(FRAMES_PER_SECTOR);
    let readable = 0..45_000 * i64::from(FRAMES_PER_SECTOR);
    let late = plan_read(boundary, 588, SampleOffset(6), readable.clone()).unwrap();
    assert_eq!((late.first_lba, late.skip_frames), (15_000, 6));
    let early = plan_read(boundary, 588, SampleOffset(-6), readable.clone()).unwrap();
    assert_eq!((early.first_lba, early.skip_frames), (14_999, 582));
    let none = plan_read(boundary, 588, SampleOffset(0), readable).unwrap();
    assert_eq!(
        (none.first_lba, none.skip_frames, none.sector_count),
        (15_000, 0, 1)
    );
}

#[test]
fn a_read_that_ends_exactly_on_a_sector_boundary_needs_no_extra_sector() {
    let p = plan(588, 588 * 2, 0).unwrap();
    assert_eq!((p.first_lba, p.sector_count, p.skip_frames), (1, 2, 0));
}

#[test]
fn unavailable_reads_report_counts_and_carry_no_audio() {
    // Entirely outside the readable area on either side.
    let below = plan_read(-5000, 100, SampleOffset(0), 0..DISC_FRAMES).unwrap_err();
    assert_eq!((below.frames_before, below.frames_after), (100, 0));
    let above = plan_read(DISC_FRAMES + 50, 100, SampleOffset(0), 0..DISC_FRAMES).unwrap_err();
    assert_eq!((above.frames_before, above.frames_after), (0, 100));
    assert!(above.to_string().contains("100"));
}

#[test]
fn empty_read_is_trivially_available() {
    let p = plan(1234, 0, 5000).unwrap();
    assert_eq!((p.sector_count, p.frames), (0, 0));
    assert_eq!(p.window(&[]).unwrap(), &[] as &[u8]);
}

#[test]
fn window_refuses_a_buffer_shorter_than_the_planned_sectors() {
    let p = plan(0, 1000, 0).unwrap();
    let short = vec![0u8; BYTES_PER_SECTOR];
    assert!(p.window(&short).is_none());
}

#[test]
fn database_values_translate_through_one_explicit_function() {
    // AccurateRip publishes "+6" for drives whose audio appears 6 frames late.
    let ar = SampleOffset::from_database(6, DatabaseConvention::AccurateRip);
    assert_eq!(ar, SampleOffset(6));
    assert_eq!(ar.to_database(DatabaseConvention::AccurateRip), 6);

    let negated = SampleOffset::from_database(6, DatabaseConvention::Negated);
    assert_eq!(negated, SampleOffset(-6));
    assert_eq!(negated.to_database(DatabaseConvention::Negated), 6);

    for v in [-2000, -1, 0, 1, 667, 2000] {
        for c in [DatabaseConvention::AccurateRip, DatabaseConvention::Negated] {
            assert_eq!(SampleOffset::from_database(v, c).to_database(c), v);
        }
    }
}

#[test]
fn offsets_display_with_an_explicit_sign() {
    assert_eq!(SampleOffset(6).to_string(), "+6");
    assert_eq!(SampleOffset(-30).to_string(), "-30");
    assert_eq!(SampleOffset(0).to_string(), "0");
}
