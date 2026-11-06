use drive_discovery::{parse_inquiry, DriveInfo, Evidence};
use mmc_transport::{BusType, WindowsDeviceInfo};

const INQUIRY: &[u8] = include_bytes!("../../../tests/fixtures/inquiry/synthetic_cd_dvd_rom.bin");

fn windows_info() -> WindowsDeviceInfo {
    WindowsDeviceInfo {
        letter: 'G',
        instance_id: Some(r"SCSI\CDROM&VEN_HP_HLDS&PROD_DVDROM_DUD1N\4&00000000&0&000400".into()),
        friendly_name: Some("hp HLDS DVDROM DUD1N".into()),
        bus_type: BusType::Sata,
        driver_version: Some("10.0.26100.9711".into()),
        driver_provider: Some("Microsoft".into()),
        driver_date: Some("2006-06-21".into()),
    }
}

#[test]
fn identity_and_windows_driver_are_separate_labelled_facts() {
    let info = DriveInfo::from_parts('G', Ok(parse_inquiry(INQUIRY).unwrap()), Ok(windows_info()));

    let inquiry = info.identity.value.as_ref().unwrap();
    assert_eq!(inquiry.revision, "T001");
    assert_eq!(info.identity.evidence, Evidence::Advertised);
    assert!(info.identity.source.contains("SCSI INQUIRY"));

    let driver = info.windows_driver.value.as_ref().unwrap();
    assert_eq!(driver.version.as_deref(), Some("10.0.26100.9711"));
    assert!(info.windows_driver.source.contains("Windows"));
    assert_ne!(inquiry.revision, driver.version.clone().unwrap());

    assert_eq!(info.transport.value.as_deref(), Some("SATA"));
    assert!(info.instance_path.as_deref().unwrap().contains("CDROM"));
}

#[test]
fn failed_inquiry_is_unknown_with_the_reason_and_keeps_driver_info() {
    let info = DriveInfo::from_parts('G', Err("device not ready".into()), Ok(windows_info()));
    assert!(info.identity.value.is_none());
    assert_eq!(info.identity.evidence, Evidence::Unknown);
    assert!(info.identity.source.contains("device not ready"));
    assert!(info.windows_driver.value.is_some());
}

#[test]
fn failed_windows_lookup_is_unknown_and_keeps_inquiry() {
    let info = DriveInfo::from_parts(
        'G',
        Ok(parse_inquiry(INQUIRY).unwrap()),
        Err("setupapi failed".into()),
    );
    assert!(info.windows_driver.value.is_none());
    assert_eq!(info.windows_driver.evidence, Evidence::Unknown);
    assert!(info.windows_driver.source.contains("setupapi failed"));
    assert!(info.transport.value.is_none());
    assert!(info.instance_path.is_none());
    assert!(info.identity.value.is_some());
}

#[test]
fn unknown_bus_type_is_reported_as_unknown_not_hidden() {
    let mut win = windows_info();
    win.bus_type = BusType::Unknown;
    let info = DriveInfo::from_parts('G', Err("x".into()), Ok(win));
    assert_eq!(info.transport.value.as_deref(), Some("unknown"));
}

#[test]
fn serializes_with_snake_case_evidence_and_hex_raw_bytes() {
    let info = DriveInfo::from_parts(
        'G',
        Ok(parse_inquiry(INQUIRY).unwrap()),
        Err("no setupapi".into()),
    );
    let json = serde_json::to_value(&info).unwrap();
    assert_eq!(json["identity"]["evidence"], "advertised");
    assert_eq!(json["windows_driver"]["evidence"], "unknown");
    assert_eq!(json["windows_driver"]["value"], serde_json::Value::Null);
    assert_eq!(json["letter"], "G");
    let raw = json["identity"]["value"]["raw"].as_str().unwrap();
    assert!(raw.starts_with("0580"), "raw hex was {raw}");
    assert_eq!(raw.len(), 72);
}
