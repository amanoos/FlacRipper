use cd_extraction::{
    frame_to_lba, frames_to_bytes, lba_to_frame, lba_to_msf, msf_to_lba, Msf, BYTES_PER_FRAME,
    BYTES_PER_SECTOR, FRAMES_PER_SECTOR,
};

#[test]
fn a_cdda_sector_is_588_stereo_frames_of_four_bytes() {
    assert_eq!(FRAMES_PER_SECTOR, 588);
    assert_eq!(BYTES_PER_FRAME, 4);
    assert_eq!(BYTES_PER_SECTOR, 2352);
    assert_eq!(
        FRAMES_PER_SECTOR as usize * BYTES_PER_FRAME,
        BYTES_PER_SECTOR
    );
}

#[test]
fn lba_and_frame_convert_with_floor_division() {
    assert_eq!(lba_to_frame(0), 0);
    assert_eq!(lba_to_frame(1), 588);
    assert_eq!(lba_to_frame(-1), -588);
    assert_eq!(frame_to_lba(0), 0);
    assert_eq!(frame_to_lba(587), 0);
    assert_eq!(frame_to_lba(588), 1);
    assert_eq!(frame_to_lba(588 * 3 + 5), 3);
    // Lead-in addresses (negative) round toward the sector that contains the frame.
    assert_eq!(frame_to_lba(-1), -1);
    assert_eq!(frame_to_lba(-588), -1);
    assert_eq!(frame_to_lba(-589), -2);
}

#[test]
fn frames_convert_to_bytes() {
    assert_eq!(frames_to_bytes(0), 0);
    assert_eq!(frames_to_bytes(1), 4);
    assert_eq!(frames_to_bytes(588), 2352);
}

#[test]
fn msf_starts_two_seconds_before_lba_zero() {
    assert_eq!(
        lba_to_msf(0),
        Msf {
            minutes: 0,
            seconds: 2,
            frames: 0
        }
    );
    assert_eq!(
        lba_to_msf(75),
        Msf {
            minutes: 0,
            seconds: 3,
            frames: 0
        }
    );
    assert_eq!(
        lba_to_msf(15000),
        Msf {
            minutes: 3,
            seconds: 22,
            frames: 0
        }
    );
}

#[test]
fn msf_round_trips_for_every_lba_on_a_100_minute_disc() {
    for lba in 0..450_000u32 {
        assert_eq!(msf_to_lba(lba_to_msf(lba)), Some(lba), "lba {lba}");
    }
}

#[test]
fn msf_before_the_two_second_offset_or_out_of_range_is_rejected() {
    let bad = |m, s, f| {
        msf_to_lba(Msf {
            minutes: m,
            seconds: s,
            frames: f,
        })
    };
    assert_eq!(bad(0, 1, 74), None);
    assert_eq!(bad(0, 0, 0), None);
    assert_eq!(bad(0, 2, 75), None);
    assert_eq!(bad(0, 60, 0), None);
    assert_eq!(bad(0, 2, 0), Some(0));
}

#[test]
fn msf_displays_as_mm_ss_ff() {
    assert_eq!(lba_to_msf(15000).to_string(), "03:22:00");
    assert_eq!(lba_to_msf(0).to_string(), "00:02:00");
}
