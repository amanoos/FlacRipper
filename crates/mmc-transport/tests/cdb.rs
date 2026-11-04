use mmc_transport::allowlist::is_allowed;
use mmc_transport::Cdb;

#[test]
fn test_unit_ready_is_six_zero_bytes() {
    assert_eq!(Cdb::test_unit_ready().as_bytes(), &[0, 0, 0, 0, 0, 0]);
}

#[test]
fn inquiry_encodes_allocation_length() {
    assert_eq!(Cdb::inquiry(36).as_bytes(), &[0x12, 0, 0, 0, 0x24, 0]);
}

#[test]
fn get_configuration_encodes_start_feature_and_length() {
    let cdb = Cdb::get_configuration(0x0000, 0x0400);
    assert_eq!(cdb.as_bytes(), &[0x46, 0, 0, 0, 0, 0, 0, 0x04, 0x00, 0]);
    let cdb = Cdb::get_configuration(0x001E, 0x0010);
    assert_eq!(
        cdb.as_bytes(),
        &[0x46, 0, 0x00, 0x1E, 0, 0, 0, 0x00, 0x10, 0]
    );
}

#[test]
fn read_toc_full_toc_with_msf() {
    let cdb = Cdb::read_toc(2, true, 1, 0x0400);
    assert_eq!(
        cdb.as_bytes(),
        &[0x43, 0x02, 0x02, 0, 0, 0, 1, 0x04, 0x00, 0]
    );
}

#[test]
fn read_toc_formatted_toc_lba() {
    let cdb = Cdb::read_toc(0, false, 1, 804);
    assert_eq!(cdb.as_bytes(), &[0x43, 0, 0, 0, 0, 0, 1, 0x03, 0x24, 0]);
}

#[test]
fn read_capacity_is_ten_byte_cdb() {
    let mut want = [0u8; 10];
    want[0] = 0x25;
    assert_eq!(Cdb::read_capacity10().as_bytes(), &want);
}

#[test]
fn read_cd_requests_cdda_user_data_only() {
    let cdb = Cdb::read_cd(0x10, 26, false);
    assert_eq!(
        cdb.as_bytes(),
        &[0xBE, 0x04, 0, 0, 0, 0x10, 0, 0, 26, 0x10, 0, 0]
    );
}

#[test]
fn read_cd_c2_flag_sets_error_info_bits() {
    let cdb = Cdb::read_cd(0x00ABCDEF, 0x010203, true);
    assert_eq!(
        cdb.as_bytes(),
        &[0xBE, 0x04, 0x00, 0xAB, 0xCD, 0xEF, 0x01, 0x02, 0x03, 0x12, 0, 0]
    );
}

#[test]
fn read10_encodes_lba_and_length() {
    let cdb = Cdb::read10(0x00001234, 8);
    assert_eq!(cdb.as_bytes(), &[0x28, 0, 0, 0, 0x12, 0x34, 0, 0, 8, 0]);
}

#[test]
fn mode_sense10_cd_capabilities_page() {
    let cdb = Cdb::mode_sense10(0x2A, 256);
    assert_eq!(
        cdb.as_bytes(),
        &[0x5A, 0x08, 0x2A, 0, 0, 0, 0, 0x01, 0x00, 0]
    );
}

#[test]
fn get_event_status_polled_media_class() {
    let cdb = Cdb::get_event_status_media(8);
    assert_eq!(cdb.as_bytes(), &[0x4A, 0x01, 0, 0, 0x10, 0, 0, 0, 8, 0]);
}

#[test]
fn disc_and_track_information() {
    assert_eq!(
        Cdb::read_disc_information(34).as_bytes(),
        &[0x51, 0, 0, 0, 0, 0, 0, 0, 34, 0]
    );
    assert_eq!(
        Cdb::read_track_information_by_track(1, 48).as_bytes(),
        &[0x52, 0x01, 0, 0, 0, 1, 0, 0, 48, 0]
    );
}

#[test]
fn every_builder_produces_an_allowlisted_opcode() {
    let all = [
        Cdb::test_unit_ready(),
        Cdb::inquiry(36),
        Cdb::get_configuration(0, 8),
        Cdb::read_toc(0, false, 1, 4),
        Cdb::read_capacity10(),
        Cdb::read_cd(0, 1, false),
        Cdb::read10(0, 1),
        Cdb::mode_sense10(0x2A, 8),
        Cdb::get_event_status_media(8),
        Cdb::read_disc_information(32),
        Cdb::read_track_information_by_track(1, 32),
    ];
    for cdb in all {
        assert!(is_allowed(cdb.opcode()), "opcode {:#04x}", cdb.opcode());
    }
}

#[test]
fn only_the_documented_read_only_opcodes_are_allowed() {
    let mut want = vec![
        0x00, 0x12, 0x46, 0x43, 0x25, 0xBE, 0x28, 0xA8, 0x5A, 0x4A, 0x51, 0x52,
    ];
    want.sort_unstable();
    let allowed: Vec<u8> = (0..=255u8).filter(|&op| is_allowed(op)).collect();
    assert_eq!(allowed, want);
}

#[test]
fn write_erase_format_and_eject_opcodes_are_rejected() {
    // WRITE(10), WRITE(12), WRITE AND VERIFY, FORMAT UNIT, START STOP UNIT (eject/load),
    // BLANK, SEND CUESHEET, RESERVE TRACK, CLOSE TRACK, WRITE BUFFER (firmware), MODE SELECT(10).
    for op in [
        0x2A, 0xAA, 0x2E, 0x04, 0x1B, 0xA1, 0x5D, 0x53, 0x5B, 0x3B, 0x55,
    ] {
        assert!(!is_allowed(op), "opcode {op:#04x} must be rejected");
    }
}

#[test]
fn read_cd_sub_asks_for_the_raw_subchannel_with_or_without_user_data() {
    let only = Cdb::read_cd_sub(0x0001_0203, 5, false);
    assert_eq!(
        only.as_bytes(),
        &[0xBE, 0x04, 0x00, 0x01, 0x02, 0x03, 0, 0, 5, 0x00, 0x01, 0]
    );
    let with = Cdb::read_cd_sub(16, 1, true);
    assert_eq!(
        with.as_bytes(),
        &[0xBE, 0x04, 0, 0, 0, 16, 0, 0, 1, 0x10, 0x01, 0]
    );
    // The same opcode the allowlist already holds: nothing new is sent to the drive.
    assert!(is_allowed(only.opcode()));
}
