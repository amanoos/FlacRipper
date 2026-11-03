use drive_discovery::{parse_cd_capabilities, parse_configuration, ParseError};

// Synthetic responses built from the MMC layouts (not captured from a real drive).
const CONFIG: &[u8] =
    include_bytes!("../../../tests/fixtures/get_config/synthetic_cd_rom_dvd_rom.bin");
const PAGE_2A: &[u8] = include_bytes!("../../../tests/fixtures/mode_sense/synthetic_page_2a.bin");

#[test]
fn header_gives_current_profile_and_profile_list() {
    let cfg = parse_configuration(CONFIG).unwrap();
    assert_eq!(cfg.current_profile, 0x0008);
    assert_eq!(cfg.current_profile_name(), "CD-ROM");
    let profiles: Vec<(u16, bool)> = cfg.profiles.iter().map(|p| (p.number, p.current)).collect();
    assert_eq!(profiles, vec![(0x0010, false), (0x0008, true)]);
    assert_eq!(cfg.profiles[0].name(), "DVD-ROM");
}

#[test]
fn features_are_named_and_carry_version_and_flags() {
    let cfg = parse_configuration(CONFIG).unwrap();
    let codes: Vec<u16> = cfg.features.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![0x0000, 0x0001, 0x001E]);
    let names: Vec<String> = cfg.features.iter().map(|f| f.name()).collect();
    assert_eq!(names, vec!["Profile List", "Core", "CD Read"]);
    let core = &cfg.features[1];
    assert_eq!(core.version, 2);
    assert!(core.persistent);
    assert!(core.current);
    assert_eq!(core.data, vec![0, 0, 0, 2, 3, 0, 0, 0]);
}

#[test]
fn cd_read_feature_exposes_c2_cd_text_and_digital_audio_play_flags() {
    let cd_read = parse_configuration(CONFIG).unwrap().cd_read().unwrap();
    assert!(cd_read.c2_flags);
    assert!(cd_read.cd_text);
    assert!(cd_read.digital_audio_play);
}

#[test]
fn missing_cd_read_feature_is_none_not_false() {
    let mut data = CONFIG[..32].to_vec();
    data[3] = 28; // declared length now covers only the first two features
    let cfg = parse_configuration(&data).unwrap();
    assert!(cfg.cd_read().is_none());
}

#[test]
fn raw_bytes_are_kept_and_serialized_as_hex() {
    let cfg = parse_configuration(CONFIG).unwrap();
    assert_eq!(cfg.raw, CONFIG);
    let json = serde_json::to_value(&cfg).unwrap();
    assert!(json["raw"].as_str().unwrap().starts_with("00000024"));
}

#[test]
fn response_shorter_than_the_header_is_an_error() {
    assert_eq!(
        parse_configuration(&CONFIG[..5]),
        Err(ParseError::Truncated { need: 8, got: 5 })
    );
    assert!(parse_configuration(&[]).is_err());
}

#[test]
fn descriptor_cut_in_the_middle_is_an_error() {
    assert!(matches!(
        parse_configuration(&CONFIG[..36]),
        Err(ParseError::Truncated { .. })
    ));
}

#[test]
fn descriptor_length_running_past_the_data_is_an_error() {
    let mut data = CONFIG.to_vec();
    data[8 + 3] = 0xFF; // first descriptor claims 255 bytes of data
    assert!(matches!(
        parse_configuration(&data),
        Err(ParseError::Truncated { .. })
    ));
}

#[test]
fn cut_at_a_descriptor_boundary_is_ok_but_marked_incomplete() {
    let cfg = parse_configuration(&CONFIG[..32]).unwrap();
    assert!(!cfg.complete);
    assert_eq!(cfg.features.len(), 2);
    assert!(parse_configuration(CONFIG).unwrap().complete);
}

#[test]
fn unknown_feature_codes_keep_their_data_and_get_a_hex_name() {
    let mut data = CONFIG.to_vec();
    data[8] = 0x7F;
    data[9] = 0xFF;
    let cfg = parse_configuration(&data).unwrap();
    assert_eq!(cfg.features[0].name(), "Unknown feature 0x7FFF");
    assert_eq!(cfg.features[0].data.len(), 8);
}

#[test]
fn no_prefix_of_a_valid_response_panics() {
    for len in 0..=CONFIG.len() {
        let _ = parse_configuration(&CONFIG[..len]);
    }
    for garbage in [[0xFFu8; 64].as_slice(), [0u8; 64].as_slice()] {
        let _ = parse_configuration(garbage);
    }
}

#[test]
fn mode_page_2a_reports_cdda_accuracy_and_c2_bits() {
    let caps = parse_cd_capabilities(PAGE_2A).unwrap();
    assert!(caps.cdda_commands_supported);
    assert!(caps.cdda_stream_accurate);
    assert!(caps.c2_pointers_supported);
    assert!(caps.audio_play);
    assert!(caps.multi_session);
}

#[test]
fn mode_page_2a_with_bits_clear_reports_false() {
    let mut data = PAGE_2A.to_vec();
    data[8 + 5] = 0x00;
    let caps = parse_cd_capabilities(&data).unwrap();
    assert!(!caps.cdda_commands_supported);
    assert!(!caps.cdda_stream_accurate);
    assert!(!caps.c2_pointers_supported);
}

#[test]
fn mode_page_2a_rejects_short_or_wrong_page() {
    assert!(matches!(
        parse_cd_capabilities(&PAGE_2A[..10]),
        Err(ParseError::Truncated { .. })
    ));
    let mut wrong = PAGE_2A.to_vec();
    wrong[8] = 0x08; // caching page, not CD capabilities
    assert!(matches!(
        parse_cd_capabilities(&wrong),
        Err(ParseError::Unexpected(_))
    ));
}

#[test]
fn empty_code_zero_descriptors_are_not_mislabelled_as_the_profile_list() {
    // Seen on real hardware: the drive emits zero-length descriptors with feature code 0x0000.
    let empty = drive_discovery::Feature {
        code: 0,
        version: 0,
        persistent: false,
        current: false,
        data: vec![],
    };
    assert_eq!(empty.name(), "Empty descriptor (code 0x0000)");
    let real = parse_configuration(CONFIG).unwrap();
    assert_eq!(real.features[0].name(), "Profile List");
}

/// CONFIG plus a Drive Serial Number feature (0x0108) carrying 16 bytes of "serial".
fn config_with_serial() -> Vec<u8> {
    let mut d = CONFIG.to_vec();
    d.extend_from_slice(&[0x01, 0x08, 0x01, 0x10]);
    d.extend_from_slice(b"SERIALNUMBER0123");
    let declared = (d.len() - 4) as u32;
    d[..4].copy_from_slice(&declared.to_be_bytes());
    d
}

#[test]
fn the_serial_number_is_zeroed_in_the_parsed_feature_and_in_the_raw_bytes() {
    let original = config_with_serial();
    let mut cfg = parse_configuration(&original).unwrap();
    let serial = cfg.features.iter().find(|f| f.code == 0x0108).unwrap();
    assert_eq!(serial.data, b"SERIALNUMBER0123");

    assert!(cfg.redact_serial_number());

    let serial = cfg.features.iter().find(|f| f.code == 0x0108).unwrap();
    assert_eq!(serial.data, vec![0u8; 16]);
    assert_eq!(cfg.raw.len(), original.len(), "layout must not change");
    assert!(!String::from_utf8_lossy(&cfg.raw).contains("SERIAL"));
    let json = serde_json::to_string(&cfg).unwrap();
    assert!(
        !json.contains("53455249414c"),
        "hex of the serial leaked: {json}"
    );
    // Everything else is untouched.
    let plain = parse_configuration(CONFIG).unwrap();
    assert_eq!(cfg.features[..3], plain.features[..3]);
    assert_eq!(cfg.current_profile, plain.current_profile);
}

#[test]
fn redacting_a_configuration_without_a_serial_number_changes_nothing() {
    let mut cfg = parse_configuration(CONFIG).unwrap();
    let before = cfg.clone();
    assert!(!cfg.redact_serial_number());
    assert_eq!(cfg, before);
}
